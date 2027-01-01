//! God-class detection: WMC + ATFD + TCC combined — issue #38's "medium" tier item,
//! deliberately held back from `LcomChecker`'s single-metric shape. `LcomChecker`'s own
//! backtest against `kubernetes/kubernetes` (925 → 360 findings after excluding
//! state-independent methods, still noisy on plain accessor-heavy data holders) is the
//! concrete evidence behind the literature's insistence that WMC/ATFD/TCC be combined,
//! not used alone: a class can have high complexity (WMC) *or* touch foreign data
//! (ATFD) *or* look internally fragmented (TCC) for perfectly ordinary reasons, but all
//! three at once is a much stronger God Class signal (PMD's `GodClassRule`, iPlasma).
//!
//! Go, TypeScript, JavaScript, Java and Kotlin here (through the `LocalTypes` adapters), Rust in
//! `rust_cohesion`; see [`GodClassChecker`]'s doc comment for the full scope/ceiling
//! list, especially ATFD's syntactic-type-only detection. ATFD's `pkg.Foo`-qualified
//! locals resolve cross-package via `ArchModel::file_import_aliases`; same-package
//! resolution needed no such step in the first place.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Tree};

use crate::arch_model::{ArchModel, PackageNode, SymbolNode};
use crate::architecture_checks::{
    ArchFinding, ArchModelChecker, TypeDeclLines, method_symbols_by_type_where,
};
use crate::checker::{GrammarCache, Language};
use crate::checkers::complexity::cyclomatic_complexity_in;
use crate::config::ArchitectureConfig;
use crate::language_profile::LanguageProfile;
use crate::local_types::{LocalTypes, for_language};
use crate::node_kind::GoKind;

/// PMD's default God Class thresholds (PMD's `GodClassRule`: `WMC > 47`, `ATFD > 5`,
/// `TCC < 0.33`). The issue that scoped this checker (#38) quoted these as `WMC ≤ 47`;
/// that reads backward for a "this class is too big" detector (a class comfortably under
/// 47 is exactly the non-God-Class case), and true PMD/Lanza-Marinescu God Class
/// detection flags classes *exceeding* the WMC threshold, not staying under it — so this
/// implements `WMC > 47`, treating the issue's `≤` as a transcription inversion rather
/// than following it literally into a threshold that would flag nearly every ordinary
/// class instead of the unusual large ones.
const WMC_THRESHOLD: usize = 47;
const ATFD_THRESHOLD: usize = 5;
const TCC_THRESHOLD: f64 = 0.33;

/// Below this many methods, WMC/ATFD naturally can't clear their thresholds and TCC's
/// pair-count denominator is too small to mean anything (a 2-method type has exactly one
/// possible pair) — same "too small to be worth evaluating" status as `LCOM_MIN_METHODS`.
const GOD_CLASS_MIN_METHODS: usize = 4;

/// God-class detector combining three metrics the literature requires together, not any
/// alone (see this module's doc comment):
///
/// - **WMC** (Weighted Method Count): sum of each method's McCabe cyclomatic complexity
///   ([`crate::checkers::complexity::cyclomatic_complexity`], reused rather than reimplemented).
///   Requires re-parsing each method's source file — `ArchModel` doesn't retain a parsed
///   `Tree` or per-method complexity, only declarations (same "no other source for this
///   data" tradeoff `PackageSizeChecker` already makes reading file contents directly).
/// - **ATFD** (Access To Foreign Data): count of distinct *foreign* `(type, field)` pairs
///   accessed across the type's methods, via a selector on a syntactically-typed local —
///   a parameter or a `var`/`:=`-declared local whose type is written out explicitly at
///   the declaration site. **Known ceiling, not fixed for v1**: this is not real type
///   inference. It cannot see through a variable whose type comes from a function's
///   return value, an interface's dynamic type, or a generic instantiation — only a
///   syntactically visible type name at the point a local is introduced. A `pkg.Foo`-
///   qualified local's field accesses now count too, resolved to `"{target_package}::
///   {name}"` via that file's `ArchModel::file_import_aliases` entry (`resolve_qualified_
///   type`) — dropped, not fabricated under raw alias text, when the alias didn't resolve
///   (an external/stdlib import, or a dot/blank import `file_import_aliases` never
///   populates an entry for). No cross-package *field validity* check exists either way —
///   same-package ATFD never validated a selector's field name against the target's real
///   fields either (see `walk_selectors_on_typed_locals`), only the package/type identity
///   changed here.
/// - **TCC** (Tight Class Cohesion, Bieman & Kang): the fraction of method pairs that
///   directly share at least one field access, reusing `ArchModel::field_accesses` —
///   the same data `LcomChecker` uses, just aggregated as a ratio of connected pairs
///   over all possible pairs instead of connected-components.
///
/// Flags a type only when **all three** cross their threshold together
/// ([`WMC_THRESHOLD`]/[`ATFD_THRESHOLD`]/[`TCC_THRESHOLD`]) — this checker exists
/// specifically because any one of these alone is noisy (see this module's doc comment).
/// Opt-in only via `model_registry()`, same as `InstabilityChecker`/`DipConcreteCouplingChecker`/`LcomChecker` — not wired into `default_checks()`.
///
/// Known false-positive ceiling, confirmed backtesting against `kubernetes/kubernetes`
/// (3 findings total across the whole repo — the triple-metric AND is far quieter than
/// `LcomChecker`'s single-metric shape, which needed a dedicated fix after a 925-finding
/// storm on the same corpus): a fluent-builder/options struct with many independent
/// boolean toggle fields and one setter method per field (`ErrorMatcher` in
/// `k8s.io/apimachinery`) reports a real, technically-correct God Class signal — high
/// WMC from comparison logic, real ATFD from comparing foreign struct fields, low TCC
/// because each setter only touches its own field — even though "split this up" is
/// debatable advice for an intentional options pattern. Same "worth a second look, not
/// proof" treatment as `LcomChecker`'s accessor-heavy-DTO ceiling.
pub struct GodClassChecker;

