//! Applies one file's change to the model, using [`PatchIndex`]'s reverse indexes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use super::*;
use std::collections::HashSet;

impl PatchIndex {
    /// Swaps `key`'s contribution from `old` to `new`; `facts` already holds `new`.
    /// Import edges and `total_files_scanned` are the caller's: they are global.
    pub(crate) fn patch(
        &mut self,
        model: &mut ArchModel,
        facts: &dyn FactsByKey,
        key: &str,
        old: Option<&FileFacts>,
        new: Option<&FileFacts>,
    ) -> PatchStats {
        let old_model = old.and_then(|f| f.model.as_ref().ok());
        let new_model = new.and_then(|f| f.model.as_ref().ok());
        let Some(path) = old.or(new).map(|f| f.path.clone()) else {
            return PatchStats::default();
        };
        let old_package = old_model.map(|m| m.package.0.clone());
        let new_package = new_model.map(|m| m.package.0.clone());
        let touched: BTreeSet<String> = old_package.iter().chain(&new_package).cloned().collect();
        let existed: Vec<bool> = touched
            .iter()
            .map(|p| model.packages.contains_key(p))
            .collect();
        let short_before: Vec<Option<String>> = touched
            .iter()
            .map(|p| self.short_name(p).cloned())
            .collect();

        if let Some(old) = old {
            self.remove(key, old);
        }
        if let Some(new) = new {
            self.add(key, new);
        }
        self.patch_counts(model, key, &path, old, new);
        self.patch_packages(model, key, &path, new_model);

        let (mut dirty_calls, dirty_types) = dirty_names(
            &signatures(old_model, self.prune),
            &signatures(new_model, self.prune),
        );
        let python = is_py(&path) && python_structure_differs(old, new);

        let packages_changed =
            touched
                .iter()
                .zip(&existed)
                .zip(&short_before)
                .any(|((p, existed), short)| {
                    model.packages.contains_key(p) != *existed
                        || self.short_name(p) != short.as_ref()
                });
        let alias_changed = self.patch_aliases(model, facts, key, &path, packages_changed);

        let mut type_files = BTreeSet::from([key.to_string()]);
        type_files.extend(alias_changed);
        for name in &dirty_types {
            type_files.extend(
                self.type_refs
                    .get(name)
                    .into_iter()
                    .flat_map(|f| f.keys().cloned()),
            );
        }
        if python {
            type_files.extend(self.python_files.iter().cloned());
        }
        let (types_changed, python_types_changed) =
            self.patch_type_edges(model, facts, &type_files);

        let mut call_files = BTreeSet::from([key.to_string()]);
        for name in &dirty_calls {
            call_files.extend(
                self.call_refs
                    .get(name)
                    .into_iter()
                    .flat_map(|f| f.keys().cloned()),
            );
        }
        if is_jvm(&path) && jvm_structure_differs(old, new, self.prune) {
            call_files.extend(self.jvm_keys.iter().cloned());
        }
        if python || python_types_changed {
            call_files.extend(self.python_files.iter().cloned());
        }
        self.patch_calls(model, facts, &call_files);

        let dirty_fields = self.patch_struct_maps(model, old_model, new_model);
        let mut field_files = BTreeSet::from([key.to_string()]);
        for name in &dirty_fields {
            field_files.extend(
                self.field_refs
                    .get(name)
                    .into_iter()
                    .flat_map(|f| f.keys().cloned()),
            );
        }
        self.patch_fields(model, facts, &field_files);
        // Promotion walks type edges and field names, so a change to either can move any site.
        if types_changed || !dirty_fields.is_empty() {
            field_files.extend(self.field_site_files.iter().cloned());
        }
        self.patch_promoted(model, facts, &field_files);

        self.patch_used_as_value(model, &touched);
        dirty_calls.extend(dirty_types);
        PatchStats {
            names_dirty: dirty_calls,
            files_resolved: call_files.len(),
        }
    }

