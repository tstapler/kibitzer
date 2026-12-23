//! Owned per-symbol edge index shared by model checkers: resolved outgoing and incoming call
//! edges, own-receiver field-access counts and a type-to-methods map, so a lookup is O(degree)
//! instead of a scan over every edge or package in the repo.
//!
//! The index owns its ids (it borrows nothing from `ArchModel`), so a long-lived owner can keep it
//! across model rebuilds and update it per file with `remove_file` plus `add_model_file`. Both the
//! batch path (`EdgeIndex::new`) and a per-file path use the same insertion code.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::arch_model::{ArchModel, SymbolKind};

/// A symbol id as it appears in `CallEdge::from`/`to` (`{pkg}::{Type}.{name}` or `{pkg}::{name}`).
/// An alias for now; an interned id can replace it without touching callers.
pub type SymbolId = String;

/// What one file contributed to the index, so `remove_file` can undo it exactly.
#[derive(Debug, Default, Clone)]
struct FileContribution {
    calls: Vec<(SymbolId, SymbolId)>,
    field_accesses: Vec<SymbolId>,
    methods: Vec<(TypeKey, SymbolId)>,
}

/// `(package path, type name)`.
type TypeKey = (String, String);

#[derive(Debug, Default, Clone)]
pub struct EdgeIndex {
    callees: HashMap<SymbolId, Vec<SymbolId>>,
    callers: HashMap<SymbolId, Vec<SymbolId>>,
    own_field_accesses: HashMap<SymbolId, usize>,
    type_methods: HashMap<TypeKey, Vec<SymbolId>>,
    by_file: HashMap<PathBuf, FileContribution>,
}

impl EdgeIndex {
    /// Batch build from a whole model; the same insertion path `add_model_file` uses.
    pub fn new(model: &ArchModel) -> Self {
        let mut index = Self::default();
        for edge in model.call_edges.iter().filter(|e| e.resolved) {
            index.add_call(&edge.file, &edge.from, &edge.to);
        }
        for access in &model.field_accesses {
            index.add_field_access(&access.file, &access.from);
        }
        for pkg in model.packages.values() {
            for sym in &pkg.symbols {
                index.add_method(sym, &pkg.path);
            }
        }
        index
    }

    /// Adds `file`'s resolved call edges, field accesses and method symbols from `model`.
    /// The caller removes the file first when it is being replaced. Scans the whole model
    /// (O(model)) to find the file's edges, so it is not a per-edit-cost fast path.
    // Unused until the resident model (gated on owner decision D-1(a), Story 5.1.1b).
    #[allow(dead_code)]
    pub fn add_model_file(&mut self, model: &ArchModel, file: &Path) {
        for edge in model
            .call_edges
            .iter()
            .filter(|e| e.resolved && e.file == file)
        {
            self.add_call(&edge.file, &edge.from, &edge.to);
        }
        for access in model.field_accesses.iter().filter(|a| a.file == file) {
            self.add_field_access(&access.file, &access.from);
        }
        for pkg in model.packages.values() {
            for sym in pkg.symbols.iter().filter(|s| s.file == file) {
                self.add_method(sym, &pkg.path);
            }
        }
    }

    /// Drops everything `file` contributed, leaving the index equal to a build without it.
    // Unused until the resident model (gated on owner decision D-1(a), Story 5.1.1b).
    #[allow(dead_code)]
    pub fn remove_file(&mut self, file: &Path) {
        let Some(contribution) = self.by_file.remove(file) else {
            return;
        };
        for (from, to) in contribution.calls {
            remove_one(&mut self.callees, &from, &to);
            remove_one(&mut self.callers, &to, &from);
        }
        for from in contribution.field_accesses {
            if let Some(n) = self.own_field_accesses.get_mut(&from) {
                *n -= 1;
                if *n == 0 {
                    self.own_field_accesses.remove(&from);
                }
            }
        }
        for (key, id) in contribution.methods {
            remove_one(&mut self.type_methods, &key, &id);
        }
    }

    /// Resolved callees of `method_id`, in model order.
    pub fn callees(&self, method_id: &str) -> &[SymbolId] {
        self.callees.get(method_id).map_or(&[], Vec::as_slice)
    }

    /// Resolved callers of `symbol_id`, in model order.
    // Unused until the resident model (gated on owner decision D-1(a), Story 5.1.1b).
    #[allow(dead_code)]
    pub fn incoming(&self, symbol_id: &str) -> &[SymbolId] {
        self.callers.get(symbol_id).map_or(&[], Vec::as_slice)
    }