impl ArchModelChecker for GodClassChecker {
    fn name(&self) -> &str {
        "god-class"
    }

    /// TypeScript and JavaScript class methods are never `exported`, so an exported-only model
    /// has none. The Go and Rust arms filter on `exported` themselves to judge what they did.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, config: &ArchitectureConfig) -> Vec<ArchFinding> {
        self.check_in_scope(model, config, &|_| true)
    }

    fn check_in_scope(
        &self,
        model: &ArchModel,
        _config: &ArchitectureConfig,
        in_scope: &dyn Fn(&Path) -> bool,
    ) -> Vec<ArchFinding> {
        model
            .packages
            .values()
            .flat_map(|pkg| god_class_findings_for_package(pkg, model, in_scope))
            .chain(crate::rust_cohesion::god_class(
                model,
                &crate::rust_cohesion::GodClassLimits {
                    wmc: WMC_THRESHOLD,
                    atfd: ATFD_THRESHOLD,
                    tcc: TCC_THRESHOLD,
                    min_methods: GOD_CLASS_MIN_METHODS,
                },
            ))
            .collect()
    }
}

/// Caches parsed files across every type in one package, since a Go type's methods
/// usually all live in the same file (and often several types in a package share files).
///
/// `GrammarCache` caches by [`Language`] only — one tree per language, reused across
/// every `parse` call on that same cache instance (its own doc comment: "reusing a prior
/// parse of the same language for this cache instance if one already happened"). It's
/// built for the single-file-per-invocation shape every other caller uses (one file, one
/// `GrammarCache`), not a multi-file cache. A backtest against `kubernetes/kubernetes`
/// caught this the hard way: sharing one `GrammarCache` here across every file in a
/// package meant every file after the first silently got back the *first* file's stale
/// tree paired with the new file's source string, producing byte-index-out-of-bounds
/// panics as soon as a later file was shorter than the first one parsed. A fresh
/// `GrammarCache::new()` per file avoids the cross-file reuse entirely.
pub(crate) struct FileCache {
    cache: HashMap<PathBuf, Option<(String, Tree)>>,
    by_extension: bool,
}

impl FileCache {
    /// Parses every file as Go.
    pub(crate) fn new() -> Self {
        Self {
            cache: HashMap::new(),
            by_extension: false,
        }
    }

    /// Parses each file as the language its extension names, when a `LocalTypes` adapter
    /// exists for it.
    pub(crate) fn by_extension() -> Self {
        Self {
            by_extension: true,
            ..Self::new()
        }
    }

    pub(crate) fn get(&mut self, file: &Path) -> Option<&(String, Tree)> {
        let by_extension = self.by_extension;
        self.cache
            .entry(file.to_path_buf())
            .or_insert_with(|| {
                let language = if by_extension {
                    Language::for_path(file)?
                } else {
                    Language::Go
                };
                let source = std::fs::read_to_string(file).ok()?;
                let tree = GrammarCache::new().parse(language, &source).ok()?;
                Some((source, tree))
            })
            .as_ref()
    }
}

/// A method's declaration node re-found in its file, with that file's language and adapter.
pub(crate) struct Located<'a> {
    pub source: &'a str,
    pub node: Node<'a>,
    pub lt: &'static dyn LocalTypes,
    pub language: Language,
}

/// `sym`'s declaration in a [`FileCache::by_extension`] cache; `None` for a language without an
/// adapter, an unreadable file or a declaration that cannot be re-found.
pub(crate) fn locate_method<'a>(files: &'a mut FileCache, sym: &SymbolNode) -> Option<Located<'a>> {
    let language = Language::for_path(&sym.file)?;
    let lt = for_language(language)?;
    let (source, tree) = files.get(&sym.file)?;
    let node = lt.find_method_node(tree.root_node(), sym.line, &sym.name, source)?;
    Some(Located {
        source,
        node,
        lt,
        language,
    })
}

/// Whether the Go, ECMAScript, Java and Kotlin arms judge `sym`: a Go method only when exported
/// (what an exported-only model used to leave), any other language's unless it is test or vendored code.
pub(crate) fn is_judged_method(sym: &SymbolNode, repo_root: &Path) -> bool {
    match Language::for_path(&sym.file) {
        Some(Language::Go) => sym.exported,
        Some(language) if for_language(language).is_some() => {
            let rel = sym.file.strip_prefix(repo_root).unwrap_or(&sym.file);
            let profile = LanguageProfile::for_language(language);
            !sym.is_test_code && !profile.is_test_code_path(rel) && !profile.is_vendored_path(rel)
        }
        _ => false,
    }
}

