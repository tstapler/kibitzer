//! Rust arm of `encapsulate-variable` (`go-encapsulate-variable`): a plain-`pub` field written
//! directly (`x.f = v`, `x.f += v`, `&mut x.f`) from a different file (module) than the one
//! declaring its struct. Syntactic and name-based, like the Go arm.
//!
//! Rust-specific narrowing (`docs/go-encapsulate-variable-false-positives.md`): only plain
//! assignments count (`&mut x.f` is the disjoint-borrow idiom), the receiver must be a function
//! parameter typed `T`/`&mut T` (a local the function built is initialisation), the struct must
//! have an inherent (non-trait) `&mut self` method somewhere (`Drop::drop`/`Iterator::next` do not
//! count; else it is plain data), its name must be unique in the
//! repo, and writes inside its own `impl` blocks are skipped. Known ceilings: receivers that are
//! not parameters (closure args, `for` bindings, call results) are not seen, and a parameter name
//! rebound anywhere in the body (`let` without self-reference, `for`, closure, `match`) is dropped; `pub(crate)` fields
//! are ignored.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::arch_model::ArchModel;
use crate::checker::{GrammarCache, Language};
use crate::node_kind::RustKind;
use crate::rust_syntax::{RustProdContext, is_production_path};

/// A struct declared with at least one plain-`pub` named field.
struct StructDecl {
    file: PathBuf,
    pub_fields: HashSet<String>,
}

/// One direct write to another module's field.
pub struct CrossModuleWrite {
    pub file: PathBuf,
    pub line: usize,
    pub caller: String,
    pub declared_in: PathBuf,
    pub type_name: String,
    pub field: String,
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.start_byte()..node.end_byte()]
}

struct ParsedFile {
    path: PathBuf,
    source: String,
    tree: tree_sitter::Tree,
}

fn rust_files(model: &ArchModel) -> Vec<ParsedFile> {
    let mut paths: Vec<PathBuf> = model
        .packages
        .values()
        .flat_map(|p| p.files.iter().cloned())
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        .filter(|f| {
            let rel = f.strip_prefix(&model.repo_root).unwrap_or(f);
            is_production_path(rel) && !crate::checkers::is_test_file(rel)
        })
        .collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|path| {
            let source = std::fs::read_to_string(&path).ok()?;
            // One cache per file: `GrammarCache` returns the first tree it parsed for a language.
            let tree = GrammarCache::new().parse(Language::Rust, &source).ok()?;
            Some(ParsedFile { path, source, tree })
        })
        .collect()
}

/// Every cross-module direct field write in the model's production Rust files.
pub fn cross_module_writes(model: &ArchModel) -> Vec<CrossModuleWrite> {
    let files = rust_files(model);
    let mut decls: HashMap<String, Option<StructDecl>> = HashMap::new();
    let mut mutators: HashSet<String> = HashSet::new();
    for f in &files {
        let prod = RustProdContext::new(f.tree.root_node(), f.source.as_bytes());
        collect_decls(f, f.tree.root_node(), &prod, &mut decls, &mut mutators);
    }
    // A repeated name is ambiguous without module resolution: drop it.
    let decls: HashMap<String, StructDecl> = decls
        .into_iter()
        .filter_map(|(n, d)| d.map(|d| (n, d)))
        .filter(|(n, _)| mutators.contains(n))
        .collect();
    let repo_modules = repo_module_names(&files);
    let mut out = Vec::new();
    for f in &files {
        let prod = RustProdContext::new(f.tree.root_node(), f.source.as_bytes());
        let mut aliases = HashSet::new();
        collect_aliases(f.tree.root_node(), &f.source, &repo_modules, &mut aliases);
        collect_writes(f, f.tree.root_node(), &prod, &decls, &aliases, &mut out);
    }
    out
}

