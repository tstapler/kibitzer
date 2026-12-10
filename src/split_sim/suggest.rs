//! `split-sim --suggest`: proposes partitions that keep every receiver type with its methods,
//! then runs each through the same simulation as a user-supplied partition.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use super::refs::{is_test_file, norm};
use super::{PartitionSpec, SplitSimOpts, SplitSimResult, run};
use crate::arch_model::{ArchModel, PackageNode, SymbolKind};

/// Most candidates returned for one package.
const MAX_CANDIDATES: usize = 3;
const HELPERS_PART: &str = "helpers";

#[derive(Debug, Clone, Serialize)]
pub struct SplitCandidate {
    pub label: String,
    pub partitions: Vec<PartitionSpec>,
    /// The simulation of `partitions`, same analysis as a hand-written `--partition`.
    pub result: SplitSimResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct SuggestResult {
    pub package: String,
    pub candidates: Vec<SplitCandidate>,
    /// Why no candidate was produced (or other caveats).
    pub notes: Vec<String>,
}

/// `(test file, type)` for each method a test file adds to a type declared in source, as in
/// `export_test.go`. A type the test file declares itself is its own, whatever its name.
fn test_file_methods(model: &ArchModel, pkg: &PackageNode) -> BTreeSet<(String, String)> {
    let types: BTreeSet<(String, &str)> = pkg
        .symbols
        .iter()
        .filter(|s| matches!(s.kind, SymbolKind::Type | SymbolKind::Interface))
        .map(|s| (norm(&model.repo_root, &s.file), s.name.as_str()))
        .collect();
    pkg.symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Method)
        .filter_map(|s| Some((norm(&model.repo_root, &s.file), s.parent.clone()?)))
        .filter(|(file, owner)| {
            is_test_file(file)
                && !types.contains(&(file.clone(), owner.as_str()))
                && types
                    .iter()
                    .any(|(f, name)| name == owner && !is_test_file(f))
        })
        .collect()
}

/// Groups of files linked by a shared receiver type, largest first. Test files take part only
/// when they add methods to a source type, since Go forbids separating the two. Source files
/// that declare no type and hold no method are returned separately: they constrain nothing.
fn receiver_groups(model: &ArchModel, package: &str) -> Option<(Vec<Vec<String>>, Vec<String>)> {
    let pkg = model.packages.get(package)?;
    let extensions = test_file_methods(model, pkg);
    let files: BTreeSet<String> = pkg
        .files
        .iter()
        .map(|f| norm(&model.repo_root, f))
        .filter(|f| !is_test_file(f) || extensions.iter().any(|(test, _)| test == f))
        .collect();
    let files: Vec<String> = files.into_iter().collect();
    let index: BTreeMap<&str, usize> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.as_str(), i))
        .collect();
    let mut parent: Vec<usize> = (0..files.len()).collect();
    let mut typed = vec![false; files.len()];
    let mut first_file_of_type: BTreeMap<&str, usize> = BTreeMap::new();
    for sym in &pkg.symbols {
        let owner = match sym.kind {
            SymbolKind::Type | SymbolKind::Interface => Some(sym.name.as_str()),
            SymbolKind::Method => sym.parent.as_deref(),
            SymbolKind::Function => None,
        };
        let Some(owner) = owner else { continue };
        let path = norm(&model.repo_root, &sym.file);
        let Some(&file) = index.get(path.as_str()) else {
            continue;
        };
        if is_test_file(&path) && !extensions.contains(&(path, owner.to_string())) {
            continue;
        }
        typed[file] = true;
        let first = *first_file_of_type.entry(owner).or_insert(file);
        crate::union_find::union(&mut parent, first, file);
    }
    let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut loose = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if typed[i] {
            let root = crate::union_find::root(&mut parent, i);
            groups.entry(root).or_default().push(f.clone());
        } else {
            loose.push(f.clone());
        }
    }
    let mut groups: Vec<Vec<String>> = groups.into_values().collect();
    groups.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    Some((groups, loose))
}

/// File name relative to the package directory, as `--partition` accepts it.
fn bare(file: &str) -> String {
    Path::new(file)
        .file_name()
        .map_or_else(|| file.to_string(), |n| n.to_string_lossy().into_owned())
}

fn unique_name(mut name: String, taken: &mut BTreeSet<String>) -> String {
    while !taken.insert(name.clone()) {
        name.push('_');
    }
    name
}

fn part_name(files: &[String], taken: &mut BTreeSet<String>) -> String {
    let stem = files
        .iter()
        .find(|f| !is_test_file(f))
        .map(|f| bare(f).trim_end_matches(".go").to_string())
        .unwrap_or_default();
    let name = if stem.is_empty() {
        "part".to_string()
    } else {
        stem
    };
    unique_name(name, taken)
}

