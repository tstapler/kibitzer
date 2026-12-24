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

fn platform_tag(file: &std::path::Path) -> Option<String> {
    file.with_extension("")
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .find(|c| PLATFORM_DIRS.contains(c))
        .map(str::to_string)
}

fn in_generated_dir(file: &std::path::Path) -> bool {
    file.components().any(|c| c.as_os_str() == "generated")
}

/// A method kept for grouping, with what the group-level guards need.
struct RustMember<'a> {
    owner: &'a str,
    sym: &'a SymbolNode,
    facts: crate::pull_up_rust::MethodFacts,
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
    let mut universe = TraitUniverse::default();
    for (_, s) in symbols
        .values()
        .filter(|(_, s)| s.kind == SymbolKind::Interface)
    {
        universe.names.insert(s.name.clone());
        universe.files.insert(s.file.clone());
    }
    let mut messages = MessageBuilder::default();
    let mut findings = Vec::new();
    for (trait_id, mut subs) in implementors {
        subs.sort_unstable();
        subs.dedup();
        if subs.len() < 2 {
            continue;
        }
        let (trait_pkg, tr) = symbols[trait_id];
        let (assoc_types, trait_module) = match rust_facts.file(model, &tr.file) {
            Some(f) => match f.traits.get(&tr.name) {
                Some(t) => (
                    t.associated_types.clone(),
                    TraitHome {
                        file: tr.file.clone(),
                        module: t.module.clone(),
                        imports: f.imports.get(&t.module).cloned().unwrap_or_default(),
                        name: tr.name.clone(),
                    },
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
                    || in_generated_dir(&m.file)
                {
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
            if may_need_import(&members[0].facts) {
                universe.load_methods(&mut rust_facts, model);
            }
            if !group_is_pullable(&members, &trait_module, &owner_names, &universe) {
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
                    fix: &format!("make it a default method on trait `{}`", tr.name),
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
    name: String,
}

/// Traits declared in the repo, for deciding whether a `use` could bring a called method into
/// scope. `methods` is filled lazily (it parses every trait-declaring file).
#[derive(Default)]
struct TraitUniverse {
    names: std::collections::HashSet<String>,
    files: std::collections::BTreeSet<std::path::PathBuf>,
    methods: Option<std::collections::HashSet<String>>,
}

impl TraitUniverse {
    fn load_methods(&mut self, rust_facts: &mut RustFacts, model: &ArchModel) {
        if self.methods.is_some() {
            return;
        }
        let mut all = std::collections::HashSet::new();
        for f in &self.files {
            if let Some(facts) = rust_facts.file(model, f) {
                all.extend(facts.trait_methods.iter().cloned());
            }
        }
        self.methods = Some(all);
    }

    fn may_provide_methods(&self, import: &str) -> bool {
        self.names
            .contains(crate::pull_up_rust::import_leaf(import))
            || crate::pull_up_rust::is_known_trait_import(import)
    }
}

fn may_need_import(f: &crate::pull_up_rust::MethodFacts) -> bool {
    f.uses_write_macro || !f.called_methods.is_empty()
}

/// The body may resolve a name only through a trait import: `write!`, a method some repo trait
/// declares or a non-prelude std trait provides, or any non-std method when the module has an
/// import (`as _`, `*Ext`) that hides which trait it brings in.
fn needs_trait_import(m: &RustMember, universe: &TraitUniverse) -> bool {
    use crate::pull_up_rust::{is_opaque_trait_import, std_trait_method};
    let f = &m.facts;
    let local = universe.methods.as_ref();
    f.uses_write_macro
        || f.called_methods
            .iter()
            .any(|c| std_trait_method(c) || local.is_some_and(|l| l.contains(c)))
        || (!f.called_methods.is_empty()
            && f.module_imports.iter().any(|i| is_opaque_trait_import(i)))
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
        let exclusive: Vec<&str> = cfgs
            .split(',')
            .filter(|c| !c.is_empty() && !crate::pull_up_rust::is_plain_feature_cfg(c))
            .collect();
        if !exclusive.is_empty() {
            collected.push(exclusive.join(","));
        }
        cur = parent;
    }
    collected.join(",")
}

/// Cross-impl guards: cfg-exclusive impls exist one per build; a name a body uses resolves in
/// the impl's module but would resolve in the trait's after the move; and a method that may
/// come from an imported trait needs the trait's module to import the same trait. The import
/// rule is a heuristic: it compares `use` path text (not resolved paths) and treats any method
/// outside a std allowlist as possibly trait-provided.
fn group_is_pullable(
    members: &[RustMember],
    trait_home: &TraitHome,
    owner_names: &[&str],
    universe: &TraitUniverse,
) -> bool {
    let first = &members[0];
    if members.iter().any(|m| m.facts.cfgs != first.facts.cfgs) {
        return false;
    }
    let tags: Vec<Option<String>> = members.iter().map(|m| platform_tag(&m.sym.file)).collect();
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
    if needs_trait_import(first, universe) {
        let unmatched = |m: &RustMember| {
            m.facts.module_imports.iter().any(|imp| {
                let leaf = crate::pull_up_rust::import_leaf(imp);
                universe.may_provide_methods(imp)
                    && leaf != trait_home.name
                    && !owner_names.contains(&leaf)
                    && !m.facts.mentions.contains(leaf)
                    && !trait_home.imports.contains(imp)
            })
        };
        if members.iter().any(unmatched) {
            return false;
        }
    }
    true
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
    let body = normalise_body(slice)?;
    // Guards against a stale model: the sliced signature must still name the method.
    if !signature_names_method(slice, &m.name) {
        return None;
    }
    let sig = if m.file.extension().is_some_and(|e| e == "go") {
        String::new()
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