fn collect_decls(
    f: &ParsedFile,
    node: Node,
    prod: &RustProdContext,
    decls: &mut HashMap<String, Option<StructDecl>>,
    mutators: &mut HashSet<String>,
) {
    match RustKind::of(node) {
        RustKind::StructItem if prod.is_production(node) => record_struct(f, node, decls),
        RustKind::ImplItem if prod.is_production(node) => {
            if let Some(ty) = node.child_by_field_name("type")
                && node.child_by_field_name("trait").is_none()
                && impl_has_mut_self_method(node, &f.source)
            {
                mutators.insert(base_type_name(ty, &f.source));
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_decls(f, child, prod, decls, mutators);
    }
}

fn record_struct(f: &ParsedFile, node: Node, decls: &mut HashMap<String, Option<StructDecl>>) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let name = text(name, &f.source).to_string();
    let mut pub_fields = HashSet::new();
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for field in body.named_children(&mut cursor) {
            if RustKind::of(field) != RustKind::FieldDeclaration {
                continue;
            }
            let mut c = field.walk();
            let is_pub = field
                .children(&mut c)
                .any(|v| v.kind() == "visibility_modifier" && text(v, &f.source) == "pub");
            if is_pub && let Some(n) = field.child_by_field_name("name") {
                pub_fields.insert(text(n, &f.source).to_string());
            }
        }
    }
    let entry = decls.entry(name);
    use std::collections::hash_map::Entry;
    match entry {
        Entry::Vacant(v) => {
            v.insert(Some(StructDecl {
                file: f.path.clone(),
                pub_fields,
            }));
        }
        Entry::Occupied(mut o) => {
            o.insert(None);
        }
    }
}

fn impl_has_mut_self_method(impl_item: Node, source: &str) -> bool {
    let Some(body) = impl_item.child_by_field_name("body") else {
        return false;
    };
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter(|m| RustKind::of(*m) == RustKind::FunctionItem)
        .filter_map(|m| m.child_by_field_name("parameters"))
        .any(|params| {
            let mut c = params.walk();
            params.named_children(&mut c).any(|p| {
                RustKind::of(p) == RustKind::SelfParameter && text(p, source).starts_with("&mut")
            })
        })
}

/// `T` of `&mut T`, `&T`, `Box<T>`-less plain paths: the last path segment, generics dropped.
fn base_type_name(ty: Node, source: &str) -> String {
    let mut node = ty;
    loop {
        match node.kind() {
            "reference_type" | "pointer_type" => match node.child_by_field_name("type") {
                Some(inner) => node = inner,
                None => break,
            },
            "generic_type" => match node.child_by_field_name("type") {
                Some(inner) => node = inner,
                None => break,
            },
            // Only an in-crate path names the declared type; `ext::Account` keeps its full text
            // so it never matches a same-named in-repo struct.
            "scoped_type_identifier" if is_in_crate_path(node, source) => {
                match node.child_by_field_name("name") {
                    Some(inner) => node = inner,
                    None => break,
                }
            }
            _ => break,
        }
    }
    text(node, source).to_string()
}

fn is_in_crate_path(scoped: Node, source: &str) -> bool {
    let first = text(scoped, source).split("::").next().unwrap_or("");
    matches!(first, "crate" | "self" | "super")
}

/// File and directory stems of the scanned files: the first segment of an in-repo `use` path.
fn repo_module_names(files: &[ParsedFile]) -> HashSet<String> {
    let mut names = HashSet::new();
    for f in files {
        names.extend(f.path.file_stem().map(|s| s.to_string_lossy().into_owned()));
        for dir in f.path.parent().into_iter().flat_map(|p| p.components()) {
            names.insert(dir.as_os_str().to_string_lossy().into_owned());
        }
    }
    names
}

