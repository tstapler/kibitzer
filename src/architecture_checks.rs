use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::checker::Language;
use crate::config::{ArchitectureConfig, DependencyRule, Severity, component_of};
use crate::glob::matches_scope;
use crate::import_graph::{ImportEdge, ImportGraph};
use crate::language_profile::LanguageProfile;

/// A finding produced by a whole-repo architecture checker. Carries a file+line where
/// the underlying import graph could attribute one (e.g. the specific import statement
/// that closes a cycle), so output still fits the `{file}:{line}: {message}` convention
/// every other checker follows — `None` when a finding is graph-wide rather than tied
/// to one edge (not needed yet, but `ImportCycleChecker` always has an edge to point at).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchFinding {
    pub file: Option<PathBuf>,
    pub line: Option<usize>,
    pub message: String,
    /// Narrows this finding's effective severity below the enclosing `Check.severity` —
    /// e.g. a zero-match-component advisory must never render `[blocking]` just because
    /// the `Check` that surfaced it is. `None` means "use `Check.severity` as-is"; this
    /// field only ever narrows toward `Advisory`, never overrides a real violation's
    /// severity upward or downward. `#[serde(default)]` so an `ArchFinding` cached to
    /// `cache.json` before this field existed still deserializes (same additive-field
    /// precedent as `CheckResult.command`, `src/check.rs:26-32`).
    #[serde(default)]
    pub severity_override: Option<Severity>,
    /// Mechanical refactor that could resolve this finding, so an agent can follow up
    /// with the named MCP call. Advisory only — never affects severity or suppression.
    /// `#[serde(default)]` keeps pre-existing cached/serialized findings deserializable.
    #[serde(default)]
    pub operation: Option<AvailableOperation>,
    /// Other files the finding spans besides the anchor `file` (e.g. the other edges of an
    /// import cycle). Scope filtering keeps the finding when any of them is in scope.
    #[serde(default)]
    pub related_files: Vec<PathBuf>,
}

/// A refactor operation attached to an [`ArchFinding`] (docs/refactor-tools.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailableOperation {
    /// Stable identifier, e.g. `split_package`.
    pub name: String,
    /// The MCP call that plans this operation.
    pub mcp_call: String,
    pub feasible: bool,
    /// Why the operation is not feasible; empty when `feasible`.
    #[serde(default)]
    pub blocker: String,
}

pub trait ArchitectureChecker {
    fn name(&self) -> &str;
    /// `model` is the repo's `ArchModel` when the caller has already built one, `None`
    /// otherwise; every current import-graph checker ignores it (symbol-level checkers
    /// implement `ArchModelChecker` instead, which always receives the model).
    fn check(
        &self,
        graph: &ImportGraph,
        config: &ArchitectureConfig,
        model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding>;

    /// Whether dispatch should build and pass an `ArchModel`; a checker returning `true`
    /// must treat `None` as "no evidence" and report nothing.
    fn needs_model(&self) -> bool {
        false
    }

    /// Same meaning as `ArchModelChecker::needs_private_symbols`, consulted only when
    /// `needs_model` is `true`.
    fn needs_private_symbols(&self) -> bool {
        false
    }
}

pub fn registry() -> Vec<Box<dyn ArchitectureChecker>> {
    let mut checkers: Vec<Box<dyn ArchitectureChecker>> = vec![
        Box::new(ImportCycleChecker),
        Box::new(LayeringChecker),
        Box::new(CouplingChecker),
        Box::new(ComponentDependencyChecker),
        Box::new(PackageSizeChecker),
        Box::new(PackageSizeRustChecker),
        Box::new(crate::parameter_object::ParameterObjectChecker),
        Box::new(crate::parameter_object::ParameterObjectRustChecker),
    ];
    checkers.extend(
        PACKAGE_SIZE_LANG_CHECKERS
            .into_iter()
            .map(|c| Box::new(c) as Box<dyn ArchitectureChecker>),
    );
    checkers
}

pub fn lookup(name: &str) -> Option<Box<dyn ArchitectureChecker>> {
    registry().into_iter().find(|c| c.name() == name)
}

pub struct ImportCycleChecker;

impl ArchitectureChecker for ImportCycleChecker {
    fn name(&self) -> &str {
        "import-cycles"
    }

    fn check(
        &self,
        graph: &ImportGraph,
        _config: &ArchitectureConfig,
        model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        let cycles = find_cycles(graph);
        cycles
            .into_iter()
            .map(|cycle| {
                let edge = graph
                    .edges
                    .iter()
                    .filter(|e| e.from == cycle[0] && cycle.contains(&e.to))
                    .min_by_key(|e| is_test_file_edge(e));
                let mut path = cycle.clone();
                path.push(cycle[0].clone());
                let related_files = cycle_edge_files(graph, &cycle);
                ArchFinding {
                    related_files,
                    file: edge.map(|e| e.file.clone()),
                    line: edge.map(|e| e.line),
                    message: format!("[import-cycle] import cycle: {}", path.join(" -> ")),
                    severity_override: None,
                    operation: model.and_then(|m| cycle_operation(m, &cycle)),
                }
            })
            .collect()
    }
}

/// Files of every import edge inside the cycle's SCC, so scope filtering sees every location
/// it spans. SCC member order is not cycle order, so edges are matched by membership.
fn cycle_edge_files(graph: &ImportGraph, cycle: &[String]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = graph
        .edges
        .iter()
        .filter(|e| cycle.contains(&e.from) && cycle.contains(&e.to))
        .map(|e| e.file.clone())
        .collect();
    files.sort();
    files.dedup();
    files
}

/// `split_package` hint for the first cycle member that has a clean partition, with the
/// simulated feasibility; `None` when the model has nothing to propose.
fn cycle_operation(
    model: &crate::arch_model::ArchModel,
    cycle: &[String],
) -> Option<AvailableOperation> {
    cycle.iter().find_map(|package| {
        let partition = crate::refactor_split::auto_partition(model, package)?;
        let sim = crate::refactor_split::simulate_split(model, package, &partition);
        Some(AvailableOperation {
            name: "split_package".into(),
            mcp_call: crate::refactor_split::plan_call(package, &partition),
            feasible: sim.feasible && sim.violations_resolved > 0,
            blocker: if sim.feasible && sim.violations_resolved == 0 {
                "simulated split does not resolve the cycle".into()
            } else {
                sim.blocker
            },
        })
    })
}

/// Returns the index into `config.layers` of the layer `node`'s path belongs to, by
/// matching a layer name against any `/`- or `::`-separated segment of `node` exactly
/// (`::` is the Rust import-graph separator; Go/Java keys contain none). `None`
/// means `node` isn't part of the declared layering and is ignored by the checker —
/// e.g. third-party/vendored packages, or a project that hasn't finished migrating
/// every package into a named layer yet.
fn layer_of(node: &str, layers: &[String]) -> Option<usize> {
    let segments: Vec<&str> = node.split('/').flat_map(|s| s.split("::")).collect();
    layers
        .iter()
        .position(|layer| segments.contains(&layer.as_str()))
}

pub struct LayeringChecker;

impl ArchitectureChecker for LayeringChecker {
    fn name(&self) -> &str {
        "layering"
    }

    /// Flags an import edge that runs from a later-declared layer back into an
    /// earlier-declared one — e.g. `infra` importing `domain` when
    /// `config.layers == ["handlers", "domain", "infra"]`. Higher layers (earlier in
    /// the list) are expected to depend on lower ones; the reverse means a lower layer
    /// has taken on a dependency it shouldn't know about.
    fn check(
        &self,
        graph: &ImportGraph,
        config: &ArchitectureConfig,
        _model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        if config.layers.is_empty() {
            return Vec::new();
        }
        graph
            .edges
            .iter()
            .filter_map(|edge| {
                let from_layer = layer_of(&edge.from, &config.layers)?;
                let to_layer = layer_of(&edge.to, &config.layers)?;
                if to_layer < from_layer {
                    Some(ArchFinding {
                        related_files: Vec::new(),
                        file: Some(edge.file.clone()),
                        line: Some(edge.line),
                        message: format!(
                            "[layering] layering violation: {} (layer '{}') imports {} \
                             (layer '{}') — '{}' is declared as a lower layer than '{}'",
                            edge.from,
                            config.layers[from_layer],
                            edge.to,
                            config.layers[to_layer],
                            config.layers[from_layer],
                            config.layers[to_layer]
                        ),
                        severity_override: None,
                        operation: None,
                    })
                } else {
                    None
                }
            })
            .collect()
    }
}

/// Fan-out/fan-in beyond this many distinct packages is flagged by `coupling`. Fixed
/// for now, matching `LONG_FUNCTION_LINES`'s fixed-then-configurable precedent in
/// `src/rules.rs` — a per-project override can follow later if the default proves
/// noisy in practice.
const MAX_FAN_OUT: usize = 10;
const MAX_FAN_IN: usize = 10;

/// Per-node `(fan_out, fan_in)` — efferent coupling `Ce` (distinct packages this node
/// imports) and afferent coupling `Ca` (distinct packages that import this node) — counted
/// straight off a set of import edges. Takes a plain edge slice (rather than
/// `&ImportGraph`) so [`InstabilityChecker`] can reuse it from `ArchModel::import_edges`
/// too — the two checkers can't drift on what `Ca`/`Ce` mean.
pub fn fan_in_out(edges: &[ImportEdge]) -> HashMap<&str, (usize, usize)> {
    // `ImportEdge` is one per import statement, so several files in `from` importing `to`
    // yield several edges; coupling is package-level, so count each pair once.
    let pairs: HashSet<(&str, &str)> = edges
        .iter()
        .map(|edge| (edge.from.as_str(), edge.to.as_str()))
        .collect();
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for (from, to) in pairs {
        counts.entry(from).or_default().0 += 1;
        counts.entry(to).or_default().1 += 1;
    }
    counts
}

fn fan_out_findings(
    graph: &ImportGraph,
    counts: &HashMap<&str, (usize, usize)>,
) -> Vec<ArchFinding> {
    graph
        .nodes
        .iter()
        .filter_map(|node| {
            let out = counts.get(node.as_str()).map_or(0, |(out, _)| *out);
            if out > MAX_FAN_OUT {
                Some(ArchFinding {
                    related_files: Vec::new(),
                    file: None,
                    line: None,
                    message: format!(
                        "[coupling] {node} imports {out} distinct packages (over {MAX_FAN_OUT}) \
                         — consider splitting its responsibilities"
                    ),
                    severity_override: None,
                    operation: None,
                })
            } else {
                None
            }
        })
        .collect()
}

fn fan_in_findings(
    graph: &ImportGraph,
    counts: &HashMap<&str, (usize, usize)>,
) -> Vec<ArchFinding> {
    graph
        .nodes
        .iter()
        .filter_map(|node| {
            let in_count = counts
                .get(node.as_str())
                .map_or(0, |(_, in_count)| *in_count);
            if in_count > MAX_FAN_IN {
                Some(ArchFinding {
                    related_files: Vec::new(),
                    file: None,
                    line: None,
                    message: format!(
                        "[coupling] {node} is imported by {in_count} distinct packages \
                         (over {MAX_FAN_IN}) — changes to it have a wide blast radius"
                    ),
                    severity_override: None,
                    operation: None,
                })
            } else {
                None
            }
        })
        .collect()
}

pub struct CouplingChecker;

impl ArchitectureChecker for CouplingChecker {
    fn name(&self) -> &str {
        "coupling"
    }

    fn check(
        &self,
        graph: &ImportGraph,
        _config: &ArchitectureConfig,
        _model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        let counts = fan_in_out(&graph.edges);
        let mut findings = fan_out_findings(graph, &counts);
        findings.extend(fan_in_findings(graph, &counts));
        findings
    }
}

/// Aggregate Go line count per package beyond which `package-size` suggests splitting it
/// into sub-packages — set at roughly 4x [`crate::checkers::file_size`]'s single-file threshold,
/// since a package this large is usually several oversized files, not just one.
pub(crate) const MAX_PACKAGE_LINES: usize = 2000;

pub struct PackageSizeChecker;

impl ArchitectureChecker for PackageSizeChecker {
    fn name(&self) -> &str {
        "package-size"
    }

    /// Sums each Go package's line count across its files (from `graph.file_packages` and
    /// `graph.excluded_files`, so external `X_test` files still count toward `X`,
    /// filtered to `.go` — this check is Go-specific, unlike the other architecture
    /// checkers here) and flags any package whose total exceeds [`MAX_PACKAGE_LINES`].
    /// Unlike those other checkers, this one reads file contents directly: `ImportGraph`
    /// deliberately doesn't carry line counts (kept lean, per its own doc comment), so
    /// there's no other source for this data. Generated files (per
    /// [`crate::checkers::file_size::is_generated`]) are excluded from the sum for the same
    /// reason `go-file-size` skips them outright — machine output isn't a candidate for
    /// a human to split.
    fn check(
        &self,
        graph: &ImportGraph,
        _config: &ArchitectureConfig,
        _model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        oversized_packages(
            graph,
            |file| file.extension().and_then(|e| e.to_str()) == Some("go"),
            |_, _| false,
        )
        .into_iter()
        .map(|(pkg, lines)| ArchFinding {
            related_files: Vec::new(),
            file: None,
            line: None,
            message: format!(
                "[package-size] {pkg} totals {lines} lines across its files (over \
                 {MAX_PACKAGE_LINES}) — consider splitting it into sub-packages"
            ),
            severity_override: None,
            operation: None,
        })
        .collect()
    }
}

/// Packages over [`MAX_PACKAGE_LINES`] among the files `keep` accepts (minus those `skip` rejects
/// once read), with their line totals.
fn oversized_packages(
    graph: &ImportGraph,
    keep: impl Fn(&std::path::Path) -> bool,
    skip: impl Fn(&std::path::Path, &str) -> bool,
) -> Vec<(&str, usize)> {
    let mut totals: BTreeMap<&str, usize> = BTreeMap::new();
    for (file, pkg) in graph.file_packages.iter().chain(&graph.excluded_files) {
        if !keep(file) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(file) else {
            continue;
        };
        if crate::checkers::file_size::is_generated(&source) || skip(file, &source) {
            continue;
        }
        *totals.entry(pkg.as_str()).or_default() += source.lines().count();
    }
    totals
        .into_iter()
        .filter(|(_, lines)| *lines > MAX_PACKAGE_LINES)
        .collect()
}

/// Per-language siblings of [`PackageSizeChecker`] over the same import-graph package key
/// (JS/TS: directory; Python, Java, Kotlin: package), opt-in under their own names because
/// `go-package-size` is a default check pinned to `.go`.
pub struct PackageSizeLangChecker {
    name: &'static str,
    languages: &'static [Language],
}

pub const PACKAGE_SIZE_LANG_CHECKERS: [PackageSizeLangChecker; 5] = [
    PackageSizeLangChecker {
        name: "package-size-typescript",
        languages: &[Language::TypeScript, Language::Tsx],
    },
    PackageSizeLangChecker {
        name: "package-size-javascript",
        languages: &[Language::JavaScript],
    },
    PackageSizeLangChecker {
        name: "package-size-python",
        languages: &[Language::Python],
    },
    PackageSizeLangChecker {
        name: "package-size-java",
        languages: &[Language::Java],
    },
    PackageSizeLangChecker {
        name: "package-size-kotlin",
        languages: &[Language::Kotlin],
    },
];

fn is_ecmascript(lang: Language) -> bool {
    matches!(
        lang,
        Language::TypeScript | Language::Tsx | Language::JavaScript
    )
}

/// A `/*!` license-preserving comment opens the file, after an optional BOM and shebang line.
fn has_license_banner(source: &str) -> bool {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let source = if source.starts_with("#!") {
        source.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        source
    };
    source.starts_with("/*!")
}

impl ArchitectureChecker for PackageSizeLangChecker {
    fn name(&self) -> &str {
        self.name
    }