    fn patch_counts(
        &mut self,
        model: &mut ArchModel,
        key: &str,
        path: &Path,
        old: Option<&FileFacts>,
        new: Option<&FileFacts>,
    ) {
        let pruning = &mut model.pruning;
        let private = |fact: Option<&FileFacts>| -> Vec<String> {
            fact.and_then(|f| f.model.as_ref().ok())
                .map_or_else(Vec::new, |m| {
                    m.symbols
                        .iter()
                        .filter(|s| !self.prune.include_private && !s.exported)
                        .map(|s| s.id.clone())
                        .collect()
                })
        };
        let count = |fact: Option<&FileFacts>, skip: fn(&ModelSkip) -> bool| {
            usize::from(fact.is_some_and(|f| f.model.as_ref().err().is_some_and(skip)))
        };
        let generated = |s: &ModelSkip| matches!(s, ModelSkip::Generated);
        let unsupported = |s: &ModelSkip| matches!(s, ModelSkip::Unsupported);
        pruning.generated_files_skipped =
            pruning.generated_files_skipped + count(new, generated) - count(old, generated);
        pruning.unsupported_language_files =
            pruning.unsupported_language_files + count(new, unsupported) - count(old, unsupported);
        let (gone, added) = (private(old), private(new));
        pruning.private_symbols_skipped =
            pruning.private_symbols_skipped + added.len() - gone.len();
        self.pruned
            .replace(&mut pruning.pruned_symbol_ids, key, added);
        let broken = matches!(new.map(|f| &f.model), Some(Err(ModelSkip::ParseError)));
        let now = broken.then(|| path.to_path_buf()).into_iter().collect();
        self.errors
            .replace(&mut pruning.files_with_parse_errors, key, now);
    }

    fn patch_packages(
        &self,
        model: &mut ArchModel,
        key: &str,
        path: &Path,
        new: Option<&ModelFacts>,
    ) {
        // The file may have moved packages, so drop it wherever it is.
        let holders: Vec<String> = model
            .packages
            .values()
            .filter(|p| p.files.iter().any(|f| f == path))
            .map(|p| p.path.clone())
            .collect();
        for holder in holders {
            let Some(package) = model.packages.get_mut(&holder) else {
                continue;
            };
            package.files.retain(|f| f != path);
            package.symbols.retain(|s| s.file != path);
            if package.files.is_empty() {
                model.packages.remove(&holder);
            }
        }
        let Some(new) = new else { return };
        let package = model
            .packages
            .entry(new.package.0.clone())
            .or_insert_with(|| PackageNode {
                path: new.package.0.clone(),
                files: Vec::new(),
                symbols: Vec::new(),
            });
        let before = |file: &Path| path_order_key(&self.repo_root, file).as_str() < key;
        let at = package.files.partition_point(|f| before(f));
        package.files.insert(at, path.to_path_buf());
        let at = package.symbols.partition_point(|s| before(&s.file));
        let symbols: Vec<SymbolNode> = visible(new, self.prune).cloned().collect();
        package.symbols.splice(at..at, symbols);
    }

    fn patch_aliases(
        &self,
        model: &mut ArchModel,
        facts: &dyn FactsByKey,
        key: &str,
        path: &Path,
        all: bool,
    ) -> Vec<String> {
        let mut files: BTreeSet<&str> = BTreeSet::from([key]);
        if all {
            files.extend(self.go_import_files.iter().map(String::as_str));
        }
        let mut changed = Vec::new();
        for k in files {
            let fact = facts.facts(k);
            let file = fact.map_or(path, |f| f.path.as_path());
            let imports = fact
                .and_then(|f| f.model.as_ref().ok())
                .map_or_else(Vec::new, |m| m.go_imports.clone());
            let short: HashMap<String, String> = imports
                .iter()
                .filter_map(|i| Some((i.path.clone(), self.short_name(&i.path)?.clone())))
                .collect();
            let next = resolve_file_import_aliases(
                &model.packages,
                &short,
                vec![(file.to_path_buf(), imports)],
            )
            .remove(file);
            if model.file_import_aliases.get(file) != next.as_ref() {
                changed.push(k.to_string());
                match next {
                    Some(aliases) => model
                        .file_import_aliases
                        .insert(file.to_path_buf(), aliases),
                    None => model.file_import_aliases.remove(file),
                };
            }
        }
        changed
    }