/// Local names that may not be the in-repo type: `use path as Name` aliases, and every name
/// imported by a `use` whose path starts outside the crate (`use ext::Account`).
fn collect_aliases(
    node: Node,
    source: &str,
    repo_modules: &HashSet<String>,
    out: &mut HashSet<String>,
) {
    if node.kind() == "use_as_clause"
        && let Some(alias) = node.child_by_field_name("alias")
    {
        out.insert(text(alias, source).to_string());
    }
    if node.kind() == "use_declaration"
        && let Some(arg) = node.child_by_field_name("argument")
    {
        let first = text(arg, source)
            .trim_start_matches("::")
            .split("::")
            .next()
            .unwrap_or("")
            .trim();
        if !matches!(first, "crate" | "self" | "super") && !repo_modules.contains(first) {
            collect_identifiers(arg, source, out);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_aliases(child, source, repo_modules, out);
    }
}

fn collect_writes(
    f: &ParsedFile,
    node: Node,
    prod: &RustProdContext,
    decls: &HashMap<String, StructDecl>,
    aliases: &HashSet<String>,
    out: &mut Vec<CrossModuleWrite>,
) {
    if RustKind::of(node) == RustKind::FunctionItem && prod.is_production(node) {
        scan_function(f, node, decls, aliases, out);
        // Nested functions are visited separately by the recursion below.
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_writes(f, child, prod, decls, aliases, out);
    }
}

fn scan_function(
    f: &ParsedFile,
    func: Node,
    decls: &HashMap<String, StructDecl>,
    aliases: &HashSet<String>,
    out: &mut Vec<CrossModuleWrite>,
) {
    let Some(body) = func.child_by_field_name("body") else {
        return;
    };
    let own_type = crate::symbol_extract::rust_impl_type_name(func, &f.source);
    let generics = generic_names(func, &f.source);
    let mut locals: HashMap<String, String> = HashMap::new();
    if let Some(params) = func.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for p in params.named_children(&mut cursor) {
            if p.kind() == "parameter"
                && let (Some(pat), Some(ty)) = (
                    p.child_by_field_name("pattern"),
                    p.child_by_field_name("type"),
                )
                && pat.kind() == "identifier"
            {
                let ty_name = base_type_name(ty, &f.source);
                // An aliased name may be a different type than the same-named in-repo struct.
                if !generics.contains(&ty_name) && !aliases.contains(&ty_name) {
                    locals.insert(text(pat, &f.source).to_string(), ty_name);
                }
            }
        }
    }
    let mut rebound = HashSet::new();
    collect_rebindings(body, &f.source, &mut rebound);
    locals.retain(|name, _| !rebound.contains(name));
    let caller = function_name(func, &f.source, own_type.as_deref());
    let scope = Scope {
        locals,
        decls,
        own_type: own_type.as_deref(),
        caller: &caller,
    };
    find_writes(f, body, &scope, out);
}

/// Type-parameter names in scope for `func` (its own and its enclosing `impl`/`trait`'s).
fn generic_names(func: Node, source: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut cur = Some(func);
    while let Some(n) = cur {
        if let Some(tp) = n.child_by_field_name("type_parameters") {
            let mut c = tp.walk();
            for p in tp.named_children(&mut c) {
                let name = match p.kind() {
                    "type_parameter" => p.child_by_field_name("name"),
                    "constrained_type_parameter" => p.child_by_field_name("left"),
                    _ => None,
                };
                if let Some(name) = name {
                    names.insert(text(name, source).to_string());
                }
            }
        }
        cur = n.parent();
    }
    names
}

/// Names a `let`, `for`, `if let`/`while let`, `match` arm or closure parameter rebinds inside
/// `node`. A parameter name rebound anywhere in the body is dropped (conservative: the later
/// writes may target the new variable). Nested `fn` items have their own scope.
fn collect_rebindings(node: Node, source: &str, out: &mut HashSet<String>) {
    if RustKind::of(node) == RustKind::FunctionItem {
        return;
    }
    if node.kind() == "let_declaration"
        && let Some(pat) = node.child_by_field_name("pattern")
    {
        // `let env = check_env!(env)` re-derives the same variable; keep it. `let x = Local {..}`
        // (no self-reference) is a different variable.
        let mut bound = HashSet::new();
        collect_identifiers(pat, source, &mut bound);
        let mut used = HashSet::new();
        if let Some(value) = node.child_by_field_name("value") {
            collect_identifiers(value, source, &mut used);
        }
        out.extend(bound.difference(&used).cloned());
    }
    let pattern = match node.kind() {
        "for_expression" | "let_condition" => node.child_by_field_name("pattern"),
        "match_pattern" | "closure_parameters" => Some(node),
        _ => None,
    };
    if let Some(pat) = pattern {
        collect_identifiers(pat, source, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_rebindings(child, source, out);
    }
}

fn collect_identifiers(node: Node, source: &str, out: &mut HashSet<String>) {
    // `shorthand_field_identifier` is the `a` in `let W { a } = s`.
    if matches!(node.kind(), "identifier" | "shorthand_field_identifier") {
        out.insert(text(node, source).to_string());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_identifiers(child, source, out);
    }
}

fn function_name(func: Node, source: &str, owner: Option<&str>) -> String {
    let name = func
        .child_by_field_name("name")
        .map_or("<fn>", |n| text(n, source));
    owner.map_or_else(|| name.to_string(), |o| format!("{o}::{name}"))
}

struct Scope<'a> {
    locals: HashMap<String, String>,
    decls: &'a HashMap<String, StructDecl>,
    own_type: Option<&'a str>,
    caller: &'a str,
}

