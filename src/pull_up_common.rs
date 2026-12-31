//! Shared engine for `pull-up-method` and `pull-up-constructor-body`: for each supertype
//! with ≥2 direct subtypes, hash the normalised body of each subtype's same-named method
//! (sliced from source via `SymbolNode::line..=end_line`) and report groups of ≥2
//! identical, same-signature bodies. A method with `end_line == None`, an unreadable
//! file, or a trivial (<2 line) body is skipped.

use std::collections::BTreeMap;

use crate::arch_model::{ArchModel, SymbolKind, SymbolNode, TypeRelationKind};
use crate::architecture_checks::ArchFinding;
use crate::checkers::rust_errors::{FindingParts, MessageBuilder};
use crate::hierarchy_checks::{
    SourceCache, go_receiver_ident_from_line, go_subtype_is_foreign, is_constructor,
    is_ignorable_symbol, methods_of, resolved_extends, subtypes_by_super, type_index,
};

/// Bodies shorter than this many non-blank lines are too generic to flag.
const MIN_BODY_LINES: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MemberKind {
    Method,
    Constructor,
}

impl MemberKind {
    fn tag(self) -> &'static str {
        match self {
            MemberKind::Method => "pull-up-method",
            MemberKind::Constructor => "pull-up-constructor-body",
        }
    }
}

/// A method whose line range lies inside another function/method of the same package and
/// file is a member of an anonymous or local class; the model attributes it to the
/// enclosing named class, which would make a pull-up finding meaningless.
fn is_nested(pkg: &crate::arch_model::PackageNode, m: &SymbolNode) -> bool {
    let Some(end) = m.end_line else {
        return false;
    };
    pkg.symbols.iter().any(|o| {
        o.id != m.id
            && o.file == m.file
            && matches!(
                o.kind,
                crate::arch_model::SymbolKind::Method | crate::arch_model::SymbolKind::Function
            )
            && o.end_line
                .is_some_and(|oe| o.line <= m.line && oe >= end && (o.line, oe) != (m.line, end))
    })
}

/// Java constructors are named after their (differing) owners; group them under one key.
fn member_key(m: &SymbolNode) -> String {
    if is_constructor(m) {
        "constructor".to_string()
    } else {
        m.name.clone()
    }
}

pub(crate) fn find_pull_up_candidates(model: &ArchModel, kind: MemberKind) -> Vec<ArchFinding> {
    let types = type_index(model);
    let pairs = resolved_extends(model, &types);
    let children = subtypes_by_super(&pairs);
    let mut sources = SourceCache::default();
    let mut findings = Vec::new();

    for (&sup_id, subs) in &children {
        let (sup_pkg, sup) = types[sup_id];
        let subs: Vec<_> = subs
            .iter()
            .copied()
            .filter(|s| {
                let (spkg, st) = types[s];
                st.name != sup.name
                    && !is_ignorable_symbol(model, st)
                    && !go_subtype_is_foreign(spkg, st, sup_pkg)
            })
            .collect();
        if subs.len() < 2 {
            continue;
        }
        let total_direct_subtypes = children[sup_id].len();
        let sup_method_names: Vec<&str> = methods_of(model, sup_pkg, &sup.name)
            .iter()
            .map(|m| m.name.as_str())
            .collect();

        type Key = (String, Vec<(String, String)>, String, String);
        let mut groups: BTreeMap<Key, Vec<(&str, &SymbolNode)>> = BTreeMap::new();
        for &sub_id in &subs {
            let (pkg, st) = types[sub_id];
            for m in methods_of(model, pkg, &st.name) {
                if is_constructor(m) != (kind == MemberKind::Constructor) || is_nested(pkg, m) {
                    continue;
                }
                let Some((sig, body)) = signature_and_body(&mut sources, model, m) else {
                    continue;
                };
                if uses_upper_snake_constant(&body) {
                    continue;
                }
                groups
                    .entry((member_key(m), m.params.clone(), sig, body))
                    .or_default()
                    .push((sub_id, m));
            }
        }
        let sup_fields = model.struct_field_names.get(sup_id);
        for ((name, _, _, body), members) in groups {
            let mut owners: Vec<&str> = members.iter().map(|(s, _)| *s).collect();
            owners.dedup();
            if owners.len() < 2 {
                continue;
            }
            // Same-named "siblings" are copies of one class (vendored/forked), and their
            // by-name supertype resolution is unreliable.
            let mut names: Vec<&str> = owners.iter().map(|o| types[o].1.name.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            if names.len() != owners.len() {
                continue;
            }
            // A method only a minority of subtypes share points at a generic base
            // (`Disposable`), not a missing common method.
            if kind == MemberKind::Method && owners.len() * 2 <= total_direct_subtypes {
                continue;
            }
            if kind == MemberKind::Method && sup_method_names.contains(&name.as_str()) {
                continue;
            }
            let is_go = members[0].1.file.extension().is_some_and(|e| e == "go");
            if is_go && !go_body_pullable(&body, sup_fields, &sup_method_names) {
                continue;
            }
            let (_, first) = members[0];
            findings.push(ArchFinding {
                related_files: Vec::new(),
                file: Some(first.file.clone()),
                line: Some(first.line),
                message: format!(
                    "[{}] '{name}' has an identical body in sibling subtypes {} of {sup_id} — \
                     consider pulling it up (Fowler, {})",
                    kind.tag(),
                    owners.join(", "),
                    match kind {
                        MemberKind::Method => "Pull Up Method",
                        MemberKind::Constructor => "Pull Up Constructor Body",
                    }
                ),
                severity_override: None,
                operation: None,
            });
        }
    }
    findings.sort_by(|a, b| (&a.file, a.line, &a.message).cmp(&(&b.file, b.line, &b.message)));
    findings
}

/// Path components that name a platform: impls under them are cfg-exclusive copies.
const PLATFORM_DIRS: &[&str] = &[
    "windows",
    "win",
    "win32",
    "unix",
    "posix",
    "macos",
    "darwin",
    "apple",
    "linux",
    "android",
    "ios",
    "wasm",
    "wasi",
    "bsd",
    "freebsd",
    "openbsd",
    "netbsd",
    "redox",
    "fuchsia",
    "solaris",
    "illumos",
    "haiku",
    "emscripten",
];

fn platform_tag(root: &std::path::Path, file: &std::path::Path) -> Option<String> {
    let file = file.strip_prefix(root).unwrap_or(file);
    file.with_extension("")
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .find(|c| PLATFORM_DIRS.contains(c))
        .map(str::to_string)
}

fn in_generated_dir(root: &std::path::Path, file: &std::path::Path) -> bool {
    let file = file.strip_prefix(root).unwrap_or(file);
    file.components().any(|c| {
        matches!(
            c.as_os_str().to_str(),
            Some(
                "generated"
                    | "gen"
                    | "out"
                    | "OUT_DIR"
                    | "third_party"
                    | "thirdparty"
                    | "external"
                    | "deps"
                    | "vendored"
                    | "vendor"
            )
        )
    })
}

/// A method kept for grouping, with what the group-level guards need.
struct RustMember<'a> {
    owner: &'a str,
    sym: &'a SymbolNode,
    facts: crate::pull_up_rust::MethodFacts,
    /// Methods of the traits declared in the impl's own module: in scope there without a `use`.
    local_trait_methods: std::collections::HashSet<String>,
    /// Modules declared directly in the impl's module (a bare `use inner::X` means one of them).
    child_mods: std::collections::HashSet<String>,
    /// The impl's module invokes an item-position macro, so its bindings are not all known.
    has_item_macros: bool,
    /// Names of every `macro_rules!` in the impl's file.
    file_macros: std::collections::HashSet<String>,
    /// Names of items and imports in the impl's file that sit under a `#[cfg(..)]`.
    file_cfg_names: std::collections::HashSet<String>,
    /// Every name the impl's module declares or imports directly.
    module_items: std::collections::HashSet<String>,
}

/// Per-file AST facts, parsed once and only for files that declare a trait-impl method.
#[derive(Default)]
struct RustFacts {
    files: std::collections::HashMap<std::path::PathBuf, Option<crate::pull_up_rust::FileFacts>>,
}

impl RustFacts {
    fn file(
        &mut self,
        model: &ArchModel,
        file: &std::path::Path,
    ) -> Option<&crate::pull_up_rust::FileFacts> {
        if !self.files.contains_key(file) {
            let text = std::fs::read_to_string(model.repo_root.join(file))
                .or_else(|_| std::fs::read_to_string(file))
                .ok();
            let facts = text.and_then(|t| crate::pull_up_rust::analyse(&t));
            self.files.insert(file.to_path_buf(), facts);
        }
        self.files.get(file)?.as_ref()
    }
}