    fn check(
        &self,
        graph: &ImportGraph,
        _config: &ArchitectureConfig,
        _model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        oversized_packages(
            graph,
            |file| Language::for_path(file).is_some_and(|l| self.languages.contains(&l)),
            |file, source| {
                let rel = file.strip_prefix(&graph.root).unwrap_or(file);
                // Test trees and vendored bundles are not a package a maintainer would split.
                Language::for_path(file).is_some_and(|l| {
                    LanguageProfile::for_language(l).is_test_code_path(rel)
                        || (is_ecmascript(l) && has_license_banner(source))
                })
            },
        )
        .into_iter()
        .map(|(pkg, lines)| ArchFinding {
            related_files: Vec::new(),
            file: None,
            line: None,
            message: format!(
                "[{}] {pkg} totals {lines} lines across its files (over \
                 {MAX_PACKAGE_LINES}) — consider splitting it into sub-packages",
                self.name
            ),
            severity_override: None,
            operation: None,
        })
        .collect()
    }
}

const RUST_PACKAGE_SIZE: &str = "package-size-rust";

/// A Rust module directory is reported only above this many production lines. Rust crates keep
/// flat, multi-thousand-line directories as a matter of course (65 of 223 nushell directories,
/// 92 of 259 bevy directories exceed 2000), so the Go bar of 2000 flagged routine code; 6000 is
/// the top 7-20% of directories across the backtest corpus (docs/package-size-rust-false-positives.md).
const RUST_MAX_MODULE_LINES: usize = 6000;
/// A module needs at least this many files over `file-size`'s bar: the shape the Go check's
/// own threshold comment calls "several oversized files, not just one".
const RUST_MIN_OVERSIZED_FILES: usize = 3;
/// At or above this share of the module in one file, the problem is that file (`rust-file-size`
/// reports it), not the directory.
const RUST_MAX_LARGEST_SHARE_PERCENT: usize = 60;
/// A directory of at least this many files whose median file is under `RUST_REGISTRY_MEDIAN`
/// lines is a one-item-per-file registry (commands, DOM interfaces, ops), not a tangle.
const RUST_REGISTRY_MIN_FILES: usize = 12;
const RUST_REGISTRY_MEDIAN: usize = 300;

/// Rust sibling of [`PackageSizeChecker`]: the "package" is a module directory, the direct `.rs`
/// files of one directory inside a Cargo crate, plus the `foo.rs` that roots `foo/`. Test and
/// generated code is not counted. Only a sprawling module is reported: over
/// [`RUST_MAX_MODULE_LINES`], several oversized files, no file dominating, not a flat registry
/// of small files (docs/package-size-rust-false-positives.md). Findings are anchored to the
/// module's root file (else its largest file) so `scope` and `kibitzer:ignore` apply.
pub struct PackageSizeRustChecker;

impl ArchitectureChecker for PackageSizeRustChecker {
    fn name(&self) -> &str {
        RUST_PACKAGE_SIZE
    }

    fn check(
        &self,
        graph: &ImportGraph,
        _config: &ArchitectureConfig,
        _model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        rust_module_dirs(graph)
            .into_values()
            .filter(ModuleDir::is_sprawling)
            .map(|d| ArchFinding {
                related_files: Vec::new(),
                file: Some(d.anchor.clone()),
                line: Some(1),
                message: format!(
                    "[{RUST_PACKAGE_SIZE}] module `{}` totals {} non-test lines across {} files \
                     (largest {}; {} > {RUST_MAX_MODULE_LINES}); split it into submodules in their own \
                     directories (kibitzer explain {RUST_PACKAGE_SIZE})",
                    d.module, d.lines, d.files, d.largest(), d.lines
                ),
                severity_override: None,
                operation: None,
            })
            .collect()
    }
}

#[derive(Default)]
struct ModuleDir {
    module: String,
    lines: usize,
    files: usize,
    /// Production lines of each file, in discovery order.
    sizes: Vec<usize>,
    /// The module's root file, else its largest file: where `scope` and `kibitzer:ignore` apply.
    anchor: std::path::PathBuf,
    anchor_is_root: bool,
}

impl ModuleDir {
    fn largest(&self) -> usize {
        self.sizes.iter().copied().max().unwrap_or(0)
    }

    fn median(&self) -> usize {
        let mut sorted = self.sizes.clone();
        sorted.sort_unstable();
        sorted.get(sorted.len() / 2).copied().unwrap_or(0)
    }

    fn is_sprawling(&self) -> bool {
        let oversized = self
            .sizes
            .iter()
            .filter(|&&n| n > crate::checkers::file_size::MAX_FILE_LINES)
            .count();
        let registry =
            self.files >= RUST_REGISTRY_MIN_FILES && self.median() < RUST_REGISTRY_MEDIAN;
        self.lines > RUST_MAX_MODULE_LINES
            && oversized >= RUST_MIN_OVERSIZED_FILES
            && self.largest() * 100 < self.lines * RUST_MAX_LARGEST_SHARE_PERCENT
            && !registry
    }
}

/// Built from `graph.files`, not `file_packages`: many crates keep `lib.rs` beside `Cargo.toml`
/// with no `src/`, which the import graph leaves out.
fn rust_module_dirs(graph: &ImportGraph) -> BTreeMap<std::path::PathBuf, ModuleDir> {
    let mut test_modules = std::collections::BTreeSet::new();
    let mut sources: Vec<(&std::path::PathBuf, std::path::PathBuf, usize)> = graph
        .files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        .filter_map(|file| {
            let crate_dir =
                crate::import_graph::find_cargo_toml_upward(file.parent()?, &graph.root)?;
            // Repo-relative, so a support crate under `tests/` counts as test code too.
            let relative = file.strip_prefix(&graph.root).ok()?;
            let test_path = relative
                .file_name()
                .is_some_and(|n| n == "tests.rs" || n == "build.rs")
                || relative.components().any(|c| {
                    matches!(
                        c.as_os_str().to_str(),
                        Some("tests" | "benches" | "examples")
                    )
                });
            if test_path {
                return None;
            }
            let measured = production_lines(file)?;
            test_modules.extend(measured.test_modules);
            Some((file, crate_dir, measured.lines))
        })
        .collect();
    // `#[cfg(test)] mod helpers;` marks the file from its parent, not from inside.
    sources.retain(|(file, ..)| {
        !test_modules
            .iter()
            .any(|m| file.starts_with(m) || **file == m.with_extension("rs"))
    });
    let dirs: std::collections::BTreeSet<&std::path::Path> =
        sources.iter().filter_map(|(f, ..)| f.parent()).collect();

    let mut totals: BTreeMap<std::path::PathBuf, ModuleDir> = BTreeMap::new();
    for (file, crate_dir, lines) in &sources {
        let is_dir_root = matches!(
            file.file_stem().and_then(|s| s.to_str()),
            Some("mod" | "lib" | "main")
        );
        let own_dir = file.with_extension("");
        // `foo.rs` roots `foo/` when that directory holds modules, so both layouts measure alike.
        // Each `src/bin/x.rs` is its own binary crate.
        let is_bin = file.parent() == Some(&crate_dir.join("src/bin"));
        let roots_own_dir = is_bin || !is_dir_root && dirs.contains(own_dir.as_path());
        let dir = if roots_own_dir {
            own_dir
        } else {
            file.parent().map(Into::into).unwrap_or_default()
        };
        let entry = totals.entry(dir.clone()).or_insert_with(|| ModuleDir {
            module: module_name(crate_dir, &dir),
            ..ModuleDir::default()
        });
        entry.lines += lines;
        entry.files += 1;
        let is_root = is_dir_root || roots_own_dir;
        let better = if is_root {
            !entry.anchor_is_root
        } else {
            !entry.anchor_is_root && *lines > entry.largest()
        };
        if better || entry.anchor.as_os_str().is_empty() {
            entry.anchor = (*file).clone();
            entry.anchor_is_root = is_root;
        }
        entry.sizes.push(*lines);
    }
    totals
}

/// `crate::a::b` for the directory `<crate>/src/a/b` (or `<crate>/a/b` without `src/`).
fn module_name(crate_dir: &std::path::Path, dir: &std::path::Path) -> String {
    let relative = dir.strip_prefix(crate_dir).unwrap_or(dir);
    let relative = relative.strip_prefix("src").unwrap_or(relative);
    std::iter::once(crate::import_graph::rust_crate_key(crate_dir))
        .chain(
            relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()),
        )
        .collect::<Vec<_>>()
        .join("::")
}

struct Measured {
    lines: usize,
    /// Paths (no extension) of the out-of-line modules this file declares as test-only.
    test_modules: Vec<std::path::PathBuf>,
}

/// Lines of `file` outside `#[cfg(test)]`/`#[test]` items; `None` for unreadable, oversized or
/// generated files.
fn production_lines(file: &std::path::Path) -> Option<Measured> {
    let source = std::fs::read_to_string(file).ok()?;
    if crate::rust_syntax::is_generated_rust(&source)
        || crate::rust_syntax::exceeds_size_cap(&source)
    {
        return None;
    }
    let mut measured = Measured {
        lines: source.lines().count(),
        test_modules: Vec::new(),
    };
    let grammar = crate::checker::GrammarCache::new();
    let Ok(tree) = grammar.parse(crate::checker::Language::Rust, &source) else {
        return Some(measured);
    };
    let root = tree.root_node();
    let context = crate::rust_syntax::RustProdContext::new(root, source.as_bytes());
    if !context.is_production(root) {
        return None;
    }
    let children_dir = match file.file_stem().and_then(|s| s.to_str()) {
        Some("mod" | "lib" | "main") => file.parent()?.to_path_buf(),
        _ => file.with_extension(""),
    };
    crate::tree_walk::walk_preorder(root, &mut |node| {
        let item = matches!(node.kind(), "mod_item" | "function_item" | "impl_item");
        if !item || context.is_production(node) {
            return true;
        }
        let rows = node.end_position().row - node.start_position().row + 1;
        measured.lines = measured.lines.saturating_sub(rows);
        if node.kind() == "mod_item" && node.child_by_field_name("body").is_none() {
            let name = node.child_by_field_name("name");
            if let Some(name) = name.and_then(|n| n.utf8_text(source.as_bytes()).ok()) {
                measured.test_modules.push(children_dir.join(name));
            }
        }
        false
    });
    Some(measured)
}

/// Builds the `[component-deps]` violation message for an edge crossing from `from_comp`
/// into `to_comp`, given the `DependencyRule` declared for `from_comp` (`None` if no rule
/// references it at all). Returns `None` when the edge is allowed. Implements the
/// deny-wins / closed-world-allow-list / deny-by-default precedence from plan.md's Pattern
/// Decisions table:
/// - `to_comp` present in `deny_depend_on` → always a violation (deny wins), even if
///   `to_comp` is also present in `may_depend_on`.
/// - Otherwise, `may_depend_on: Some(list)` is a closed-world allow-list — `to_comp` not in
///   `list` is a violation.
/// - `may_depend_on: None` is open-world (deny-list-only, depguard-style) — allowed unless
///   caught by `deny_depend_on` above. (`may_depend_on`'s `None` vs. `Some(vec![])` distinction
///   isn't pinned by any Story 1.1.1 acceptance criterion; this reading matches Story
///   7.2.1/7.2.2's dogfooding examples, which rely on `may_depend_on: None` +
///   `deny_depend_on: [...]` to express a deny-list-only rule without enumerating every
///   allowed component.)
/// - No `DependencyRule` at all for `from_comp` → deny-by-default, always a violation.
fn component_dependency_finding(
    from_comp: &str,
    from_node: &str,
    to_comp: &str,
    to_node: &str,
    rule: Option<&DependencyRule>,
) -> Option<String> {
    let base = format!("[component-deps] {from_comp} ({from_node}) imports {to_comp} ({to_node})");
    match rule {
        None => Some(format!(
            "{base} — '{from_comp}' has no declared dependency rule (deny-by-default)"
        )),
        Some(rule) => {
            if rule.deny_depend_on.iter().any(|d| d == to_comp) {
                return Some(format!(
                    "{base} — '{from_comp}' may not depend on: {}",
                    rule.deny_depend_on.join(", ")
                ));
            }
            match &rule.may_depend_on {
                Some(allowed) => {
                    if allowed.iter().any(|a| a == to_comp) {
                        None
                    } else {
                        Some(format!(
                            "{base} — '{from_comp}' may depend on: {}",
                            allowed.join(", ")
                        ))
                    }
                }
                None => None,
            }
        }
    }
}

/// Returns an advisory `ArchFinding` when none of `declared` satisfies `is_matched` — a
/// declared component/rule glob that matches nothing in the current scan, surfaced so a
/// stale or typo'd pattern is noticed instead of silently never firing. `describe` renders
/// the subject of the message (e.g. `"component 'domain' (glob '**/domain')"`); `noun`
/// names what was searched for a match (e.g. `"nodes in the import graph"`,
/// `"declarations"`), so Phase 2/3's `ContentChecker`/`NamingChecker` can reuse this same
/// helper with their own wording (plan.md Story 1.1.3's shared-helper requirement).
/// `severity_override` is always `Some(Severity::Advisory)` — this never masquerades as a
/// blocking finding, regardless of the enclosing `Check.severity`.
pub(crate) fn zero_match_advisory<T>(
    declared: &[T],
    is_matched: impl Fn(&T) -> bool,
    describe: impl Fn(&T) -> String,
    noun: &str,
) -> Option<ArchFinding> {
    if declared.is_empty() || declared.iter().any(is_matched) {
        return None;
    }
    Some(ArchFinding {
        related_files: Vec::new(),
        file: None,
        line: None,
        message: format!(
            "[component] {} matched 0 {noun} — rules referencing it will never fire",
            describe(&declared[0])
        ),
        severity_override: Some(Severity::Advisory),
        operation: None,
    })
}

/// Arbitrary named-component allow/deny dependency rules — `component-deps`. Expresses
/// rules an ordered `layers` list can't (e.g. "services must not import `net/http`"),
/// registered alongside (not replacing) `ImportCycleChecker`/`LayeringChecker`/`CouplingChecker`.
/// `layers` continues to work unchanged via `ArchitectureConfig::effective_components()`/
/// `effective_dependency_rules()`, which desugar `layers` into this same `Component`/
/// `DependencyRule` shape — see the golden-regression tests below proving the two checkers
/// agree on every existing `LayeringChecker` fixture.
pub struct ComponentDependencyChecker;

impl ArchitectureChecker for ComponentDependencyChecker {
    fn name(&self) -> &str {
        "component-deps"
    }

    fn check(
        &self,
        graph: &ImportGraph,
        config: &ArchitectureConfig,
        _model: Option<&crate::arch_model::ArchModel>,
    ) -> Vec<ArchFinding> {
        let components = config.effective_components();
        let rules = config.effective_dependency_rules();

        let mut findings: Vec<ArchFinding> = graph
            .edges
            .iter()
            // Graph-membership guard (pre-mortem.md P1 #3(i)): an edge's endpoints must
            // themselves be real `graph.nodes` entries — not just strings a component glob
            // happens to textually match — before either side is resolved to a component.
            // Defense-in-depth: today's `build_go`/`build_js` already guarantee this by
            // construction, but a future language extractor shouldn't be trusted implicitly.
            .filter(|edge| graph.nodes.contains(&edge.from) && graph.nodes.contains(&edge.to))
            .filter_map(|edge| {
                let from_comp = component_of(&edge.from, &components)?;
                let to_comp = component_of(&edge.to, &components)?;
                if from_comp == to_comp {
                    return None;
                }
                let rule = rules.iter().find(|r| r.component == from_comp);
                let message =
                    component_dependency_finding(from_comp, &edge.from, to_comp, &edge.to, rule)?;
                Some(ArchFinding {
                    related_files: Vec::new(),
                    file: Some(edge.file.clone()),
                    line: Some(edge.line),
                    message,
                    severity_override: None,
                    operation: None,
                })
            })
            .collect();

        findings.extend(components.iter().filter_map(|component| {
            zero_match_advisory(
                std::slice::from_ref(component),
                |c| graph.nodes.iter().any(|n| matches_scope(n, &c.paths)),
                |c| format!("component '{}' (glob '{}')", c.name, c.paths.join(", ")),
                "nodes in the import graph",
            )
        }));

        findings
    }
}