    /// Returns `(any edge changed, any Python file's edge changed)`.
    fn patch_type_edges(
        &mut self,
        model: &mut ArchModel,
        facts: &dyn FactsByKey,
        files: &BTreeSet<String>,
    ) -> (bool, bool) {
        let empty: Vec<RawTypeRelationSite> = Vec::new();
        let sites = |k: &str| {
            facts
                .facts(k)
                .and_then(|f| f.model.as_ref().ok())
                .map_or(&empty, |m| &m.type_sites)
        };
        let mut by_name: TypeRelationIndex<'_> = HashMap::new();
        let mut by_package: TypeRelationPackageIndex<'_> = HashMap::new();
        for site in files.iter().flat_map(|k| sites(k)) {
            for name in type_site_names(site) {
                let Some((name, targets)) = self.types.get_key_value(name) else {
                    continue;
                };
                if by_name.contains_key(name.as_str()) {
                    continue;
                }
                let list = by_name.entry(name.as_str()).or_default();
                for target in targets.values() {
                    list.push((target.pkg.as_str(), target.id.as_str(), target.kind));
                    by_package.insert(
                        (target.pkg.as_str(), name.as_str()),
                        (target.id.as_str(), target.kind),
                    );
                }
            }
        }
        let needs_resolver = files
            .iter()
            .any(|k| sites(k).iter().any(|s| s.python_import.is_some()));
        let resolver = needs_resolver.then(|| PythonResolver::new(&model.packages, &[]));
        let mut resolved = Vec::with_capacity(files.len());
        for k in files {
            let edges: Vec<TypeRelationEdge> = resolve_type_sites(
                &by_name,
                &by_package,
                &model.file_import_aliases,
                resolver.as_ref(),
                &|id| self.python_ids.contains_key(id),
                sites(k).clone(),
            );
            resolved.push((k, edges));
        }
        drop(resolver);
        let (mut any, mut any_python) = (false, false);
        for (k, edges) in resolved {
            let python = facts.facts(k).is_some_and(|f| is_py(&f.path))
                || edges.first().is_some_and(|e| is_py(&e.file))
                || self.python_files.contains(k);
            let changed = self.type_edges.replace(&mut model.type_edges, k, edges);
            any |= changed;
            any_python |= changed && python;
        }
        (any, any_python)
    }

    fn patch_calls(
        &mut self,
        model: &mut ArchModel,
        facts: &dyn FactsByKey,
        files: &BTreeSet<String>,
    ) {
        let empty: Vec<RawCallSite> = Vec::new();
        let sites = |k: &str| {
            facts
                .facts(k)
                .and_then(|f| f.model.as_ref().ok())
                .map_or(&empty, |m| &m.call_sites)
        };
        let needs_resolver = files
            .iter()
            .any(|k| sites(k).iter().any(|s| s.python.is_some()));
        let resolver =
            needs_resolver.then(|| PythonResolver::new(&model.packages, &model.type_edges));
        let jvm = files
            .iter()
            .any(|k| sites(k).iter().any(|s| s.jvm.is_some()))
            .then(|| JvmResolver::new(&model.packages, &self.jvm_files));
        let mut resolved = Vec::with_capacity(files.len());
        for k in files {
            let edges: Vec<CallEdge> = sites(k)
                .iter()
                .map(|site| {
                    let rust = is_rust(&site.file);
                    let name = callee_name(&site.callee_text);
                    let candidates =
                        |index: &HashMap<String, BTreeMap<(String, usize), Target>>| {
                            index
                                .get(name)
                                .into_iter()
                                .flat_map(BTreeMap::values)
                                .filter(|t| t.rust == rust)
                                .map(|t| (t.pkg.clone(), t.id.clone()))
                                .collect::<Vec<_>>()
                        };
                    resolve_call_site(
                        resolver.as_ref(),
                        jvm.as_ref(),
                        &candidates(&self.functions),
                        &candidates(&self.methods),
                        site.clone(),
                    )
                })
                .collect();
            resolved.push((k, edges));
        }
        drop((resolver, jvm));
        for (k, edges) in resolved {
            self.calls.replace(&mut model.call_edges, k, edges);
        }
    }