/// The Rust arm: siblings are the implementors of one local trait, the method must come
/// from their `impl Trait for X` blocks, and the trait must have no default for it. Bodies a
/// default method could not host unchanged are skipped (see `pull_up_rust` and
/// docs/pull-up-method-false-positives.md): `self`/`Self`, impl-level generics, associated
/// types, return-type inference, constants, and names that resolve per module.
pub(crate) fn find_rust_trait_candidates(model: &ArchModel) -> Vec<ArchFinding> {
    const CHECK: &str = "pull-up-method-rust";
    let symbols: BTreeMap<&str, (&crate::arch_model::PackageNode, &SymbolNode)> = model
        .packages
        .values()
        .flat_map(|pkg| pkg.symbols.iter().map(move |s| (s.id.as_str(), (pkg, s))))
        .filter(|(_, (_, s))| {
            matches!(s.kind, SymbolKind::Type | SymbolKind::Interface)
                && s.file.extension().is_some_and(|e| e == "rs")
        })
        .collect();
    let mut implementors: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in &model.type_edges {
        if e.resolved
            && e.kind == Some(TypeRelationKind::Implements)
            && symbols.contains_key(e.from.as_str())
            && symbols.contains_key(e.to.as_str())
        {
            implementors.entry(&e.to).or_default().push(&e.from);
        }
    }
    let mut rust_facts = RustFacts::default();
    let mut cf_cache: std::collections::HashMap<std::path::PathBuf, CrateFacts> =
        std::collections::HashMap::new();
    let mut universe = TraitUniverse::default();
    for (_, s) in symbols.values() {
        if s.kind == SymbolKind::Interface {
            universe.files.insert(s.file.clone());
        } else {
            universe.type_names.insert(s.name.clone());
        }
    }
    let mut messages = MessageBuilder::default();
    let mut foreign_use_names: Option<std::collections::HashSet<String>> = None;
    let mut findings = Vec::new();
    for (trait_id, mut subs) in implementors {
        subs.sort_unstable();
        subs.dedup();
        if subs.len() < 2 {
            continue;
        }
        let (trait_pkg, tr) = symbols[trait_id];
        let (assoc_types, trait_module) = match rust_facts.file(model, &tr.file) {
            Some(f) if f.generated || in_generated_dir(&model.repo_root, &tr.file) => continue,
            Some(f) => match f.traits.get(&tr.name) {
                Some(t) => (
                    t.associated_types.clone(),
                    TraitHome::new(&tr.file, &tr.name, t, f),
                ),
                None => continue,
            },
            None => continue,
        };
        let has_default = |name: &str| {
            trait_pkg.symbols.iter().any(|s| {
                s.in_trait_default && s.parent.as_deref() == Some(&tr.name) && s.name == name
            })
        };
        // (method, `via_trait`, signature, body): `From<A>` and `From<B>` never merge.
        type Key = (String, String, String, String);
        let mut groups: BTreeMap<Key, Vec<RustMember>> = BTreeMap::new();
        for &sub_id in &subs {
            let (pkg, st) = symbols[sub_id];
            for m in methods_of(model, pkg, &st.name) {
                let Some(via) = m.via_trait.as_deref() else {
                    continue;
                };
                // A trait with type arguments: the body may only fit one instantiation.
                if via.contains('<')
                    || via.split('<').next() != Some(tr.name.as_str())
                    || has_default(&m.name)
                    || in_generated_dir(&model.repo_root, &m.file)
                {
                    continue;
                }
                if impl_is_of_a_foreign_trait(
                    &mut rust_facts,
                    model,
                    (&m.file, &m.name, m.line),
                    (&trait_module.file, &trait_module.module, &tr.name),
                    &mut foreign_use_names,
                ) {
                    continue;
                }
                let Some(file) = rust_facts.file(model, &m.file) else {
                    continue;
                };
                let Some(f) = file.methods.get(&(m.name.clone(), m.line)) else {
                    continue;
                };
                if file.generated
                    || !f.body_is_substantial
                    || f.names_self
                    || f.uses_impl_generic
                    || f.names_constant
                    || mentions_any(&f.mentions, &assoc_types)
                {
                    continue;
                }
                groups
                    .entry((
                        m.name.clone(),
                        via.to_string(),
                        f.signature.clone(),
                        f.body.clone(),
                    ))
                    .or_default()
                    .push(RustMember {
                        owner: sub_id,
                        sym: m,
                        local_trait_methods: file
                            .traits
                            .values()
                            .filter(|t| t.module == f.module)
                            .flat_map(|t| t.methods.iter().cloned())
                            .collect(),
                        child_mods: file.child_mods.get(&f.module).cloned().unwrap_or_default(),
                        has_item_macros: file.item_macro_modules.contains(&f.module),
                        file_macros: file.macros.iter().map(|d| d.name.clone()).collect(),
                        file_cfg_names: file.cfg_item_names.clone(),
                        module_items: file
                            .module_items
                            .get(&f.module)
                            .cloned()
                            .unwrap_or_default(),
                        facts: f.clone(),
                    });
            }
        }
        for ((name, _, _, _), mut members) in groups {
            let mut owners: Vec<&str> = members.iter().map(|m| m.owner).collect();
            owners.dedup();
            let mut names: Vec<&str> = owners.iter().map(|o| symbols[o].1.name.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            // Same-named types are cfg/platform copies; a minority of implementors sharing a
            // body is a variation point, not a missing default.
            if owners.len() < 2 || names.len() != owners.len() || owners.len() * 2 <= subs.len() {
                continue;
            }
            for m in &mut members {
                let inherited = ancestor_cfgs(&mut rust_facts, model, &m.sym.file);
                m.facts.cfgs = join_cfgs(&m.facts.cfgs, &inherited);
            }
            let owner_names: Vec<&str> =
                owners.iter().map(|o| symbols[o].1.name.as_str()).collect();
            if trait_module.by_value_self.contains(&name) {
                continue;
            }
            let trait_root = crate_root(&mut rust_facts, model, &trait_module.file);
            if members
                .iter()
                .any(|m| crate_root(&mut rust_facts, model, &m.sym.file) != trait_root)
            {
                continue;
            }
            // A lint level stricter at the trait than at an impl (`#![forbid(unsafe_code)]` on the
            // trait's module, `#[deny(warnings)]` on the trait), or `no_implicit_prelude` anywhere.
            let trait_lints = lints_at(
                &mut rust_facts,
                model,
                &trait_module.file,
                &trait_module.module,
                &trait_module.lints,
            );
            let mut lint_blocked = trait_lints
                .iter()
                .any(|l| l.contains("no_implicit_prelude"));
            for m in &members {
                let at = lints_at(
                    &mut rust_facts,
                    model,
                    &m.sym.file,
                    &m.facts.module,
                    &m.facts.lints,
                );
                lint_blocked |= at.iter().any(|l| l.contains("no_implicit_prelude"))
                    || !trait_lints.is_subset(&at);
                // Under `no_std`, `to_string`, `format!` and `vec!` exist only through `alloc`
                // imports that differ per module: only call-, macro- and type-free bodies are safe.
                let no_std = |set: &std::collections::BTreeSet<String>| {
                    set.iter().any(|l| l.contains("no_std"))
                };
                // A where clause on the trait, or one on an impl with a subject that is not a bare
                // type parameter, steers inference differently in the default body; a plain
                // clause on an impl blocks inference-driven calls (`.into()`, `.parse()`).
                lint_blocked |= trait_lints.contains(crate::pull_up_rust::WHERE_TRAIT)
                    || at.contains(crate::pull_up_rust::WHERE_COMPLEX)
                    || (at.contains(crate::pull_up_rust::WHERE_IMPL)
                        && m.facts
                            .called_methods
                            .iter()
                            .any(|c| INFERENCE_CALLS.contains(&c.as_str())));
                lint_blocked |= (no_std(&at) || no_std(&trait_lints))
                    && (!m.facts.called_methods.is_empty()
                        || m.facts
                            .invoked_macros
                            .iter()
                            .any(|n| !CORE_PRELUDE_MACROS.contains(&n.as_str()))
                        || m.facts
                            .body_mentions
                            .iter()
                            .any(|n| n.starts_with(|c: char| c.is_uppercase())));
            }
            if lint_blocked {
                continue;
            }
            let cf = *cf_cache
                .entry(trait_root.clone())
                .or_insert_with(|| crate_facts(model, &trait_root));
            if members.iter().any(|m| !m.facts.module_imports.is_empty())
                || !trait_module.imports.is_empty()
            {
                universe.load_methods(&mut rust_facts, model);
            }
            let mut resolver = ScopeResolver {
                rust_facts: &mut rust_facts,
                model,
                trait_file: &trait_module.file,
                trait_module: &trait_module.module,
            };
            if !group_is_pullable(
                &members,
                &trait_module,
                &owner_names,
                &universe,
                &mut resolver,
                cf,
            ) || touches_private_member(&mut rust_facts, model, &members, &trait_module)
            {
                continue;
            }
            let first = members[0].sym;
            findings.push(ArchFinding {
                related_files: Vec::new(),
                file: Some(first.file.clone()),
                line: Some(first.line),
                message: messages.build(&FindingParts {
                    check: CHECK,
                    symbol: &name,
                    line: first.line,
                    problem: &format!(
                        "identical body in the impls for {} ({} of {} implementors)",
                        names.join(", "),
                        owners.len(),
                        subs.len()
                    ),
                    fix: &format!(
                        "make it a default method on trait `{}` (carry over `#[inline]`/`#[must_use]`)",
                        tr.name
                    ),
                }),
                severity_override: None,
                operation: None,
            });
        }
    }
    findings.sort_by(|a, b| (&a.file, a.line, &a.message).cmp(&(&b.file, b.line, &b.message)));
    findings
}

fn mentions_any(
    mentions: &std::collections::HashSet<String>,
    names: &std::collections::BTreeSet<String>,
) -> bool {
    names.iter().any(|n| mentions.contains(n))
}

/// Where the trait lives: its file, inline-module path, and the trait-looking `use` paths of
/// that module.
struct TraitHome {
    file: std::path::PathBuf,
    module: Vec<String>,
    imports: std::collections::BTreeSet<String>,
    bindings: std::collections::BTreeMap<String, String>,
    /// Out-of-line `mod x;` declared directly in the trait's module.
    child_mods: std::collections::HashSet<String>,
    /// Macros the trait's scope defines only after the trait: not in scope in a default body.
    late_macros: std::collections::HashSet<String>,
    /// Methods whose by-value `self` rules out a default body.
    by_value_self: std::collections::BTreeSet<String>,
    name: String,
    /// Every module declared directly in the trait's module, inline or out of line.
    all_child_mods: std::collections::HashSet<String>,
    /// The traits the trait's module declares, with their methods: in scope in a default body.
    local_traits: Vec<(String, std::collections::BTreeSet<String>)>,
    /// The trait's module invokes an item-position macro (see `RustMember::has_item_macros`).
    has_item_macros: bool,
    /// Names of every `macro_rules!` in the trait's file.
    file_macros: std::collections::HashSet<String>,
    /// Names of items and imports in the trait's file that sit under a `#[cfg(..)]`.
    cfg_names: std::collections::HashSet<String>,
    /// Every name the trait's module declares or imports directly.
    module_items: std::collections::HashSet<String>,
    /// Each method's signature as the trait declares it, whitespace-free.
    signatures: std::collections::BTreeMap<String, String>,
    /// `deny`/`forbid` attributes (and `no_implicit_prelude`) on the trait item.
    lints: std::collections::BTreeSet<String>,
}

impl TraitHome {
    fn new(
        tr_file: &std::path::Path,
        name: &str,
        t: &crate::pull_up_rust::TraitFacts,
        f: &crate::pull_up_rust::FileFacts,
    ) -> Self {
        let in_scope = |def: &&crate::pull_up_rust::MacroDef| t.module.starts_with(&def.module);
        let late_macros = f
            .macros
            .iter()
            .filter(in_scope)
            .filter(|d| d.offset > t.offset)
            .filter(|d| {
                !f.macros
                    .iter()
                    .filter(in_scope)
                    .any(|e| e.name == d.name && e.offset < t.offset)
            })
            .map(|d| d.name.clone())
            .collect();
        TraitHome {
            file: tr_file.to_path_buf(),
            module: t.module.clone(),
            imports: f.imports.get(&t.module).cloned().unwrap_or_default(),
            bindings: f.bindings.get(&t.module).cloned().unwrap_or_default(),
            child_mods: f
                .mod_decl_homes
                .iter()
                .filter(|(_, home)| **home == t.module)
                .map(|(n, _)| n.clone())
                .collect(),
            late_macros,
            by_value_self: t.by_value_self.clone(),
            name: name.to_string(),
            all_child_mods: f.child_mods.get(&t.module).cloned().unwrap_or_default(),
            local_traits: f
                .traits
                .iter()
                .filter(|(_, other)| other.module == t.module)
                .map(|(n, other)| (n.clone(), other.methods.clone()))
                .collect(),
            has_item_macros: f.item_macro_modules.contains(&t.module),
            file_macros: f.macros.iter().map(|d| d.name.clone()).collect(),
            cfg_names: f.cfg_item_names.clone(),
            module_items: f.module_items.get(&t.module).cloned().unwrap_or_default(),
            signatures: t.signatures.clone(),
            lints: t.lints.clone(),
        }
    }
}

/// Traits and types declared in the repo, for deciding what a `use` could bring into scope.
/// The rest is filled lazily by `load_methods` (it parses every Rust file of the model).
#[derive(Default)]
struct TraitUniverse {
    files: std::collections::BTreeSet<std::path::PathBuf>,
    type_names: std::collections::HashSet<String>,
    trait_methods: Option<std::collections::HashMap<String, std::collections::HashSet<String>>>,
    /// Variants of the repo's enums, by enum name.
    enums: std::collections::HashMap<String, std::collections::HashSet<String>>,
    /// Names some repo `pub use` brings in from outside the repo (`pub use std::io::Write`):
    /// a repo type of the same name does not make an import of that name a plain type.
    ext_reexported: std::collections::HashSet<String>,
}

impl TraitUniverse {
    fn load_methods(&mut self, rust_facts: &mut RustFacts, model: &ArchModel) {
        if self.trait_methods.is_some() {
            return;
        }
        let mut all: std::collections::HashMap<String, std::collections::HashSet<String>> =
            std::collections::HashMap::new();
        for f in &self.files {
            if let Some(facts) = rust_facts.file(model, f) {
                for (name, t) in &facts.traits {
                    all.entry(name.clone())
                        .or_default()
                        .extend(t.methods.iter().cloned());
                }
            }
        }
        self.trait_methods = Some(all);
        let mut mod_names = std::collections::HashSet::new();
        let mut reexports: Vec<String> = Vec::new();
        for file in rust_files(model) {
            let Some(facts) = rust_facts.file(model, &file) else {
                continue;
            };
            for (name, variants) in &facts.enums {
                self.enums
                    .entry(name.clone())
                    .or_default()
                    .extend(variants.iter().cloned());
            }
            mod_names.extend(facts.child_mods.values().flatten().cloned());
            reexports.extend(facts.reexports.values().flatten().cloned());
        }
        for path in reexports {
            let target = import_target(&path);
            let root = target.split("::").next().unwrap_or(target);
            let outside = matches!(root, "std" | "core" | "alloc")
                || (!matches!(root, "crate" | "self" | "super") && !mod_names.contains(root));
            if outside {
                let leaf = target.rsplit("::").next().unwrap_or(target);
                self.ext_reexported.insert(leaf.to_string());
                self.ext_reexported
                    .insert(crate::pull_up_rust::import_leaf(&path).to_string());
            }
        }
    }
}

/// Every Rust file that declares a type or trait of the model.
fn rust_files(model: &ArchModel) -> std::collections::BTreeSet<std::path::PathBuf> {
    model
        .packages
        .values()
        .flat_map(|p| p.symbols.iter())
        .filter(|s| s.file.extension().is_some_and(|e| e == "rs"))
        .map(|s| s.file.clone())
        .collect()
}

/// `use a::b::C as D` -> `a::b::C`.
fn import_target(import: &str) -> &str {
    import.split(" as ").next().unwrap_or(import)
}

/// What the manifest and root file say about the crate: the edition (`0` when unknown) and
/// whether the root denies unused imports.
#[derive(Clone, Copy, Default)]
struct CrateFacts {
    edition: u32,
    denies_unused: bool,
    /// The root denies or forbids some lint, so a lost `#[allow(..)]` may turn a warning fatal.
    denies_lints: bool,
}

/// Whether `import`, written in the impl's module and in the trait's module, names one item: an
/// absolute path always does; `self::`/`super::` never; a bare `inner::X` is crate-relative in
/// edition 2015, and otherwise names a child module when either module declares one of that name.
fn resolves_alike(import: &str, m: &RustMember, home: &TraitHome, cf: CrateFacts) -> bool {
    match import.split("::").next().unwrap_or(import) {
        "crate" | "std" | "core" | "alloc" => true,
        "self" | "super" => false,
        first => {
            cf.edition == 2015
                || !(m.child_mods.contains(first) || home.all_child_mods.contains(first))
        }
    }
}

/// The methods a body calls, counting `write!` as the `write_fmt` call it expands to.
fn effective_calls(f: &crate::pull_up_rust::MethodFacts) -> std::collections::BTreeSet<&str> {
    let mut calls: std::collections::BTreeSet<&str> =
        f.called_methods.iter().map(String::as_str).collect();
    if f.uses_write_macro {
        calls.insert("write_fmt");
    }
    calls
}

/// Whether importing `import` into the impl's module (but not the trait's) could change what a
/// method call in the body resolves to. The imported name is looked up in the repo's traits and
/// types, then in the std traits; a name found nowhere (an external crate) could be any trait, so
/// the body must then call only prelude-trait methods.
fn import_may_change_calls(
    import: &str,
    f: &crate::pull_up_rust::MethodFacts,
    universe: &TraitUniverse,
) -> bool {
    use crate::pull_up_rust::{is_all_caps, is_prelude_only_method};
    let target = import_target(import);
    let leaf = target.rsplit("::").next().unwrap_or(target);
    if is_all_caps(leaf) {
        return false;
    }
    let calls = effective_calls(f);
    let std_rooted = matches!(target.split("::").next(), Some("std" | "core" | "alloc"));
    let repo_trait = universe.trait_methods.as_ref().and_then(|t| t.get(leaf));
    let mut known = false;
    let mut hazard = false;
    if std_rooted {
        // `std::io::Error` is a type, `std::error::Error` a trait: both are "known".
        known = true;
        hazard |= crate::std_traits::std_trait_methods(leaf)
            .is_some_and(|ms| calls.iter().any(|c| ms.contains(c)));
    } else if let Some(ms) = repo_trait {
        known = true;
        hazard |= calls.iter().any(|c| ms.contains(*c));
    } else if !universe.ext_reexported.contains(leaf)
        && (universe.type_names.contains(leaf)
            || matches!(target.split("::").next(), Some("crate" | "self" | "super")))
    {
        // A repo-local name that is no repo trait is a type (possibly macro-generated), unless
        // some `pub use` re-exports an outside item under that name (`pub use std::io::Write`).
        known = true;
    }
    if known {
        return hazard;
    }
    calls.iter().any(|c| !is_prelude_only_method(c))
}

/// `use super::*` (or `use crate::*`) in an impl module whose parent is the trait's own module
/// imports exactly what the trait's default body would see.
fn glob_is_trait_scope(import: &str, m: &RustMember, home: &TraitHome) -> bool {
    match import {
        "super::*" => {
            if m.sym.file == home.file {
                return m.facts.module.len() == home.module.len() + 1
                    && m.facts.module.starts_with(&home.module);
            }
            let (name, candidates) = parent_candidates(&m.sym.file);
            m.facts.module.is_empty()
                && home.child_mods.contains(&name)
                && candidates.contains(&home.file)
        }
        "crate::*" => {
            home.module.is_empty()
                && matches!(
                    home.file.file_name().and_then(|n| n.to_str()),
                    Some("lib.rs" | "main.rs")
                )
        }
        _ => false,
    }
}

fn same_scope(m: &RustMember, home: &TraitHome) -> bool {
    m.sym.file == home.file && m.facts.module == home.module
}

/// What a module puts in scope for a glob import of it.
#[derive(Default)]
struct Scope {
    /// Trait-looking, non-glob imports.
    imports: std::collections::BTreeSet<String>,
    /// Methods of the traits the module declares.
    trait_methods: std::collections::HashSet<String>,
    bindings: std::collections::BTreeMap<String, String>,
    /// A glob inside the scope that could not be followed.
    unresolved: bool,
}

/// Follows `use super::*` and `use child::*` through the repo's files, a few levels deep.
struct ScopeResolver<'a> {
    rust_facts: &'a mut RustFacts,
    model: &'a ArchModel,
    trait_file: &'a std::path::Path,
    trait_module: &'a [String],
}