/// Cyclic SCCs (Tarjan) of the import graph: components with >1 node or a self-edge.
/// Public so `src/mermaid.rs` can highlight cycle edges.
///
/// Go `_test.go` edges are checked per package: production edges first, then each
/// package `P` again with only `P`'s own test edges added.
pub fn find_cycles(graph: &ImportGraph) -> Vec<Vec<String>> {
    let mut cycles = cyclic_sccs(graph, &|e| !is_test_file_edge(e));

    // A package already in a production cycle is not re-checked: that cycle is itself a
    // compile error and is reported as-is.
    let in_cycle: HashSet<String> = cycles.iter().flatten().cloned().collect();
    let mut test_edges_by_pkg: BTreeMap<&str, Vec<&ImportEdge>> = BTreeMap::new();
    for e in graph.edges.iter().filter(|e| is_test_file_edge(e)) {
        test_edges_by_pkg.entry(&e.from).or_default().push(e);
    }
    let production = ReverseProduction::new(graph);
    let mut seen: HashSet<Vec<String>> = cycles.iter().map(|c| canonical(c)).collect();
    for (pkg, test_edges) in test_edges_by_pkg {
        if in_cycle.contains(pkg) || !production.any_reaches(pkg, &test_edges) {
            continue;
        }
        let with_own_tests = |e: &ImportEdge| !is_test_file_edge(e) || e.from == pkg;
        for scc in cyclic_sccs(graph, &with_own_tests) {
            if scc.iter().any(|m| m == pkg) && seen.insert(canonical(&scc)) {
                cycles.push(scc);
            }
        }
    }
    cycles
}

fn canonical(scc: &[String]) -> Vec<String> {
    let mut key = scc.to_vec();
    key.sort();
    key
}

/// The non-`_test.go` edges reversed and integer-indexed, built once so the per-package
/// prefilter in `find_cycles` stays cheap on large graphs (kubernetes: thousands of
/// packages with test edges).
struct ReverseProduction {
    index: HashMap<String, usize>,
    predecessors: Vec<Vec<usize>>,
}

impl ReverseProduction {
    fn new(graph: &ImportGraph) -> Self {
        let index: HashMap<String, usize> = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), i))
            .collect();
        let mut predecessors = vec![Vec::new(); index.len()];
        for e in graph.edges.iter().filter(|e| !is_test_file_edge(e)) {
            if let (Some(&from), Some(&to)) = (index.get(&e.from), index.get(&e.to)) {
                predecessors[to].push(from);
            }
        }
        Self {
            index,
            predecessors,
        }
    }

    /// True when some test edge's target reaches `pkg` over production edges, i.e. adding
    /// `pkg`'s own test edges closes a cycle through `pkg`.
    fn any_reaches(&self, pkg: &str, test_edges: &[&ImportEdge]) -> bool {
        let Some(&goal) = self.index.get(pkg) else {
            return false;
        };
        let targets: HashSet<usize> = test_edges
            .iter()
            .filter_map(|e| self.index.get(&e.to).copied())
            .collect();
        let mut seen = vec![false; self.predecessors.len()];
        let mut work = vec![goal];
        while let Some(node) = work.pop() {
            if std::mem::replace(&mut seen[node], true) {
                continue;
            }
            if targets.contains(&node) {
                return true;
            }
            work.extend(&self.predecessors[node]);
        }
        false
    }
}

/// Cyclic strongly connected components of the graph restricted to edges for which
/// `include` is true.
fn cyclic_sccs(graph: &ImportGraph, include: &dyn Fn(&ImportEdge) -> bool) -> Vec<Vec<String>> {
    struct Tarjan<'a> {
        graph: &'a ImportGraph,
        include: &'a dyn Fn(&ImportEdge) -> bool,
        index_counter: usize,
        stack: Vec<String>,
        on_stack: HashMap<String, bool>,
        indices: HashMap<String, usize>,
        lowlink: HashMap<String, usize>,
        sccs: Vec<Vec<String>>,
    }

    impl<'a> Tarjan<'a> {
        fn strongconnect(&mut self, node: &str) {
            self.indices.insert(node.to_string(), self.index_counter);
            self.lowlink.insert(node.to_string(), self.index_counter);
            self.index_counter += 1;
            self.stack.push(node.to_string());
            self.on_stack.insert(node.to_string(), true);

            for edge in self.graph.edges_from(node).filter(|e| (self.include)(e)) {
                let successor = edge.to.clone();
                if !self.indices.contains_key(&successor) {
                    self.strongconnect(&successor);
                    let successor_low = self.lowlink[&successor];
                    let node_low = self.lowlink[node];
                    self.lowlink
                        .insert(node.to_string(), node_low.min(successor_low));
                } else if *self.on_stack.get(&successor).unwrap_or(&false) {
                    let successor_index = self.indices[&successor];
                    let node_low = self.lowlink[node];
                    self.lowlink
                        .insert(node.to_string(), node_low.min(successor_index));
                }
            }

            if self.lowlink[node] == self.indices[node] {
                let mut component = Vec::new();
                loop {
                    let member = self.stack.pop().unwrap();
                    self.on_stack.insert(member.clone(), false);
                    let is_member_node = member == node;
                    component.push(member);
                    if is_member_node {
                        break;
                    }
                }
                self.sccs.push(component);
            }
        }
    }

    let mut tarjan = Tarjan {
        graph,
        include,
        index_counter: 0,
        stack: Vec::new(),
        on_stack: HashMap::new(),
        indices: HashMap::new(),
        lowlink: HashMap::new(),
        sccs: Vec::new(),
    };

    for node in &graph.nodes {
        if !tarjan.indices.contains_key(node) {
            tarjan.strongconnect(node);
        }
    }

    tarjan
        .sccs
        .into_iter()
        .filter(|scc| {
            scc.len() > 1
                || graph
                    .edges_from(&scc[0])
                    .any(|e| e.to == scc[0] && include(e))
        })
        .collect()
}

/// Go `_test.go` imports belong to a test build, not the production build. `_test.go`
/// edges from two different packages' test builds (e.g. `http` tests importing
/// `http/internal/test`, whose own tests import `http`) never compile together, so Go
/// accepts the combination; see `find_cycles` for how test builds are checked.
fn is_test_file_edge(edge: &ImportEdge) -> bool {
    LanguageProfile::for_language(Language::Go).is_test_path(&edge.file)
}

// ---------------------------------------------------------------------------------
// ArchModel-based checkers: unlike `ArchitectureChecker` (ImportGraph only), these need
// per-package symbol composition (interface vs. concrete type counts) that only
// `ArchModel` carries. Mirrors the `ArchitectureChecker`/`DeclarationChecker` dual-registry
// split in `check.rs::AnyArchitectureChecker` — a third checker "shape" for a third graph
// type, dispatched the same way.
// ---------------------------------------------------------------------------------

pub trait ArchModelChecker {
    fn name(&self) -> &str;
    fn check(
        &self,
        model: &crate::arch_model::ArchModel,
        config: &ArchitectureConfig,
    ) -> Vec<ArchFinding>;

    /// `build_arch_model_for_check` prunes unexported symbols by default, matching every
    /// existing `ArchModelChecker`'s exported-surface-only scope. Override to `true` for a
    /// checker whose subject is unexported symbols (e.g. `UnreferencedPrivateSymbolChecker`).
    fn needs_private_symbols(&self) -> bool {
        false
    }

    /// `check` for a caller that will drop findings anchored outside `in_scope` anyway, so a
    /// checker whose per-file work is costly can skip it. The default ignores the filter.
    fn check_in_scope(
        &self,
        model: &crate::arch_model::ArchModel,
        config: &ArchitectureConfig,
        _in_scope: &dyn Fn(&std::path::Path) -> bool,
    ) -> Vec<ArchFinding> {
        self.check(model, config)
    }
}

pub fn model_registry() -> Vec<Box<dyn ArchModelChecker>> {
    let mut checkers: Vec<Box<dyn ArchModelChecker>> = vec![
        Box::new(InstabilityChecker),
        Box::new(DipConcreteCouplingChecker),
        Box::new(LcomChecker),
        Box::new(crate::god_class::GodClassChecker),
        Box::new(crate::isp_fat_interface::IspFatInterfaceChecker),
        Box::new(crate::isp_fat_interface_rust::IspFatInterfaceRustChecker),
        Box::new(crate::unreferenced_symbols::UnreferencedPrivateSymbolChecker),
        Box::new(crate::single_call_site_delegation::SingleCallSiteDelegationChecker),
        Box::new(crate::single_call_site_delegation::SingleCallSiteDelegationRustChecker),
        Box::new(crate::middle_man::MiddleManChecker),
        Box::new(crate::middle_man::MiddleManRustChecker),
        Box::new(crate::encapsulate_variable::EncapsulateVariableChecker),
        Box::new(crate::remove_setting_method::RemoveSettingMethodChecker),
        Box::new(crate::remove_setting_method::RemoveSettingMethodRustChecker),
        Box::new(crate::feature_envy::FeatureEnvyChecker),
        Box::new(crate::rust_feature_envy::FeatureEnvyRustChecker),
        Box::new(crate::remove_subclass::RemoveSubclassChecker),
        Box::new(crate::extract_superclass::ExtractSuperclassChecker),
        Box::new(crate::extract_superclass::ExtractSuperclassRustChecker),
        Box::new(crate::collapse_hierarchy::CollapseHierarchyChecker),
        Box::new(crate::push_down_method::PushDownMethodChecker),
        Box::new(crate::push_down_field::PushDownFieldChecker),
        Box::new(crate::pull_up_method::PullUpMethodChecker),
        Box::new(crate::pull_up_method::PullUpMethodRustChecker),
        Box::new(crate::pull_up_constructor_body::PullUpConstructorBodyChecker),
        Box::new(crate::pull_up_field::PullUpFieldChecker),
        Box::new(crate::checkers::go_type_switch_clustering::TypeSwitchClusteringChecker),
        Box::new(crate::go_package_focus::GoPackageFocusChecker::default()),
    ];
    checkers.extend(crate::delegation_langs::lang_checkers());
    checkers.extend(
        crate::isp_fat_interface_lang::ISP_LANG_CHECKERS
            .into_iter()
            .map(|c| Box::new(c) as Box<dyn ArchModelChecker>),
    );
    checkers
}

pub fn lookup_model(name: &str) -> Option<Box<dyn ArchModelChecker>> {
    model_registry().into_iter().find(|c| c.name() == name)
}

/// 0.3/0.7 split each metric into thirds around Martin's I/A plot — no stronger literature
/// citation exists for these exact cutoffs than "comfortably inside vs. outside the zone,"
/// same status as `MAX_FAN_OUT`/`MAX_FAN_IN` above.
const STABLE_MAX: f64 = 0.3;
const UNSTABLE_MIN: f64 = 0.7;
const CONCRETE_MAX: f64 = 0.3;
const ABSTRACT_MIN: f64 = 0.7;

/// Martin's Instability metric: `I = Ce/(Ca+Ce)`, efferent over total coupling.
fn instability_of(fan_out: usize, fan_in: usize) -> f64 {
    fan_out as f64 / (fan_out + fan_in) as f64
}

/// Flags packages in Robert Martin's "zone of pain" (`I<=STABLE_MAX`, `A<=CONCRETE_MAX` —
/// stable+concrete, expensive to change) or "zone of uselessness" (`I>=UNSTABLE_MIN`,
/// `A>=ABSTRACT_MIN` — unstable+abstract, no real dependents). Skips packages with zero
/// import edges (no instability signal) or zero `Type`/`Interface` symbols (no abstractness
/// signal — see [`PackageNode::has_type_level_symbols`](crate::arch_model::PackageNode::has_type_level_symbols)).
pub struct InstabilityChecker;

impl ArchModelChecker for InstabilityChecker {
    fn name(&self) -> &str {
        "instability"
    }

    fn check(
        &self,
        model: &crate::arch_model::ArchModel,
        _config: &ArchitectureConfig,
    ) -> Vec<ArchFinding> {
        let counts = fan_in_out(&model.import_edges);
        model
            .packages
            .values()
            .filter_map(|pkg| instability_finding(pkg, &counts))
            .collect()
    }
}

fn instability_finding(
    pkg: &crate::arch_model::PackageNode,
    counts: &HashMap<&str, (usize, usize)>,
) -> Option<ArchFinding> {
    let (fan_out, fan_in) = *counts.get(pkg.path.as_str())?;
    if fan_out + fan_in == 0 || !pkg.has_type_level_symbols() {
        return None;
    }
    let instability = instability_of(fan_out, fan_in);
    let abstractness = pkg.abstractness();

    if instability <= STABLE_MAX && abstractness <= CONCRETE_MAX {
        return Some(ArchFinding {
            related_files: Vec::new(),
            file: None,
            line: None,
            message: format!(
                "[instability] {} is in the zone of pain (I={instability:.2}, A={abstractness:.2}): \
                 stable (many dependents) and concrete (no interfaces) — changes here are \
                 expensive and risky; consider extracting an interface other packages can \
                 depend on instead",
                pkg.path
            ),
            severity_override: None,
            operation: None,
        });
    }
    if instability >= UNSTABLE_MIN && abstractness >= ABSTRACT_MIN {
        return Some(ArchFinding {
            related_files: Vec::new(),
            file: None,
            line: None,
            message: format!(
                "[instability] {} is in the zone of uselessness (I={instability:.2}, \
                 A={abstractness:.2}): unstable and abstract — an interface/abstraction \
                 with essentially no dependents; consider inlining or removing it",
                pkg.path
            ),
            severity_override: None,
            operation: None,
        });
    }
    None
}

/// Package-level DIP proxy: flags an import edge from a stable package into a mostly-
/// concrete one. Package-granular, not symbol-granular — can miss a concrete import
/// reached past a sibling interface, and can over-flag a package that's mostly concrete
/// but exposes one widely-used interface. Treat findings as "worth a look," not proof.
pub struct DipConcreteCouplingChecker;

impl ArchModelChecker for DipConcreteCouplingChecker {
    fn name(&self) -> &str {
        "dip-concrete-coupling"
    }

    fn check(
        &self,
        model: &crate::arch_model::ArchModel,
        _config: &ArchitectureConfig,
    ) -> Vec<ArchFinding> {
        let counts = fan_in_out(&model.import_edges);
        // Distinct pairs here match `fan_in_out`'s Ce/Ca counting; kept separate for sorted output.
        let mut pairs: std::collections::BTreeSet<(&str, &str)> = std::collections::BTreeSet::new();
        for edge in &model.import_edges {
            pairs.insert((edge.from.as_str(), edge.to.as_str()));
        }

        pairs
            .into_iter()
            .filter_map(|(from, to)| dip_finding(model, &counts, from, to))
            .collect()
    }
}