fn find_writes(f: &ParsedFile, node: Node, scope: &Scope, out: &mut Vec<CrossModuleWrite>) {
    // A nested fn has its own scope and is scanned by `collect_writes`.
    if RustKind::of(node) == RustKind::FunctionItem {
        return;
    }
    if RustKind::of(node) == RustKind::FieldExpression
        && let (Some(value), Some(field)) = (
            node.child_by_field_name("value"),
            node.child_by_field_name("field"),
        )
        && value.kind() == "identifier"
        && RustKind::of(field) == RustKind::FieldIdentifier
        && !crate::rust_fields::is_callee(node)
        && let Some(ty) = scope.locals.get(text(value, &f.source))
        && let Some(decl) = scope.decls.get(ty)
        && scope.own_type != Some(ty.as_str())
        && decl.file != f.path
        && decl.pub_fields.contains(text(field, &f.source))
        && is_assigned(node)
    {
        out.push(CrossModuleWrite {
            file: f.path.clone(),
            line: node.start_position().row + 1,
            caller: scope.caller.to_string(),
            declared_in: decl.file.clone(),
            type_name: ty.clone(),
            field: text(field, &f.source).to_string(),
        });
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        find_writes(f, child, scope, out);
    }
}

/// `x.f = v` / `x.f += v`, including through projections such as `x.f.g = v` or `x.f[i] = v`.
fn is_assigned(field_expr: Node) -> bool {
    let mut cur = field_expr;
    while let Some(parent) = cur.parent() {
        match RustKind::of(parent) {
            RustKind::FieldExpression => cur = parent,
            RustKind::IndexExpression
                if parent.named_child(0).is_some_and(|b| b.id() == cur.id()) =>
            {
                cur = parent
            }
            RustKind::AssignmentExpression | RustKind::CompoundAssignmentExpr => {
                return parent
                    .child_by_field_name("left")
                    .is_some_and(|l| l.id() == cur.id());
            }
            _ => return false,
        }
    }
    false
}