impl ScopeResolver<'_> {
    /// `all_imports`: a child's scope (`super::*`) sees the module's private `use`s; a glob of a
    /// sibling sees only its `pub use`s.
    fn scope_of(
        &mut self,
        file: &std::path::Path,
        module: &[String],
        all_imports: bool,
        depth: u8,
    ) -> Scope {
        let mut scope = Scope::default();
        if file == self.trait_file && module == self.trait_module {
            return scope;
        }
        let Some(facts) = self.rust_facts.file(self.model, file) else {
            scope.unresolved = true;
            return scope;
        };
        let source = if all_imports {
            &facts.imports
        } else {
            &facts.reexports
        };
        let imports = source.get(module).cloned().unwrap_or_default();
        scope.unresolved = facts.item_macro_modules.contains(module);
        scope.bindings = facts.bindings.get(module).cloned().unwrap_or_default();
        for t in facts.traits.values().filter(|t| t.module == module) {
            scope.trait_methods.extend(t.methods.iter().cloned());
        }
        for imp in imports {
            if !imp.ends_with('*') {
                scope.imports.insert(imp);
                continue;
            }
            match self.glob_scope(file, module, &imp, depth) {
                Some(inner) => {
                    scope.imports.extend(inner.imports);
                    scope.trait_methods.extend(inner.trait_methods);
                    scope.bindings.extend(inner.bindings);
                    scope.unresolved |= inner.unresolved;
                }
                None => scope.unresolved = true,
            }
        }
        scope
    }

    /// The scope a glob import stands for; `None` when it is not a plain `super::*` or glob of a
    /// child module.
    fn glob_scope(
        &mut self,
        file: &std::path::Path,
        module: &[String],
        glob: &str,
        depth: u8,
    ) -> Option<Scope> {
        let depth = depth.checked_sub(1)?;
        let head = glob.strip_suffix("::*")?;
        if head == "super" {
            if let Some((_, parent)) = module.split_last() {
                return Some(self.scope_of(file, parent, true, depth));
            }
            let (name, candidates) = parent_candidates(file);
            for cand in candidates {
                let Some(facts) = self.rust_facts.file(self.model, &cand) else {
                    continue;
                };
                if facts.mod_decls.contains_key(&name) {
                    let home = facts.mod_decl_homes.get(&name)?.clone();
                    return Some(self.scope_of(&cand, &home, true, depth));
                }
            }
            return None;
        }
        if head.contains("::") || head.starts_with(|c: char| !c.is_ascii_lowercase()) {
            return None;
        }
        let facts = self.rust_facts.file(self.model, file)?;
        if facts.mod_decl_homes.get(head).map(Vec::as_slice) != Some(module) {
            return None;
        }
        let dir = file.parent()?;
        let stem = file.file_stem()?.to_str()?;
        let base = if matches!(stem, "mod" | "lib" | "main") {
            dir.to_path_buf()
        } else {
            dir.join(stem)
        };
        [
            base.join(format!("{head}.rs")),
            base.join(head).join("mod.rs"),
        ]
        .into_iter()
        .find(|p| self.rust_facts.file(self.model, p).is_some())
        .map(|child| self.scope_of(&child, &[], false, depth))
    }
}