    pub fn local_field_access_count(&self, method_id: &str) -> usize {
        self.own_field_accesses.get(method_id).copied().unwrap_or(0)
    }

    /// Methods declared on `type_name` in the package at `pkg_path`.
    pub fn methods_of(&self, pkg_path: &str, type_name: &str) -> &[SymbolId] {
        self.type_methods
            .get(&(pkg_path.to_string(), type_name.to_string()))
            .map_or(&[], Vec::as_slice)
    }

    pub fn type_has_methods(&self, pkg_path: &str, type_name: &str) -> bool {
        !self.methods_of(pkg_path, type_name).is_empty()
    }

    fn add_call(&mut self, file: &Path, from: &str, to: &str) {
        self.callees
            .entry(from.to_string())
            .or_default()
            .push(to.to_string());
        self.callers
            .entry(to.to_string())
            .or_default()
            .push(from.to_string());
        self.contribution(file)
            .calls
            .push((from.to_string(), to.to_string()));
    }

    fn add_field_access(&mut self, file: &Path, from: &str) {
        *self.own_field_accesses.entry(from.to_string()).or_insert(0) += 1;
        self.contribution(file)
            .field_accesses
            .push(from.to_string());
    }

    fn add_method(&mut self, sym: &crate::arch_model::SymbolNode, pkg_path: &str) {
        if sym.kind != SymbolKind::Method {
            return;
        }
        let Some(parent) = sym.parent.as_deref() else {
            return;
        };
        let key = (pkg_path.to_string(), parent.to_string());
        self.type_methods
            .entry(key.clone())
            .or_default()
            .push(sym.id.clone());
        self.contribution(&sym.file)
            .methods
            .push((key, sym.id.clone()));
    }

    fn contribution(&mut self, file: &Path) -> &mut FileContribution {
        self.by_file.entry(file.to_path_buf()).or_default()
    }

    /// Order-insensitive view of every map, for equality against a rebuild.
    #[cfg(test)]
    fn canonical(&self) -> CanonicalIndex {
        CanonicalIndex {
            callees: sorted(&self.callees),
            callers: sorted(&self.callers),
            own_field_accesses: {
                let mut v: Vec<_> = self
                    .own_field_accesses
                    .iter()
                    .map(|(k, n)| (k.clone(), *n))
                    .collect();
                v.sort();
                v
            },
            type_methods: sorted(&self.type_methods),
        }
    }
}

#[cfg(test)]
impl PartialEq for EdgeIndex {
    fn eq(&self, other: &Self) -> bool {
        self.canonical() == other.canonical()
    }
}

#[cfg(test)]
impl Eq for EdgeIndex {}

#[cfg(test)]
#[derive(PartialEq, Eq)]
struct CanonicalIndex {
    callees: Vec<(SymbolId, Vec<SymbolId>)>,
    callers: Vec<(SymbolId, Vec<SymbolId>)>,
    own_field_accesses: Vec<(SymbolId, usize)>,
    type_methods: Vec<(TypeKey, Vec<SymbolId>)>,
}

#[cfg(test)]
fn sorted<K: Clone + Ord + std::hash::Hash>(
    map: &HashMap<K, Vec<SymbolId>>,
) -> Vec<(K, Vec<SymbolId>)> {
    let mut v: Vec<(K, Vec<SymbolId>)> = map
        .iter()
        .map(|(k, ids)| {
            let mut ids = ids.clone();
            ids.sort();
            (k.clone(), ids)
        })
        .collect();
    v.sort();
    v
}

