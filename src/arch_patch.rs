//! Per-file patching of an assembled `ArchModel` (plan Stories 3.1.1b-e): one file's
//! contribution is swapped in place, and only files whose raw sites mention a changed name are
//! re-resolved. The result equals `assemble` over the same facts, edge order included.
//!
//! Each model vector is grouped by file in `PathOrder`, so a file's segment is found from the
//! per-file lengths without scanning edges. SCIP overlays are not handled (the resident path
//! falls back to batch for them). This file holds the reverse indexes; `apply` patches.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::arch_assemble::path_order_key;
use crate::arch_model::{
    ArchModel, CallEdge, FieldAccessEdge, PackageNode, PruneConfig, SymbolKind, SymbolNode,
    TypeRelationEdge, TypeRelationIndex, TypeRelationPackageIndex, resolve_call_site,
    resolve_field_access_edges, resolve_file_import_aliases, resolve_promoted_field_accesses,
    resolve_type_sites,
};
use crate::file_facts::{FileFacts, ModelFacts, ModelSkip};

mod apply;
#[cfg(test)]
mod tests;
use crate::jvm_calls::{JvmFileFacts, JvmResolver};
use crate::python_calls::PythonResolver;
use crate::symbol_extract::{RawCallSite, RawFieldAccessSite, RawTypeRelationSite};

/// The facts of every file, keyed by `PathOrder` key.
pub(crate) trait FactsByKey {
    fn facts(&self, key: &str) -> Option<&FileFacts>;
    fn all(&self) -> Box<dyn Iterator<Item = (&String, &FileFacts)> + '_>;
}

/// What one patch touched, for tests and telemetry.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct PatchStats {
    /// Names whose definitions changed.
    pub names_dirty: BTreeSet<String>,
    /// Files whose call sites were re-resolved.
    pub files_resolved: usize,
}

type Files = BTreeMap<String, usize>;
/// file -> declared `(field, type text)`.
type DeclaredByFile = BTreeMap<String, Vec<(String, String)>>;
type Refs = HashMap<String, Files>;

fn add_ref(refs: &mut Refs, name: &str, key: &str) {
    *refs
        .entry(name.to_string())
        .or_default()
        .entry(key.to_string())
        .or_default() += 1;
}

fn drop_ref(refs: &mut Refs, name: &str, key: &str) {
    let Some(files) = refs.get_mut(name) else {
        return;
    };
    if let Some(n) = files.get_mut(key) {
        *n -= 1;
        if *n == 0 {
            files.remove(key);
        }
    }
    if files.is_empty() {
        refs.remove(name);
    }
}

#[derive(Debug, Clone)]
struct Target {
    pkg: String,
    id: String,
    rust: bool,
    kind: SymbolKind,
}

/// Per-file lengths of one model vector.
#[derive(Debug, Default, Clone)]
struct Segments(Files);

impl Segments {
    fn count(&mut self, key: &str) {
        *self.0.entry(key.to_string()).or_default() += 1;
    }

    /// Replaces `key`'s run in `vec`; `true` when it differs from what was there.
    fn replace<T: PartialEq>(&mut self, vec: &mut Vec<T>, key: &str, items: Vec<T>) -> bool {
        let start: usize = self
            .0
            .range::<str, _>((std::ops::Bound::Unbounded, std::ops::Bound::Excluded(key)))
            .map(|(_, n)| n)
            .sum();
        let old = self.0.get(key).copied().unwrap_or(0);
        if vec[start..start + old] == items[..] {
            return false;
        }
        if items.is_empty() {
            self.0.remove(key);
        } else {
            self.0.insert(key.to_string(), items.len());
        }
        vec.splice(start..start + old, items);
        true
    }
}

fn is_py(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "py")
}

fn is_rust(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "rs")
}

fn is_callable(kind: SymbolKind) -> bool {
    matches!(kind, SymbolKind::Function | SymbolKind::Method)
}

/// The name a non-Python call site is looked up by.
fn callee_name(callee_text: &str) -> &str {
    callee_text
        .rsplit_once('.')
        .map_or(callee_text, |(_, last)| last)
}

/// Every name a type site's resolution can depend on.
fn type_site_names(site: &RawTypeRelationSite) -> Vec<&str> {
    let mut names = vec![site.target_text.as_str()];
    if let Some((_, name)) = site.target_text.split_once('.') {
        names.push(name);
    }
    if is_rust(&site.file) {
        let from = site.type_id.rsplit_once("::");
        names.push(from.map_or(site.type_id.as_str(), |(_, n)| n));
    }
    names
}