/// A glob over a type (`use Kind::*`, `use std::cmp::Ordering::*`) brings variants, not traits.
fn is_type_glob(import: &str, universe: &TraitUniverse) -> bool {
    let Some(head) = import.strip_suffix("::*") else {
        return false;
    };
    let leaf = head.rsplit("::").next().unwrap_or(head);
    let traits = universe.trait_methods.as_ref();
    leaf.starts_with(|c: char| c.is_ascii_uppercase())
        && !traits.is_some_and(|t| t.contains_key(leaf))
        && crate::std_traits::std_trait_methods(leaf).is_none()
}

/// Whether the variants a glob over a type brings in are names the body uses: `use Opt::*` makes
/// `Some` a variant of `Opt`. An enum read from neither the repo nor the std table could bring any
/// prelude name.
fn type_glob_hazard(
    import: &str,
    f: &crate::pull_up_rust::MethodFacts,
    universe: &TraitUniverse,
) -> bool {
    let head = import.strip_suffix("::*").unwrap_or(import);
    let leaf = head.rsplit("::").next().unwrap_or(head);
    let std_variants: &[&str] = match leaf {
        "Option" => &["Some", "None"],
        "Result" => &["Ok", "Err"],
        "Ordering" => &[
            "Less", "Equal", "Greater", "Relaxed", "Release", "Acquire", "AcqRel", "SeqCst",
        ],
        _ => &[],
    };
    let known = !std_variants.is_empty() || universe.enums.contains_key(leaf);
    if !known {
        return f
            .body_mentions
            .iter()
            .any(|n| crate::pull_up_rust::SHADOWABLE.contains(&n.as_str()));
    }
    std_variants.iter().any(|v| f.body_mentions.contains(*v))
        || universe
            .enums
            .get(leaf)
            .is_some_and(|vs| vs.iter().any(|v| f.body_mentions.contains(v)))
}

/// What a body can still see wrongly when part of its scope is unknown (a glob that could not be
/// followed, a macro that expands to items): a prelude, std-crate or primitive name it mentions, a
/// method that an imported trait could supply, or a field of some type.
fn unknown_scope_hazard(f: &crate::pull_up_rust::MethodFacts) -> bool {
    use crate::pull_up_rust::{is_prelude_only_method, is_tracked_name};
    f.body_mentions.iter().any(|n| is_tracked_name(n))
        || effective_calls(f)
            .iter()
            .any(|c| !is_prelude_only_method(c))
        || f.members_used
            .difference(&f.called_methods)
            .next()
            .is_some()
}

/// A name the impl's module binds over a prelude name the body uses, which the trait's module
/// does not bind the same way.
fn shadows_prelude(
    bindings: &std::collections::BTreeMap<String, String>,
    f: &crate::pull_up_rust::MethodFacts,
    home: &TraitHome,
) -> bool {
    bindings.iter().any(|(name, path)| {
        f.body_mentions.contains(name)
            && (path == "<item>" || home.bindings.get(name) != Some(path))
    })
}

/// The reverse of `shadows_prelude`: names the trait's module (or a glob in it) binds that the
/// body uses and the impl's module does not bind the same way.
fn trait_binds_differently(
    bindings: &std::collections::BTreeMap<String, String>,
    m: &RustMember,
) -> bool {
    bindings.iter().any(|(name, path)| {
        m.facts.body_mentions.contains(name)
            && (path == "<item>" || m.facts.prelude_bindings.get(name) != Some(path))
    })
}

/// Whether moving the body into the trait changes what its names and method calls resolve to
/// because the impl's module has something the trait's module lacks (a trait declared there, an
/// import that supplies a called method, one that shadows a prelude name), or the other way round.
fn scope_differs(
    m: &RustMember,
    home: &TraitHome,
    owner_names: &[&str],
    universe: &TraitUniverse,
    resolver: &mut ScopeResolver,
    cf: CrateFacts,
) -> bool {
    if same_scope(m, home) {
        return false;
    }
    impl_scope_differs(m, home, owner_names, universe, resolver, cf)
        || trait_scope_differs(m, home, universe, resolver, cf)
}

/// Whether a glob that stands for `scope` (or could not be followed, `None`) changes what the body
/// resolves to; `own` is judged against the module that wrote the glob.
fn glob_hazard(
    scope: Option<&Scope>,
    f: &crate::pull_up_rust::MethodFacts,
    differs: &dyn Fn(&std::collections::BTreeMap<String, String>) -> bool,
    unmatched_import: &dyn Fn(&str) -> bool,
) -> bool {
    use crate::pull_up_rust::{is_prelude_only_method, is_tracked_name};
    let calls = effective_calls(f);
    let unknown = || {
        calls.iter().any(|c| !is_prelude_only_method(c))
            || f.body_mentions.iter().any(|n| is_tracked_name(n))
    };
    let Some(scope) = scope else {
        return unknown();
    };
    (scope.unresolved && unknown())
        || calls.iter().any(|c| scope.trait_methods.contains(*c))
        || differs(&scope.bindings)
        || scope.imports.iter().any(|i| unmatched_import(i))
}

fn impl_scope_differs(
    m: &RustMember,
    home: &TraitHome,
    owner_names: &[&str],
    universe: &TraitUniverse,
    resolver: &mut ScopeResolver,
    cf: CrateFacts,
) -> bool {
    use crate::pull_up_rust::import_leaf;
    let f = &m.facts;
    if f.called_methods
        .iter()
        .any(|c| m.local_trait_methods.contains(c))
        || shadows_prelude(&f.prelude_bindings, f, home)
        || (m.has_item_macros && unknown_scope_hazard(f))
    {
        return true;
    }
    let matched = |imp: &str| home.imports.contains(imp) && resolves_alike(imp, m, home, cf);
    for imp in &f.module_imports {
        let alias = import_leaf(imp);
        if alias == home.name || owner_names.contains(&alias) || matched(imp) {
            continue;
        }
        if !imp.ends_with('*') {
            if import_may_change_calls(imp, f, universe) {
                return true;
            }
            continue;
        }
        if glob_is_trait_scope(imp, m, home) {
            continue;
        }
        if is_type_glob(imp, universe) {
            if type_glob_hazard(imp, f, universe) {
                return true;
            }
            continue;
        }
        let scope = resolver.glob_scope(&m.sym.file, &f.module, imp, 3);
        if glob_hazard(scope.as_ref(), f, &|b| shadows_prelude(b, f, home), &|i| {
            !matched(i) && import_may_change_calls(i, f, universe)
        }) {
            return true;
        }
    }
    false
}

/// What the trait's module has in scope that the impl's module lacks: a tracked name it binds
/// (`type Result<T>`, `struct Vec`, `mod core`), a trait it declares or imports, a glob, an
/// item-position macro. A default body sees all of it. An impl module that globs the trait's own
/// scope (`use super::*`) sees the same names and never differs this way.
fn trait_scope_differs(
    m: &RustMember,
    home: &TraitHome,
    universe: &TraitUniverse,
    resolver: &mut ScopeResolver,
    cf: CrateFacts,
) -> bool {
    use crate::pull_up_rust::import_leaf;
    let f = &m.facts;
    if f.module_imports
        .iter()
        .any(|i| glob_is_trait_scope(i, m, home))
    {
        return false;
    }
    let imports_trait = |name: &str| {
        f.module_imports
            .iter()
            .any(|i| import_target(i).rsplit("::").next() == Some(name))
    };
    let calls = effective_calls(f);
    if trait_binds_differently(&home.bindings, m)
        || (home.has_item_macros && unknown_scope_hazard(f))
        || home.local_traits.iter().any(|(name, methods)| {
            !imports_trait(name) && calls.iter().any(|c| methods.contains(*c))
        })
    {
        return true;
    }
    let same_import =
        |imp: &str| f.module_imports.contains(imp) && resolves_alike(imp, m, home, cf);
    for imp in &home.imports {
        if same_import(imp) || import_leaf(imp) == home.name {
            continue;
        }
        if !imp.ends_with('*') {
            if import_may_change_calls(imp, f, universe) {
                return true;
            }
            continue;
        }
        if is_type_glob(imp, universe) {
            if type_glob_hazard(imp, f, universe) {
                return true;
            }
            continue;
        }
        let scope = resolver.glob_scope(&home.file, &home.module, imp, 3);
        if glob_hazard(
            scope.as_ref(),
            f,
            &|b| trait_binds_differently(b, m),
            &|i| !same_import(i) && import_may_change_calls(i, f, universe),
        ) {
            return true;
        }
    }
    false
}