    /// Rebuilds the merged field maps of every type the file declared; returns the type names
    /// whose field sets changed.
    fn patch_struct_maps(
        &self,
        model: &mut ArchModel,
        old: Option<&ModelFacts>,
        new: Option<&ModelFacts>,
    ) -> BTreeSet<String> {
        let mut keys: BTreeSet<(&str, &str)> = BTreeSet::new();
        for m in old.into_iter().chain(new) {
            let package = m.package.0.as_str();
            keys.extend(
                m.struct_field_types
                    .iter()
                    .map(|(ty, _, _)| (package, ty.as_str())),
            );
        }
        let mut dirty = BTreeSet::new();
        for (package, ty) in keys {
            let key = format!("{package}::{ty}");
            let mut types: BTreeMap<String, String> = BTreeMap::new();
            let files = self.struct_fields.get(ty).and_then(|p| p.get(package));
            for (field, text) in files.into_iter().flat_map(|f| f.values()).flatten() {
                types.insert(field.clone(), text.clone());
            }
            let names: BTreeSet<String> = types.keys().cloned().collect();
            let before = model.struct_field_names.get(&key);
            if before != (!names.is_empty()).then_some(&names) {
                dirty.insert(ty.to_string());
            }
            if names.is_empty() {
                model.struct_field_names.remove(&key);
                model.struct_field_types.remove(&key);
            } else {
                model.struct_field_names.insert(key.clone(), names);
                model.struct_field_types.insert(key, types);
            }
        }
        dirty
    }

    fn patch_fields(
        &mut self,
        model: &mut ArchModel,
        facts: &dyn FactsByKey,
        files: &BTreeSet<String>,
    ) {
        for k in files {
            let sites = field_sites(facts, k);
            let mut declared: HashMap<(String, String), HashSet<String>> = HashMap::new();
            for site in sites {
                let ty = &site.receiver_type;
                for package in self
                    .struct_fields
                    .get(ty)
                    .into_iter()
                    .flat_map(BTreeMap::keys)
                {
                    let key = format!("{package}::{ty}");
                    if let Some(names) = model.struct_field_names.get(&key) {
                        declared.insert(
                            (package.clone(), ty.clone()),
                            names.iter().cloned().collect(),
                        );
                    }
                }
            }
            let edges: Vec<FieldAccessEdge> = resolve_field_access_edges(&declared, sites);
            self.fields.replace(&mut model.field_accesses, k, edges);
        }
    }

    fn patch_promoted(
        &mut self,
        model: &mut ArchModel,
        facts: &dyn FactsByKey,
        files: &BTreeSet<String>,
    ) {
        // One pass over every listed file's sites: the parent map is built once.
        let keys: Vec<&String> = files.iter().collect();
        let sites: Vec<RawFieldAccessSite> = keys
            .iter()
            .flat_map(|k| field_sites(facts, k).iter().cloned())
            .collect();
        let edges =
            resolve_promoted_field_accesses(&model.struct_field_names, &model.type_edges, &sites);
        let mut by_file: HashMap<PathBuf, Vec<FieldAccessEdge>> = HashMap::new();
        for edge in edges {
            by_file.entry(edge.file.clone()).or_default().push(edge);
        }
        for k in keys {
            let edges = facts
                .facts(k)
                .and_then(|f| by_file.remove(&f.path))
                .unwrap_or_default();
            self.promoted
                .replace(&mut model.promoted_field_accesses, k, edges);
        }
    }

    /// Recomputes `used_as_value` for the packages the change can reach: its own and, for
    /// Rust, every ancestor module.
    fn patch_used_as_value(&self, model: &mut ArchModel, touched: &BTreeSet<String>) {
        let mut affected: BTreeSet<&str> = BTreeSet::new();
        for package in touched {
            affected.insert(package);
            affected.extend(package.match_indices("::").map(|(at, _)| &package[..at]));
        }
        for path in affected {
            let Some(package) = model.packages.get_mut(path) else {
                continue;
            };
            let own = self.value_names.get(path);
            let prefix = format!("{path}::");
            let mut with_descendants: Option<HashSet<&str>> = None;
            for symbol in &mut package.symbols {
                let inherited = is_rust(&symbol.file)
                    && with_descendants
                        .get_or_insert_with(|| {
                            self.value_names
                                .range(prefix.clone()..)
                                .take_while(|(k, _)| k.starts_with(&prefix))
                                .flat_map(|(_, names)| names.keys().map(String::as_str))
                                .collect()
                        })
                        .contains(symbol.name.as_str());
                symbol.used_as_value = is_callable(symbol.kind)
                    && (inherited || own.is_some_and(|n| n.contains_key(&symbol.name)));
            }
        }
    }
}