/// Removes one occurrence of `value` under `key`, dropping the key when it empties.
/// Linear in the length of the value list.
// Unused until the resident model (gated on owner decision D-1(a), Story 5.1.1b).
#[allow(dead_code)]
fn remove_one<K: std::hash::Hash + Eq>(map: &mut HashMap<K, Vec<SymbolId>>, key: &K, value: &str) {
    if let Some(values) = map.get_mut(key) {
        if let Some(pos) = values.iter().position(|v| v == value) {
            values.remove(pos);
        }
        if values.is_empty() {
            map.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::{
        AccessKind, CallEdge, FieldAccessEdge, PackageNode, PruningSummary, SymbolNode,
    };
    use std::collections::BTreeMap;

    fn method(type_name: &str, name: &str, file: &str) -> SymbolNode {
        SymbolNode {
            id: format!("pkg::{type_name}.{name}"),
            name: name.to_string(),
            kind: SymbolKind::Method,
            file: PathBuf::from(file),
            line: 1,
            exported: true,
            parent: Some(type_name.to_string()),
            is_pure_delegation: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
            is_constant_return: false,
        }
    }

    fn edge(from: &str, to: &str, file: &str, resolved: bool) -> CallEdge {
        CallEdge {
            from: from.to_string(),
            to: to.to_string(),
            resolved,
            file: PathBuf::from(file),
            line: 1,
            source: Default::default(),
            external: false,
        }
    }

    fn model(symbols: Vec<SymbolNode>, call_edges: Vec<CallEdge>) -> ArchModel {
        ArchModel {
            repo_root: PathBuf::new(),
            packages: BTreeMap::from([(
                "pkg".to_string(),
                PackageNode {
                    path: "pkg".to_string(),
                    files: vec![],
                    symbols,
                },
            )]),
            import_edges: vec![],
            call_edges,
            field_accesses: vec![FieldAccessEdge {
                from: "pkg::Order.Total".to_string(),
                to: "pkg::Order.n".to_string(),
                access: AccessKind::Read,
                file: PathBuf::from("a.go"),
                line: 1,
            }],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            pruning: PruningSummary::default(),
            struct_field_names: BTreeMap::new(),
            struct_field_types: BTreeMap::new(),
            promoted_field_accesses: vec![],
        }
    }

    fn full_model() -> ArchModel {
        model(
            vec![
                method("Order", "Total", "a.go"),
                method("Pricing", "Rate", "b.go"),
            ],
            vec![
                edge("pkg::Order.Total", "pkg::Run", "a.go", true),
                edge("pkg::Pricing.Rate", "pkg::Run", "b.go", true),
                edge("pkg::Pricing.Rate", "pkg::Order.Total", "b.go", true),
                edge("pkg::Pricing.Rate", "ext", "b.go", false),
            ],
        )
    }

    fn without_b_go(m: &ArchModel) -> ArchModel {
        let mut m = m.clone();
        m.call_edges.retain(|e| e.file != Path::new("b.go"));
        for pkg in m.packages.values_mut() {
            pkg.symbols.retain(|s| s.file != Path::new("b.go"));
        }
        m
    }

    #[test]
    fn incoming_should_exclude_deleted_file_edges_and_equal_full_build_when_b_go_deleted() {
        let full = full_model();
        let mut index = EdgeIndex::new(&full);
        assert_eq!(index.incoming("pkg::Run").len(), 2);

        index.remove_file(Path::new("b.go"));

        assert_eq!(index.incoming("pkg::Run"), ["pkg::Order.Total".to_string()]);
        assert!(index.incoming("pkg::Order.Total").is_empty());
        assert_eq!(index, EdgeIndex::new(&without_b_go(&full)));
    }

    #[test]
    fn new_should_index_only_resolved_edges_and_expose_both_directions() {
        let index = EdgeIndex::new(&full_model());

        assert_eq!(
            index.callees("pkg::Pricing.Rate"),
            ["pkg::Run".to_string(), "pkg::Order.Total".to_string()]
        );
        assert_eq!(
            index.incoming("pkg::Order.Total"),
            ["pkg::Pricing.Rate".to_string()]
        );
        assert_eq!(index.local_field_access_count("pkg::Order.Total"), 1);
        assert_eq!(index.local_field_access_count("pkg::Pricing.Rate"), 0);
    }

    #[test]
    fn type_has_methods_should_follow_the_type_to_methods_map() {
        let index = EdgeIndex::new(&full_model());

        assert!(index.type_has_methods("pkg", "Pricing"));
        assert_eq!(
            index.methods_of("pkg", "Order"),
            ["pkg::Order.Total".to_string()]
        );
        assert!(!index.type_has_methods("pkg", "Missing"));
        assert!(!index.type_has_methods("other", "Pricing"));
    }

    #[test]
    fn remove_then_add_model_file_should_equal_a_rebuild() {
        let full = full_model();
        let mut index = EdgeIndex::new(&full);

        index.remove_file(Path::new("b.go"));
        index.add_model_file(&full, Path::new("b.go"));

        assert_eq!(index, EdgeIndex::new(&full));
    }

    #[test]
    fn remove_file_should_ignore_a_file_the_index_never_saw() {
        let mut index = EdgeIndex::new(&full_model());
        index.remove_file(Path::new("never.go"));
        assert_eq!(index, EdgeIndex::new(&full_model()));
    }
}