/// The crate a file belongs to (the path through its last `src` directory) and its module path.
fn module_key(file: &std::path::Path, inline: &[String]) -> (String, Vec<String>) {
    let parts: Vec<&str> = file.iter().filter_map(|c| c.to_str()).collect();
    let (crate_key, rest) = match parts.iter().rposition(|p| *p == "src") {
        Some(i) => (parts[..=i].join("/"), &parts[i + 1..]),
        None => (
            parts[..parts.len().saturating_sub(1)].join("/"),
            &parts[parts.len().saturating_sub(1)..],
        ),
    };
    let mut segs: Vec<String> = Vec::new();
    for (i, p) in rest.iter().enumerate() {
        let last = i + 1 == rest.len();
        let stem = if last { p.trim_end_matches(".rs") } else { p };
        let root_file = last && (stem == "mod" || (stem == "lib" || stem == "main") && i == 0);
        if !root_file {
            segs.push(stem.to_string());
        }
    }
    segs.extend(inline.iter().cloned());
    (crate_key, segs)
}

/// A private (or `pub(super)`/`pub(in ..)`) method, field or item whose name the body uses, that
/// can be named from an impl's module but not from the trait's: the body can reach it from the
/// impl but not from a default method. Methods and fields are matched by name against what the
/// body reads through a dot, items against the names after `crate::` in its paths (the receiver's
/// type is not inferred). The repo's restricted members are read lazily, only for groups that
/// passed every other guard.
fn touches_private_member(
    rust_facts: &mut RustFacts,
    model: &ArchModel,
    members: &[RustMember],
    home: &TraitHome,
) -> bool {
    use crate::pull_up_rust::Visibility;
    let used = &members[0].facts.members_used;
    let paths = &members[0].facts.crate_path_names;
    if used.is_empty() && paths.is_empty() {
        return false;
    }
    type Key = (String, Vec<String>);
    let trait_key = module_key(&home.file, &home.module);
    let impl_keys: Vec<Key> = members
        .iter()
        .map(|m| module_key(&m.sym.file, &m.facts.module))
        .collect();
    let inside = |outer: &Key, inner: &Key| outer.0 == inner.0 && inner.1.starts_with(&outer.1);
    let scope_of = |file: &std::path::Path, vis: &Visibility| -> Key {
        match vis {
            Visibility::Module(m) => module_key(file, m),
            Visibility::Parent(m) => {
                let (krate, mut segs) = module_key(file, m);
                segs.pop();
                (krate, segs)
            }
            Visibility::Path(p) => (module_key(file, &[]).0, p.clone()),
        }
    };
    let blocks = |key: &Key| impl_keys.iter().any(|k| inside(key, k)) && !inside(key, &trait_key);
    for file in rust_files(model) {
        let Some(facts) = rust_facts.file(model, &file) else {
            continue;
        };
        let members_hit = facts
            .restricted_members
            .iter()
            .filter(|(name, _)| used.contains(name));
        let items_hit = facts
            .restricted_items
            .iter()
            .filter(|(name, _)| paths.contains(name));
        if members_hit
            .chain(items_hit)
            .any(|(_, vis)| blocks(&scope_of(&file, vis)))
        {
            return true;
        }
    }
    false
}

fn join_cfgs(a: &str, b: &str) -> String {
    let mut all: Vec<&str> = a
        .split(',')
        .chain(b.split(','))
        .filter(|c| !c.is_empty())
        .collect();
    all.sort_unstable();
    all.join(",")
}

/// The files that could declare `file` as an out-of-line module, nearest convention first:
/// `dir/x.rs` is declared in `dir/mod.rs`, `dir.rs`, `lib.rs` or `main.rs`; `dir/mod.rs` one
/// level up.
fn parent_candidates(file: &std::path::Path) -> (String, Vec<std::path::PathBuf>) {
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let dir = file.parent().unwrap_or_else(|| std::path::Path::new(""));
    let (name, home) = if stem == "mod" {
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        (name.to_string(), dir.parent().unwrap_or(dir))
    } else {
        (stem.to_string(), dir)
    };
    let mut c = vec![
        home.join("mod.rs"),
        home.join("lib.rs"),
        home.join("main.rs"),
    ];
    if let (Some(grand), Some(dn)) = (home.parent(), home.file_name().and_then(|s| s.to_str())) {
        c.push(grand.join(format!("{dn}.rs")));
    }
    c.retain(|p| p != file);
    (name, c)
}

/// `#[cfg(..)]` on the `mod x;` declarations that lead from the crate root to `file`. A
/// declaration this cannot find (a `#[path]` module, an unusual layout) contributes nothing.
fn ancestor_cfgs(rust_facts: &mut RustFacts, model: &ArchModel, file: &std::path::Path) -> String {
    let mut collected = Vec::new();
    let mut cur = file.to_path_buf();
    for _ in 0..16 {
        let (name, candidates) = parent_candidates(&cur);
        let Some((parent, cfgs)) = candidates.into_iter().find_map(|p| {
            let cfgs = rust_facts.file(model, &p)?.mod_decls.get(&name)?.clone();
            Some((p, cfgs))
        }) else {
            break;
        };
        // `mod_decls` already dropped additive feature cfgs (see `walk_items`).
        let exclusive: Vec<&str> = cfgs.split(',').filter(|c| !c.is_empty()).collect();
        if !exclusive.is_empty() {
            collected.push(exclusive.join(","));
        }
        cur = parent;
    }
    collected.join(",")
}

/// The trait whose import a pre-2021 crate needs for `name` (`try_from` needs `TryFrom`).
fn edition_prelude_traits(f: &crate::pull_up_rust::MethodFacts) -> Vec<&'static str> {
    [
        ("TryFrom", "try_from"),
        ("TryInto", "try_into"),
        ("FromIterator", "from_iter"),
    ]
    .into_iter()
    .filter(|(t, m)| f.body_mentions.contains(*t) || f.body_mentions.contains(*m))
    .map(|(t, _)| t)
    .collect()
}

/// Whether the impl's module imports `name` the way the trait's module does (or sees the trait's
/// own scope), so a body that needs it outside the prelude resolves the same in both.
fn imports_like_trait(m: &RustMember, home: &TraitHome, name: &str) -> bool {
    same_scope(m, home)
        || m.facts
            .module_imports
            .iter()
            .any(|i| glob_is_trait_scope(i, m, home))
        || home
            .bindings
            .get(name)
            .is_some_and(|p| m.facts.prelude_bindings.get(name) == Some(p))
}

/// Whether a crate that denies unused imports fails once the move leaves an impl-module import
/// unused: an import the trait's module also has and the body needed.
fn leaves_denied_unused_import(
    m: &RustMember,
    home: &TraitHome,
    owner_names: &[&str],
    universe: &TraitUniverse,
    cf: CrateFacts,
) -> bool {
    if same_scope(m, home) {
        return false;
    }
    let f = &m.facts;
    let by_binding = f
        .prelude_bindings
        .iter()
        .any(|(n, p)| f.body_mentions.contains(n) && home.bindings.get(n) == Some(p));
    by_binding
        || f.module_imports.iter().any(|imp| {
            let alias = crate::pull_up_rust::import_leaf(imp);
            !imp.ends_with('*')
                && alias != home.name
                && !owner_names.contains(&alias)
                && home.imports.contains(imp)
                && resolves_alike(imp, m, home, cf)
                && import_may_change_calls(imp, f, universe)
        })
}

/// The root source file of the crate target holding `file` (`lib.rs`, `main.rs`, a `src/bin/x.rs`,
/// a `tests/x.rs`): found by following `mod x;` declarations upward. A file no declaration can be
/// found for (a `#[path]` module, a `mod` inside a macro) is its own root, so it never groups with
/// another target's files.
fn crate_root(
    rust_facts: &mut RustFacts,
    model: &ArchModel,
    file: &std::path::Path,
) -> std::path::PathBuf {
    let mut cur = file.to_path_buf();
    for _ in 0..32 {
        let (name, candidates) = parent_candidates(&cur);
        let Some(parent) = candidates.into_iter().find(|p| {
            rust_facts
                .file(model, p)
                .is_some_and(|f| f.mod_decls.contains_key(&name))
        }) else {
            break;
        };
        cur = parent;
    }
    cur
}

fn crate_facts(model: &ArchModel, root: &std::path::Path) -> CrateFacts {
    let source = std::fs::read_to_string(model.repo_root.join(root))
        .or_else(|_| std::fs::read_to_string(root))
        .unwrap_or_default();
    let (mut unused, mut lints) = (
        crate::pull_up_crate::denies_unused_imports(&source),
        crate::pull_up_crate::denies_any_lint(&source),
    );
    let (m_unused, m_any) = crate::pull_up_crate::manifest_denies(&model.repo_root, root);
    unused |= m_unused;
    lints |= m_any;
    // Levels set below the root (`#![deny(..)]` in a module file, `#[deny(..)] mod b;`) are found
    // by reading every file of the package.
    let pkg = crate::pull_up_crate::package_dir(&model.repo_root, root);
    for file in rust_files(model) {
        let abs = model.repo_root.join(&file);
        if pkg.as_ref().is_some_and(|p| abs.starts_with(p))
            && let Ok(text) = std::fs::read_to_string(&abs)
        {
            let (u, a) = crate::pull_up_crate::source_denies(&text);
            unused |= u;
            lints |= a;
        }
    }
    CrateFacts {
        edition: crate::pull_up_crate::manifest_edition(&model.repo_root, root),
        denies_unused: unused,
        denies_lints: lints,
    }
}

