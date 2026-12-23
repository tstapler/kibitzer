//! Rust arm of Remove Setting Method: `remove-setting-method-rust`. A non-`pub` inherent
//! `set_<field>(&mut self, v)` whose whole body is `self.<field> = v` and whose only callers
//! are the type's own constructors (`new`, `new_*`, `with_*`, `from_*`, `default`).
//!
//! Rust has no call edges, so callers are every `set_*` identifier in the repo's `.rs` files,
//! matched by name alone (a same-named setter on another type suppresses the finding, never
//! adds one). A setter nothing calls is not reported: rustc's `dead_code` lint already does.
//! See docs/remove-setting-method-false-positives.md.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::arch_model::ArchModel;
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::{GrammarCache, Language};
use crate::checkers::is_test_file;
use crate::checkers::rust_errors::{FindingParts, MessageBuilder};
use crate::config::ArchitectureConfig;
use crate::node_kind::RustKind;
use crate::rust_fields::has_self_parameter;
use crate::rust_syntax::RustProdContext;

const CHECK: &str = "remove-setting-method-rust";
const SETTER_PREFIX: &str = "set_";

pub struct RemoveSettingMethodRustChecker;

impl ArchModelChecker for RemoveSettingMethodRustChecker {
    fn name(&self) -> &str {
        CHECK
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let mut setters = Vec::new();
        let mut uses: HashMap<String, Vec<Use>> = HashMap::new();
        for file in rust_files(model) {
            let Ok(source) = std::fs::read_to_string(&file) else {
                continue;
            };
            if !source.contains(SETTER_PREFIX) {
                continue;
            }
            let Ok(tree) = GrammarCache::new().parse(Language::Rust, &source) else {
                continue;
            };
            let in_scope = !is_test_file(file.strip_prefix(&model.repo_root).unwrap_or(&file));
            let mut scan = Scan {
                source: &source,
                file: &file,
                prod: RustProdContext::new(tree.root_node(), source.as_bytes()),
                candidates: in_scope,
                setters: &mut setters,
                uses: &mut uses,
            };
            scan.walk(tree.root_node());
        }
        let mut messages = MessageBuilder::default();
        let mut findings: Vec<ArchFinding> = setters
            .iter()
            .filter_map(|s| {
                let used = uses.get(&s.name)?;
                let only_constructors = used
                    .iter()
                    .all(|u| u.constructor_of.as_ref() == Some(&s.type_name));
                (only_constructors
                    && called_once_per_constructor(used)
                    && writes_field_alone(s, &setters))
                .then(|| finding(s, &mut messages))
            })
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

/// A constructor argument replaces the setter only if each constructor calls it once.
fn called_once_per_constructor(used: &[Use]) -> bool {
    let mut seen = std::collections::HashSet::new();
    used.iter()
        .all(|u| u.site.as_ref().is_some_and(|k| seen.insert(k.clone())))
}

/// Two setters writing one field mean the field is set more than once.
fn writes_field_alone(s: &Setter, all: &[Setter]) -> bool {
    all.iter()
        .filter(|o| o.type_name == s.type_name && o.field == s.field)
        .count()
        == 1
}

fn rust_files(model: &ArchModel) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = model
        .packages
        .values()
        .flat_map(|p| p.files.iter())
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        .cloned()
        .collect();
    files.sort();
    files.dedup();
    files
}

struct Setter {
    type_name: String,
    name: String,
    field: String,
    file: PathBuf,
    line: usize,
}

/// One mention of a `set_*` name outside its own `fn` declaration.
struct Use {
    /// The impl type of the constructor the mention is a plain method call inside, if it is one.
    constructor_of: Option<String>,
    /// The (file, node id) of that constructor, to spot several calls from one constructor.
    site: Option<(PathBuf, usize)>,
}

fn finding(s: &Setter, messages: &mut MessageBuilder) -> ArchFinding {
    ArchFinding {
        related_files: Vec::new(),
        file: Some(s.file.clone()),
        line: Some(s.line),
        message: messages.build(&FindingParts {
            check: CHECK,
            symbol: &format!("{}::{}", s.type_name, s.name),
            line: s.line,
            problem: &format!(
                "only constructors call it, so `{}` is effectively set once",
                s.field
            ),
            fix: &format!(
                "take `{}` as a constructor argument and remove the setter (Fowler, Remove Setting Method)",
                s.field
            ),
        }),
        severity_override: None,
        operation: None,
    }
}

struct Scan<'a> {
    source: &'a str,
    file: &'a Path,
    prod: RustProdContext<'a>,
    candidates: bool,
    setters: &'a mut Vec<Setter>,
    uses: &'a mut HashMap<String, Vec<Use>>,
}