fn dip_finding(
    model: &crate::arch_model::ArchModel,
    counts: &HashMap<&str, (usize, usize)>,
    from: &str,
    to: &str,
) -> Option<ArchFinding> {
    let (from_out, from_in) = *counts.get(from)?;
    if from_out + from_in == 0 {
        return None;
    }
    let from_instability = instability_of(from_out, from_in);
    if from_instability > STABLE_MAX {
        return None;
    }
    let to_pkg = model.package(to)?;
    if !to_pkg.has_type_level_symbols() {
        return None;
    }
    let to_abstractness = to_pkg.abstractness();
    if to_abstractness > CONCRETE_MAX {
        return None;
    }
    Some(ArchFinding {
        related_files: Vec::new(),
        file: None,
        line: None,
        message: format!(
            "[dip-concrete-coupling] {from} (stable, I={from_instability:.2}) imports {to} \
             (concrete, A={to_abstractness:.2}) directly — a stable package depending on a \
             concrete implementation is expensive to change if that implementation needs to \
             vary; consider depending on an interface instead"
        ),
        severity_override: None,
        operation: None,
    })
}

/// Minimum method count — after excluding state-independent methods, see
/// [`methods_with_own_signal`] — before a type is evaluated for LCOM4. A type with fewer
/// methods is too small for "should be split into N classes" to be actionable, even if its
/// components technically number more than one (e.g. two independent one-line getters).
/// No stronger literature citation than "too small to be worth splitting," same status as
/// `MAX_FAN_OUT`/`STABLE_MAX` above.
const LCOM_MIN_METHODS: usize = 4;

/// SRP proxy: LCOM4 — the number of connected components in the graph where a type's own
/// methods are nodes and an edge joins two methods that either share a field access (read
/// or write, from `ArchModel::field_accesses`, #39) or call each other. `LCOM4 == 1` means
/// every method participates in one cohesive cluster; `LCOM4 > 1` means the methods split
/// into that many mutually-disconnected groups — a deterministic proxy for "this type
/// bundles more than one responsibility" (the literature's God Class/Blob smell; this
/// checker is intentionally the single-metric slice of that, not the WMC/ATFD-combined
/// version PMD/iPlasma use) and a candidate input for Extract Class. Go-only: Rust is
/// not applicable (`docs/lcom-false-positives.md`). See [`lcom4_components`]'s doc for a known
/// false-positive ceiling on plain data holders.
pub struct LcomChecker;

impl ArchModelChecker for LcomChecker {
    fn name(&self) -> &str {
        "lcom"
    }

    fn check(
        &self,
        model: &crate::arch_model::ArchModel,
        _config: &ArchitectureConfig,
    ) -> Vec<ArchFinding> {
        model
            .packages
            .values()
            .flat_map(|pkg| lcom_findings_for_package(pkg, model))
            .collect()
    }
}

/// Groups a package's Go `Method` symbols by owning type name, keyed by the type's bare
/// name (not owner-qualified — `SymbolNode::parent` already stores it that way).
/// Non-`.go` methods are excluded entirely, not just left with an empty edge set: LCOM's
/// connectivity signal (`ArchModel::field_accesses`, and `call_edges` for the languages
/// `call_graph_supports` covers) doesn't exist at all for other languages, so a type with
/// zero call/field data would otherwise read as "maximally disconnected" — every method
/// its own component — when the true answer is "unknown," not "zero cohesion." See
/// `LcomChecker`'s doc comment.
pub(crate) fn methods_by_type(pkg: &crate::arch_model::PackageNode) -> BTreeMap<&str, Vec<&str>> {
    method_symbols_by_type_where(pkg, |sym| {
        sym.file.extension().is_some_and(|ext| ext == "go")
    })
    .into_iter()
    .map(|(ty, syms)| (ty, syms.into_iter().map(|s| s.id.as_str()).collect()))
    .collect()
}

/// Declaration lines of each type per file, to tell apart same-named classes nested in one file
/// (`A.Row`, `B.Row`), whose methods share both id and file.
pub(crate) struct TypeDeclLines<'a>(
    std::collections::HashMap<(&'a std::path::Path, &'a str), Vec<usize>>,
);

impl<'a> TypeDeclLines<'a> {
    pub(crate) fn new(pkg: &'a crate::arch_model::PackageNode) -> Self {
        let mut map: std::collections::HashMap<(&std::path::Path, &str), Vec<usize>> =
            std::collections::HashMap::new();
        for sym in &pkg.symbols {
            if sym.kind != crate::arch_model::SymbolKind::Method
                && sym.kind != crate::arch_model::SymbolKind::Function
            {
                map.entry((sym.file.as_path(), sym.id.as_str()))
                    .or_default()
                    .push(sym.line);
            }
        }
        Self(map)
    }

    /// Line of the closest declaration of `method`'s owner at or above it; 0 when none is found.
    pub(crate) fn owner_line(&self, method: &crate::arch_model::SymbolNode) -> usize {
        let Some((owner_id, _)) = method.id.rsplit_once('.') else {
            return 0;
        };
        self.0
            .get(&(method.file.as_path(), owner_id))
            .and_then(|lines| lines.iter().copied().filter(|&l| l <= method.line).max())
            .unwrap_or(0)
    }
}

/// A package's `Method` symbols grouped by owning type, with the per-symbol filter chosen by the
/// caller. Keeps the symbols (not ids): overloads share one id, so a per-id lookup would judge only
/// one of them.
pub(crate) fn method_symbols_by_type_where(
    pkg: &crate::arch_model::PackageNode,
    keep: impl Fn(&crate::arch_model::SymbolNode) -> bool,
) -> BTreeMap<&str, Vec<&crate::arch_model::SymbolNode>> {
    let mut map: BTreeMap<&str, Vec<&crate::arch_model::SymbolNode>> = BTreeMap::new();
    for sym in &pkg.symbols {
        if sym.kind == crate::arch_model::SymbolKind::Method
            && let Some(parent) = &sym.parent
            && keep(sym)
        {
            map.entry(parent.as_str()).or_default().push(sym);
        }
    }
    map
}

/// Filters `method_ids` (all belonging to one type) down to those with at least one
/// connectivity signal of their own — a field access, or a resolved call to/from another
/// method of the same type (`type_prefix`). A method with neither (a blank/`_`-receiver
/// marker-interface stub, or any named-but-unused receiver with the same property) touches
/// no state kibitzer can observe: excluding it from the LCOM4 graph, rather than counting
/// it as its own forced singleton component, is the standard treatment for pure/utility
/// methods in the cohesion-metric literature. The alternative — only excluding literally
/// blank (`_`) receivers — was rejected because a named-but-unused receiver has the exact
/// same "touches nothing" property; singling out the syntax rather than the behavior would
/// just move the false positive to `func (t T) OpenAPISchemaType() string { return "..." }`.
///
/// Confirmed as a real false positive backtesting against `kubernetes/kubernetes`:
/// `k8s.io/apiextensions-apiserver/pkg/apis/apiextensions/v1.JSON` (one field, `Raw
/// []byte`) was flagged `LCOM4=3` — its four real methods (`MarshalJSON`/`UnmarshalJSON`/
/// `MarshalCBOR`/`UnmarshalCBOR`) all touch `Raw` and correctly cluster into one component,
/// but two `OpenAPISchemaType()`/`OpenAPISchemaFormat()` marker-interface stubs (blank `_`
/// receiver, no field access, no calls) each counted as their own "unrelated
/// responsibility." That pattern — `String()`, `DeepCopyObject()`, marker-interface
/// stubs — is pervasive in real Go code, especially test/mock files satisfying an
/// interface by design.
fn methods_with_own_signal<'a>(
    method_ids: &[&'a str],
    model: &crate::arch_model::ArchModel,
    type_prefix: &str,
) -> Vec<&'a str> {
    method_ids
        .iter()
        .copied()
        .filter(|&id| {
            let has_field = model.field_accesses.iter().any(|a| a.from == id);
            let has_call = model.call_edges.iter().any(|e| {
                e.resolved
                    && e.from.starts_with(type_prefix)
                    && e.to.starts_with(type_prefix)
                    && (e.from == id || e.to == id)
            });
            has_field || has_call
        })
        .collect()
}

/// Unions every pair of methods (by index into `parent`) sharing a field access. Returns
/// whether kibitzer observed *any* field access for this type at all — `false` means zero
/// accesses total, not just zero shared ones (see `lcom4_components`'s doc comment).
fn union_shared_field_accesses(
    index: &HashMap<&str, usize>,
    model: &crate::arch_model::ArchModel,
    parent: &mut [usize],
) -> bool {
    let mut methods_by_field: HashMap<&str, Vec<usize>> = HashMap::new();
    for access in &model.field_accesses {
        if let Some(&i) = index.get(access.from.as_str()) {
            methods_by_field
                .entry(access.to.as_str())
                .or_default()
                .push(i);
        }
    }
    for members in methods_by_field.values() {
        for pair in members.windows(2) {
            crate::union_find::union(parent, pair[0], pair[1]);
        }
    }
    !methods_by_field.is_empty()
}

/// Unions every pair of methods joined by a resolved call edge within `type_prefix`.
/// Returns whether any such edge existed at all.
fn union_same_type_calls(
    index: &HashMap<&str, usize>,
    model: &crate::arch_model::ArchModel,
    type_prefix: &str,
    parent: &mut [usize],
) -> bool {
    let mut found = false;
    for edge in &model.call_edges {
        if !edge.resolved
            || !edge.from.starts_with(type_prefix)
            || !edge.to.starts_with(type_prefix)
        {
            continue;
        }
        if let (Some(&a), Some(&b)) = (index.get(edge.from.as_str()), index.get(edge.to.as_str())) {
            found = true;
            crate::union_find::union(parent, a, b);
        }
    }
    found
}

/// `method_ids` is expected to already be filtered by [`methods_with_own_signal`] — a
/// method with no connectivity signal of its own is excluded before it ever reaches here,
/// rather than being counted as a forced singleton component.
///
/// A type with zero connectivity signal at all — e.g. every `Method`'s receiver's
/// underlying Go type isn't a struct (`type Set[T comparable] map[T]struct{}`), so
/// `field_accesses` has zero entries — never reaches this function in the first place:
/// every one of its methods fails `methods_with_own_signal`'s per-method filter (no field
/// access, no same-type call), so `lcom_findings_for_package`'s `evaluated.len() <
/// LCOM_MIN_METHODS` gate returns early before calling here (see
/// `lcom_skips_a_type_with_zero_field_or_call_signal_at_all`, which is the real regression
/// test for that case). Once `method_ids` is non-empty, `has_field_signal`/
/// `has_call_signal` below are structurally guaranteed to include at least one — every
/// member of `method_ids` cleared the same own-signal filter, and both endpoints of the
/// field-access/call-edge entry that gave it that signal land in `index` together (a call
/// edge's `to` gets the identical signal as its `from`; a field access's `from` is by
/// construction the method that produced it). The `debug_assert!` below encodes that
/// invariant rather than silently trusting it — earlier code returned `Option<usize>` for
/// a case this function could never actually observe from its one call site, once
/// `methods_with_own_signal` existed (this was PR #84's deferred "whole-type vs
/// per-method zero-signal skip" ceiling — the granularity gap it described was already
/// closed by `methods_with_own_signal` itself; the dead `None` branch here just hadn't
/// been noticed and removed yet).
///
/// Known false-positive ceiling, confirmed backtesting against `k8s.io/apimachinery`: a
/// large struct with one independent getter/setter pair per field (`ObjectMeta`) reports a
/// high, technically-correct LCOM4 even though "split this up" is poor advice for a plain
/// data holder — treat a finding as "worth a second look," not proof, same convention as
/// `DipConcreteCouplingChecker`.
fn lcom4_components(
    method_ids: &[&str],
    model: &crate::arch_model::ArchModel,
    type_prefix: &str,
) -> usize {
    let index: HashMap<&str, usize> = method_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i))
        .collect();
    let mut parent: Vec<usize> = (0..method_ids.len()).collect();

    let has_field_signal = union_shared_field_accesses(&index, model, &mut parent);
    let has_call_signal = union_same_type_calls(&index, model, type_prefix, &mut parent);
    debug_assert!(
        method_ids.is_empty() || has_field_signal || has_call_signal,
        "every method_ids entry must have cleared methods_with_own_signal, which \
         guarantees at least one field-access or same-type call edge exists for this type"
    );

    (0..method_ids.len())
        .map(|i| crate::union_find::root(&mut parent, i))
        .collect::<std::collections::HashSet<_>>()
        .len()
}