/// Std, core and alloc trait names (the prelude, and `fmt`, `io`, `hash`, `ops`, `iter`, `convert`,
/// `borrow`, `marker`, `cmp`, `str`, `string`, `error`, `any`, `default`, `clone`, `future`,
/// `task`, `sync`, `ptr`, `mem`, `num`, `path`, `process`, `os`, `net`, `time`, `collections`,
/// `rc`, `cell` ones) that real code reuses for its own traits. Deliberately generous.
const WELL_KNOWN_TRAITS: &[&str] = &[
    // prelude
    "Copy",
    "Send",
    "Sized",
    "Sync",
    "Unpin",
    "Drop",
    "Fn",
    "FnMut",
    "FnOnce",
    "AsMut",
    "AsRef",
    "From",
    "Into",
    "DoubleEndedIterator",
    "ExactSizeIterator",
    "Extend",
    "IntoIterator",
    "Iterator",
    "Option",
    "Result",
    "Clone",
    "Default",
    "Eq",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "ToOwned",
    "ToString",
    "TryFrom",
    "TryInto",
    "FromIterator",
    // fmt, error, any, default, clone
    "Display",
    "Debug",
    "Error",
    "Write",
    "Binary",
    "LowerExp",
    "LowerHex",
    "Octal",
    "Pointer",
    "UpperExp",
    "UpperHex",
    "Any",
    "Formatter",
    // io
    "Read",
    "BufRead",
    "Seek",
    "IsTerminal",
    "Hash",
    "Hasher",
    "BuildHasher",
    // ops
    "Add",
    "AddAssign",
    "Sub",
    "SubAssign",
    "Mul",
    "MulAssign",
    "Div",
    "DivAssign",
    "Rem",
    "RemAssign",
    "Neg",
    "Not",
    "BitAnd",
    "BitAndAssign",
    "BitOr",
    "BitOrAssign",
    "BitXor",
    "BitXorAssign",
    "Shl",
    "ShlAssign",
    "Shr",
    "ShrAssign",
    "Deref",
    "DerefMut",
    "Index",
    "IndexMut",
    "RangeBounds",
    "Try",
    "FromResidual",
    "Coroutine",
    "CoerceUnsized",
    // iter, convert, borrow, marker, cmp, str, string
    "Sum",
    "Product",
    "FusedIterator",
    "TrustedLen",
    "Borrow",
    "BorrowMut",
    "Cow",
    "Freeze",
    "PhantomData",
    "StructuralPartialEq",
    "Pattern",
    "FromStr",
    "ToSocketAddrs",
    "Infallible",
    // future, task, sync, ptr, mem, num, path, process, os, net, time, collections, rc, cell
    "Future",
    "IntoFuture",
    "Wake",
    "Stream",
    "Termination",
    "Step",
    "Allocator",
    "GlobalAlloc",
    "Pointee",
    "AsRawFd",
    "AsFd",
    "FromRawFd",
    "IntoRawFd",
    "AsRawHandle",
    "AsRawSocket",
    "OsStrExt",
    "OsStringExt",
    "PermissionsExt",
    "FileExt",
    "MetadataExt",
    "CommandExt",
    "ExitStatusExt",
    "FileTypeExt",
    "Zeroable",
    "Float",
    "Integer",
    "Unsigned",
    "Signed",
    "Bounded",
    "One",
    "Zero",
    "AsPath",
    "Wrapping",
    "Duration",
    "Instant",
    "Entry",
    "Cell",
    "RefCell",
    "Rc",
    "Arc",
    "Mutex",
    "RwLock",
    "Once",
    "Lazy",
];

/// Whether an impl method's trait is, despite the bare-name match, not the local trait: its
/// module imports the name from outside the crate, or does not provably reach the local trait
/// while the name is a well-known std name or is imported from outside the crate somewhere.
fn impl_is_of_a_foreign_trait(
    rust_facts: &mut RustFacts,
    model: &ArchModel,
    (file, method, line): (&std::path::Path, &str, usize),
    (trait_file, trait_module, name): (&std::path::Path, &[String], &str),
    foreign_names: &mut Option<std::collections::HashSet<String>>,
) -> bool {
    let Some(module) = rust_facts.file(model, file).and_then(|f| {
        f.methods
            .get(&(method.to_string(), line))
            .map(|m| m.module.clone())
    }) else {
        return false;
    };
    if rust_facts
        .file(model, file)
        .is_some_and(|f| impl_names_a_foreign_trait(f, &module, name))
    {
        return true;
    }
    if file == trait_file && module == trait_module {
        return false;
    }
    if trait_import_proven_local(
        rust_facts,
        model,
        (file, &module),
        (trait_file, trait_module),
        name,
    ) {
        return false;
    }
    WELL_KNOWN_TRAITS.contains(&name)
        || foreign_names
            .get_or_insert_with(|| crate_foreign_use_names(model, rust_facts))
            .contains(name)
}

/// The module `use`s the bare trait name from outside the crate: a path that is not `crate::`,
/// `self::` or `super::`, a rename to that name, or a glob from such a path.
fn impl_names_a_foreign_trait(
    file: &crate::pull_up_rust::FileFacts,
    module: &[String],
    name: &str,
) -> bool {
    file.use_paths.get(module).is_some_and(|paths| {
        paths.iter().any(|p| {
            crate::pull_up_rust::path_is_foreign(p)
                && (p.ends_with('*') || crate::pull_up_rust::import_leaf(p) == name)
        })
    })
}

/// Leaves of every `use` path that starts outside the crate, in every Rust file of the model
/// (`use std::hash::Hasher;`, `pub use serde::Serialize;`, a rename to the name).
fn crate_foreign_use_names(
    model: &ArchModel,
    rust_facts: &mut RustFacts,
) -> std::collections::HashSet<String> {
    let files: Vec<std::path::PathBuf> = model
        .packages
        .values()
        .flat_map(|p| p.files.iter())
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        .cloned()
        .collect();
    let mut local_mods = std::collections::HashSet::new();
    for file in &files {
        if let Some(facts) = rust_facts.file(model, file) {
            local_mods.extend(facts.mod_decls.keys().cloned());
            local_mods.extend(facts.child_mods.values().flatten().cloned());
        }
    }
    let mut names = std::collections::HashSet::new();
    for file in &files {
        if let Some(facts) = rust_facts.file(model, file) {
            for p in facts.use_paths.values().flatten() {
                let root = p.split("::").next().unwrap_or("");
                if crate::pull_up_rust::path_is_foreign(p)
                    && !local_mods.contains(root)
                    && !p.ends_with('*')
                {
                    names.insert(crate::pull_up_rust::import_leaf(p).to_string());
                }
            }
        }
    }
    names
}

/// The module path from the crate root of an inline-module path in `file`.
fn abs_module(
    rust_facts: &mut RustFacts,
    model: &ArchModel,
    file: &std::path::Path,
    inline: &[String],
) -> Vec<String> {
    let mut segs: Vec<String> = inline.iter().rev().cloned().collect();
    let mut cur = file.to_path_buf();
    for _ in 0..32 {
        let (name, candidates) = parent_candidates(&cur);
        let Some((parent, home)) = candidates.into_iter().find_map(|p| {
            let f = rust_facts.file(model, &p)?;
            f.mod_decls.contains_key(&name).then(|| {
                (
                    p.clone(),
                    f.mod_decl_homes.get(&name).cloned().unwrap_or_default(),
                )
            })
        }) else {
            break;
        };
        segs.push(name);
        segs.extend(home.iter().rev().cloned());
        cur = parent;
    }
    segs.reverse();
    segs
}

/// Whether the impl's module reaches the trait through a `use` that resolves, by walking
/// `crate::`/`self::`/`super::` paths, to the module that declares it (a glob counts only when its
/// target is that module itself, not a re-exporter).
fn trait_import_proven_local(
    rust_facts: &mut RustFacts,
    model: &ArchModel,
    (impl_file, impl_module): (&std::path::Path, &[String]),
    (trait_file, trait_module): (&std::path::Path, &[String]),
    name: &str,
) -> bool {
    let Some(paths) = rust_facts
        .file(model, impl_file)
        .and_then(|f| f.use_paths.get(impl_module).cloned())
    else {
        return false;
    };
    let candidates: Vec<&String> = paths
        .iter()
        .filter(|p| {
            !crate::pull_up_rust::path_is_foreign(p)
                && (p.ends_with('*') || crate::pull_up_rust::import_leaf(p) == name)
        })
        .collect();
    if candidates.is_empty() {
        return false;
    }
    let here = abs_module(rust_facts, model, impl_file, impl_module);
    let there = abs_module(rust_facts, model, trait_file, trait_module);
    candidates.iter().any(|p| {
        let bare = p.split(" as ").next().unwrap_or(p);
        let mut segs: Vec<&str> = bare.split("::").collect();
        segs.pop();
        let (mut base, skip) = match segs.first() {
            Some(&"crate") => (Vec::new(), 1),
            Some(&"self") => (here.clone(), 1),
            Some(&"super") => {
                let mut b = here.clone();
                let mut n = 0;
                while segs.get(n) == Some(&"super") {
                    if b.pop().is_none() {
                        return false;
                    }
                    n += 1;
                }
                (b, n)
            }
            _ => return false,
        };
        base.extend(segs[skip..].iter().map(|s| s.to_string()));
        base == there
    })
}

/// Calls whose result type comes from inference, which an impl's where clause can fix.
const INFERENCE_CALLS: &[&str] = &[
    "into",
    "try_into",
    "from",
    "parse",
    "collect",
    "sum",
    "product",
    "default",
    "unwrap_or_default",
];

/// Macros `core` puts in every crate's prelude, `no_std` or not (`format!`, `vec!` and `println!`
/// are not among them).
const CORE_PRELUDE_MACROS: &[&str] = &[
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "matches",
    "panic",
    "unreachable",
    "unimplemented",
    "todo",
    "concat",
    "stringify",
];