fn spec_for(files: &[String], taken: &mut BTreeSet<String>) -> PartitionSpec {
    PartitionSpec {
        name: part_name(files, taken),
        files: files.iter().map(|f| bare(f)).collect(),
    }
}

/// Up to [`MAX_CANDIDATES`] partitions of `package`, each simulated with `opts`. Most test files
/// are left out: `split-sim` follows each to the part holding its source file.
pub fn suggest(model: &ArchModel, package: &str, opts: &SplitSimOpts) -> SuggestResult {
    let mut out = SuggestResult {
        package: package.to_string(),
        candidates: Vec::new(),
        notes: Vec::new(),
    };
    let Some((groups, loose)) = receiver_groups(model, package) else {
        out.notes
            .push(format!("package {package} is not in the model"));
        return out;
    };
    if groups.len() < 2 {
        let note = if groups.is_empty() {
            "no file declares a type or method, so there is nothing to group by receiver"
        } else {
            "every receiver type is linked through shared files, so no split keeps types with their methods; the package looks cohesive"
        };
        out.notes.push(note.into());
        return out;
    }
    let mut proposals: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    let mut all = groups.clone();
    if !loose.is_empty() {
        all.push(loose.clone());
    }
    proposals.push(("one part per receiver-type group".into(), all));
    if groups.len() > 2 {
        let rest: Vec<String> = groups[1..]
            .iter()
            .flatten()
            .chain(&loose)
            .cloned()
            .collect();
        proposals.push((
            "largest receiver-type group vs. everything else".into(),
            vec![groups[0].clone(), rest],
        ));
    }
    if !loose.is_empty() && groups.len() > 2 {
        let rest: Vec<String> = groups[1..].iter().flatten().cloned().collect();
        proposals.push((
            "types in two parts, free-function files in a third".into(),
            vec![groups[0].clone(), rest, loose.clone()],
        ));
    }
    debug_assert!(proposals.len() <= MAX_CANDIDATES);
    for (label, parts) in proposals {
        let mut taken = BTreeSet::new();
        let partitions: Vec<PartitionSpec> = parts
            .iter()
            .map(|files| {
                if files == &loose {
                    let name = unique_name(HELPERS_PART.to_string(), &mut taken);
                    return PartitionSpec {
                        name,
                        files: files.iter().map(|f| bare(f)).collect(),
                    };
                }
                spec_for(files, &mut taken)
            })
            .collect();
        let result = run(model, package, &partitions, opts);
        out.candidates.push(SplitCandidate {
            label,
            partitions,
            result,
        });
    }
    out
}

/// Text form: each candidate leads with its verdict, then the flags to paste.
pub fn render_text(r: &SuggestResult) -> String {
    use std::fmt::Write as _;
    let mut s = format!("split-sim --suggest {}\n", r.package);
    for note in &r.notes {
        let _ = writeln!(s, "NOTE: {note}");
    }
    for (i, c) in r.candidates.iter().enumerate() {
        let _ = writeln!(s, "\n--- candidate {} ({}) ---", i + 1, c.label);
        let verdict = if let Some(reason) = &c.result.abstained {
            format!("ABSTAINED: {reason}")
        } else if c.result.feasible {
            let must_export = c.result.exported_surface_delta.must_export.len();
            if must_export > 0 {
                format!(
                    "FEASIBLE (must export {must_export}): no hard blockers, no production cycles"
                )
            } else {
                "FEASIBLE: no hard blockers, no production cycles".to_string()
            }
        } else {
            let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
            for b in c
                .result
                .blockers
                .iter()
                .filter(|b| b.severity == super::BlockerSeverity::Hard)
            {
                *kinds.entry(b.kind.as_str()).or_default() += 1;
            }
            let mut why: Vec<String> = kinds
                .into_iter()
                .map(|(kind, n)| {
                    if n > 1 {
                        format!("{kind} x{n}")
                    } else {
                        kind.to_string()
                    }
                })
                .collect();
            if c.result
                .cycles
                .iter()
                .any(|c| c.severity == super::CycleSeverity::Production)
            {
                why.push("production import cycle".into());
            }
            format!("NOT FEASIBLE: BLOCKER: {}", why.join(", "))
        };
        let _ = writeln!(s, "{verdict}");
        let flags: Vec<String> = c
            .partitions
            .iter()
            .map(|p| format!("--partition {}={}", p.name, p.files.join(",")))
            .collect();
        let _ = writeln!(s, "{}", flags.join(" \\\n"));
    }
    s
}