fn lcom_findings_for_package(
    pkg: &crate::arch_model::PackageNode,
    model: &crate::arch_model::ArchModel,
) -> Vec<ArchFinding> {
    methods_by_type(pkg)
        .into_iter()
        .filter_map(|(type_name, ids)| {
            let type_prefix = format!("{}::{type_name}.", pkg.path);
            let evaluated = methods_with_own_signal(&ids, model, &type_prefix);
            if evaluated.len() < LCOM_MIN_METHODS {
                return None;
            }
            let components = lcom4_components(&evaluated, model, &type_prefix);
            if components <= 1 {
                return None;
            }
            Some(ArchFinding {
                related_files: Vec::new(),
                file: None,
                line: None,
                message: format!(
                    "[lcom] {}::{type_name} has LCOM4={components} across {} methods: they split \
                     into {components} disconnected groups (no shared field access or call between \
                     them) — likely bundles {components} unrelated responsibilities; consider \
                     Extract Class",
                    pkg.path,
                    evaluated.len()
                ),
                severity_override: None,
                operation: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Component;
    use crate::import_graph::ImportEdge;
    use std::path::PathBuf;

    #[test]
    fn is_test_file_edge_matches_the_legacy_body_on_every_edge_case_path() {
        let legacy = |p: &std::path::Path| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("_test.go"))
        };
        for p in crate::language_profile::edge_case_paths() {
            let e = ImportEdge {
                from: String::new(),
                to: String::new(),
                file: PathBuf::from(p),
                line: 1,
            };
            assert_eq!(is_test_file_edge(&e), legacy(&e.file), "{p:?}");
        }
    }

    fn edge(from: &str, to: &str) -> ImportEdge {
        ImportEdge {
            from: from.to_string(),
            to: to.to_string(),
            file: PathBuf::from(format!("{from}.go")),
            line: 1,
        }
    }

    fn edge_at(from: &str, to: &str, file: &str, line: usize) -> ImportEdge {
        ImportEdge {
            from: from.to_string(),
            to: to.to_string(),
            file: PathBuf::from(file),
            line,
        }
    }

    #[test]
    fn find_cycles_reports_self_import_from_own_test_file() {
        let mut g = ImportGraph::default();
        g.nodes.insert("a".to_string());
        g.edges.push(edge_at("a", "a", "a/a_test.go", 3));
        assert_eq!(find_cycles(&g), vec![vec!["a".to_string()]]);
    }

    #[test]
    fn find_cycles_does_not_recheck_package_already_in_production_cycle() {
        let mut g = ImportGraph::default();
        g.nodes.extend(["a", "b"].map(String::from));
        g.edges.push(edge_at("a", "b", "a/a.go", 1));
        g.edges.push(edge_at("b", "a", "b/b.go", 1));
        g.edges.push(edge_at("a", "b", "a/a_test.go", 2));
        assert_eq!(find_cycles(&g).len(), 1);
    }

    #[test]
    fn find_cycles_keeps_production_cycle_members_when_a_cycle_package_has_test_edges() {
        // Re-checking `a` with its test edge would yield {a, b, c}; the skip keeps {a, b}.
        let mut g = ImportGraph::default();
        g.nodes.extend(["a", "b", "c"].map(String::from));
        g.edges.push(edge_at("a", "b", "a/a.go", 1));
        g.edges.push(edge_at("b", "a", "b/b.go", 1));
        g.edges.push(edge_at("a", "c", "a/a_test.go", 2));
        g.edges.push(edge_at("c", "a", "c/c.go", 1));
        let cycles = find_cycles(&g);
        assert_eq!(cycles.len(), 1, "got: {cycles:?}");
        assert_eq!(canonical(&cycles[0]), vec!["a", "b"]);
    }

    #[test]
    fn find_cycles_reports_cycle_closed_only_by_one_packages_test_edge() {
        let mut g = ImportGraph::default();
        g.nodes.extend(["a", "b"].map(String::from));
        g.edges.push(edge_at("b", "a", "b/b.go", 1));
        g.edges.push(edge_at("a", "b", "a/a_test.go", 2));
        let cycles = find_cycles(&g);
        assert_eq!(cycles.len(), 1);
        let mut members = cycles[0].clone();
        members.sort();
        assert_eq!(members, vec!["a", "b"]);
    }

    #[test]
    fn fan_in_out_counts_distinct_package_pairs_when_two_files_import_same_package() {
        let edges = vec![
            edge_at("a", "b", "a/f1.go", 3),
            edge_at("a", "b", "a/f2.go", 4),
        ];
        let counts = fan_in_out(&edges);
        assert_eq!(counts["a"], (1, 0), "Ce(a) must be 1, not 2");
        assert_eq!(counts["b"], (0, 1), "Ca(b) must be 1, not 2");
    }

    #[test]
    fn fan_in_out_keeps_distinct_targets_separate() {
        let edges = vec![
            edge_at("a", "b", "a/f1.go", 3),
            edge_at("a", "c", "a/f1.go", 4),
        ];
        assert_eq!(fan_in_out(&edges)["a"], (2, 0));
    }

    #[test]
    fn multi_import_fixture_has_efferent_coupling_of_one() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("testdata/dogfood-architecture");
        let files: Vec<std::path::PathBuf> = ["a.go", "b.go"]
            .iter()
            .map(|f| root.join("multi_import").join(f))
            .chain([root.join("domain/domain.go"), root.join("infra/infra.go")])
            .collect();
        let graph = crate::import_graph::build(&root, &files).unwrap();
        assert_eq!(
            graph
                .edges
                .iter()
                .filter(|e| e.from.ends_with("multi_import"))
                .count(),
            2
        );
        let counts = fan_in_out(&graph.edges);
        let (_, (ce, _)) = counts
            .iter()
            .find(|(k, _)| k.ends_with("multi_import"))
            .unwrap();
        assert_eq!(*ce, 1, "two files importing domain are one package pair");
    }

    #[test]
    fn lookup_finds_import_cycles_checker() {
        assert!(lookup("import-cycles").is_some());
    }

    #[test]
    fn lookup_returns_none_for_unknown_name() {
        assert!(lookup("does-not-exist").is_none());
    }

    #[test]
    #[allow(non_snake_case)]
    fn import_cycle_should_ListEveryEdgeFile_When_CycleSpansFiles() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("a".to_string());
        graph.nodes.insert("b".to_string());
        graph.edges.push(edge("a", "b"));
        graph.edges.push(edge("b", "a"));

        let findings = ImportCycleChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(
            findings[0].related_files,
            vec![PathBuf::from("a.go"), PathBuf::from("b.go")]
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn import_cycle_should_ListEveryEdgeFile_When_CycleHasThreeNodes() {
        let mut graph = ImportGraph::default();
        graph.nodes.extend(["a", "b", "c"].map(String::from));
        graph.edges.push(edge("a", "b"));
        graph.edges.push(edge("b", "c"));
        graph.edges.push(edge("c", "a"));

        let findings = ImportCycleChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(
            findings[0].related_files,
            vec![
                PathBuf::from("a.go"),
                PathBuf::from("b.go"),
                PathBuf::from("c.go")
            ]
        );
    }

    #[test]
    fn detects_two_node_cycle() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("a".to_string());
        graph.nodes.insert("b".to_string());
        graph.edges.push(edge("a", "b"));
        graph.edges.push(edge("b", "a"));

        let findings = ImportCycleChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(findings.len(), 1);
        // Story 6.1.1: mandatory `[import-cycle]` bracket prefix.
        assert!(
            findings[0]
                .message
                .starts_with("[import-cycle] import cycle: ")
        );
        assert!(findings[0].message.contains("import cycle"));
    }

    #[test]
    fn acyclic_graph_has_no_findings() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("a".to_string());
        graph.nodes.insert("b".to_string());
        graph.nodes.insert("c".to_string());
        graph.edges.push(edge("a", "b"));
        graph.edges.push(edge("b", "c"));

        assert!(
            ImportCycleChecker
                .check(&graph, &ArchitectureConfig::default(), None)
                .is_empty()
        );
    }

    #[test]
    fn detects_three_node_cycle() {
        let mut graph = ImportGraph::default();
        for n in ["a", "b", "c"] {
            graph.nodes.insert(n.to_string());
        }
        graph.edges.push(edge("a", "b"));
        graph.edges.push(edge("b", "c"));
        graph.edges.push(edge("c", "a"));

        let findings = ImportCycleChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn lookup_finds_layering_and_coupling_checkers() {
        assert!(lookup("layering").is_some());
        assert!(lookup("coupling").is_some());
    }

    #[test]
    fn layering_flags_a_reverse_dependency() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/infra".to_string());
        graph.nodes.insert("app/domain".to_string());
        graph.edges.push(edge("app/infra", "app/domain"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        let findings = LayeringChecker.check(&graph, &config, None);

        assert_eq!(findings.len(), 1);
        // Story 6.1.1: mandatory `[layering]` bracket prefix.
        assert_eq!(
            findings[0].message,
            "[layering] layering violation: app/infra (layer 'infra') imports app/domain \
             (layer 'domain') — 'infra' is declared as a lower layer than 'domain'"
        );
    }

    #[test]
    fn layering_flags_a_reverse_dependency_when_rust_node_keys_use_double_colon() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app::db".to_string());
        graph.nodes.insert("app::ui".to_string());
        graph.edges.push(edge("app::db", "app::ui"));
        let config = ArchitectureConfig {
            layers: vec!["ui".to_string(), "db".to_string()],
            ..Default::default()
        };

        let findings = LayeringChecker.check(&graph, &config, None);

        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("app::db (layer 'db')"));
    }

    #[test]
    fn layer_of_is_unchanged_for_node_keys_without_double_colon() {
        let layers = vec!["domain".to_string(), "infra".to_string()];
        assert_eq!(layer_of("app/infra", &layers), Some(1));
        assert_eq!(layer_of("app/domain/x", &layers), Some(0));
        assert_eq!(layer_of("com.acme.infra", &layers), None);
        assert_eq!(layer_of("app/domain2", &layers), None);
    }

    #[test]
    fn layering_allows_a_forward_dependency() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/domain".to_string());
        graph.nodes.insert("app/infra".to_string());
        graph.edges.push(edge("app/domain", "app/infra"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        assert!(LayeringChecker.check(&graph, &config, None).is_empty());
    }

    #[test]
    fn layering_ignores_packages_outside_the_declared_layers() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/vendor/lib".to_string());
        graph.nodes.insert("app/other/lib".to_string());
        graph.edges.push(edge("app/vendor/lib", "app/other/lib"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        assert!(LayeringChecker.check(&graph, &config, None).is_empty());
    }

    #[test]
    fn layering_with_no_declared_layers_has_no_findings() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("a".to_string());
        graph.nodes.insert("b".to_string());
        graph.edges.push(edge("a", "b"));

        assert!(
            LayeringChecker
                .check(&graph, &ArchitectureConfig::default(), None)
                .is_empty()
        );
    }

    #[test]
    fn coupling_flags_high_fan_out() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("hub".to_string());
        for n in 0..(MAX_FAN_OUT + 1) {
            let dep = format!("dep{n}");
            graph.nodes.insert(dep.clone());
            graph.edges.push(edge("hub", &dep));
        }

        let findings = CouplingChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert!(
            findings
                .iter()
                .any(|f| f.message.contains("hub") && f.message.contains("imports"))
        );
    }

    #[test]
    fn coupling_flags_high_fan_in() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("core".to_string());
        for n in 0..(MAX_FAN_IN + 1) {
            let dep = format!("dep{n}");
            graph.nodes.insert(dep.clone());
            graph.edges.push(edge(&dep, "core"));
        }

        let findings = CouplingChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert!(
            findings
                .iter()
                .any(|f| f.message.contains("core") && f.message.contains("imported by"))
        );
    }

    #[test]
    fn coupling_below_threshold_has_no_findings() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("a".to_string());
        graph.nodes.insert("b".to_string());
        graph.edges.push(edge("a", "b"));

        assert!(
            CouplingChecker
                .check(&graph, &ArchitectureConfig::default(), None)
                .is_empty()
        );
    }

    // --- Story 1.1.1: ComponentDependencyChecker ---

    #[test]
    fn lookup_finds_component_deps_checker() {
        assert!(lookup("component-deps").is_some());
    }

    #[test]
    fn component_deps_flags_disallowed_edge() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("dogfood.example/app/domain".to_string());
        graph.nodes.insert("dogfood.example/app/infra".to_string());
        graph.edges.push(edge_at(
            "dogfood.example/app/domain",
            "dogfood.example/app/infra",
            "domain/domain.go",
            5,
        ));
        let config = ArchitectureConfig {
            components: vec![
                Component {
                    name: "domain".into(),
                    paths: vec!["**/domain".into()],
                },
                Component {
                    name: "infra".into(),
                    paths: vec!["**/infra".into()],
                },
            ],
            dependency_rules: vec![DependencyRule {
                component: "domain".into(),
                may_depend_on: Some(vec!["domain".into()]),
                deny_depend_on: vec![],
            }],
            ..Default::default()
        };

        let findings = ComponentDependencyChecker.check(&graph, &config, None);

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, Some(PathBuf::from("domain/domain.go")));
        assert_eq!(findings[0].line, Some(5));
        assert_eq!(
            findings[0].message,
            "[component-deps] domain (dogfood.example/app/domain) imports infra \
             (dogfood.example/app/infra) — 'domain' may depend on: domain"
        );
        assert_eq!(findings[0].severity_override, None);
    }

    #[test]
    fn component_deps_deny_wins_over_allow() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("dogfood.example/app/domain".to_string());
        graph.nodes.insert("dogfood.example/app/infra".to_string());
        graph.edges.push(edge_at(
            "dogfood.example/app/domain",
            "dogfood.example/app/infra",
            "domain/domain.go",
            5,
        ));
        let config = ArchitectureConfig {
            components: vec![
                Component {
                    name: "domain".into(),
                    paths: vec!["**/domain".into()],
                },
                Component {
                    name: "infra".into(),
                    paths: vec!["**/infra".into()],
                },
            ],
            dependency_rules: vec![DependencyRule {
                component: "domain".into(),
                may_depend_on: Some(vec!["infra".into()]),
                deny_depend_on: vec!["infra".into()],
            }],
            ..Default::default()
        };

        let findings = ComponentDependencyChecker.check(&graph, &config, None);

        // Deny wins even though "infra" also appears in `may_depend_on`.
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn component_deps_denies_by_default_with_no_rule() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("dogfood.example/app/domain".to_string());
        graph.nodes.insert("dogfood.example/app/infra".to_string());
        graph.edges.push(edge_at(
            "dogfood.example/app/domain",
            "dogfood.example/app/infra",
            "domain/domain.go",
            5,
        ));
        let config = ArchitectureConfig {
            components: vec![
                Component {
                    name: "domain".into(),
                    paths: vec!["**/domain".into()],
                },
                Component {
                    name: "infra".into(),
                    paths: vec!["**/infra".into()],
                },
            ],
            dependency_rules: vec![],
            ..Default::default()
        };

        let findings = ComponentDependencyChecker.check(&graph, &config, None);

        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn component_deps_ignores_same_component_edges() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("dogfood.example/app/domain".to_string());
        graph
            .nodes
            .insert("dogfood.example/app/domain/sub".to_string());
        graph.edges.push(edge_at(
            "dogfood.example/app/domain",
            "dogfood.example/app/domain/sub",
            "domain/domain.go",
            5,
        ));
        let config = ArchitectureConfig {
            components: vec![Component {
                name: "domain".into(),
                paths: vec!["**/domain".into(), "**/domain/**".into()],
            }],
            dependency_rules: vec![],
            ..Default::default()
        };

        // Both endpoints resolve to the same "domain" component regardless of any
        // declared rule.
        assert!(
            ComponentDependencyChecker
                .check(&graph, &config, None)
                .is_empty()
        );
    }

    #[test]
    fn component_deps_ignores_unmapped_nodes() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("dogfood.example/app/domain".to_string());
        graph.nodes.insert("fmt".to_string());
        graph.edges.push(edge_at(
            "dogfood.example/app/domain",
            "fmt",
            "domain/domain.go",
            5,
        ));
        let config = ArchitectureConfig {
            components: vec![Component {
                name: "domain".into(),
                paths: vec!["**/domain".into()],
            }],
            dependency_rules: vec![DependencyRule {
                component: "domain".into(),
                may_depend_on: Some(vec!["domain".into()]),
                deny_depend_on: vec![],
            }],
            ..Default::default()
        };

        assert!(
            ComponentDependencyChecker
                .check(&graph, &config, None)
                .is_empty()
        );
    }

    /// pre-mortem.md P1 #3(i): an edge's target must resolve to an actual `graph.nodes`
    /// entry, not just any string a component glob syntactically matches.
    #[test]
    fn component_deps_ignores_glob_matching_external_import_not_in_graph_nodes() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("dogfood.example/app/domain".to_string());
        // A real graph node the "infra" component's glob legitimately matches, so this
        // test isolates the graph-membership guard rather than confounding it with the
        // (correct, but separate) zero-match-component advisory from Story 1.1.3.
        graph
            .nodes
            .insert("dogfood.example/app/infra/client".to_string());
        graph.edges.push(edge_at(
            "dogfood.example/app/domain",
            "some-vendor/infra-client",
            "domain/domain.go",
            5,
        ));
        let config = ArchitectureConfig {
            components: vec![Component {
                name: "infra".into(),
                paths: vec!["**/infra/**".into()],
            }],
            dependency_rules: vec![DependencyRule {
                component: "domain".into(),
                may_depend_on: Some(vec!["domain".into()]),
                deny_depend_on: vec![],
            }],
            ..Default::default()
        };

        // "some-vendor/infra-client" textually matches "**/infra/**" but was never a
        // walked repo-local file (`build_go`/`build_js` would never have produced this
        // edge), so it must never resolve to a component or a violation.
        assert!(
            ComponentDependencyChecker
                .check(&graph, &config, None)
                .is_empty()
        );
    }

    // --- Story 1.1.2: `layers`-desugar golden regression tests ---

    /// Compares two checkers' findings by `(file, line)` only — message text differs by
    /// design (`[component-deps]` vs. `layering violation:`). Excludes
    /// `component-deps`-only zero-match-component advisories (Story 1.1.3), which have no
    /// `LayeringChecker` analog; this comparison is about violation-finding parity.
    fn assert_same_findings_by_location(layering: &[ArchFinding], component_deps: &[ArchFinding]) {
        let mut layering_locations: Vec<(Option<PathBuf>, Option<usize>)> =
            layering.iter().map(|f| (f.file.clone(), f.line)).collect();
        let mut component_deps_locations: Vec<(Option<PathBuf>, Option<usize>)> = component_deps
            .iter()
            .filter(|f| f.severity_override.is_none())
            .map(|f| (f.file.clone(), f.line))
            .collect();
        layering_locations.sort();
        component_deps_locations.sort();
        assert_eq!(
            layering_locations, component_deps_locations,
            "layering findings {layering:?} vs component-deps findings {component_deps:?}"
        );
    }

    #[test]
    fn layers_desugar_matches_layering_for_reverse_dependency() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/infra".to_string());
        graph.nodes.insert("app/domain".to_string());
        graph.edges.push(edge("app/infra", "app/domain"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        let layering_findings = LayeringChecker.check(&graph, &config, None);
        let component_deps_findings = ComponentDependencyChecker.check(&graph, &config, None);

        assert_eq!(layering_findings.len(), 1);
        assert_same_findings_by_location(&layering_findings, &component_deps_findings);
    }

    #[test]
    fn layers_desugar_matches_layering_for_forward_dependency() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/domain".to_string());
        graph.nodes.insert("app/infra".to_string());
        graph.edges.push(edge("app/domain", "app/infra"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        let layering_findings = LayeringChecker.check(&graph, &config, None);
        let component_deps_findings = ComponentDependencyChecker.check(&graph, &config, None);

        assert!(layering_findings.is_empty());
        assert_same_findings_by_location(&layering_findings, &component_deps_findings);
    }

    #[test]
    fn layers_desugar_matches_layering_ignoring_outside_packages() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/vendor/lib".to_string());
        graph.nodes.insert("app/other/lib".to_string());
        graph.edges.push(edge("app/vendor/lib", "app/other/lib"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        let layering_findings = LayeringChecker.check(&graph, &config, None);
        let component_deps_findings = ComponentDependencyChecker.check(&graph, &config, None);

        assert!(layering_findings.is_empty());
        assert_same_findings_by_location(&layering_findings, &component_deps_findings);
    }

    #[test]
    fn layers_desugar_matches_layering_with_no_declared_layers() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("a".to_string());
        graph.nodes.insert("b".to_string());
        graph.edges.push(edge("a", "b"));
        let config = ArchitectureConfig::default();

        let layering_findings = LayeringChecker.check(&graph, &config, None);
        let component_deps_findings = ComponentDependencyChecker.check(&graph, &config, None);

        assert!(layering_findings.is_empty());
        assert_same_findings_by_location(&layering_findings, &component_deps_findings);
    }

    #[test]
    fn layers_desugar_does_not_substring_match_segment_names() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/domain2".to_string());
        graph.nodes.insert("app/infra".to_string());
        graph.edges.push(edge("app/domain2", "app/infra"));
        let config = ArchitectureConfig {
            layers: vec!["domain".to_string(), "infra".to_string()],
            ..Default::default()
        };

        let layering_findings = LayeringChecker.check(&graph, &config, None);
        let component_deps_findings = ComponentDependencyChecker.check(&graph, &config, None);

        // "domain2" matches neither `layer_of()`'s exact-segment match nor the desugared
        // `**/domain`/`**/domain/**` globs (glob anchors on the full segment).
        assert!(layering_findings.is_empty());
        assert_same_findings_by_location(&layering_findings, &component_deps_findings);
    }

    // --- Story 1.1.3: zero-match component glob -> advisory finding ---

    #[test]
    fn component_deps_flags_zero_match_component_as_advisory_even_when_check_is_blocking() {
        let mut graph = ImportGraph::default();
        graph.nodes.insert("app/handlers".to_string());
        graph.nodes.insert("app/infra".to_string());
        let config = ArchitectureConfig {
            components: vec![Component {
                name: "domain".into(),
                paths: vec!["**/domain".into()],
            }],
            ..Default::default()
        };

        let findings = ComponentDependencyChecker.check(&graph, &config, None);

        let advisory = findings
            .iter()
            .find(|f| f.severity_override == Some(Severity::Advisory))
            .expect("zero-match advisory finding present");
        assert_eq!(advisory.file, None);
        assert_eq!(advisory.line, None);
        assert_eq!(
            advisory.message,
            "[component] component 'domain' (glob '**/domain') matched 0 nodes in the \
             import graph — rules referencing it will never fire"
        );
        // `severity_override` is unconditionally `Some(Advisory)` here — it never depends
        // on what severity an enclosing `Check` would use (`Blocking` or `Advisory`); the
        // `check()` signature carries no `Check`, so the actual "still renders `[advisory]`
        // under a blocking Check" wiring lives in mcp.rs/check.rs (Tasks 1.1.3b/c/f),
        // outside this file's scope.
    }

    #[test]
    fn zero_match_advisory_helper_ignores_matched_items() {
        let matched = vec!["a", "b"];
        assert_eq!(
            zero_match_advisory(&matched, |_| true, |s| s.to_string(), "things"),
            None
        );
    }

    #[test]
    fn zero_match_advisory_helper_ignores_empty_declared_list() {
        let declared: Vec<&str> = vec![];
        assert_eq!(
            zero_match_advisory(&declared, |_| false, |s| s.to_string(), "things"),
            None
        );
    }

    #[test]
    fn lookup_finds_package_size_checker() {
        assert!(lookup("package-size").is_some());
    }

    /// Unique per-test scratch dir: `PackageSizeChecker` reads real files off disk, so
    /// (unlike this module's other checkers, which only ever construct an `ImportGraph`
    /// by hand) its tests need actual files to point `graph.file_packages` at.
    struct TempDir {
        path: crate::test_dir::TestDir,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                crate::test_dir::TestDir::new(&format!("kibitzer-package-size-test-{name}-"));
            Self { path }
        }

        fn write(&self, rel_path: &str, lines: usize) -> PathBuf {
            let file = self.path.join(rel_path);
            std::fs::write(&file, "x\n".repeat(lines)).unwrap();
            file
        }
    }

    #[test]
    fn package_size_flags_a_package_over_the_threshold() {
        let dir = TempDir::new("over");
        let file = dir.write("a.go", MAX_PACKAGE_LINES + 1);

        let mut graph = ImportGraph::default();
        graph.nodes.insert("pkg".to_string());
        graph.file_packages.insert(file, "pkg".to_string());

        let findings = PackageSizeChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("pkg"));
        assert!(findings[0].message.contains("consider splitting"));
    }

    #[test]
    fn package_size_counts_external_test_files_excluded_from_the_graph() {
        let dir = TempDir::new("xtest");
        let file = dir.write("a.go", MAX_PACKAGE_LINES / 2 + 1);
        let xtest = dir.write("a_test.go", MAX_PACKAGE_LINES / 2 + 1);

        let mut graph = ImportGraph::default();
        graph.nodes.insert("pkg".to_string());
        graph.file_packages.insert(file, "pkg".to_string());
        graph.excluded_files.insert(xtest, "pkg".to_string());

        let findings = PackageSizeChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn package_size_sums_multiple_files_in_the_same_package() {
        let dir = TempDir::new("sum");
        let file_a = dir.write("a.go", MAX_PACKAGE_LINES / 2 + 1);
        let file_b = dir.write("b.go", MAX_PACKAGE_LINES / 2 + 1);

        let mut graph = ImportGraph::default();
        graph.nodes.insert("pkg".to_string());
        graph.file_packages.insert(file_a, "pkg".to_string());
        graph.file_packages.insert(file_b, "pkg".to_string());

        let findings = PackageSizeChecker.check(&graph, &ArchitectureConfig::default(), None);

        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn package_size_ignores_non_go_files() {
        let dir = TempDir::new("non-go");
        let file = dir.write("a.ts", MAX_PACKAGE_LINES + 1);

        let mut graph = ImportGraph::default();
        graph.nodes.insert("pkg".to_string());
        graph.file_packages.insert(file, "pkg".to_string());

        assert!(
            PackageSizeChecker
                .check(&graph, &ArchitectureConfig::default(), None)
                .is_empty()
        );
    }

    #[test]
    fn package_size_excludes_generated_files_from_the_sum() {
        let dir = TempDir::new("generated");
        let mut content = "// Code generated by protoc-gen-go. DO NOT EDIT.\n".to_string();
        content.push_str(&"x\n".repeat(MAX_PACKAGE_LINES + 1));
        let file = dir.path.join("a.go");
        std::fs::write(&file, &content).unwrap();

        let mut graph = ImportGraph::default();
        graph.nodes.insert("pkg".to_string());
        graph.file_packages.insert(file, "pkg".to_string());

        assert!(
            PackageSizeChecker
                .check(&graph, &ArchitectureConfig::default(), None)
                .is_empty()
        );
    }

    #[test]
    fn package_size_below_threshold_has_no_findings() {
        let dir = TempDir::new("under");
        let file = dir.write("a.go", MAX_PACKAGE_LINES);

        let mut graph = ImportGraph::default();
        graph.nodes.insert("pkg".to_string());
        graph.file_packages.insert(file, "pkg".to_string());

        assert!(
            PackageSizeChecker
                .check(&graph, &ArchitectureConfig::default(), None)
                .is_empty()
        );
    }

    fn model_package(
        path: &str,
        symbols: Vec<crate::arch_model::SymbolNode>,
    ) -> crate::arch_model::PackageNode {
        crate::arch_model::PackageNode {
            path: path.to_string(),
            files: vec![],
            symbols,
        }
    }

    fn model_symbol(
        name: &str,
        kind: crate::arch_model::SymbolKind,
    ) -> crate::arch_model::SymbolNode {
        crate::arch_model::SymbolNode {
            id: format!("{name}::{name}"),
            name: name.to_string(),
            kind,
            file: PathBuf::from(format!("{name}.go")),
            line: 1,
            exported: true,
            parent: None,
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

    fn model_of(
        packages: Vec<crate::arch_model::PackageNode>,
        import_edges: Vec<ImportEdge>,
    ) -> crate::arch_model::ArchModel {
        crate::arch_model::ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages: packages.into_iter().map(|p| (p.path.clone(), p)).collect(),
            import_edges,
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: crate::arch_model::PruningSummary::default(),
        }
    }

    #[test]
    fn lookup_model_finds_instability_checker() {
        assert!(lookup_model("instability").is_some());
        assert!(lookup_model("dip-concrete-coupling").is_some());
        assert!(lookup_model("does-not-exist").is_none());
    }

    #[test]
    fn instability_flags_zone_of_pain() {
        // "stable" has 10 dependents and 0 dependencies (I=0), and no interfaces (A=0).
        let stable = model_package(
            "stable",
            vec![model_symbol("Widget", crate::arch_model::SymbolKind::Type)],
        );
        let edges: Vec<ImportEdge> = (0..10)
            .map(|i| edge(&format!("dependent{i}"), "stable"))
            .collect();
        let model = model_of(vec![stable], edges);

        let findings = InstabilityChecker.check(&model, &ArchitectureConfig::default());

        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.starts_with("[instability]"));
        assert!(findings[0].message.contains("zone of pain"));
    }

    #[test]
    fn instability_flags_zone_of_uselessness() {
        // "unused_iface" has 10 dependencies and 0 dependents (I=1), all-interface (A=1).
        let unused = model_package(
            "unused_iface",
            vec![model_symbol(
                "Reader",
                crate::arch_model::SymbolKind::Interface,
            )],
        );
        let edges: Vec<ImportEdge> = (0..10)
            .map(|i| edge("unused_iface", &format!("dependency{i}")))
            .collect();
        let model = model_of(vec![unused], edges);

        let findings = InstabilityChecker.check(&model, &ArchitectureConfig::default());

        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("zone of uselessness"));
    }

    #[test]
    fn instability_skips_package_with_no_edges() {
        let isolated = model_package(
            "isolated",
            vec![model_symbol("Widget", crate::arch_model::SymbolKind::Type)],
        );
        let model = model_of(vec![isolated], vec![]);

        assert!(
            InstabilityChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn instability_does_not_flag_balanced_package() {
        // 5 dependents, 5 dependencies (I=0.5), half-interface (A=0.5) — neither zone.
        let balanced = model_package(
            "balanced",
            vec![
                model_symbol("Widget", crate::arch_model::SymbolKind::Type),
                model_symbol("Reader", crate::arch_model::SymbolKind::Interface),
            ],
        );
        let mut edges: Vec<ImportEdge> = (0..5)
            .map(|i| edge(&format!("dependent{i}"), "balanced"))
            .collect();
        edges.extend((0..5).map(|i| edge("balanced", &format!("dependency{i}"))));
        let model = model_of(vec![balanced], edges);

        assert!(
            InstabilityChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn dip_flags_stable_package_importing_concrete_package() {
        // "stable" has 10 dependents, 1 dependency (I≈0.09, stable) on "concrete", which
        // has no interfaces (A=0).
        let concrete = model_package(
            "concrete",
            vec![model_symbol("Impl", crate::arch_model::SymbolKind::Type)],
        );
        let stable = model_package("stable", vec![]);
        let mut edges: Vec<ImportEdge> = (0..10)
            .map(|i| edge(&format!("dependent{i}"), "stable"))
            .collect();
        edges.push(edge("stable", "concrete"));
        let model = model_of(vec![concrete, stable], edges);

        let findings = DipConcreteCouplingChecker.check(&model, &ArchitectureConfig::default());

        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.starts_with("[dip-concrete-coupling]"));
        assert!(findings[0].message.contains("stable"));
        assert!(findings[0].message.contains("concrete"));
    }

    #[test]
    fn dip_does_not_flag_stable_package_importing_an_interface_heavy_package() {
        let abstract_pkg = model_package(
            "iface_heavy",
            vec![model_symbol(
                "Reader",
                crate::arch_model::SymbolKind::Interface,
            )],
        );
        let stable = model_package("stable", vec![]);
        let mut edges: Vec<ImportEdge> = (0..10)
            .map(|i| edge(&format!("dependent{i}"), "stable"))
            .collect();
        edges.push(edge("stable", "iface_heavy"));
        let model = model_of(vec![abstract_pkg, stable], edges);

        assert!(
            DipConcreteCouplingChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn dip_does_not_flag_unstable_package_importing_concrete_package() {
        // "unstable" has 0 dependents, so I=1 — not stable, shouldn't be flagged even
        // though its dependency is fully concrete.
        let concrete = model_package(
            "concrete",
            vec![model_symbol("Impl", crate::arch_model::SymbolKind::Type)],
        );
        let unstable = model_package("unstable", vec![]);
        let edges = vec![edge("unstable", "concrete")];
        let model = model_of(vec![concrete, unstable], edges);

        assert!(
            DipConcreteCouplingChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    // --- LcomChecker (#38) ---

    fn lcom_method(pkg: &str, type_name: &str, method_name: &str) -> crate::arch_model::SymbolNode {
        crate::arch_model::SymbolNode {
            id: format!("{pkg}::{type_name}.{method_name}"),
            name: method_name.to_string(),
            kind: crate::arch_model::SymbolKind::Method,
            file: PathBuf::from(format!("{pkg}/{method_name}.go")),
            line: 1,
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

    fn lcom_field_access(
        from: &str,
        to: &str,
        access: crate::arch_model::AccessKind,
    ) -> crate::arch_model::FieldAccessEdge {
        crate::arch_model::FieldAccessEdge {
            from: from.to_string(),
            to: to.to_string(),
            access,
            file: PathBuf::from("f.go"),
            line: 1,
        }
    }

    fn lcom_call_edge(from: &str, to: &str) -> crate::arch_model::CallEdge {
        crate::arch_model::CallEdge {
            from: from.to_string(),
            to: to.to_string(),
            resolved: true,
            file: PathBuf::from("f.go"),
            line: 1,
            source: Default::default(),
            external: false,
        }
    }

    fn model_with_edges(
        packages: Vec<crate::arch_model::PackageNode>,
        call_edges: Vec<crate::arch_model::CallEdge>,
        field_accesses: Vec<crate::arch_model::FieldAccessEdge>,
    ) -> crate::arch_model::ArchModel {
        crate::arch_model::ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages: packages.into_iter().map(|p| (p.path.clone(), p)).collect(),
            import_edges: vec![],
            call_edges,
            field_accesses,
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: crate::arch_model::PruningSummary::default(),
        }
    }

    // --- methods_by_type's three exclusion filters (kind, parent, file extension) ---

    #[test]
    fn methods_by_type_excludes_a_non_method_symbol_even_with_a_parent_set() {
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "Real"),
                crate::arch_model::SymbolNode {
                    id: "pkg::T.NotAMethod".to_string(),
                    name: "NotAMethod".to_string(),
                    kind: crate::arch_model::SymbolKind::Function,
                    file: PathBuf::from("pkg/notamethod.go"),
                    line: 1,
                    exported: true,
                    parent: Some("T".to_string()),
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
                },
            ],
        );
        let ids = methods_by_type(&pkg);
        let t_ids = ids.get("T").expect("T has at least one method");
        assert!(!t_ids.contains(&"pkg::T.NotAMethod"), "got: {t_ids:?}");
        assert_eq!(t_ids, &vec!["pkg::T.Real"]);
    }

    #[test]
    fn methods_by_type_excludes_a_method_with_no_parent() {
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "Real"),
                crate::arch_model::SymbolNode {
                    id: "pkg::Orphan".to_string(),
                    name: "Orphan".to_string(),
                    kind: crate::arch_model::SymbolKind::Method,
                    file: PathBuf::from("pkg/orphan.go"),
                    line: 1,
                    exported: true,
                    parent: None,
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
                },
            ],
        );
        let ids = methods_by_type(&pkg);
        assert_eq!(ids.len(), 1, "got: {ids:?}");
        assert_eq!(ids.get("T"), Some(&vec!["pkg::T.Real"]));
    }

    #[test]
    fn methods_by_type_excludes_a_method_from_a_non_go_file() {
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "Real"),
                crate::arch_model::SymbolNode {
                    id: "pkg::T.FromRust".to_string(),
                    name: "FromRust".to_string(),
                    kind: crate::arch_model::SymbolKind::Method,
                    file: PathBuf::from("pkg/fromrust.rs"),
                    line: 1,
                    exported: true,
                    parent: Some("T".to_string()),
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
                },
            ],
        );
        let ids = methods_by_type(&pkg);
        let t_ids = ids.get("T").expect("T has at least one method");
        assert!(!t_ids.contains(&"pkg::T.FromRust"), "got: {t_ids:?}");
        assert_eq!(t_ids, &vec!["pkg::T.Real"]);
    }

    #[test]
    fn lcom_flags_a_type_whose_methods_split_into_two_disconnected_groups() {
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
            ],
        );
        // A/B share field X; C/D share field Y — two disconnected clusters.
        let field_accesses = vec![
            lcom_field_access("pkg::T.A", "pkg::T.X", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.B", "pkg::T.X", crate::arch_model::AccessKind::Write),
            lcom_field_access("pkg::T.C", "pkg::T.Y", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.D", "pkg::T.Y", crate::arch_model::AccessKind::Write),
        ];
        let model = model_with_edges(vec![pkg], vec![], field_accesses);

        let findings = LcomChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("[lcom]"));
        assert!(findings[0].message.contains("LCOM4=2"));
    }

    #[test]
    fn lcom_does_not_flag_a_cohesive_type() {
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
            ],
        );
        // Every method touches the same field X — one cohesive cluster.
        let field_accesses = ["A", "B", "C", "D"]
            .iter()
            .map(|m| {
                lcom_field_access(
                    &format!("pkg::T.{m}"),
                    "pkg::T.X",
                    crate::arch_model::AccessKind::Read,
                )
            })
            .collect();
        let model = model_with_edges(vec![pkg], vec![], field_accesses);

        assert!(
            LcomChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn lcom_skips_types_below_the_minimum_method_threshold() {
        // Only 2 methods, fully disconnected — would be LCOM4=2, but too small a type for
        // that to be actionable advice.
        let pkg = model_package(
            "pkg",
            vec![lcom_method("pkg", "T", "A"), lcom_method("pkg", "T", "B")],
        );
        let model = model_with_edges(vec![pkg], vec![], vec![]);

        assert!(
            LcomChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn lcom_skips_a_type_with_exactly_three_disconnected_methods() {
        // Boundary case for LCOM_MIN_METHODS (4): 3 fully-disconnected methods is one below
        // the threshold, so this must be skipped even though it would score LCOM4=3.
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
            ],
        );
        let field_accesses = vec![
            lcom_field_access("pkg::T.A", "pkg::T.X", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.B", "pkg::T.Y", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.C", "pkg::T.Z", crate::arch_model::AccessKind::Read),
        ];
        let model = model_with_edges(vec![pkg], vec![], field_accesses);

        assert!(
            LcomChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn lcom_flags_a_type_with_exactly_four_disconnected_methods() {
        // Boundary case for LCOM_MIN_METHODS (4): 4 fully-disconnected methods is exactly at
        // the threshold, so this must fire (LCOM4=4) — catches a `>` vs `>=` off-by-one.
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
            ],
        );
        let field_accesses = vec![
            lcom_field_access("pkg::T.A", "pkg::T.W", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.B", "pkg::T.X", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.C", "pkg::T.Y", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.D", "pkg::T.Z", crate::arch_model::AccessKind::Read),
        ];
        let model = model_with_edges(vec![pkg], vec![], field_accesses);

        let findings = LcomChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("LCOM4=4"), "got: {findings:?}");
    }

    #[test]
    fn lcom_counts_a_same_type_call_edge_as_cohesion() {
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
            ],
        );
        // No shared field access, but A calls B and C calls D — still two clusters, not
        // four isolated methods, since call edges also count toward cohesion.
        let call_edges = vec![
            lcom_call_edge("pkg::T.A", "pkg::T.B"),
            lcom_call_edge("pkg::T.C", "pkg::T.D"),
        ];
        let model = model_with_edges(vec![pkg], call_edges, vec![]);

        let findings = LcomChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("LCOM4=2"));
    }

    #[test]
    fn lcom_ignores_call_edges_to_a_different_type() {
        // A method's calls to a different type must never count toward its own type's
        // cohesion — the type-prefix filter in `lcom4_components` is load-bearing. Real
        // in-type field-access signal (A/B share X, C/D share Y) gives a baseline of 2
        // components; a cross-type call from A must not merge that with anything else.
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
            ],
        );
        let field_accesses = vec![
            lcom_field_access("pkg::T.A", "pkg::T.X", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.B", "pkg::T.X", crate::arch_model::AccessKind::Write),
            lcom_field_access("pkg::T.C", "pkg::T.Y", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.D", "pkg::T.Y", crate::arch_model::AccessKind::Write),
        ];
        let call_edges = vec![lcom_call_edge("pkg::T.A", "pkg::Other.Helper")];
        let model = model_with_edges(vec![pkg], call_edges, field_accesses);

        let findings = LcomChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("LCOM4=2"));
    }

    #[test]
    fn lcom_skips_a_type_with_zero_field_or_call_signal_at_all() {
        // Regression for a real false positive found backtesting against
        // k8s.io/apimachinery/pkg/util/sets: `type Byte map[byte]struct{}` has 16
        // independent methods that never produce a `recv.Field` selector (the receiver
        // itself is the map) — zero field_accesses and zero same-type call_edges, not
        // "16 disconnected components." Must be skipped entirely, not flagged as maximally
        // incohesive.
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "Byte", "Insert"),
                lcom_method("pkg", "Byte", "Delete"),
                lcom_method("pkg", "Byte", "Has"),
                lcom_method("pkg", "Byte", "List"),
            ],
        );
        let model = model_with_edges(vec![pkg], vec![], vec![]);

        assert!(
            LcomChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty()
        );
    }

    #[test]
    fn lcom_excludes_a_marker_interface_stub_with_no_field_access_or_calls() {
        // Regression for a real false positive backtesting against kubernetes/kubernetes:
        // apiextensions/v1.JSON (one field, four real marshal methods that all correctly
        // cluster into one component) was flagged LCOM4=3 solely because two blank-`_`-
        // receiver OpenAPISchema*() marker-interface stubs each counted as their own
        // forced singleton component. A method with no field access and no same-type call
        // must be excluded from the graph entirely, not treated as evidence of a second
        // responsibility.
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
                lcom_method("pkg", "T", "Marker"),
            ],
        );
        // A/B/C/D all touch the same field X — one cohesive cluster. Marker touches
        // nothing and calls nothing (the OpenAPISchemaType()-style stub shape).
        let field_accesses = ["A", "B", "C", "D"]
            .iter()
            .map(|m| {
                lcom_field_access(
                    &format!("pkg::T.{m}"),
                    "pkg::T.X",
                    crate::arch_model::AccessKind::Read,
                )
            })
            .collect();
        let model = model_with_edges(vec![pkg], vec![], field_accesses);

        assert!(
            LcomChecker
                .check(&model, &ArchitectureConfig::default())
                .is_empty(),
            "a state-independent marker method must not count as a forced singleton component"
        );
    }

    #[test]
    fn lcom_still_flags_a_genuine_split_alongside_an_excluded_marker_stub() {
        // Companion to the regression above: excluding a signal-free marker method must not
        // also hide a real disconnection among the methods that do have signal.
        let pkg = model_package(
            "pkg",
            vec![
                lcom_method("pkg", "T", "A"),
                lcom_method("pkg", "T", "B"),
                lcom_method("pkg", "T", "C"),
                lcom_method("pkg", "T", "D"),
                lcom_method("pkg", "T", "Marker"),
            ],
        );
        // A/B share field X; C/D share field Y — two disconnected real clusters, plus the
        // signal-free Marker method (excluded, not a third component).
        let field_accesses = vec![
            lcom_field_access("pkg::T.A", "pkg::T.X", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.B", "pkg::T.X", crate::arch_model::AccessKind::Write),
            lcom_field_access("pkg::T.C", "pkg::T.Y", crate::arch_model::AccessKind::Read),
            lcom_field_access("pkg::T.D", "pkg::T.Y", crate::arch_model::AccessKind::Write),
        ];
        let model = model_with_edges(vec![pkg], vec![], field_accesses);

        let findings = LcomChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(
            findings[0].message.contains("LCOM4=2"),
            "got: {}",
            findings[0].message
        );
        assert!(
            findings[0].message.contains("across 4 methods"),
            "Marker should not be counted in the evaluated total: {}",
            findings[0].message
        );
    }

    fn rust_decl_findings(
        src: &str,
        config: &crate::config::ArchitectureConfig,
        name: &str,
    ) -> Vec<ArchFinding> {
        let repo = crate::test_support::TempRepo::new("rust-decl-rules", &[("src/lib.rs", src)]);
        repo.run_registry_entry(name, config).unwrap()
    }

    fn src_component_config() -> crate::config::ArchitectureConfig {
        crate::config::ArchitectureConfig {
            components: vec![Component {
                name: "core".to_string(),
                paths: vec!["src/**".to_string()],
            }],
            naming_rules: vec![crate::config::NamingRule {
                component: "core".to_string(),
                kind: "struct".to_string(),
                pattern: ".*(Repository|Client)$".to_string(),
            }],
            ..Default::default()
        }
    }

    #[test]
    #[allow(non_snake_case)]
    fn naming_rules_should_FlagCacheManager_When_SuffixManagerForbiddenInRust() {
        let config = src_component_config();
        let found = rust_decl_findings("pub struct CacheManager;\n", &config, "naming-rules");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("CacheManager"));

        let skipped = "macro_rules! m { ($n:ident) => { pub struct $n; } }\nm!(FooManager);\n\
                       #[cfg(test)]\nstruct BarManager;\n";
        let found = rust_decl_findings(skipped, &config, "naming-rules");
        assert!(found.iter().all(|f| f.file.is_none()), "{found:?}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn content_rules_should_FlagStruct_When_OnlyInterfacesAllowedInRust() {
        let mut config = src_component_config();
        config.naming_rules.clear();
        config.content_rules = vec![crate::config::ContentRule {
            component: "core".to_string(),
            allowed_kinds: vec!["interface".to_string()],
        }];
        let found = rust_decl_findings("trait Ok {}\nstruct Bad;\n", &config, "content-rules");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("Bad"));
    }
}