/// One `(type, is_go, methods)` group per judged class. A Go type's methods may span files of
/// its package, and the Go arm keeps its pre-port semantics (symbols resolved by id, last one
/// wins, duplicates counted) so its output stays byte-identical. Other languages key on the file
/// and the owner's declaration line: same-named nested classes (`Builder`, `Impl`) are distinct
/// types, even two in one file.
fn god_class_groups<'a>(
    pkg: &'a PackageNode,
    repo_root: &Path,
) -> Vec<(&'a str, bool, Vec<&'a SymbolNode>)> {
    let by_id: HashMap<&str, &SymbolNode> =
        pkg.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let decl_lines = TypeDeclLines::new(pkg);
    let mut groups: BTreeMap<(&str, Option<&Path>, usize), Vec<&SymbolNode>> = BTreeMap::new();
    for (type_name, syms) in method_symbols_by_type_where(pkg, |s| is_judged_method(s, repo_root)) {
        for sym in syms {
            if Language::for_path(&sym.file) == Some(Language::Go) {
                let sym = by_id.get(sym.id.as_str()).copied().unwrap_or(sym);
                groups.entry((type_name, None, 0)).or_default().push(sym);
            } else {
                groups
                    .entry((
                        type_name,
                        Some(sym.file.as_path()),
                        decl_lines.owner_line(sym),
                    ))
                    .or_default()
                    .push(sym);
            }
        }
    }
    groups
        .into_iter()
        .map(|((type_name, file, _), syms)| (type_name, file.is_none(), syms))
        .collect()
}

fn god_class_findings_for_package(
    pkg: &PackageNode,
    model: &ArchModel,
    in_scope: &dyn Fn(&Path) -> bool,
) -> Vec<ArchFinding> {
    let mut files = FileCache::by_extension();

    god_class_groups(pkg, &model.repo_root)
        .into_iter()
        .filter_map(|(type_name, go, syms)| {
            // A group anchored out of scope is dropped by the caller; skip its WMC/ATFD parse.
            let anchor = syms.iter().min_by_key(|s| (&s.file, s.line));
            if anchor.is_some_and(|a| !in_scope(&a.file)) {
                return None;
            }
            let mut ids: Vec<&str> = syms.iter().map(|s| s.id.as_str()).collect();
            if !go {
                // Overloads share an id, so the cohesion graph and the method minimum count ids.
                ids.sort_unstable();
                ids.dedup();
            }
            if ids.len() < GOD_CLASS_MIN_METHODS {
                return None;
            }
            let wmc = total_wmc(&syms, &mut files);
            let atfd = distinct_foreign_field_accesses(&syms, type_name, &mut files, model);
            let tcc = tight_class_cohesion(&ids, model, !go);

            if wmc <= WMC_THRESHOLD || atfd <= ATFD_THRESHOLD || tcc >= TCC_THRESHOLD {
                return None;
            }
            // Anchored so a `**/*.go` scope (or the Rust-only default entry's `**/*.rs`) can place it.
            Some(ArchFinding {
                related_files: Vec::new(),
                file: anchor.map(|s| s.file.clone()),
                line: anchor.map(|s| s.line),
                message: format!(
                    "[god-class] {}::{type_name} has WMC={wmc} (over {WMC_THRESHOLD}), \
                     ATFD={atfd} (over {ATFD_THRESHOLD}), TCC={tcc:.2} (under \
                     {TCC_THRESHOLD}) across {} methods — high complexity, heavy foreign- \
                     data access, and low internal cohesion together are a God Class \
                     signal; consider Extract Class or moving foreign-data logic closer \
                     to the data it uses",
                    pkg.path,
                    ids.len()
                ),
                severity_override: None,
                operation: None,
            })
        })
        .collect()
}

/// Sum of each method's cyclomatic complexity. A method whose file fails to re-parse (
/// moved/deleted between model build and this check, or a real I/O error) contributes 0
/// rather than aborting the whole type's evaluation — same "skip what we can't read"
/// tolerance `PackageSizeChecker` shows for an unreadable file.
fn total_wmc(syms: &[&SymbolNode], files: &mut FileCache) -> usize {
    syms.iter()
        .filter_map(|sym| {
            let loc = locate_method(files, sym)?;
            cyclomatic_complexity_in(loc.language, loc.node, loc.source.as_bytes())
        })
        .sum()
}

pub(crate) fn node_text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.start_byte()..node.end_byte()]
}

/// TCC (Bieman & Kang): the fraction of method pairs that directly share at least one
/// field access, out of every possible pair. Reuses `ArchModel::field_accesses` — the
/// same data `LcomChecker` unions into connected components, here counted as a ratio of
/// pairwise connections instead. Unlike `LcomChecker`, this doesn't first filter out
/// state-independent methods: TCC's denominator (`n * (n-1) / 2`) is over *all* of the
/// type's methods, marker stubs included, matching the metric's own definition rather
/// than borrowing LCOM's own-signal filter, which would understate `n` and inflate TCC.
fn tight_class_cohesion(ids: &[&str], model: &ArchModel, dedupe_members: bool) -> f64 {
    let n = ids.len();
    if n < 2 {
        return 1.0; // Vacuously cohesive — never reached given GOD_CLASS_MIN_METHODS.
    }
    let index: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut methods_by_field: HashMap<&str, Vec<usize>> = HashMap::new();
    for access in &model.field_accesses {
        if let Some(&i) = index.get(access.from.as_str()) {
            methods_by_field
                .entry(access.to.as_str())
                .or_default()
                .push(i);
        }
    }
    let mut connected_pairs: HashSet<(usize, usize)> = HashSet::new();
    for members in methods_by_field.values_mut() {
        // Overloads share an id, so one method can appear many times; a pair needs two distinct
        // methods. Go keeps the old self-pairing so its output does not change.
        if dedupe_members {
            members.sort_unstable();
            members.dedup();
        }
        for a in 0..members.len() {
            for b in (a + 1)..members.len() {
                connected_pairs.insert((members[a].min(members[b]), members[a].max(members[b])));
            }
        }
    }
    let total_pairs = n * (n - 1) / 2;
    connected_pairs.len() as f64 / total_pairs as f64
}