/// The lint-level attributes in effect at an item: the crate root's, every ancestor module's
/// (inner and outer, in the file that declares it), the item file's own and its inline
/// modules', and `extra` (the item's and its impl's outer attributes).
fn lints_at(
    rust_facts: &mut RustFacts,
    model: &ArchModel,
    file: &std::path::Path,
    module: &[String],
    extra: &std::collections::BTreeSet<String>,
) -> std::collections::BTreeSet<String> {
    let mut set = extra.clone();
    if let Some(f) = rust_facts.file(model, file) {
        set.extend(f.file_lints.iter().cloned());
        for i in 1..=module.len() {
            if let Some(l) = f.module_lints.get(&module[..i]) {
                set.extend(l.iter().cloned());
            }
        }
    }
    let mut cur = file.to_path_buf();
    for _ in 0..16 {
        let (name, candidates) = parent_candidates(&cur);
        let Some((parent, found)) = candidates.into_iter().find_map(|p| {
            let f = rust_facts.file(model, &p)?;
            if !f.mod_decls.contains_key(&name) {
                return None;
            }
            let mut found: std::collections::BTreeSet<String> = f.file_lints.clone();
            if let Some(l) = f.mod_decl_lints.get(&name) {
                found.extend(l.iter().cloned());
            }
            if let Some(home) = f.mod_decl_homes.get(&name) {
                for i in 1..=home.len() {
                    if let Some(l) = f.module_lints.get(&home[..i]) {
                        found.extend(l.iter().cloned());
                    }
                }
            }
            Some((p, found))
        }) else {
            break;
        };
        set.extend(found);
        cur = parent;
    }
    set
}

/// Cross-impl guards: cfg-exclusive impls exist one per build; a name a body uses resolves in
/// the impl's module but would resolve in the trait's after the move (a per-module item, an
/// import that shadows the prelude, a macro defined after the trait or shadowing a std one), the
/// trait's module binds something the impl's does not, and a method that may come from an
/// imported trait needs the trait's module to import the same trait. Before edition 2021
/// `TryFrom`/`TryInto`/`FromIterator` are imports like any other trait. The import rules compare
/// `use` path text (not resolved paths) except where `resolves_alike` knows better.
fn group_is_pullable(
    members: &[RustMember],
    trait_home: &TraitHome,
    owner_names: &[&str],
    universe: &TraitUniverse,
    resolver: &mut ScopeResolver,
    cf: CrateFacts,
) -> bool {
    let first = &members[0];
    // Impls under a `#[cfg(..)]` (even one shared by all) move into an ungated trait.
    if members.iter().any(|m| m.facts.cfgs != first.facts.cfgs) || !first.facts.cfgs.is_empty() {
        return false;
    }
    if members.iter().any(|m| {
        m.facts
            .body_mentions
            .iter()
            .any(|n| m.file_cfg_names.contains(n) || trait_home.cfg_names.contains(n))
    }) {
        return false;
    }
    // A moved body takes the trait's parameter names and generics, and loses the impl's lint
    // attributes and its own line, file and type-name context.
    let declared = trait_home.signatures.get(&first.sym.name);
    let written: String = first
        .facts
        .signature
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let agrees = |d: &String| {
        d.strip_prefix(&written)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("where"))
    };
    if !declared.is_some_and(agrees) {
        return false;
    }
    if members.iter().any(|m| m.facts.other_attrs) {
        return false;
    }
    if cf.denies_lints && members.iter().any(|m| m.facts.allows_lints) {
        return false;
    }
    // A method-local name that a module also declares as an item: `let zed = zed();` reads the
    // function before the binding, and the trait's module may not have it.
    if members.iter().any(|m| {
        !same_scope(m, trait_home)
            && m.facts
                .local_name_uses
                .iter()
                .any(|n| m.module_items.contains(n) || trait_home.module_items.contains(n))
    }) {
        return false;
    }
    if first.facts.casts_fn_pointer {
        return false;
    }
    if first.facts.invoked_macros.iter().any(|m| {
        matches!(
            m.as_str(),
            "line" | "column" | "file" | "module_path" | "dbg"
        )
    }) || first.facts.body_mentions.iter().any(|n| {
        matches!(
            n.as_str(),
            "type_name_of_val" | "type_name" | "Location" | "caller"
        )
    }) {
        return false;
    }
    let tags: Vec<Option<String>> = members
        .iter()
        .map(|m| platform_tag(&resolver.model.repo_root, &m.sym.file))
        .collect();
    if tags.iter().any(|t| t != &tags[0]) {
        return false;
    }
    if first.facts.names_free_item {
        let same_module = members
            .iter()
            .all(|m| m.sym.file == trait_home.file && m.facts.module == trait_home.module);
        if !same_module {
            return false;
        }
    }
    let invoked = &first.facts.invoked_macros;
    // The expansion of a macro that is not a std one is not read: it may name `Self`, a location
    // or a static.
    if first.facts.unknown_macro
        || invoked
            .iter()
            .any(|mac| !crate::pull_up_rust::STD_MACROS.contains(&mac.as_str()))
    {
        return false;
    }
    if invoked
        .iter()
        .any(|mac| trait_home.late_macros.contains(mac))
    {
        return false;
    }
    let std_invoked = || {
        invoked
            .iter()
            .filter(|n| crate::pull_up_rust::STD_MACROS.contains(&n.as_str()))
    };
    if std_invoked().any(|n| {
        trait_home.file_macros.contains(n) || members.iter().any(|m| m.file_macros.contains(n))
    }) {
        return false;
    }
    if cf.edition < crate::pull_up_crate::PRELUDE_EDITION {
        let needed = edition_prelude_traits(&first.facts);
        if needed.iter().any(|t| {
            members
                .iter()
                .any(|m| !imports_like_trait(m, trait_home, t))
        }) {
            return false;
        }
    }
    // A name the destination module already has in scope (an import, a function) that the body
    // spells out as a path turns `unused_qualifications` and its kin into errors.
    if cf.denies_unused
        && trait_home
            .module_items
            .iter()
            .any(|n| first.facts.body_mentions.contains(n))
    {
        return false;
    }
    if cf.denies_unused
        && members
            .iter()
            .any(|m| leaves_denied_unused_import(m, trait_home, owner_names, universe, cf))
    {
        return false;
    }
    !members
        .iter()
        .any(|m| scope_differs(m, trait_home, owner_names, universe, resolver, cf))
}

/// `(parameter-list text, normalised body)`. The text is needed because `params` is only
/// populated for Go/TS/JS: without it, same-text Java constructors taking different
/// parameter *types* would compare equal. Go gets `""` (its receiver differs by design).
fn signature_and_body(
    sources: &mut SourceCache,
    model: &ArchModel,
    m: &SymbolNode,
) -> Option<(String, String)> {
    let end = m.end_line?;
    if end < m.line || m.line == 0 {
        return None;
    }
    let lines = sources.lines(model, &m.file)?;
    let slice = lines.get(m.line - 1..end.min(lines.len()))?;
    let is_python = m.file.extension().is_some_and(|e| e == "py");
    let body = if is_python {
        crate::pull_up_python::normalise_body(slice)
            .filter(|b| crate::pull_up_python::is_pullable(b))?
    } else {
        normalise_body(slice)?
    };
    // Guards against a stale model: the sliced signature must still name the method.
    if !signature_names_method(slice, &m.name) {
        return None;
    }
    let sig = if m.file.extension().is_some_and(|e| e == "go") {
        String::new()
    } else if is_python {
        // Decorators and `async` change what the body means once moved.
        format!(
            "{} {}",
            crate::pull_up_python::header_kind(&lines[..m.line - 1], slice),
            signature_params_text(slice, &m.name)
        )
    } else {
        signature_params_text(slice, &m.name)
    };
    Some((sig, body))
}

/// A signature longer than this is not one; the cap keeps a brace-less span (an arrow
/// function, a one-liner) from being joined and scanned whole, once per nested symbol.
const MAX_SIGNATURE_LINES: usize = 16;

/// Signature lines: from the first line up to and including the opening-brace line.
fn signature_lines(slice: &[String]) -> &[String] {
    let head = &slice[..slice.len().min(MAX_SIGNATURE_LINES)];
    let end = head
        .iter()
        .position(|l| l.trim_end().ends_with('{'))
        .unwrap_or(head.len().saturating_sub(1));
    &head[..(end + 1).min(head.len())]
}

fn signature_names_method(slice: &[String], name: &str) -> bool {
    find_word(&signature_lines(slice).join(" "), name, 0).is_some()
}

/// Byte offset of `word` as a whole identifier in `text`, at or after `from`. An empty
/// `word` (some JS/TS members have no name) never matches; `match_indices` always advances,
/// so no input can make this loop.
fn find_word(text: &str, word: &str, from: usize) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    text.get(from..)?
        .match_indices(word)
        .map(|(i, _)| from + i)
        .find(|&at| {
            !text[..at].ends_with(is_ident) && !text[at + word.len()..].starts_with(is_ident)
        })
}

/// Whitespace-collapsed text of the balanced `( ... )` group after the method name in the
/// signature lines, so a leading `@Annotation("x")` is not mistaken for the parameter list.
/// (Java constructors: the name is the class name.)
fn signature_params_text(slice: &[String], name: &str) -> String {
    let text = signature_lines(slice).join(" ");
    let mut from = 0;
    while let Some(at) = find_word(&text, name, from) {
        let after = at + name.len();
        let rest = text[after..].trim_start();
        if rest.starts_with('(') {
            let mut depth = 0usize;
            let mut out = String::new();
            for c in rest.chars() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            out.push(c);
                            break;
                        }
                    }
                    _ => {}
                }
                out.push(c);
            }
            return out.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        from = after;
    }
    String::new()
}