#[cfg(test)]
mod operation_field_tests {
    use super::*;

    #[test]
    fn operation_round_trips_through_serde_json() {
        let f = ArchFinding {
            related_files: Vec::new(),
            file: None,
            line: Some(3),
            message: "m".into(),
            severity_override: None,
            operation: Some(AvailableOperation {
                name: "split_package".into(),
                mcp_call: "plan_split_refactor({})".into(),
                feasible: false,
                blocker: "why".into(),
            }),
        };
        let back: ArchFinding = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back, f);
    }

    #[test]
    fn old_json_without_operation_deserializes() {
        let f: ArchFinding = serde_json::from_str(
            r#"{"file":null,"line":null,"message":"m","severity_override":null}"#,
        )
        .unwrap();
        assert_eq!(f.operation, None);
    }
}

#[cfg(test)]
mod package_size_rust_tests {
    use super::*;
    use crate::test_support::TempRepo;

    const CARGO: (&str, &str) = ("Cargo.toml", "[package]\nname = \"app\"\n");

    fn findings(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        let repo = TempRepo::new("package-size-rust", files);
        repo.run_registry_entry(RUST_PACKAGE_SIZE, &ArchitectureConfig::default())
            .unwrap()
    }

    fn run(files: &[(&str, &str)]) -> Vec<String> {
        findings(files).into_iter().map(|f| f.message).collect()
    }

