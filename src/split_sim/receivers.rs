//! Which type each Go method belongs to. A type is identified by (package clause, name), so a
//! `foo_test` type never stands in for a `foo` type of the same name. Both `--suggest`
//! grouping and the blocker checks use this one index, so they cannot disagree.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use tree_sitter::Node;

use super::refs::norm;
use crate::arch_model::{PackageNode, SymbolKind, SymbolNode};
use crate::node_kind::GoKind;

/// Longest alias chain followed. Real code uses one or two; without a cap, every method on a
/// long chain or cycle records every link, which is O(aliases * methods) memory.
const MAX_ALIAS_DEPTH: usize = 16;

/// Facts about one file that `ArchModel` doesn't carry.
#[derive(Debug, Default)]
pub(super) struct FileDecls {
    pub package: String,
    /// Top-level type names; the model's symbols also include function-local types.
    pub types: BTreeSet<String>,
    /// `type A = B` with a local `B`: alias to target.
    pub aliases: BTreeMap<String, String>,
    /// Receiver type name of every method, as written.
    pub receivers: BTreeSet<String>,
}

pub(super) fn file_decls(src: &str) -> FileDecls {
    let mut out = FileDecls::default();
    let Some(tree) = crate::go_syntax::parse(src) else {
        return out;
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        match GoKind::of(node) {
            GoKind::PackageClause => package_clause(node, src, &mut out),
            GoKind::MethodDeclaration => {
                out.receivers
                    .extend(crate::symbol_extract::go_receiver_type_name(node, src));
            }
            GoKind::TypeDeclaration => type_declaration(node, src, &mut out),
            _ => {}
        }
    }
    out
}

fn package_clause(node: Node, src: &str, out: &mut FileDecls) {
    let mut cursor = node.walk();
    if let Some(name) = node
        .named_children(&mut cursor)
        .find(|n| GoKind::of(*n) == GoKind::PackageIdentifier)
    {
        out.package = text(name, src).to_string();
    }
}

fn type_declaration(node: Node, src: &str, out: &mut FileDecls) {
    let mut cursor = node.walk();
    for spec in node.named_children(&mut cursor) {
        let Some(name) = spec.child_by_field_name("name") else {
            continue;
        };
        let name = text(name, src).to_string();
        let target = spec
            .child_by_field_name("type")
            .and_then(|t| local_type_name(t, src));
        match (GoKind::of(spec), target) {
            (GoKind::TypeSpec, _) => {
                out.types.insert(name);
            }
            (GoKind::TypeAlias, Some(target)) => {
                out.aliases.insert(name, target);
            }
            _ => {}
        }
    }
}

/// `B` for `B`, `*B` or `(B)`; `None` for qualified, generic or composite types.
fn local_type_name(node: Node, src: &str) -> Option<String> {
    let node = crate::symbol_extract::go_unwrap_type(node)?;
    (GoKind::of(node) == GoKind::TypeIdentifier).then(|| text(node, src).to_string())
}

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    &src[node.start_byte()..node.end_byte()]
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ReceiverKey {
    package: String,
    type_name: String,
}

impl ReceiverKey {
    fn new(package: &str, type_name: &str) -> Self {
        Self {
            package: package.to_string(),
            type_name: type_name.to_string(),
        }
    }
}

pub(super) struct Method<'a> {
    pub file: String,
    pub symbol: &'a SymbolNode,
    /// Files declaring the aliases this method's receiver is written through.
    pub alias_files: Vec<String>,
}

#[derive(Default)]
pub(super) struct Receiver<'a> {
    /// Top-level declarations, sorted by (file, line). Several under build tags; none when
    /// the type lives in a file the model skips.
    pub declarations: Vec<(String, &'a SymbolNode)>,
    pub methods: Vec<Method<'a>>,
}

#[derive(Default)]
pub(super) struct ReceiverTypes<'a> {
    pub types: BTreeMap<ReceiverKey, Receiver<'a>>,
    concrete: BTreeSet<ReceiverKey>,
    /// Alias to (target name, declaring file).
    aliases: BTreeMap<ReceiverKey, (String, String)>,
}