/// Distinct `(foreign_type, field_name)` pairs accessed, across all of `ids`' method
/// bodies, through a syntactically-typed local that isn't this type's own receiver — see
/// [`GodClassChecker`]'s doc comment for what "syntactically-typed" and "foreign" mean
/// here (no real type inference). A qualified (`pkg.Foo`) local resolves to its real
/// cross-package target via `model.file_import_aliases` (per `LocalTypes::resolve_qualified_type`)
/// when that file's imports resolved one; otherwise it's dropped, same as before
/// cross-package resolution existed — never counted under its raw, ambiguous
/// `"alias.Foo"` text.
fn distinct_foreign_field_accesses(
    syms: &[&SymbolNode],
    own_type: &str,
    files: &mut FileCache,
    model: &ArchModel,
) -> usize {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for sym in syms {
        let Some(loc) = locate_method(files, sym) else {
            continue;
        };
        let file_aliases = model.file_import_aliases.get(&sym.file);
        collect_foreign_field_accesses(
            loc.lt,
            loc.node,
            loc.source,
            own_type,
            file_aliases,
            &mut seen,
        );
    }
    seen.len()
}

/// `local_type`'s foreign-type identity for ATFD purposes, or `None` when it isn't
/// foreign: a same-package bare name equal to `own_type` is the receiver's own type, not
/// foreign data; a qualified (`pkg.Foo`) name resolves via `resolve_qualified_type` (see
/// its own doc comment for why an unresolved qualified name — an external/stdlib import —
/// is dropped rather than kept under its raw, ambiguous text).
fn foreign_type_of(
    lt: &dyn LocalTypes,
    local_type: &str,
    own_type: &str,
    file_aliases: Option<&HashMap<String, String>>,
) -> Option<String> {
    if local_type.contains('.') {
        lt.resolve_qualified_type(local_type, file_aliases)
    } else if local_type != own_type && !lt.is_library_type(local_type) {
        Some(local_type.to_string())
    } else {
        None
    }
}

/// Threaded context for `walk_selectors_on_typed_locals`'s recursive walk — bundled
/// rather than passed as separate parameters once cross-package resolution added a
/// fourth thing every recursive call needs to carry unchanged.
struct ForeignAccessCtx<'a> {
    lt: &'a dyn LocalTypes,
    own_type: &'a str,
    typed_locals: &'a HashMap<String, String>,
    file_aliases: Option<&'a HashMap<String, String>>,
}

pub(crate) fn collect_foreign_field_accesses(
    lt: &dyn LocalTypes,
    method: Node,
    source: &str,
    own_type: &str,
    file_aliases: Option<&HashMap<String, String>>,
    out: &mut HashSet<(String, String)>,
) {
    let mut typed_locals = HashMap::new();
    lt.collect_typed_locals(method, source, &mut typed_locals);
    if typed_locals.is_empty() {
        return;
    }
    let ctx = ForeignAccessCtx {
        lt,
        own_type,
        typed_locals: &typed_locals,
        file_aliases,
    };
    walk_selectors_on_typed_locals(method, source, &ctx, out);
}

fn walk_selectors_on_typed_locals(
    node: Node,
    source: &str,
    ctx: &ForeignAccessCtx,
    out: &mut HashSet<(String, String)>,
) {
    if let Some((operand, field)) = ctx.lt.data_member_access(node)
        && let Some(local_type) = ctx.typed_locals.get(node_text(operand, source))
        && let Some(foreign_type) =
            foreign_type_of(ctx.lt, local_type, ctx.own_type, ctx.file_aliases)
    {
        out.insert((foreign_type, node_text(field, source).to_string()));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_selectors_on_typed_locals(child, source, ctx, out);
    }
}