/// The call sites looked up by callee name, not by a language resolver.
fn name_resolved(model: &ModelFacts) -> impl Iterator<Item = &RawCallSite> {
    model
        .call_sites
        .iter()
        .filter(|s| s.python.is_none() && s.jvm.is_none())
}

fn visible(model: &ModelFacts, prune: PruneConfig) -> impl Iterator<Item = &SymbolNode> {
    model
        .symbols
        .iter()
        .filter(move |s| prune.include_private || s.exported)
}

type Signature<'a> = (&'a str, SymbolKind, &'a str, &'a str, Option<&'a str>);

/// The part of each symbol that resolution reads.
fn signatures<'a>(model: Option<&'a ModelFacts>, prune: PruneConfig) -> Vec<Signature<'a>> {
    model.map_or_else(Vec::new, |m| {
        let package = m.package.0.as_str();
        visible(m, prune)
            .map(|s| {
                (
                    package,
                    s.kind,
                    s.name.as_str(),
                    s.id.as_str(),
                    s.parent.as_deref(),
                )
            })
            .collect()
    })
}

/// Names whose set of definitions differs between `old` and `new`, split into callables and
/// types. A reorder of same-named types changes which one wins an exact-package lookup.
fn dirty_names(
    old: &[Signature<'_>],
    new: &[Signature<'_>],
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut calls = BTreeSet::new();
    let mut types = BTreeSet::new();
    if old == new {
        return (calls, types);
    }
    let mut balance: HashMap<&Signature<'_>, isize> = HashMap::new();
    for s in old {
        *balance.entry(s).or_default() += 1;
    }
    for s in new {
        *balance.entry(s).or_default() -= 1;
    }
    for (s, n) in &balance {
        if *n != 0 {
            let into = if is_callable(s.1) {
                &mut calls
            } else {
                &mut types
            };
            into.insert(s.2.to_string());
        }
    }
    let only_types = |list: &[Signature<'_>]| {
        list.iter()
            .filter(|s| !is_callable(s.1))
            .map(|s| (s.1, s.2.to_string()))
            .collect::<Vec<_>>()
    };
    let (before, after) = (only_types(old), only_types(new));
    if before != after {
        for (_, name) in before.iter().chain(&after) {
            if before.iter().filter(|(_, n)| n == name).count() > 1
                || after.iter().filter(|(_, n)| n == name).count() > 1
            {
                types.insert(name.clone());
            }
        }
    }
    (calls, types)
}

fn is_jvm(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e == "java" || e == "kt" || e == "kts")
}

/// Whether anything the Java/Kotlin resolver reads differs between the two versions of a file.
fn jvm_structure_differs(
    old: Option<&FileFacts>,
    new: Option<&FileFacts>,
    prune: PruneConfig,
) -> bool {
    fn model(f: Option<&FileFacts>) -> Option<&ModelFacts> {
        f.and_then(|f| f.model.as_ref().ok())
    }
    let (old, new) = (model(old), model(new));
    let all = PruneConfig {
        include_private: true,
    };
    old.is_some() != new.is_some()
        || signatures(old, all) != signatures(new, all)
        || signatures(old, prune) != signatures(new, prune)
        || old.and_then(|m| m.jvm.as_ref()) != new.and_then(|m| m.jvm.as_ref())
}

/// Whether anything the Python resolver reads differs between the two versions of a file.
fn python_structure_differs(old: Option<&FileFacts>, new: Option<&FileFacts>) -> bool {
    fn model(f: Option<&FileFacts>) -> Option<&ModelFacts> {
        f.and_then(|f| f.model.as_ref().ok())
    }
    let (old, new) = (model(old), model(new));
    let all = PruneConfig {
        include_private: true,
    };
    let sites = |m: Option<&ModelFacts>| {
        m.map_or_else(Vec::new, |m| {
            m.type_sites
                .iter()
                .map(|s| {
                    (
                        s.type_id.clone(),
                        s.target_text.clone(),
                        s.kind_hint,
                        s.python_import.clone(),
                    )
                })
                .collect()
        })
    };
    old.is_some() != new.is_some()
        || signatures(old, all) != signatures(new, all)
        || sites(old) != sites(new)
}

/// Reverse indexes over the facts, mirroring one assembled model.
#[derive(Debug, Clone)]
pub(crate) struct PatchIndex {
    repo_root: PathBuf,
    prune: PruneConfig,
    functions: HashMap<String, BTreeMap<(String, usize), Target>>,
    methods: HashMap<String, BTreeMap<(String, usize), Target>>,
    /// Keyed `(package, file, position)`: the order `resolve_type_edges` indexes in.
    types: HashMap<String, BTreeMap<(String, String, usize), Target>>,
    python_ids: HashMap<String, usize>,
    call_refs: Refs,
    type_refs: Refs,
    field_refs: Refs,
    python_files: BTreeSet<String>,
    /// Java and Kotlin files with a model, and the facts their resolver reads.
    jvm_keys: BTreeSet<String>,
    jvm_files: BTreeMap<PathBuf, JvmFileFacts>,
    go_import_files: BTreeSet<String>,
    field_site_files: BTreeSet<String>,
    /// type name -> package -> file -> what that file declares.
    struct_fields: HashMap<String, BTreeMap<String, DeclaredByFile>>,
    value_names: BTreeMap<String, HashMap<String, usize>>,
    short_names: HashMap<String, BTreeMap<String, String>>,
    calls: Segments,
    type_edges: Segments,
    fields: Segments,
    promoted: Segments,
    pruned: Segments,
    errors: Segments,
}

impl PatchIndex {
    /// Indexes the facts `model` was assembled from.
    pub(crate) fn build(repo_root: &Path, model: &ArchModel, facts: &dyn FactsByKey) -> Self {
        let mut index = Self {
            repo_root: repo_root.to_path_buf(),
            prune: PruneConfig {
                include_private: model.pruning.include_private,
            },
            functions: HashMap::new(),
            methods: HashMap::new(),
            types: HashMap::new(),
            python_ids: HashMap::new(),
            call_refs: Refs::new(),
            type_refs: Refs::new(),
            field_refs: Refs::new(),
            python_files: BTreeSet::new(),
            jvm_keys: BTreeSet::new(),
            jvm_files: BTreeMap::new(),
            go_import_files: BTreeSet::new(),
            field_site_files: BTreeSet::new(),
            struct_fields: HashMap::new(),
            value_names: BTreeMap::new(),
            short_names: HashMap::new(),
            calls: Segments::default(),
            type_edges: Segments::default(),
            fields: Segments::default(),
            promoted: Segments::default(),
            pruned: Segments::default(),
            errors: Segments::default(),
        };
        for (key, fact) in facts.all() {
            index.add(key, fact);
            index.count_skips(key, fact);
        }
        let key_of = |file: &Path, seg: &mut Segments| {
            seg.count(&path_order_key(repo_root, file));
        };
        model
            .call_edges
            .iter()
            .for_each(|e| key_of(&e.file, &mut index.calls));
        model
            .type_edges
            .iter()
            .for_each(|e| key_of(&e.file, &mut index.type_edges));
        model
            .field_accesses
            .iter()
            .for_each(|e| key_of(&e.file, &mut index.fields));
        model
            .promoted_field_accesses
            .iter()
            .for_each(|e| key_of(&e.file, &mut index.promoted));
        index
    }

    fn count_skips(&mut self, key: &str, fact: &FileFacts) {
        match &fact.model {
            Ok(model) => {
                for s in &model.symbols {
                    if !self.prune.include_private && !s.exported {
                        self.pruned.count(key);
                    }
                }
            }
            Err(ModelSkip::ParseError) => self.errors.count(key),
            Err(_) => {}
        }
    }

    fn add(&mut self, key: &str, fact: &FileFacts) {
        let model = match &fact.model {
            Ok(model) => model,
            Err(_) => return,
        };
        let package = model.package.0.clone();
        let rust = is_rust(&fact.path);
        for (position, symbol) in model.symbols.iter().enumerate() {
            if !self.prune.include_private && !symbol.exported {
                continue;
            }
            let target = Target {
                pkg: package.clone(),
                id: symbol.id.clone(),
                rust,
                kind: symbol.kind,
            };
            let at = (key.to_string(), position);
            match symbol.kind {
                SymbolKind::Function => {
                    let by_name = self.functions.entry(symbol.name.clone()).or_default();
                    by_name.insert(at, target);
                }
                SymbolKind::Method => {
                    let by_name = self.methods.entry(symbol.name.clone()).or_default();
                    by_name.insert(at, target);
                }
                SymbolKind::Type | SymbolKind::Interface => {
                    let by_name = self.types.entry(symbol.name.clone()).or_default();
                    by_name.insert((package.clone(), at.0, at.1), target);
                }
            }
            if is_py(&fact.path) {
                *self.python_ids.entry(symbol.id.clone()).or_default() += 1;
            }
        }
        if let Some(jvm) = &model.jvm {
            self.jvm_keys.insert(key.to_string());
            self.jvm_files.insert(fact.path.clone(), jvm.clone());
        }
        for site in name_resolved(model) {
            add_ref(&mut self.call_refs, callee_name(&site.callee_text), key);
        }
        for site in &model.type_sites {
            for name in type_site_names(site) {
                add_ref(&mut self.type_refs, name, key);
            }
        }
        for site in &model.field_sites {
            add_ref(&mut self.field_refs, &site.receiver_type, key);
            self.field_site_files.insert(key.to_string());
        }
        if is_py(&fact.path) {
            self.python_files.insert(key.to_string());
        }
        if !model.go_imports.is_empty() {
            self.go_import_files.insert(key.to_string());
        }
        for (ty, field, type_text) in &model.struct_field_types {
            self.struct_fields
                .entry(ty.clone())
                .or_default()
                .entry(package.clone())
                .or_default()
                .entry(key.to_string())
                .or_default()
                .push((field.clone(), type_text.clone()));
        }
        let values = self.value_names.entry(package.clone()).or_default();
        for name in &model.value_names {
            *values.entry(name.clone()).or_default() += 1;
        }
        if let Some(name) = &model.go_package_name {
            self.short_names
                .entry(package)
                .or_default()
                .insert(key.to_string(), name.clone());
        }
    }

    fn remove(&mut self, key: &str, fact: &FileFacts) {
        let Ok(model) = &fact.model else { return };
        let package = model.package.0.as_str();
        for (position, symbol) in model.symbols.iter().enumerate() {
            if !self.prune.include_private && !symbol.exported {
                continue;
            }
            let at = (key.to_string(), position);
            match symbol.kind {
                SymbolKind::Function => drop_target(&mut self.functions, &symbol.name, &at),
                SymbolKind::Method => drop_target(&mut self.methods, &symbol.name, &at),
                SymbolKind::Type | SymbolKind::Interface => drop_target(
                    &mut self.types,
                    &symbol.name,
                    &(package.to_string(), at.0, at.1),
                ),
            }
            if is_py(&fact.path)
                && let Some(n) = self.python_ids.get_mut(&symbol.id)
            {
                *n -= 1;
                if *n == 0 {
                    self.python_ids.remove(&symbol.id);
                }
            }
        }
        self.jvm_keys.remove(key);
        self.jvm_files.remove(&fact.path);
        for site in name_resolved(model) {
            drop_ref(&mut self.call_refs, callee_name(&site.callee_text), key);
        }
        for site in &model.type_sites {
            for name in type_site_names(site) {
                drop_ref(&mut self.type_refs, name, key);
            }
        }
        for site in &model.field_sites {
            drop_ref(&mut self.field_refs, &site.receiver_type, key);
        }
        self.field_site_files.remove(key);
        self.python_files.remove(key);
        self.go_import_files.remove(key);
        for (ty, _, _) in &model.struct_field_types {
            let Some(packages) = self.struct_fields.get_mut(ty) else {
                continue;
            };
            if let Some(files) = packages.get_mut(package) {
                files.remove(key);
                if files.is_empty() {
                    packages.remove(package);
                }
            }
            if packages.is_empty() {
                self.struct_fields.remove(ty);
            }
        }
        if let Some(values) = self.value_names.get_mut(package) {
            for name in &model.value_names {
                if let Some(n) = values.get_mut(name) {
                    *n -= 1;
                    if *n == 0 {
                        values.remove(name);
                    }
                }
            }
            if values.is_empty() {
                self.value_names.remove(package);
            }
        }
        if let Some(files) = self.short_names.get_mut(package) {
            files.remove(key);
            if files.is_empty() {
                self.short_names.remove(package);
            }
        }
    }

    fn short_name(&self, package: &str) -> Option<&String> {
        self.short_names.get(package)?.values().next()
    }
}

fn field_sites<'a>(facts: &'a dyn FactsByKey, key: &str) -> &'a [RawFieldAccessSite] {
    facts
        .facts(key)
        .and_then(|f| f.model.as_ref().ok())
        .map_or(&[], |m| &m.field_sites)
}

fn drop_target<K: Ord>(index: &mut HashMap<String, BTreeMap<K, Target>>, name: &str, at: &K) {
    if let Some(targets) = index.get_mut(name) {
        targets.remove(at);
        if targets.is_empty() {
            index.remove(name);
        }
    }
}