impl Scan<'_> {
    fn text(&self, node: Node) -> &str {
        &self.source[node.start_byte()..node.end_byte()]
    }

    fn walk(&mut self, node: Node) {
        match RustKind::of(node) {
            RustKind::FunctionItem => {
                if self.candidates && self.prod.is_production(node) {
                    self.record_setter(node);
                }
            }
            RustKind::Identifier | RustKind::FieldIdentifier => self.record_use(node),
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child);
        }
    }

    fn record_setter(&mut self, function: Node) {
        if let Some(setter) = self.setter_of(function) {
            self.setters.push(setter);
        }
    }

    fn setter_of(&self, function: Node) -> Option<Setter> {
        let name = function.child_by_field_name("name")?;
        let name_text = self.text(name);
        if name_text.len() <= SETTER_PREFIX.len()
            || !name_text.starts_with(SETTER_PREFIX)
            || self.is_public(function)
            || function.child_by_field_name("return_type").is_some()
        {
            return None;
        }
        let type_name = self.inherent_impl_type(function)?;
        let field = self.assigned_field(function)?;
        Some(Setter {
            type_name,
            name: name_text.to_string(),
            field,
            file: self.file.to_path_buf(),
            line: function.start_position().row + 1,
        })
    }

    /// Plain `pub`; `pub(crate)`, `pub(super)` and `pub(in ..)` are crate-internal.
    fn is_public(&self, function: Node) -> bool {
        let mut cursor = function.walk();
        function
            .children(&mut cursor)
            .find(|c| RustKind::of(*c) == RustKind::VisibilityModifier)
            .is_some_and(|v| v.named_child_count() == 0)
    }

    /// The type of the inherent `impl` block directly enclosing `function`.
    fn inherent_impl_type(&self, function: Node) -> Option<String> {
        let list = function.parent()?;
        let imp = list.parent()?;
        if RustKind::of(list) != RustKind::DeclarationList
            || RustKind::of(imp) != RustKind::ImplItem
            || imp.child_by_field_name("trait").is_some()
        {
            return None;
        }
        let ty = imp.child_by_field_name("type")?;
        Some(strip_generics(self.text(ty)))
    }

    /// The field, when the signature is `(&mut self, v)` and the body is only `self.field = v`.
    fn assigned_field(&self, function: Node) -> Option<String> {
        let params = function.child_by_field_name("parameters")?;
        let mut cursor = params.walk();
        let list: Vec<Node> = params.named_children(&mut cursor).collect();
        let [receiver, value] = list.as_slice() else {
            return None;
        };
        let squashed: String = self.text(*receiver).split_whitespace().collect();
        if squashed != "&mutself" || !has_self_parameter(function, self.source) {
            return None;
        }
        let param = self.text(value.child_by_field_name("pattern")?).to_string();
        let body = function.child_by_field_name("body")?;
        let mut cursor = body.walk();
        let mut statements = body.named_children(&mut cursor);
        let only = statements.next()?;
        if statements.next().is_some() {
            return None;
        }
        let assign = if RustKind::of(only) == RustKind::ExpressionStatement {
            only.named_child(0)?
        } else {
            only
        };
        if RustKind::of(assign) != RustKind::AssignmentExpression {
            return None;
        }
        let (left, right) = (
            assign.child_by_field_name("left")?,
            assign.child_by_field_name("right")?,
        );
        let on_self = RustKind::of(left) == RustKind::FieldExpression
            && self.text(left.child_by_field_name("value")?) == "self"
            && RustKind::of(right) == RustKind::Identifier
            && self.text(right) == param;
        if !on_self {
            return None;
        }
        Some(self.text(left.child_by_field_name("field")?).to_string())
    }

    fn record_use(&mut self, node: Node) {
        let name = self.text(node);
        if !name.starts_with(SETTER_PREFIX) {
            return;
        }
        let parent = node.parent();
        if parent.is_some_and(|p| {
            RustKind::of(p) == RustKind::FunctionItem
                && p.child_by_field_name("name")
                    .is_some_and(|n| n.id() == node.id())
        }) {
            return;
        }
        let (constructor_of, site) = match self.constructor_calling(node) {
            Some((ty, id)) => (Some(ty), Some((self.file.to_path_buf(), id))),
            None => (None, None),
        };
        self.uses.entry(name.to_string()).or_default().push(Use {
            constructor_of,
            site,
        });
    }

    /// The impl type when `node` is the method name of a plain `recv.set_x(..)` call written
    /// directly in a constructor body (not in a closure, a macro, or a test).
    fn constructor_calling(&self, node: Node) -> Option<(String, usize)> {
        let field_expr = node.parent()?;
        if RustKind::of(node) != RustKind::FieldIdentifier
            || RustKind::of(field_expr) != RustKind::FieldExpression
            || !crate::rust_fields::is_callee(field_expr)
            || !self.prod.is_production(node)
        {
            return None;
        }
        let mut cur = field_expr.parent();
        while let Some(n) = cur {
            match RustKind::of(n) {
                RustKind::ClosureExpression => return None,
                _ if matches!(
                    n.kind(),
                    "for_expression" | "while_expression" | "loop_expression"
                ) =>
                {
                    return None;
                }
                RustKind::FunctionItem => {
                    let ty = self.constructor_type(n)?;
                    let receiver = field_expr.child_by_field_name("value")?;
                    return self
                        .is_local_of_type(n, receiver, &ty)
                        .then_some((ty, n.id()));
                }
                _ => cur = n.parent(),
            }
        }
        None
    }

    /// True when `receiver` is a local bound only by `let x = Type { .. }` / `Type::..(..)` (or
    /// `Self`) in `function`; parameters and unknown bindings could be another type.
    fn is_local_of_type(&self, function: Node, receiver: Node, ty: &str) -> bool {
        if RustKind::of(receiver) != RustKind::Identifier {
            return false;
        }
        let name = self.text(receiver);
        let mut bindings = Vec::new();
        collect_lets(function, self.source, name, &mut bindings);
        !bindings.is_empty()
            && bindings.iter().all(|value| {
                let head = match RustKind::of(*value) {
                    RustKind::StructExpression => value
                        .child_by_field_name("name")
                        .map(|n| strip_generics(self.text(n))),
                    RustKind::CallExpression => {
                        value.child_by_field_name("function").and_then(|f| {
                            let path = strip_generics(self.text(f));
                            path.split("::")
                                .next()
                                .filter(|_| path.contains("::"))
                                .map(str::to_string)
                        })
                    }
                    _ => None,
                };
                head.is_some_and(|h| h == ty || h == "Self")
            })
    }

    fn constructor_type(&self, function: Node) -> Option<String> {
        let name = self.text(function.child_by_field_name("name")?);
        let is_constructor = !has_self_parameter(function, self.source)
            && (matches!(name, "new" | "default")
                || ["new_", "with_", "from_"]
                    .iter()
                    .any(|p| name.starts_with(p)));
        if !is_constructor {
            return None;
        }
        self.inherent_impl_type(function)
    }
}