/// A `FOO_BAR` token: a constant that may resolve to a different value in each sibling.
fn uses_upper_snake_constant(body: &str) -> bool {
    body.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|t| {
            t.len() >= 3
                && t.contains('_')
                && t.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
}

/// The lines between the signature's opening-brace line (the first line ending in `{`, so
/// a `{` inside a return type like Go's `interface{}` is not mistaken for it) and the
/// closing `}` line, whitespace-collapsed, comment-only lines dropped, Go receiver name
/// replaced by `RECV`. `None` for a brace-less body (e.g. Kotlin expression body), a
/// one-line `{ ... }` body, or one under [`MIN_BODY_LINES`].
fn normalise_body(slice: &[String]) -> Option<String> {
    let open = slice.iter().position(|l| l.trim_end().ends_with('{'))?;
    let last = slice.len().checked_sub(1)?;
    if open >= last || slice[last].trim() != "}" {
        return None;
    }
    let mut body = slice[open + 1..last].join("\n");
    if let Some(recv) = go_receiver_ident_from_line(slice.first()?) {
        body = replace_ident(&body, recv, "RECV");
    }
    let mut in_block_comment = false;
    let mut norm: Vec<String> = Vec::new();
    for raw in body.lines() {
        let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut l = collapsed.as_str();
        if in_block_comment {
            let Some(i) = l.find("*/") else { continue };
            in_block_comment = false;
            l = l[i + 2..].trim_start();
        } else if l.starts_with("/*") {
            match l.find("*/") {
                Some(i) => l = l[i + 2..].trim_start(),
                None => {
                    in_block_comment = true;
                    continue;
                }
            }
        }
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        norm.push(l.to_string());
    }
    (norm.len() >= MIN_BODY_LINES).then(|| norm.join("\n"))
}

/// A Go base type cannot see the struct that embeds it, so a text-identical body only moves
/// up if every use of the receiver (normalised to `RECV`) is `RECV.<member>` with `member`
/// declared on the supertype itself; a bare `RECV` or an outer-only member means the same
/// text binds to different concrete types in each sibling.
fn go_body_pullable(
    body: &str,
    sup_fields: Option<&std::collections::BTreeSet<String>>,
    sup_methods: &[&str],
) -> bool {
    let mut rest = body;
    while let Some(i) = rest.find("RECV") {
        let before_ok = !rest[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let after = &rest[i + 4..];
        rest = after;
        if !before_ok || after.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(member_text) = after.strip_prefix('.') else {
            return false;
        };
        let end = member_text
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(member_text.len());
        let member = &member_text[..end];
        if !(sup_fields.is_some_and(|f| f.contains(member)) || sup_methods.contains(&member)) {
            return false;
        }
    }
    true
}

fn replace_ident(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut ident = String::new();
    let flush = |ident: &mut String, out: &mut String| {
        out.push_str(if ident == from { to } else { ident });
        ident.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            ident.push(c);
        } else {
            flush(&mut ident, &mut out);
            out.push(c);
        }
    }
    flush(&mut ident, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn go_receiver_names_are_normalised() {
        let a = normalise_body(&lines("func (a *A) Do() {\n\ta.x++\n\ta.y()\n}"));
        let b = normalise_body(&lines("func (b *B) Do() {\n\tb.x++\n\tb.y()\n}"));
        assert!(a.is_some());
        assert_eq!(a, b);
    }

    #[test]
    fn whitespace_and_comments_are_ignored_but_code_differences_are_not() {
        let a = normalise_body(&lines("void m() {\n  // hi\n  a();\n    b();\n}"));
        let b = normalise_body(&lines("void m() {\n  a();\n  b();\n}"));
        let c = normalise_body(&lines("void m() {\n  a();\n  c();\n}"));
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn brace_in_a_go_return_type_is_not_the_body_opener() {
        let one_liner = normalise_body(&lines("func (m *M) Value() interface{} {\n\treturn m\n}"));
        assert_eq!(
            one_liner, None,
            "a one-statement body stays too small to flag"
        );
    }

    #[test]
    fn go_bodies_are_pullable_only_through_supertype_declared_members() {
        let fields = std::collections::BTreeSet::from(["n".to_string()]);
        assert!(go_body_pullable(
            "RECV.n++\nRECV.log()",
            Some(&fields),
            &["log"]
        ));
        assert!(
            !go_body_pullable("RECV.Opts.mark()", Some(&fields), &["log"]),
            "outer-only member"
        );
        assert!(!go_body_pullable("return RECV", None, &[]), "bare receiver");
        assert!(
            go_body_pullable("x := 1\nuse(x)", None, &[]),
            "no receiver use"
        );
        assert!(
            go_body_pullable("MYRECV.q()\nRECVX.z()", None, &[]),
            "not the receiver token"
        );
    }

    #[test]
    fn find_word_terminates_on_an_empty_name_and_respects_word_boundaries() {
        assert_eq!(find_word("void m() {", "", 0), None);
        assert_eq!(find_word("void m() {", "m", 0), Some(5));
        assert_eq!(find_word("void mm() { m(); }", "m", 0), Some(12));
        assert_eq!(find_word("void m() {", "m", 6), None);
        assert_eq!(find_word("héllo m", "m", 0), Some(7));
    }

    #[test]
    fn a_method_with_an_empty_name_is_skipped_not_hung_on() {
        let slice = lines("  () {\n    a();\n    b();\n  }");
        assert!(!signature_names_method(&slice, ""));
        assert_eq!(signature_params_text(&slice, ""), "");
    }

    #[test]
    fn signature_window_is_capped_for_brace_less_spans() {
        let long: Vec<String> = (0..10_000).map(|i| format!("  step({i});")).collect();
        assert!(signature_lines(&long).len() <= MAX_SIGNATURE_LINES);
        let mut with_brace = vec!["void m(".to_string(), "  int x) {".to_string()];
        with_brace.extend((0..5).map(|i| format!("  a({i});")));
        assert_eq!(
            signature_lines(&with_brace).len(),
            2,
            "stops at the brace line"
        );
    }

    #[test]
    fn signature_params_text_captures_types_and_ignores_layout() {
        let a = signature_params_text(
            &lines("  private A(JavaDriverClient client,\n     String q)\n  {"),
            "A",
        );
        let b = signature_params_text(&lines("  private B(SimpleClient client, String q) {"), "B");
        assert_ne!(a, b, "different parameter types");
        let a2 = signature_params_text(&lines("  A(JavaDriverClient client, String q) {"), "A");
        assert_eq!(a, a2, "layout does not matter");
        assert!(a.starts_with('(') && a.ends_with(')'), "{a}");
    }

    #[test]
    fn signature_params_text_skips_a_leading_annotation_with_parens() {
        let sup = |ty: &str| {
            signature_params_text(
                &lines(&format!(
                    "  @SuppressWarnings(\"unchecked\")\n  A({ty} x) {{"
                )),
                "A",
            )
        };
        assert_ne!(sup("int"), sup("long"));
        assert!(!sup("int").contains("unchecked"), "{}", sup("int"));
    }

    #[test]
    fn code_after_a_block_comment_close_is_kept() {
        let with_tail = normalise_body(&lines("void m() {\n  /* x */ a();\n  b();\n}"));
        let plain = normalise_body(&lines("void m() {\n  a();\n  b();\n}"));
        assert_eq!(with_tail, plain);
        let multi = normalise_body(&lines("void m() {\n  /* x\n  y */ a();\n  b();\n}"));
        assert_eq!(multi, plain);
        let only = normalise_body(&lines("void m() {\n  /* x */\n  a();\n  b();\n}"));
        assert_eq!(only, plain);
    }

    #[test]
    fn stale_signature_slice_is_rejected() {
        let model = crate::hierarchy_checks::fixtures::model(vec![], vec![]);
        let dir = crate::hierarchy_checks::fixtures::scratch_dir();
        let f = dir.join("A.java");
        std::fs::write(&f, "class A {\n  A() {\n    a();\n    b();\n  }\n}\n").unwrap();
        let mut m = crate::hierarchy_checks::fixtures::sym(
            "p",
            "A",
            crate::arch_model::SymbolKind::Method,
            Some("A"),
        );
        m.file = f.clone();
        m.line = 2;
        m.end_line = Some(5);
        let mut sources = SourceCache::default();
        assert!(signature_and_body(&mut sources, &model, &m).is_some());
        // The file was edited since the model was built: those lines are another method now.
        std::fs::write(
            &f,
            "class A {\n  void other() {\n    a();\n    b();\n  }\n}\n",
        )
        .unwrap();
        let mut fresh = SourceCache::default();
        assert!(signature_and_body(&mut fresh, &model, &m).is_none());
    }

    #[test]
    fn dereference_statements_are_code_not_comments() {
        let a = normalise_body(&lines("func (a *A) F() {\n\t*a.p = 1\n\ta.q()\n}"));
        let b = normalise_body(&lines("func (b *B) F() {\n\t*b.p = 2\n\tb.q()\n}"));
        assert!(a.is_some());
        assert_ne!(a, b);
        let c = normalise_body(&lines(
            "void m() {\n  /* note\n   * more\n   */\n  a();\n  b();\n}",
        ));
        let d = normalise_body(&lines("void m() {\n  a();\n  b();\n}"));
        assert_eq!(c, d, "block comments are still ignored");
    }

    #[test]
    fn upper_snake_constants_are_detected() {
        assert!(uses_upper_snake_constant("use(DEFAULT_URL)"));
        assert!(!uses_upper_snake_constant("use(defaultUrl, HTTP, a_b)"));
    }

    #[test]
    fn trivial_or_braceless_bodies_are_skipped() {
        assert_eq!(normalise_body(&lines("int m() {\n  return 1;\n}")), None);
        assert_eq!(normalise_body(&lines("fun m() = 1")), None);
    }

    #[test]
    fn constructor_detection() {
        use crate::arch_model::SymbolKind;
        use crate::hierarchy_checks::fixtures::sym;
        let mut ts = sym("p", "constructor", SymbolKind::Method, Some("A"));
        assert!(is_constructor(&ts));
        ts.name = "run".into();
        assert!(!is_constructor(&ts));
        let mut j = sym("p", "A", SymbolKind::Method, Some("A"));
        assert!(
            !is_constructor(&j),
            "name==owner outside .java is not a ctor"
        );
        j.file = PathBuf::from("/r/A.java");
        assert!(is_constructor(&j));
    }
}