/// Same "a selector that's really a method call doesn't count as data access" exclusion
/// `symbol_extract::selector_is_call_target` applies to receiver field accesses — ATFD
/// (Lanza & Marinescu's original definition) is about foreign *attribute* access, not
/// foreign method calls.
pub(crate) fn is_call_target(selector: Node) -> bool {
    selector.parent().is_some_and(|p| {
        GoKind::of(p) == GoKind::CallExpression
            && p.child_by_field_name("function").is_some_and(|f| {
                f.start_byte() == selector.start_byte() && f.end_byte() == selector.end_byte()
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::{AccessKind, FieldAccessEdge, SymbolKind};
    use crate::local_types::GO;
    use std::collections::BTreeMap;

    fn write_go_file(dir: &Path, name: &str, contents: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }

    fn method_symbol(
        pkg: &str,
        type_name: &str,
        name: &str,
        file: &Path,
        line: usize,
    ) -> SymbolNode {
        SymbolNode {
            id: format!("{pkg}::{type_name}.{name}"),
            name: name.to_string(),
            kind: SymbolKind::Method,
            file: file.to_path_buf(),
            line,
            exported: true,
            parent: Some(type_name.to_string()),
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        }
    }

    fn field_access(from: &str, type_name: &str, field: &str, pkg: &str) -> FieldAccessEdge {
        FieldAccessEdge {
            from: from.to_string(),
            to: format!("{pkg}::{type_name}.{field}"),
            access: AccessKind::Read,
            file: PathBuf::new(),
            line: 0,
        }
    }

    #[test]
    fn file_cache_parses_a_second_shorter_file_correctly_after_a_longer_first_one() {
        // Regression for a real panic found backtesting against kubernetes/kubernetes:
        // sharing one `GrammarCache` across files meant a file parsed after a longer one
        // got that longer file's stale tree back, paired with its own (shorter) source —
        // `node_text` then indexed past the end of the second file's string. Parsing a
        // long file first, then a short one, and confirming the short one's own content
        // comes back (not a byte-index panic, not the long file's leftover content) is
        // the direct regression check.
        let dir = crate::test_support::unique_temp_dir("god-class-file-cache");
        let long = write_go_file(
            &dir,
            "long.go",
            &format!(
                "package pkg\n\nfunc Long() {{\n{}\n}}\n",
                "\t_ = 1\n".repeat(200)
            ),
        );
        let short = write_go_file(&dir, "short.go", "package pkg\n\nfunc Short() {}\n");

        let mut files = FileCache::new();
        {
            let (long_source, _) = files.get(&long).expect("long.go parses");
            assert_eq!(long_source.matches("Long").count(), 1);
        }

        let (short_source, short_tree) = files.get(&short).expect("short.go parses");
        assert_eq!(short_source, "package pkg\n\nfunc Short() {}\n");
        let node = GO
            .find_method_node(short_tree.root_node(), 3, "Short", short_source)
            .expect("Short is found in short.go's own (correctly re-parsed) tree");
        // The real assertion is that this matched a node inside `short_source`'s own
        // byte range, not a leftover node from the (much longer) cached `long.go` tree —
        // indexing past `short_source`'s end is exactly the panic this regression covers.
        assert!(node.end_byte() <= short_source.len());
    }

    #[test]
    fn tcc_is_one_when_every_pair_shares_a_field() {
        let ids = ["m1", "m2", "m3"];
        let model = ArchModel {
            repo_root: PathBuf::new(),
            packages: BTreeMap::new(),
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![
                field_access("m1", "T", "x", "pkg"),
                field_access("m2", "T", "x", "pkg"),
                field_access("m3", "T", "x", "pkg"),
            ],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: crate::arch_model::PruningSummary::default(),
        };
        assert_eq!(tight_class_cohesion(&ids, &model, true), 1.0);
    }

    #[test]
    fn tcc_does_not_pair_a_method_with_itself_when_it_reads_a_field_twice() {
        let ids = ["m1", "m2", "m3"];
        let mut model = empty_test_model();
        model.field_accesses = vec![
            field_access("m1", "T", "x", "pkg"),
            field_access("m1", "T", "x", "pkg"),
            field_access("m2", "T", "y", "pkg"),
        ];
        assert_eq!(tight_class_cohesion(&ids, &model, true), 0.0);
    }

    #[test]
    fn tcc_is_zero_when_no_pair_shares_a_field() {
        let ids = ["m1", "m2", "m3"];
        let model = ArchModel {
            repo_root: PathBuf::new(),
            packages: BTreeMap::new(),
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![
                field_access("m1", "T", "x", "pkg"),
                field_access("m2", "T", "y", "pkg"),
                field_access("m3", "T", "z", "pkg"),
            ],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: crate::arch_model::PruningSummary::default(),
        };
        assert_eq!(tight_class_cohesion(&ids, &model, true), 0.0);
    }

    #[test]
    fn wmc_sums_cyclomatic_complexity_across_methods() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let file = write_go_file(
            &dir,
            "t.go",
            "package pkg\n\ntype T struct{}\n\nfunc (t T) A() {\n\tif true {\n\t}\n}\n\nfunc (t T) B() {\n\tif true {\n\t} else if false {\n\t}\n}\n",
        );
        let a = method_symbol("pkg", "T", "A", &file, 5);
        let b = method_symbol("pkg", "T", "B", &file, 10);
        let mut files = FileCache::new();
        // A: 1 (base) + 1 (if) = 2. B: 1 (base) + 1 (if) + 1 (else if) = 3. Total 5.
        assert_eq!(total_wmc(&[&a, &b], &mut files), 5);
    }

    #[test]
    fn wmc_scores_typescript_and_javascript_with_the_ecmascript_branch_kinds() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        // for-of + two `case`s + ternary + `&&`: none but the ternary and `&&` exist in Java's spec.
        let body = "class T {\n  m(xs, a, b) { for (const x of xs) {} switch (a) { case 1: break; case 2: break; default: break; } return a && b ? 1 : 2; }\n}\n";
        for name in ["t.ts", "t.tsx", "t.js"] {
            let file = write_go_file(&dir, name, body);
            let sym = method_symbol("pkg", "T", "m", &file, 2);
            let mut files = FileCache::by_extension();
            assert_eq!(total_wmc(&[&sym], &mut files), 6, "{name}");
        }
    }

    fn model_with_aliases(aliases: BTreeMap<PathBuf, HashMap<String, String>>) -> ArchModel {
        ArchModel {
            repo_root: PathBuf::new(),
            packages: BTreeMap::new(),
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: aliases,
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: crate::arch_model::PruningSummary::default(),
        }
    }

    fn empty_test_model() -> ArchModel {
        model_with_aliases(BTreeMap::new())
    }

    #[test]
    fn atfd_counts_distinct_foreign_fields_through_a_typed_parameter() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let file = write_go_file(
            &dir,
            "t.go",
            "package pkg\n\ntype T struct{}\n\ntype Other struct{ Y int }\n\nfunc (t T) M(o *Other) {\n\t_ = o.Y\n\t_ = o.Y\n}\n",
        );
        let sym = method_symbol("pkg", "T", "M", &file, 7);
        let mut files = FileCache::new();
        assert_eq!(
            distinct_foreign_field_accesses(&[&sym], "T", &mut files, &empty_test_model()),
            1,
            "same (Other, Y) pair accessed twice must count once"
        );
    }

    #[test]
    fn atfd_ignores_access_through_the_receivers_own_type() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let file = write_go_file(
            &dir,
            "t.go",
            "package pkg\n\ntype T struct{ X int }\n\nfunc (t T) M(other T) {\n\t_ = other.X\n}\n",
        );
        let sym = method_symbol("pkg", "T", "M", &file, 5);
        let mut files = FileCache::new();
        assert_eq!(
            distinct_foreign_field_accesses(&[&sym], "T", &mut files, &empty_test_model()),
            0
        );
    }

    #[test]
    fn atfd_ignores_a_foreign_method_call_not_a_field_access() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let file = write_go_file(
            &dir,
            "t.go",
            "package pkg\n\ntype T struct{}\n\ntype Other struct{}\n\nfunc (o Other) Helper() int { return 0 }\n\nfunc (t T) M(o *Other) {\n\t_ = o.Helper()\n}\n",
        );
        let sym = method_symbol("pkg", "T", "M", &file, 9);
        let mut files = FileCache::new();
        assert_eq!(
            distinct_foreign_field_accesses(&[&sym], "T", &mut files, &empty_test_model()),
            0
        );
    }

    #[test]
    fn atfd_drops_a_cross_package_qualified_type_with_no_resolvable_alias() {
        // No `file_import_aliases` entry for this file at all (as if the import were
        // stdlib/external, or simply unmodeled) — must drop the access rather than
        // fabricate a foreign-type identity from the raw, ambiguous `"other.Other"` text.
        let dir = crate::test_support::unique_temp_dir("god-class");
        let file = write_go_file(
            &dir,
            "t.go",
            "package pkg\n\ntype T struct{}\n\nfunc (t T) M(o other.Other) {\n\t_ = o.Y\n}\n",
        );
        let sym = method_symbol("pkg", "T", "M", &file, 5);
        let mut files = FileCache::new();
        assert_eq!(
            distinct_foreign_field_accesses(&[&sym], "T", &mut files, &empty_test_model()),
            0,
            "an unresolvable qualified type must not be counted under its raw alias text"
        );
    }

    #[test]
    fn atfd_resolves_a_cross_package_qualified_type_via_the_files_import_alias() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let file = write_go_file(
            &dir,
            "t.go",
            "package pkg\n\ntype T struct{}\n\nfunc (t T) M(o other.Other) {\n\t_ = o.Y\n}\n",
        );
        let sym = method_symbol("pkg", "T", "M", &file, 5);
        let mut files = FileCache::new();
        let mut aliases = BTreeMap::new();
        aliases.insert(
            file.clone(),
            HashMap::from([("other".to_string(), "some/other".to_string())]),
        );
        assert_eq!(
            distinct_foreign_field_accesses(&[&sym], "T", &mut files, &model_with_aliases(aliases)),
            1,
            "a resolvable cross-package qualified type must now count toward ATFD"
        );
    }

    /// `(file name, source, method line, method name)` per language, each reading `d.a` and
    /// `d.b` of a `Data` parameter and branching twice.
    const POLYGLOT: [(&str, &str, usize, &str); 4] = [
        (
            "t.ts",
            "class T {\n  m(d: Data) { if (d.a) { } if (d.b) { } return d.a; }\n}\n",
            2,
            "m",
        ),
        (
            "T.java",
            "class T {\n  int m(Data d) { if (d.a > 0) { } if (d.b > 0) { } return d.a; }\n}\n",
            2,
            "m",
        ),
        (
            "t.kt",
            "class T {\n  fun m(d: Data): Int { if (d.a > 0) { }; if (d.b > 0) { }; return d.a }\n}\n",
            2,
            "m",
        ),
        (
            "t.js",
            "class T {\n  m() { const d = new Data(); if (d.a) { } if (d.b) { } return d.a; }\n}\n",
            2,
            "m",
        ),
    ];

    #[test]
    fn atfd_and_wmc_read_a_non_go_method_through_its_languages_adapter() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        for (name, src, line, method) in POLYGLOT {
            let file = write_go_file(&dir, name, src);
            let sym = method_symbol("pkg", "T", method, &file, line);
            let mut files = FileCache::by_extension();
            assert_eq!(
                distinct_foreign_field_accesses(&[&sym], "T", &mut files, &empty_test_model()),
                2,
                "{name}: (Data, a) and (Data, b)"
            );
            assert_eq!(total_wmc(&[&sym], &mut files), 3, "{name}: 1 + two ifs");
        }
    }

    #[test]
    fn atfd_ignores_a_non_go_own_type_receiver_and_a_method_call() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let cases = [
            (
                "t.ts",
                "class T {\n  m(o: T, d: Data) { return o.x + d.run(); }\n}\n",
            ),
            (
                "T.java",
                "class T {\n  int m(T o, Data d) { return o.x + d.run(); }\n}\n",
            ),
            (
                "t.kt",
                "class T {\n  fun m(o: T, d: Data): Int { return o.x + d.run() }\n}\n",
            ),
        ];
        for (name, src) in cases {
            let file = write_go_file(&dir, name, src);
            let sym = method_symbol("pkg", "T", "m", &file, 2);
            let mut files = FileCache::by_extension();
            assert_eq!(
                distinct_foreign_field_accesses(&[&sym], "T", &mut files, &empty_test_model()),
                0,
                "{name}"
            );
        }
    }

    #[test]
    fn locate_method_skips_languages_without_an_adapter() {
        let dir = crate::test_support::unique_temp_dir("god-class");
        let mut files = FileCache::by_extension();
        for (name, src, line, method) in [
            (
                "t.py",
                "class T:\n    def m(self, d: Data): return d.a\n",
                2,
                "m",
            ),
            ("t.rs", "impl T {\n    fn m(&self) {}\n}\n", 2, "m"),
        ] {
            let file = write_go_file(&dir, name, src);
            let sym = method_symbol("pkg", "T", method, &file, line);
            assert!(locate_method(&mut files, &sym).is_none(), "{name}");
        }
    }

    #[test]
    fn is_judged_method_keeps_only_exported_go_and_every_non_test_ported_method() {
        let root = Path::new("/repo");
        let sym = |file: &str, exported: bool| {
            let mut s = method_symbol("pkg", "T", "m", Path::new(file), 1);
            s.exported = exported;
            s
        };
        assert!(is_judged_method(&sym("/repo/a.go", true), root));
        assert!(!is_judged_method(&sym("/repo/a.go", false), root));
        for ported in ["a.ts", "a.tsx", "a.js", "A.java", "a.kt"] {
            let file = format!("/repo/src/{ported}");
            assert!(is_judged_method(&sym(&file, false), root), "{ported}");
        }
        for test_path in [
            "src/test/java/A.java",
            "a.test.ts",
            "src/__tests__/a.ts",
            "tests/unit/inspector_test.ts",
            "src/TestA.java",
        ] {
            let file = format!("/repo/{test_path}");
            assert!(!is_judged_method(&sym(&file, true), root), "{test_path}");
        }
        let mut flagged = sym("/repo/src/Prod.java", true);
        flagged.is_test_code = true;
        assert!(!is_judged_method(&flagged, root));
        for other in ["a.py", "a.rs", "a.sh", "Makefile"] {
            let file = format!("/repo/{other}");
            assert!(!is_judged_method(&sym(&file, true), root), "{other}");
        }
    }

    #[test]
    fn a_jvm_asm_or_cglib_tree_is_not_judged_but_other_sources_are() {
        let root = Path::new("/repo");
        for (file, judged) in [
            (
                "/repo/spring-core/src/main/java/org/springframework/asm/A.java",
                false,
            ),
            ("/repo/x/cglib/core/A.kt", false),
            ("/repo/src/main/java/p/A.java", true),
            ("/repo/asm/a.ts", true),
        ] {
            let sym = method_symbol("pkg", "T", "m", Path::new(file), 1);
            assert_eq!(is_judged_method(&sym, root), judged, "{file}");
        }
    }

    #[test]
    fn a_checkout_under_an_asm_directory_keeps_its_jvm_methods_judged() {
        let root = Path::new("/work/asm/repo");
        for file in ["/work/asm/repo/src/A.java", "/work/cglib/repo/src/A.kt"] {
            let root = if file.contains("cglib") {
                Path::new("/work/cglib/repo")
            } else {
                root
            };
            let sym = method_symbol("pkg", "T", "m", Path::new(file), 1);
            assert!(is_judged_method(&sym, root), "{file}");
        }
    }

    #[test]
    fn a_checkout_under_a_test_directory_is_not_a_test_file() {
        let sym = method_symbol("pkg", "T", "m", Path::new("/work/tests/repo/src/A.java"), 1);
        assert!(is_judged_method(&sym, Path::new("/work/tests/repo")));
    }

    #[test]
    fn check_in_scope_skips_a_group_anchored_outside_the_scope() {
        let java = include_str!("../testdata/language-parity-model/god-class/java/a.java");
        let repo = crate::test_support::TempRepo::new("god-class-scope", &[("src/a.java", java)]);
        let model =
            crate::check::build_arch_model_for_check(repo.root(), repo.files(), true).unwrap();
        let run = |keep: bool| {
            GodClassChecker
                .check_in_scope(&model, &ArchitectureConfig::default(), &|_| keep)
                .len()
        };
        assert_eq!((run(true), run(false)), (1, 0));
    }

    fn heavy_methods(prefixes: &[&str], cond: &str, other: &str) -> String {
        let branches = cond.repeat(12);
        prefixes
            .iter()
            .enumerate()
            .map(|(i, head)| {
                head.replace("{n}", &i.to_string())
                    .replace("{branches}", &branches)
                    .replace("{other}", other)
            })
            .collect()
    }

    /// The model-private build must not change what the Go and Rust arms judge: a type whose
    /// fourth method is unexported (Go) or private (Rust) stays below the method minimum.
    fn assert_same_on_pruned_and_private_models(files: &[(&str, &str)], expect_findings: usize) {
        let repo = crate::test_support::TempRepo::new("god-class-private", files);
        let findings = |include_private| {
            let model = crate::check::build_arch_model_for_check(
                repo.root(),
                repo.files(),
                include_private,
            )
            .unwrap();
            GodClassChecker
                .check(&model, &ArchitectureConfig::default())
                .into_iter()
                .map(|f| f.message)
                .collect::<Vec<_>>()
        };
        let pruned = findings(false);
        assert_eq!(findings(true), pruned);
        assert_eq!(pruned.len(), expect_findings, "{pruned:?}");
    }

    #[test]
    fn go_arm_judges_the_same_methods_on_a_model_that_kept_private_symbols() {
        let method = "func (g *G) {n}(o *Other) int {\n{branches}return g.{f} + o.A + o.B + o.C + o.D + o.E + o.F\n}\n\n";
        let go = |names: [&str; 4]| {
            let body: String = names
                .iter()
                .zip(["a", "b", "c", "d"])
                .map(|(n, f)| {
                    method
                        .replace("{f}", f)
                        .replace("{n}", n)
                        .replace("{branches}", &"if o.A > 0 {\n}\n".repeat(12))
                })
                .collect();
            format!(
                "package p\n\ntype Other struct{{ A, B, C, D, E, F int }}\n\ntype G struct{{ a, b, c, d int }}\n\n{body}"
            )
        };
        let gomod = ("go.mod", "module example.com/m\n\ngo 1.22\n");
        let all_exported = go(["Ma", "Mb", "Mc", "Md"]);
        assert_same_on_pruned_and_private_models(&[gomod, ("p/p.go", &all_exported)], 1);
        let one_private = go(["Ma", "Mb", "Mc", "md"]);
        assert_same_on_pruned_and_private_models(&[gomod, ("p/p.go", &one_private)], 0);
    }

    fn go_god_class_messages(files: &[(&str, &str)]) -> Vec<String> {
        let repo = crate::test_support::TempRepo::new("god-class-go-legacy", files);
        let model =
            crate::check::build_arch_model_for_check(repo.root(), repo.files(), true).unwrap();
        GodClassChecker
            .check(&model, &ArchitectureConfig::default())
            .into_iter()
            .map(|f| f.message)
            .collect()
    }

    fn go_heavy_method(name: &str, field: &str, reads: usize) -> String {
        let own = vec![format!("g.{field}"); reads].join(" + ");
        format!(
            "func (g *G) {name}(o *Other) int {{\n{}return {own} + o.A + o.B + o.C + o.D + o.E + o.F\n}}\n\n",
            "if o.A > 0 {\n}\n".repeat(12)
        )
    }

    const GO_HEADER: &str = "package p\n\ntype Other struct{ A, B, C, D, E, F int }\n\ntype G struct{ a, b, c, d int }\n\n";
    const GO_MOD: (&str, &str) = ("go.mod", "module example.com/m\n\ngo 1.22\n");

    #[test]
    fn go_arm_keeps_counting_a_method_that_reads_its_own_field_twice_as_cohesive() {
        let body: String = [("Ma", "a"), ("Mb", "b"), ("Mc", "c"), ("Md", "d")]
            .iter()
            .map(|(n, f)| go_heavy_method(n, f, 2))
            .collect();
        let src = format!("{GO_HEADER}{body}");
        assert_eq!(
            go_god_class_messages(&[GO_MOD, ("p/p.go", &src)]),
            [] as [String; 0]
        );
    }

    #[test]
    fn go_arm_counts_a_method_defined_in_two_files_twice() {
        let body: String = [("Ma", "a"), ("Mb", "b"), ("Mc", "c"), ("Md", "d")]
            .iter()
            .map(|(n, f)| go_heavy_method(n, f, 1))
            .collect();
        let src = format!("{GO_HEADER}{body}");
        let dup = format!("package p\n\n{}", go_heavy_method("Md", "d", 1));
        let found = go_god_class_messages(&[GO_MOD, ("p/p.go", &src), ("p/p_windows.go", &dup)]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("across 5 methods"), "{found:?}");
    }

    #[test]
    fn rust_arm_judges_the_same_methods_on_a_model_that_kept_private_symbols() {
        let rust = |vis: [&str; 4]| {
            let body = heavy_methods(
                &["    {vis0}fn m{n}(&self, o: &Other) -> u8 { {branches}self.{f} + o.a + o.b + o.c + o.d + o.e + o.f }\n";
                    4],
                "if o.a > 0 {} ",
                "",
            );
            let mut out = String::new();
            for (i, line) in body.lines().enumerate() {
                out.push_str(
                    &line
                        .replace("{vis0}", vis[i])
                        .replace("{f}", ["a", "b", "c", "d"][i]),
                );
                out.push('\n');
            }
            format!(
                "pub struct Other {{ pub a: u8, pub b: u8, pub c: u8, pub d: u8, pub e: u8, pub f: u8 }}\npub struct G {{ a: u8, b: u8, c: u8, d: u8 }}\nimpl G {{\n{out}}}\n"
            )
        };
        let toml = ("Cargo.toml", "[package]\nname = \"app\"\n");
        let all_pub = rust(["pub ", "pub ", "pub ", "pub "]);
        assert_same_on_pruned_and_private_models(&[toml, ("src/lib.rs", &all_pub)], 1);
        let one_private = rust(["pub ", "pub ", "pub ", ""]);
        assert_same_on_pruned_and_private_models(&[toml, ("src/lib.rs", &one_private)], 0);
    }
}