    fn lines(n: usize) -> String {
        "pub struct S;\n".repeat(n)
    }

    /// One module directory `src/big/` holding a `f{i}.rs` of each size, behind `mod big;`.
    fn module_of(sizes: &[usize]) -> Vec<(String, String)> {
        let mut files = vec![
            (
                "Cargo.toml".to_string(),
                "[package]\nname = \"app\"\n".to_string(),
            ),
            ("src/lib.rs".to_string(), "mod big;\n".to_string()),
        ];
        files.extend(
            sizes
                .iter()
                .enumerate()
                .map(|(i, n)| (format!("src/big/f{i}.rs"), lines(*n))),
        );
        files
    }

    fn run_module(sizes: &[usize]) -> Vec<String> {
        let owned = module_of(sizes);
        let files: Vec<(&str, &str)> = owned
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        run(&files)
    }

    #[test]
    fn flags_a_module_of_several_oversized_files_over_the_threshold() {
        let found = run_module(&[1600, 1600, 1600, 1600]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("module `app::big`"), "{found:?}");
        assert!(found[0].contains("6400 non-test lines"), "{found:?}");
        assert!(found[0].contains("across 4 files"), "{found:?}");
        assert!(found[0].contains("largest 1600; 6400 > 6000"), "{found:?}");
    }

    #[test]
    fn the_threshold_is_strictly_over_6000_lines() {
        assert!(run_module(&[2000, 2000, 2000]).is_empty());
        assert_eq!(run_module(&[2000, 2000, 2001]).len(), 1);
    }

    #[test]
    fn needs_three_files_over_the_file_size_bar() {
        // Two oversized files: a big pair is not "several oversized files".
        assert!(run_module(&[2000, 2000, 500, 500, 500, 500, 100]).is_empty());
        // Exactly 500 lines is not oversized; 501 is.
        assert!(run_module(&[2000, 2000, 500, 500, 500, 500, 500]).is_empty());
        assert_eq!(run_module(&[2000, 2000, 501, 500, 500, 500, 100]).len(), 1);
    }

    #[test]
    fn a_dominant_file_is_left_to_rust_file_size() {
        // 3660 of 6100 is exactly 60%: the file is the problem, not the directory.
        assert!(run_module(&[3660, 800, 800, 840]).is_empty());
        assert_eq!(run_module(&[3650, 800, 800, 850]).len(), 1);
        assert!(run_module(&[5000, 700, 700, 700]).is_empty());
    }

    #[test]
    fn a_flat_registry_of_small_files_is_not_a_tangle() {
        // 12 files, median 200: one item per file (commands, DOM interfaces, ops).
        let mut registry = vec![1500, 1500, 1500];
        registry.extend([200; 9]);
        assert!(run_module(&registry).is_empty());
        // One file fewer is under the registry size.
        registry.pop();
        assert_eq!(registry.len(), 11);
        assert_eq!(run_module(&registry).len(), 1);
        // A median of exactly 300 is not a registry.
        let mut mid = vec![1500, 1500, 1500];
        mid.extend([300; 9]);
        assert_eq!(run_module(&mid).len(), 1);
    }