/// Initializers of every `let name = ..` under `node`; a `let` with no initializer is
/// recorded as the declaration itself so it never matches a constructor expression.
fn collect_lets<'t>(node: Node<'t>, source: &str, name: &str, out: &mut Vec<Node<'t>>) {
    if RustKind::of(node) == RustKind::LetDeclaration
        && let Some(pattern) = node.child_by_field_name("pattern")
        && pattern
            .utf8_text(source.as_bytes())
            .is_ok_and(|t| t == name)
    {
        out.push(node.child_by_field_name("value").unwrap_or(node));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_lets(child, source, name, out);
    }
}

fn strip_generics(name: &str) -> String {
    name.split('<').next().unwrap_or(name).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempRepo;

    fn run_files(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        let mut all = vec![("Cargo.toml", "[package]\nname = \"app\"\n")];
        all.extend_from_slice(files);
        TempRepo::new("remove-setting-method-rust", &all)
            .run_registry_entry(CHECK, &ArchitectureConfig::default())
            .expect("check runs")
    }

    fn run(src: &str) -> Vec<ArchFinding> {
        run_files(&[("src/lib.rs", src)])
    }

    const TYPE: &str = "pub struct Conn { name: String, n: u32 }\n";
    const SETTER: &str = "    fn set_name(&mut self, v: String) { self.name = v; }\n";

    fn imp(body: &str) -> String {
        format!("{TYPE}impl Conn {{\n{SETTER}{body}}}\n")
    }

    const NEW_CALLS: &str = "    pub fn new(n: String) -> Self {\n        let mut c = Conn { name: String::new(), n: 0 };\n        c.set_name(n);\n        c\n    }\n";

    #[test]
    fn fires_when_only_the_constructor_calls_the_setter() {
        let found = run(&imp(NEW_CALLS));
        assert_eq!(found.len(), 1, "{found:?}");
        let msg = &found[0].message;
        assert!(
            msg.starts_with("remove-setting-method-rust: Conn::set_name (line 3)"),
            "{msg}"
        );
        assert!(msg.contains("`name`"), "{msg}");
        assert!(msg.contains("Remove Setting Method"), "{msg}");
    }

    #[test]
    fn fires_for_crate_visible_setters_and_every_constructor_name() {
        for ctor in ["new", "new_with_name", "with_name", "from_name", "default"] {
            let body = NEW_CALLS.replace("fn new(", &format!("fn {ctor}("));
            let src = imp(&body).replace("    fn set_name", "    pub(crate) fn set_name");
            assert_eq!(run(&src).len(), 1, "{ctor}");
        }
    }

    #[test]
    fn fires_for_a_generic_type() {
        let src = "pub struct W<T> { v: T }\nimpl<T> W<T> {\n    fn set_v(&mut self, x: T) { self.v = x }\n    pub fn new(x: T, y: T) -> Self { let mut w = W { v: y }; w.set_v(x); w }\n}\n";
        assert_eq!(run(src).len(), 1);
    }

    #[test]
    fn is_silent_when_the_constructor_calls_the_setter_in_a_loop() {
        let body = "    pub fn new() -> Self {\n        let mut c = Conn { name: String::new(), n: 0 };\n        for i in 0..3 { c.set_name(i.to_string()); }\n        c\n    }\n";
        assert!(run(&imp(body)).is_empty());
    }

    #[test]
    fn is_silent_when_one_constructor_calls_the_setter_twice() {
        let body = "    pub fn new() -> Self {\n        let mut c = Conn { name: String::new(), n: 0 };\n        c.set_name(String::new());\n        c.set_name(String::new());\n        c\n    }\n";
        assert!(run(&imp(body)).is_empty());
    }

    #[test]
    fn is_silent_when_two_setters_write_the_same_field() {
        let body = "    fn set_name2(&mut self, v: String) { self.name = v; }\n    pub fn new() -> Self {\n        let mut c = Conn { name: String::new(), n: 0 };\n        c.set_name(String::new());\n        c.set_name2(String::new());\n        c\n    }\n";
        assert!(run(&imp(body)).is_empty());
    }

    #[test]
    fn is_silent_when_the_setter_is_called_outside_a_constructor() {
        let body =
            format!("{NEW_CALLS}    pub fn rename(&mut self, n: String) {{ self.set_name(n); }}\n");
        assert!(run(&imp(&body)).is_empty());
    }

    #[test]
    fn is_silent_when_another_file_calls_the_setter() {
        let other =
            "use crate::Conn;\npub fn rename(c: &mut Conn) { c.set_name(String::new()); }\n";
        let lib = format!("mod other;\n{}", imp(NEW_CALLS));
        assert!(run_files(&[("src/lib.rs", &lib), ("src/other.rs", other)]).is_empty());
    }

    #[test]
    fn is_silent_for_a_setter_nothing_calls() {
        assert!(run(&imp("")).is_empty(), "rustc dead_code reports this");
    }

    #[test]
    fn is_silent_for_a_public_setter() {
        let src = imp(NEW_CALLS).replace("    fn set_name", "    pub fn set_name");
        assert!(run(&src).is_empty());
    }

    #[test]
    fn is_silent_for_a_setter_that_does_more_than_assign() {
        for setter in [
            "    fn set_name(&mut self, v: String) { if v.is_empty() { return; } self.name = v; }\n",
            "    fn set_name(&mut self, v: String) { self.name = v; self.n += 1; }\n",
            "    fn set_name(&mut self, v: String) { self.name = v.trim().to_string(); }\n",
            "    fn set_name(&mut self, v: String) { self.name = v.clone(); }\n",
            "    fn set_name(&mut self, v: String, w: u32) { self.name = v; }\n",
            "    fn set_name(&mut self) { self.name = String::new(); }\n",
            "    fn set_name(&self, v: String) { self.name = v; }\n",
        ] {
            let src = imp(NEW_CALLS).replace(SETTER, setter);
            assert!(run(&src).is_empty(), "{setter}");
        }
    }

    #[test]
    fn is_silent_for_a_fluent_setter_that_returns_the_receiver() {
        let setter = "    fn set_name(&mut self, v: String) -> &mut Self { self.name = v; self }\n";
        assert!(run(&imp(NEW_CALLS).replace(SETTER, setter)).is_empty());
    }

    #[test]
    fn is_silent_for_a_trait_method_implementation() {
        let src = "pub trait Named { fn set_name(&mut self, v: String); }\npub struct C { name: String }\nimpl Named for C {\n    fn set_name(&mut self, v: String) { self.name = v; }\n}\nimpl C {\n    pub fn new(n: String) -> Self { let mut c = C { name: String::new() }; c.set_name(n); c }\n}\n";
        assert!(run(src).is_empty());
    }

    #[test]
    fn is_silent_when_a_closure_or_macro_makes_the_call() {
        let in_closure = NEW_CALLS.replace("c.set_name(n);", "let f = |s| c.set_name(s); f(n);");
        assert!(run(&imp(&in_closure)).is_empty(), "closure");
        let in_macro = NEW_CALLS.replace("c.set_name(n);", "assert!({ c.set_name(n); true });");
        assert!(run(&imp(&in_macro)).is_empty(), "macro");
    }

    #[test]
    fn is_silent_when_the_setter_is_passed_as_a_value() {
        let src = imp(NEW_CALLS)
            + "pub fn all(v: Vec<(Conn, String)>) { v.into_iter().for_each(|(mut c, s)| Conn::set_name(&mut c, s)); }\n";
        assert!(run(&src).is_empty());
    }

    #[test]
    fn is_silent_when_a_method_of_the_type_calls_it_even_in_a_constructor_like_name() {
        let body = format!(
            "{NEW_CALLS}    pub fn new_name(&mut self, n: String) {{ self.set_name(n); }}\n"
        );
        assert!(
            run(&imp(&body)).is_empty(),
            "takes self, so not a constructor"
        );
    }

    #[test]
    fn is_silent_when_a_constructor_of_another_type_calls_it() {
        let src = imp("")
            + "pub struct Other;\nimpl Other {\n    pub fn new(c: &mut Conn) -> Self { c.set_name(String::new()); Other }\n}\n";
        assert!(run(&src).is_empty());
    }

    #[test]
    fn is_silent_when_the_constructor_calls_the_setter_on_another_type() {
        let src = imp("")
            + "impl Conn {\n    pub fn new(mut o: Other) -> Conn { o.set_name(String::new()); Conn { name: String::new(), n: 0 } }\n}\npub struct Other { name: String }\nimpl Other {\n    pub fn set_name(&mut self, v: String) { self.name = v; }\n}\n";
        assert!(run(&src).is_empty());
    }

    #[test]
    fn a_same_named_call_on_another_type_suppresses_by_name() {
        let src = imp(NEW_CALLS)
            + "pub struct B { name: String }\nimpl B {\n    fn set_name(&mut self, v: String) { self.name = v; }\n    pub fn rename(&mut self) { self.set_name(String::new()); }\n}\n";
        assert!(run(&src).is_empty());
    }

    #[test]
    fn is_silent_for_test_only_setters_and_non_setter_names() {
        let test_only = format!(
            "{TYPE}#[cfg(test)]\nmod tests {{\n    use super::*;\n    impl Conn {{\n{SETTER}{NEW_CALLS}    }}\n}}\n"
        );
        assert!(run(&test_only).is_empty());
        for name in ["reset_name", "setup", "set_", "settle"] {
            let src = imp(NEW_CALLS).replace("set_name", name);
            assert!(run(&src).is_empty(), "{name}");
        }
    }

    #[test]
    fn a_call_from_test_code_keeps_the_setter() {
        let src = imp(NEW_CALLS)
            + "#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn t() { let mut c = Conn::new(String::new()); c.set_name(String::new()); }\n}\n";
        assert!(run(&src).is_empty());
    }

    #[test]
    fn reports_each_setter_in_line_order() {
        let src = "pub struct S { a: u8, b: u8 }\nimpl S {\n    fn set_a(&mut self, v: u8) { self.a = v; }\n    fn set_b(&mut self, v: u8) { self.b = v; }\n    pub fn new() -> Self { let mut s = S { a: 0, b: 0 }; s.set_a(1); s.set_b(2); s }\n}\n";
        let found = run(src);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].line < found[1].line);
    }
}