/// Repo-relative display of `path`.
pub fn display(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempRepo;

    const ACCOUNT: &str = "pub struct Account {\n    pub balance: i64,\n    pub history: Vec<i64>,\n    pub pos: P,\n    id: u32,\n}\nimpl Account {\n    pub fn deposit(&mut self, n: i64) { self.balance += n; }\n    pub fn reset(&mut self, other: &mut Account) { other.balance = 0; }\n}\n";

    /// `(caller, field)` of every write found with `account.rs` and `other.rs` as sources.
    fn writes(account: &str, other: &str) -> Vec<(String, String)> {
        let repo = TempRepo::new(
            "encapsulate-variable-rust",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", "mod account;\nmod other;\n"),
                ("src/account.rs", account),
                ("src/other.rs", other),
            ],
        );
        let model = crate::arch_model::build_model_from_files(
            repo.root(),
            repo.files(),
            &crate::arch_model::PruneConfig::default(),
        )
        .unwrap();
        cross_module_writes(&model)
            .into_iter()
            .map(|w| (w.caller, w.field))
            .collect()
    }

    fn other(body: &str) -> String {
        format!("use crate::account::Account;\n\n{body}\n")
    }

    #[test]
    fn fires_on_the_defect_shapes() {
        let src = other(
            "pub fn a(x: &mut Account) { x.balance = 1; }\n\
             pub fn b(x: &mut Account) { x.balance += 2; }\n\
             pub fn c(x: &mut Account) { x.history[0] = 3; }\n\
             pub fn d(x: &mut Account) { x.pos.y = 4; }\n",
        );
        let got = writes(ACCOUNT, &src);
        let callers: Vec<&str> = got.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(callers, ["a", "b", "c", "d"], "{got:?}");
    }

    #[test]
    fn silent_on_idiomatic_shapes() {
        let src = other(
            "pub fn read(x: &Account) -> i64 { x.balance }\n\
             pub fn via_method(x: &mut Account) { x.deposit(3); }\n\
             pub fn borrow(x: &mut Account) { let r = &mut x.balance; *r += 1; take(&mut x.history); }\n\
             pub fn built() { let mut x = Account::new(); x.balance = 1; let mut y = Account { balance: 0, history: vec![] }; y.balance = 2; }\n\
             pub fn untyped(x: &mut Other) { x.balance = 1; }\n\
             #[cfg(test)]\nmod tests { use super::*; fn t(x: &mut Account) { x.balance = 1; } }\n",
        );
        assert!(writes(ACCOUNT, &src).is_empty());
    }

    #[test]
    fn silent_when_a_parameter_name_is_rebound() {
        let found = writes(
            ACCOUNT,
            &other(
                "pub fn a(x: &mut Account) { let mut x = Account::new(); x.balance = 1; }\n\
                 pub fn h(x: &mut Account) { let x = Local::from(1); x.balance = 1; }\n\
                 pub fn b(x: &mut Account, y: i64) { let x = Local { balance: y }; x.balance = y; }\n\
                 pub fn c(x: &mut Account) { for x in items() { x.balance = 1; } }\n\
                 pub fn d(a: &mut Account) { let f = |a: &mut Local| { a.balance = 2; }; }\n\
                 pub fn e(x: &mut Account) { if let Some(x) = find() { x.balance = 3; } }\n\
                 pub fn g(x: &mut Account) { match find() { Some(x) => x.balance = 4, None => {} } }\n",
            ),
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn silent_when_a_struct_pattern_shorthand_rebinds_the_name() {
        let found = writes(
            ACCOUNT,
            &other(
                "pub fn r(a: &mut Account, s: Wrap) { let Wrap { a } = s; a.balance = 0; }\n\
                 pub fn i(a: &mut Account, s: Option<W>) { if let Some(W { a }) = s { a.balance = 0; } }\n\
                 pub fn l(a: &mut Account, s: W) { let W { a } = s else { return; }; a.balance = 0; }\n\
                 pub fn m(a: &mut Account, s: Wrap) { match s { Wrap { a } => a.balance = 0 } }\n",
            ),
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn silent_for_foreign_qualified_or_aliased_types() {
        let src = "pub fn a(x: &mut ext::Account) { x.balance = 0; }\n\
                   use ext2::Thing as Account;\n\
                   pub fn c(x: &mut Account) { x.balance = 5; }\n";
        let found = writes(ACCOUNT, src);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn silent_for_plain_foreign_import_sharing_the_name() {
        for imp in [
            "use ext::Account;",
            "use ext::{Other, Account};",
            "use ::ext::Account;",
        ] {
            let src = format!("{imp}\npub fn a(x: &mut Account) {{ x.balance = 1; }}\n");
            let found = writes(ACCOUNT, &src);
            assert!(found.is_empty(), "{imp}: {found:?}");
        }
    }

    #[test]
    fn fires_for_in_repo_module_import() {
        let src = "use account::Account;\npub fn a(x: &mut Account) { x.balance = 1; }\n";
        assert_eq!(writes(ACCOUNT, src).len(), 1);
    }

    #[test]
    fn fires_for_crate_qualified_path_to_the_type() {
        let src = "pub fn a(x: &mut crate::account::Account) { x.balance = 0; }\n";
        assert_eq!(
            writes(ACCOUNT, src),
            vec![("a".to_string(), "balance".to_string())]
        );
    }

    #[test]
    fn fires_when_a_parameter_is_rederived_from_itself() {
        let found = writes(
            ACCOUNT,
            &other("pub fn a(x: &mut Account) { let x = check(x); x.balance = 1; }"),
        );
        assert_eq!(found, vec![("a".to_string(), "balance".to_string())]);
    }

    #[test]
    fn silent_when_the_type_is_a_generic_parameter() {
        let found = writes(
            ACCOUNT,
            &other(
                "pub fn a<Account>(x: &mut Account) { x.balance = 1; }\n\
                 pub struct W; impl W { pub fn m<Account: Copy>(&self, x: &mut Account) { x.balance = 1; } }\n\
                 pub fn n<T>(x: &mut Account) { x.balance = 1; }\n",
            ),
        );
        assert_eq!(found, vec![("n".to_string(), "balance".to_string())]);
    }

    #[test]
    fn silent_for_plain_data_structs_without_mutators() {
        let account = "pub struct Account { pub balance: i64 }\nimpl Account { pub fn get(&self) -> i64 { self.balance } }\n";
        assert!(
            writes(
                account,
                &other("pub fn a(x: &mut Account) { x.balance = 1; }")
            )
            .is_empty()
        );
    }

    #[test]
    fn silent_when_the_only_mut_self_method_is_a_trait_impl() {
        for trait_impl in [
            "impl Drop for Account { fn drop(&mut self) {} }",
            "impl Iterator for Account { type Item = i64; fn next(&mut self) -> Option<i64> { None } }",
        ] {
            let account = format!("pub struct Account {{ pub balance: i64 }}\n{trait_impl}\n");
            assert!(
                writes(
                    &account,
                    &other("pub fn a(x: &mut Account) { x.balance = 1; }")
                )
                .is_empty()
            );
        }
    }

    #[test]
    fn silent_for_private_fields_and_dto_named_types() {
        let account = "pub struct Account { pub balance: i64, id: u32 }\nimpl Account { pub fn m(&mut self) {} }\n";
        assert!(writes(account, &other("pub fn a(x: &mut Account) { x.id = 1; }")).is_empty());
    }

    #[test]
    fn silent_when_writer_is_in_the_declaring_file_or_the_types_own_impl() {
        let same_file = format!("{ACCOUNT}pub fn f(x: &mut Account) {{ x.balance = 1; }}\n");
        assert!(writes(&same_file, "").is_empty());
    }

    #[test]
    fn silent_on_ambiguous_type_names() {
        let src = other(
            "pub struct Account { pub balance: i64 }\npub fn a(x: &mut Account) { x.balance = 1; }",
        );
        assert!(writes(ACCOUNT, &src).is_empty());
    }

    #[test]
    fn checker_reports_finding_text_and_honours_dto_suffix() {
        let repo = TempRepo::new(
            "encapsulate-variable-rust-finding",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", "mod account;\nmod other;\n"),
                (
                    "src/account.rs",
                    "pub struct Account { pub balance: i64, pub id2: i64 }\nimpl Account { pub fn m(&mut self) {} }\npub struct AppConfig { pub v: i64 }\nimpl AppConfig { pub fn m(&mut self) {} }\n",
                ),
                (
                    "src/other.rs",
                    "use crate::account::*;\npub fn a(x: &mut Account, c: &mut AppConfig) {\n    x.balance = 1;\n    x.id2 = 1;\n    c.v = 2;\n}\n",
                ),
            ],
        );
        let found = repo
            .run_registry_entry("encapsulate-variable", &Default::default())
            .unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            found[0].message,
            "[encapsulate-variable] src/other.rs::a writes Account.balance/id2 (declared in src/account.rs) from outside its module — consider adding a setter."
        );
        assert_eq!(found[0].line, Some(3));
    }
}