impl<'a> ReceiverTypes<'a> {
    /// `files` yields the facts of each of the package's files, keyed by normalised path.
    pub fn new<'d>(
        root: &Path,
        pkg: &'a PackageNode,
        files: impl IntoIterator<Item = (&'d str, &'d FileDecls)>,
    ) -> Self {
        let files: BTreeMap<&str, &FileDecls> = files.into_iter().collect();
        let mut out = Self::default();
        for (file, decls) in &files {
            out.add_names(file, decls);
        }
        for symbol in &pkg.symbols {
            let file = norm(root, &symbol.file);
            if let Some(decls) = files.get(file.as_str()) {
                out.add_symbol(file, symbol, decls);
            }
        }
        for receiver in out.types.values_mut() {
            receiver
                .declarations
                .sort_by(|a, b| (&a.0, a.1.line).cmp(&(&b.0, b.1.line)));
        }
        out
    }

    fn add_names(&mut self, file: &str, decls: &FileDecls) {
        for name in &decls.types {
            self.concrete.insert(ReceiverKey::new(&decls.package, name));
        }
        for (alias, target) in &decls.aliases {
            self.aliases
                .entry(ReceiverKey::new(&decls.package, alias))
                .or_insert_with(|| (target.clone(), file.to_string()));
        }
    }

    fn add_symbol(&mut self, file: String, symbol: &'a SymbolNode, decls: &FileDecls) {
        match (symbol.kind, &symbol.parent) {
            (SymbolKind::Type | SymbolKind::Interface, _) if decls.types.contains(&symbol.name) => {
                let key = ReceiverKey::new(&decls.package, &symbol.name);
                let receiver = self.types.entry(key).or_default();
                receiver.declarations.push((file, symbol));
            }
            (SymbolKind::Method, Some(owner)) => {
                let (key, alias_files) = self.resolve(&decls.package, owner);
                self.types.entry(key).or_default().methods.push(Method {
                    file,
                    symbol,
                    alias_files,
                });
            }
            _ => {}
        }
    }

    /// Follows aliases, but never past a name that some file declares as a real type (an
    /// alias in one build variant must not steal the struct's methods in another). Stops at a
    /// repeated name or after [`MAX_ALIAS_DEPTH`] links; also returns the distinct files used.
    fn resolve(&self, package: &str, name: &str) -> (ReceiverKey, Vec<String>) {
        let mut key = ReceiverKey::new(package, name);
        let mut through: Vec<String> = Vec::new();
        let mut visited = BTreeSet::new();
        while visited.len() < MAX_ALIAS_DEPTH && !self.concrete.contains(&key) {
            let Some((target, file)) = self.aliases.get(&key) else {
                break;
            };
            if !visited.insert(key.clone()) {
                break;
            }
            if !through.contains(file) {
                through.push(file.clone());
            }
            key = ReceiverKey::new(package, target);
        }
        (key, through)
    }

    pub fn key_for(&self, package: &str, name: &str) -> ReceiverKey {
        self.resolve(package, name).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_decls_lists_only_top_level_types() {
        let d = file_decls(
            "package lib\n\ntype A struct{}\n\ntype (\n\tB int\n\tC interface{}\n)\n\nfunc f() { type local struct{} }\n",
        );
        assert_eq!(d.package, "lib");
        assert_eq!(d.types.into_iter().collect::<Vec<_>>(), vec!["A", "B", "C"]);
    }

    #[test]
    fn file_decls_records_local_aliases_and_skips_qualified_targets() {
        let d = file_decls("package lib\n\ntype G = Alpha\ntype P = *Alpha\ntype Q = other.T\n");
        let aliases: Vec<(&str, &str)> = d
            .aliases
            .iter()
            .map(|(a, t)| (a.as_str(), t.as_str()))
            .collect();
        assert_eq!(aliases, vec![("G", "Alpha"), ("P", "Alpha")]);
    }

    fn types_from(files: &[(&str, &str)]) -> ReceiverTypes<'static> {
        let decls: Vec<(&str, FileDecls)> =
            files.iter().map(|(f, s)| (*f, file_decls(s))).collect();
        let pkg = Box::leak(Box::new(PackageNode {
            path: "p".into(),
            files: Vec::new(),
            symbols: Vec::new(),
        }));
        ReceiverTypes::new(Path::new("."), pkg, decls.iter().map(|(f, d)| (*f, d)))
    }

    #[test]
    fn key_for_resolves_alias_chains_and_terminates_on_a_cycle() {
        let t = types_from(&[
            ("a.go", "package lib\ntype Alpha struct{}\ntype G = Alpha\n"),
            ("b.go", "package lib\ntype H = G\ntype X = Y\ntype Y = X\n"),
        ]);
        assert_eq!(t.key_for("lib", "H"), ReceiverKey::new("lib", "Alpha"));
        let _ = t.key_for("lib", "X");
    }

    /// `type A0 = A1` ... `type A{n-1} = A0`, one source per alias.
    fn alias_cycle(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| format!("package lib\ntype A{i} = A{}\n", (i + 1) % n))
            .collect()
    }

    #[test]
    fn a_long_alias_cycle_costs_a_bounded_amount_per_method() {
        let sources = alias_cycle(8000);
        let names: Vec<String> = (0..sources.len()).map(|i| format!("f{i}.go")).collect();
        let files: Vec<(&str, &str)> = names
            .iter()
            .zip(&sources)
            .map(|(f, s)| (f.as_str(), s.as_str()))
            .collect();
        let (_, through) = types_from(&files).resolve("lib", "A0");
        assert_eq!(through.len(), MAX_ALIAS_DEPTH);
    }

    #[test]
    fn alias_files_are_listed_once_and_a_short_cycle_stops_at_the_repeat() {
        let source: String = std::iter::once("package lib\n".to_string())
            .chain((0..8000).map(|i| format!("type A{i} = A{}\n", (i + 1) % 8000)))
            .collect();
        let (_, through) = types_from(&[("a.go", &source)]).resolve("lib", "A0");
        assert_eq!(through, ["a.go"]);

        let t = types_from(&[
            ("x.go", "package lib\ntype X = Y\n"),
            ("y.go", "package lib\ntype Y = X\n"),
        ]);
        let (key, through) = t.resolve("lib", "X");
        assert_eq!(key, ReceiverKey::new("lib", "X"));
        assert_eq!(through, ["x.go", "y.go"]);
    }

    #[test]
    fn key_for_prefers_a_real_declaration_over_an_alias() {
        let t = types_from(&[
            ("a.go", "package lib\ntype T = Other\n"),
            ("b.go", "package lib\ntype T struct{}\n"),
        ]);
        assert_eq!(t.key_for("lib", "T"), ReceiverKey::new("lib", "T"));
    }

    #[test]
    fn receiver_key_differs_between_a_package_and_its_external_test_package() {
        let t = types_from(&[]);
        assert_ne!(t.key_for("lib", "fake"), t.key_for("lib_test", "fake"));
    }
}