    #[test]
    fn counts_the_sibling_root_file_with_its_directory() {
        let big = lines(1700);
        let found = findings(&[
            CARGO,
            ("src/big.rs", &big),
            ("src/big/a.rs", &big),
            ("src/big/b.rs", &big),
            ("src/big/c.rs", &big),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("module `app::big` totals 6800"));
        assert!(found[0].file.as_ref().unwrap().ends_with("src/big.rs"));
    }

    #[test]
    fn measures_a_crate_without_a_src_directory() {
        let big = lines(1600);
        let found = run(&[
            CARGO,
            ("lib.rs", &big),
            ("a.rs", &big),
            ("b.rs", &big),
            ("c.rs", &big),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("module `app` totals 6400"), "{found:?}");
    }

    #[test]
    fn anchors_the_finding_at_line_one_of_the_root_file_else_the_largest() {
        let big = lines(1600);
        let with_root = findings(&[
            CARGO,
            ("src/lib.rs", "mod big;\n"),
            ("src/big/a.rs", &lines(1700)),
            ("src/big/mod.rs", &big),
            ("src/big/b.rs", &big),
            ("src/big/c.rs", &big),
        ]);
        let anchor = with_root[0].file.as_ref().unwrap();
        assert!(anchor.ends_with("src/big/mod.rs"), "{anchor:?}");
        assert_eq!(with_root[0].line, Some(1));

        let without_root = findings(&[
            CARGO,
            ("src/lib.rs", "mod big;\n"),
            ("src/big/a.rs", &big),
            ("src/big/b.rs", &lines(1700)),
            ("src/big/c.rs", &big),
            ("src/big/d.rs", &big),
        ]);
        let anchor = without_root[0].file.as_ref().unwrap();
        assert!(anchor.ends_with("src/big/b.rs"), "{anchor:?}");
    }

    #[test]
    fn flags_a_binary_target_and_a_workspace_member_separately() {
        let big = lines(1600);
        let found = run(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n"),
            ("a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("a/src/main.rs", &big),
            ("a/src/x.rs", &big),
            ("a/src/y.rs", &big),
            ("a/src/z.rs", &big),
            ("b/Cargo.toml", "[package]\nname = \"b\"\n"),
            ("b/src/lib.rs", &big),
            ("b/src/u.rs", &big),
            ("b/src/v.rs", &big),
            ("b/src/w.rs", &big),
        ]);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().any(|m| m.contains("module `a` totals 6400")));
        assert!(found.iter().any(|m| m.contains("module `b` totals 6400")));
    }

    #[test]
    fn a_src_bin_file_is_its_own_module_not_part_of_the_library() {
        let big = lines(1600);
        let found = run(&[
            CARGO,
            ("src/lib.rs", &big),
            ("src/a.rs", &big),
            ("src/b.rs", &big),
            ("src/bin/tool.rs", &big),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn test_generated_and_child_directory_lines_do_not_count() {
        let inline_tests = format!(
            "{}#[cfg(test)]\nmod tests {{\n{}}}\n",
            lines(1400),
            lines(2000)
        );
        let generated = format!("// @generated\n{}", lines(3000));
        let big = lines(1500);
        // Production code is 4 x 1400 = 5600, under the bar; each excluded item would push it over.
        let found = run(&[
            CARGO,
            ("src/lib.rs", "#[cfg(test)]\nmod testutil;\n"),
            ("src/a.rs", &inline_tests),
            ("src/b.rs", &lines(1400)),
            ("src/c.rs", &lines(1400)),
            ("src/d.rs", &lines(1400)),
            ("src/gen.rs", &generated),
            ("src/tests.rs", &big),
            ("src/testutil.rs", &big),
            ("src/sub/e.rs", &big),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn test_trees_benches_examples_and_build_scripts_never_count() {
        let big = lines(3000);
        let found = run(&[
            CARGO,
            ("src/lib.rs", "pub fn f() {}\n"),
            ("tests/a.rs", &big),
            ("tests/b.rs", &big),
            ("tests/c.rs", &big),
            ("benches/b.rs", &big),
            ("examples/e.rs", &big),
            ("build.rs", &big),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_crate_split_into_small_modules_is_quiet() {
        let mut files = vec![CARGO, ("src/lib.rs", "pub mod m0;\n")];
        let body = lines(900);
        let paths: Vec<String> = (0..10).map(|i| format!("src/m{i}/leaf.rs")).collect();
        files.extend(paths.iter().map(|p| (p.as_str(), body.as_str())));
        let found = run(&files);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_feature_gated_module_is_still_measured() {
        let big = lines(1600);
        let found = run(&[
            CARGO,
            ("src/lib.rs", "#[cfg(feature = \"x\")]\nmod god;\n"),
            ("src/god/a.rs", &big),
            ("src/god/b.rs", &big),
            ("src/god/c.rs", &big),
            ("src/god/d.rs", &big),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
    }
}

#[cfg(test)]
mod package_size_lang_tests {
    use super::*;
    use crate::test_support::TempRepo;

    /// `(name, extension, package header, comment prefix, directory)` per language.
    const LANGS: [(&str, &str, &str, &str, &str); 5] = [
        ("package-size-typescript", "ts", "", "//", "src/big"),
        ("package-size-javascript", "js", "", "//", "src/big"),
        ("package-size-python", "py", "", "#", "big"),
        ("package-size-java", "java", "package big;\n", "//", "big"),
        ("package-size-kotlin", "kt", "package big\n", "//", "big"),
    ];

    fn body(header: &str, comment: &str, lines: usize) -> String {
        format!("{header}{}", format!("{comment}\n").repeat(lines))
    }

    /// One package `big` with a file of each size (package header line counted in the size).
    fn package(lang: usize, sizes: &[usize]) -> Vec<(String, String)> {
        let (_, ext, header, comment, dir) = LANGS[lang];
        let mut files = Vec::new();
        if ext == "py" {
            files.push((format!("{dir}/__init__.py"), String::new()));
        }
        for (i, n) in sizes.iter().enumerate() {
            let head_lines = header.lines().count();
            files.push((
                format!("{dir}/f{i}.{ext}"),
                body(header, comment, n - head_lines),
            ));
        }
        files
    }

    fn run(name: &str, files: &[(String, String)]) -> Vec<String> {
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let repo = TempRepo::new("package-size-lang", &refs);
        repo.run_registry_entry(name, &ArchitectureConfig::default())
            .unwrap()
            .into_iter()
            .map(|f| f.message)
            .collect()
    }

    #[test]
    fn every_language_flags_a_package_strictly_over_2000_lines_summed_across_files() {
        for (i, (name, ..)) in LANGS.iter().enumerate() {
            let over = run(name, &package(i, &[1000, 1001]));
            assert_eq!(over.len(), 1, "{name}: {over:?}");
            assert!(over[0].starts_with(&format!("[{name}] ")), "{over:?}");
            assert!(over[0].contains("totals 2001 lines"), "{name}: {over:?}");
            let at = run(name, &package(i, &[1000, 1000]));
            assert!(at.is_empty(), "{name}: {at:?}");
        }
    }

    #[test]
    fn a_language_name_ignores_the_other_languages_files_in_the_same_directory() {
        let mut files = package(0, &[1500, 1500]);
        files.extend(package(1, &[1500, 1500]));
        // ts and js files share `src/big`: 3000 each, not 6000 pooled, and neither sees the other.
        for name in ["package-size-typescript", "package-size-javascript"] {
            let found = run(name, &files);
            assert_eq!(found.len(), 1, "{name}: {found:?}");
            assert!(found[0].contains("totals 3000 lines"), "{found:?}");
        }
        assert!(run("package-size-python", &files).is_empty());
    }

    #[test]
    fn java_and_kotlin_sharing_a_package_name_each_count_only_their_own_files() {
        let files = vec![
            ("big/A.java".to_string(), body("package big;\n", "//", 1499)),
            ("big/B.java".to_string(), body("package big;\n", "//", 1499)),
            ("big/a.kt".to_string(), body("package big\n", "//", 1499)),
            ("big/b.kt".to_string(), body("package big\n", "//", 1499)),
        ];
        for name in ["package-size-java", "package-size-kotlin"] {
            let found = run(name, &files);
            assert_eq!(found.len(), 1, "{name}: {found:?}");
            assert!(found[0].contains("totals 3000 lines"), "{found:?}");
        }
    }

    #[test]
    fn java_and_kotlin_files_without_a_package_line_are_not_counted() {
        let java = vec![("e/NoPkg.java".to_string(), body("", "//", 2001))];
        assert!(run("package-size-java", &java).is_empty());
        let kts = vec![("f/s.kts".to_string(), body("", "//", 2001))];
        assert!(run("package-size-kotlin", &kts).is_empty());
        let kts_pkg = vec![
            ("k/a.kt".to_string(), body("package kk\n", "//", 1000)),
            ("k/s.kts".to_string(), body("package kk\n", "//", 1001)),
        ];
        assert_eq!(run("package-size-kotlin", &kts_pkg).len(), 1);
    }

    #[test]
    fn java_test_tree_sharing_a_package_name_with_main_is_not_pooled() {
        let files = vec![
            (
                "src/main/java/x/A.java".to_string(),
                body("package x;\n", "//", 1000),
            ),
            (
                "src/test/java/x/ATest.java".to_string(),
                body("package x;\n", "//", 1001),
            ),
        ];
        assert!(run("package-size-java", &files).is_empty());
        let mut main_only = files;
        main_only[1].0 = "src/main/java/x/B.java".to_string();
        assert_eq!(run("package-size-java", &main_only).len(), 1);
    }

    #[test]
    fn test_files_do_not_count_toward_the_package_in_any_language() {
        // (language index, test file path, production file path)
        let cases = [
            (0, "src/big/t.spec.ts", "src/big/p.ts"),
            (1, "src/big/t.test.js", "src/big/p.js"),
            (1, "src/big/tests/t.js", "src/big/p.js"),
            (2, "big/test_t.py", "big/p.py"),
            (2, "big/tests/t.py", "big/p.py"),
            (2, "big/tests.py", "big/p.py"),
            (2, "big/conftest.py", "big/p.py"),
            (3, "src/test/java/big/T.java", "src/main/java/big/P.java"),
            (4, "src/test/kotlin/big/t.kt", "src/main/kotlin/big/p.kt"),
        ];
        for (lang, test_path, prod_path) in cases {
            let (name, _, header, comment, _) = LANGS[lang];
            let mut files = vec![
                (prod_path.to_string(), body(header, comment, 1500)),
                (test_path.to_string(), body(header, comment, 1500)),
            ];
            if lang == 2 {
                files.push(("big/__init__.py".to_string(), String::new()));
            }
            let found = run(name, &files);
            assert!(found.is_empty(), "{name} {test_path}: {found:?}");
            files[0].1 = body(header, comment, 2001);
            let found = run(name, &files);
            assert_eq!(found.len(), 1, "{name} {prod_path}: {found:?}");
        }
    }

    #[test]
    fn a_bundled_third_party_file_with_a_license_banner_is_not_counted() {
        for (lang, ext) in [(0, "ts"), (0, "tsx"), (1, "js")] {
            let (name, ..) = LANGS[lang];
            let vendored = format!("/*!\n * lib v1\n */\n{}", "//\n".repeat(1600));
            // A BOM or a shebang line before the banner does not hide it.
            for prefix in ["", "\u{feff}", "#!/usr/bin/env node\n"] {
                let files = vec![
                    (
                        format!("src/big/vendor-lib.{ext}"),
                        format!("{prefix}{vendored}"),
                    ),
                    (format!("src/big/app.{ext}"), body("", "//", 1000)),
                ];
                assert!(run(name, &files).is_empty(), "{name} {ext} {prefix:?}");
            }
            // A plain `/*` header is first-party code and still counts.
            let plain = vendored.replacen("/*!", "/*", 1);
            let files = vec![
                (format!("src/big/lib.{ext}"), plain),
                (format!("src/big/app.{ext}"), body("", "//", 1000)),
            ];
            assert_eq!(run(name, &files).len(), 1, "{name}");
        }
    }

    #[test]
    fn the_license_banner_skip_is_limited_to_ecmascript_files_that_start_with_it() {
        let banner = |n: usize| format!("/*!\n * lib\n */\n{}", "//\n".repeat(n));
        // A `/*!` that is not the first bytes, or in a non-ECMAScript file, is still counted.
        let late = format!("//\n{}", banner(1600));
        let files = vec![
            ("src/big/late.ts".to_string(), late),
            ("src/big/app.ts".to_string(), body("", "//", 1000)),
        ];
        assert_eq!(run("package-size-typescript", &files).len(), 1);
        for (lang, ext, header) in [
            (2, "py", ""),
            (3, "java", "package big;\n"),
            (4, "kt", "package big\n"),
        ] {
            let (name, _, _, comment, dir) = LANGS[lang];
            let mut files = vec![
                (
                    format!("{dir}/v.{ext}"),
                    format!("{header}{}", banner(1600)),
                ),
                (format!("{dir}/app.{ext}"), body(header, comment, 1000)),
            ];
            if ext == "py" {
                files.push(("big/__init__.py".to_string(), String::new()));
            }
            assert_eq!(run(name, &files).len(), 1, "{name}");
        }
    }

    #[test]
    fn test_path_detection_uses_the_path_below_the_repo_root() {
        // The repo itself sits under a `test/` directory; its production files still count.
        let holder = TempRepo::new(
            "package-size-lang-root",
            &[
                ("test/proj/src/big/a.ts", &body("", "//", 1000)),
                ("test/proj/src/big/b.ts", &body("", "//", 1001)),
            ],
        );
        let root = holder.root().join("test/proj");
        let graph = crate::import_graph::build(&root, holder.files()).unwrap();
        let found =
            PACKAGE_SIZE_LANG_CHECKERS[0].check(&graph, &ArchitectureConfig::default(), None);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn a_package_info_annotation_is_not_read_as_the_package_name() {
        // `@NullMarked package big;` must group with the other files of `big`.
        let files = vec![
            (
                "big/package-info.java".to_string(),
                "@NullMarked\npackage big;\n".to_string(),
            ),
            ("big/A.java".to_string(), body("package big;\n", "//", 999)),
            ("big/B.java".to_string(), body("package big;\n", "//", 999)),
        ];
        // A and B alone sum to exactly 2000; only the annotated file tips `big` over.
        let found = run("package-size-java", &files);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("big totals 2002 lines"), "{found:?}");
    }

    #[test]
    fn typescript_counts_tsx_files_toward_the_directory() {
        let files = vec![
            ("src/big/a.ts".to_string(), body("", "//", 1000)),
            ("src/big/b.tsx".to_string(), body("", "//", 1001)),
        ];
        assert_eq!(run("package-size-typescript", &files).len(), 1);
        assert!(run("package-size-javascript", &files).is_empty());
    }

    #[test]
    fn generated_files_do_not_count() {
        for (i, (name, ext, ..)) in LANGS.iter().enumerate() {
            let mut files = package(i, &[1000, 1001]);
            let generated = format!("// Code generated by tool. DO NOT EDIT.\n{}", files[0].1);
            let at = files
                .iter()
                .position(|(p, _)| p.ends_with(&format!("f0.{ext}")));
            files[at.unwrap()].1 = generated;
            assert!(run(name, &files).is_empty(), "{name}");
        }
    }

    #[test]
    fn go_package_size_still_ignores_these_languages() {
        let files = package(0, &[1500, 1500]);
        assert!(run("package-size", &files).is_empty());
    }

    #[test]
    fn the_names_are_registered_but_not_default_checks() {
        for (name, ..) in LANGS {
            assert!(lookup(name).is_some(), "{name}");
            assert!(
                !crate::config::default_checks()
                    .iter()
                    .any(|c| c.name == name),
                "{name} must stay opt-in"
            );
        }
    }
}
