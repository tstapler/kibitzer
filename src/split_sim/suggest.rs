//! `split-sim --suggest`: proposes partitions that keep every receiver type with its methods,
//! then runs each through the same simulation as a user-supplied partition.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use super::receivers::{FileDecls, ReceiverTypes, file_decls};
use super::refs::{is_test_file, norm};
use super::{
    BlockerSeverity, MAX_PARTS, PartitionSpec, SplitSimOpts, SplitSimResult, base_coverage,
    blocker_line, external_test_note, read_regular_in_root, run,
};
use crate::arch_model::{ArchModel, PackageNode};

/// Most candidates returned for one package.
const MAX_CANDIDATES: usize = 3;
const HELPERS_PART: &str = "helpers";
/// Most blockers, and most warnings, printed per candidate.
const MAX_LISTED: usize = 5;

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
    /// Set, with no candidates, when a package file can't be analysed.
    pub abstained: Option<String>,
    pub candidates: Vec<SplitCandidate>,
    /// Why no candidate was produced (or other caveats).
    pub notes: Vec<String>,
    /// Limits of the analysis that apply to every candidate.
    pub caveats: Vec<String>,
}

/// How a package's files must be kept together.
struct ReceiverGroups {
    /// Files linked by a shared receiver type, each with a source file; largest first.
    groups: Vec<Vec<String>>,
    /// Source files that declare no type and hold no method: they constrain nothing.
    loose: Vec<String>,
    /// Linked files that are all `_test.go`: they join a part, never form one.
    test_only: Vec<Vec<String>>,
}

/// Links files that share a receiver type, since Go forbids separating a type from its
/// methods. A test file counts only for a type that has methods and spans several files; the
/// others are left for `split-sim` to place by name.
fn receiver_groups(
    files: &BTreeMap<String, FileDecls>,
    receivers: &ReceiverTypes,
) -> ReceiverGroups {
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    let mut parent: Vec<usize> = (0..names.len()).collect();
    let mut typed = vec![false; names.len()];
    for receiver in receivers.types.values() {
        let linked: BTreeSet<&str> = receiver
            .declarations
            .iter()
            .map(|(file, _)| file)
            .chain(
                receiver
                    .methods
                    .iter()
                    .flat_map(|m| std::iter::once(&m.file).chain(&m.alias_files)),
            )
            .map(String::as_str)
            .collect();
        let tests_matter = !receiver.methods.is_empty() && linked.len() > 1;
        let mut first = None;
        for file in linked {
            if is_test_file(file) && !tests_matter {
                continue;
            }
            if let Ok(i) = names.binary_search(&file) {
                typed[i] = true;
                crate::union_find::union(&mut parent, *first.get_or_insert(i), i);
            }
        }
    }
    let mut components: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut loose = Vec::new();
    for (i, file) in names.iter().enumerate() {
        if typed[i] {
            let root = crate::union_find::root(&mut parent, i);
            components.entry(root).or_default().push(file.to_string());
        } else if !is_test_file(file) {
            loose.push(file.to_string());
        }
    }
    let (mut groups, mut test_only): (Vec<_>, Vec<_>) = components
        .into_values()
        .partition(|g| g.iter().any(|f| !is_test_file(f)));
    groups.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    test_only.sort();
    ReceiverGroups {
        groups,
        loose,
        test_only,
    }
}

/// Adds each test-only group to the part holding the `foo.go` of one of its `foo_test.go`
/// files, else to the lexically first part.
fn attach_test_only(partitions: &mut [PartitionSpec], test_only: &[Vec<String>]) {
    for group in test_only {
        let anchor = group
            .iter()
            .find_map(|test| {
                let source = format!("{}.go", bare(test).trim_end_matches("_test.go"));
                partitions.iter().position(|p| p.files.contains(&source))
            })
            .or_else(|| (0..partitions.len()).min_by_key(|&i| &partitions[i].name));
        if let Some(i) = anchor {
            partitions[i].files.extend(group.iter().map(|f| bare(f)));
        }
    }
}

/// `split-sim` notes external test files it places itself; this covers the listed ones.
fn note_listed_external_tests(
    files: &BTreeMap<String, FileDecls>,
    partitions: &[PartitionSpec],
    result: &mut SplitSimResult,
) {
    for (file, decls) in files {
        if !is_test_file(file) || !decls.package.ends_with("_test") {
            continue;
        }
        let name = bare(file);
        if let Some(part) = partitions.iter().find(|p| p.files.contains(&name)) {
            result
                .coverage
                .notes
                .push(external_test_note(file, &part.name));
        }
    }
}

fn read_package(
    model: &ArchModel,
    pkg: &PackageNode,
) -> Result<BTreeMap<String, FileDecls>, String> {
    let mut files = BTreeMap::new();
    let mut unreadable = Vec::new();
    for f in &pkg.files {
        let file = norm(&model.repo_root, f);
        match read_regular_in_root(&model.repo_root, &file) {
            Some(src) => {
                files.insert(file, file_decls(&src));
            }
            None => unreadable.push(file),
        }
    }
    if unreadable.is_empty() {
        Ok(files)
    } else {
        Err(format!(
            "could not read source files: {}",
            unreadable.join(", ")
        ))
    }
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

/// Up to [`MAX_CANDIDATES`] partitions of `package`, each simulated with `opts`. Test files
/// that constrain nothing are left out: `split-sim` follows each to the part holding its
/// source file.
pub fn suggest(model: &ArchModel, package: &str, opts: &SplitSimOpts) -> SuggestResult {
    let mut out = SuggestResult {
        package: package.to_string(),
        abstained: None,
        candidates: Vec::new(),
        notes: Vec::new(),
        caveats: base_coverage(model).notes,
    };
    let Some(pkg) = model.packages.get(package) else {
        out.notes
            .push(format!("package {package} is not in the model"));
        return out;
    };
    // Before grouping, so an incomplete package is never reported as cohesive.
    let loaded = super::skipped::inspect(model, package)
        .and_then(|skipped| Ok((skipped, read_package(model, pkg)?)));
    let (skipped, files) = match loaded {
        Ok(loaded) => loaded,
        Err(reason) => {
            out.abstained = Some(reason);
            return out;
        }
    };
    let receivers = ReceiverTypes::new(
        &model.repo_root,
        pkg,
        files.iter().map(|(f, d)| (f.as_str(), d)),
    );
    let ReceiverGroups {
        groups,
        loose,
        test_only,
    } = receiver_groups(&files, &receivers);
    if groups.len() < 2 {
        let note = if groups.is_empty() {
            "no file declares a type or method, so there is nothing to group by receiver"
        } else {
            "every receiver type is linked through shared files, so no split keeps types with their methods; the package looks cohesive"
        };
        out.notes.push(note.into());
        // No candidate will carry these.
        out.notes.extend(skipped.iter().map(blocker_line));
        return out;
    }
    let mut proposals: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    let mut all = groups.clone();
    if !loose.is_empty() {
        all.push(loose.clone());
    }
    if all.len() > MAX_PARTS {
        let rest = all.split_off(MAX_PARTS - 1).concat();
        all.push(rest);
        out.notes.push(format!(
            "more than {MAX_PARTS} groups: the smallest share the last part of candidate 1"
        ));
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
        let mut partitions: Vec<PartitionSpec> = parts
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
        attach_test_only(&mut partitions, &test_only);
        let mut result = run(model, package, &partitions, opts);
        note_listed_external_tests(&files, &partitions, &mut result);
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
    if let Some(reason) = &r.abstained {
        let _ = writeln!(s, "ABSTAINED: {reason}");
        return s;
    }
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
        for line in details(&c.result, &r.caveats) {
            let _ = writeln!(s, "  {line}");
        }
        let flags: Vec<String> = c
            .partitions
            .iter()
            .map(|p| {
                let arg = format!("{}={}", p.name, p.files.join(","));
                format!("--partition {}", shell_word(&arg))
            })
            .collect();
        let _ = writeln!(s, "{}", flags.join(" \\\n"));
    }
    if !r.candidates.is_empty() {
        s.push('\n');
        for caveat in &r.caveats {
            let _ = writeln!(s, "note: {caveat}");
        }
    }
    s
}

/// `arg` as one shell word, since file names are untrusted and the line is meant to be pasted.
/// Control characters use bash/zsh `$'...'` so none reaches the terminal raw.
fn shell_word(arg: &str) -> Cow<'_, str> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._/,=-".contains(c);
    if arg.chars().all(plain) {
        return Cow::Borrowed(arg);
    }
    if !arg.contains(char::is_control) {
        return Cow::Owned(format!("'{}'", arg.replace('\'', r"'\''")));
    }
    let mut out = String::from("$'");
    for c in arg.chars() {
        if c.is_control() {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                out.push_str(&format!("\\x{byte:02x}"));
            }
        } else {
            if matches!(c, '\\' | '\'') {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out.push('\'');
    Cow::Owned(out)
}

/// A candidate's hard blockers, then the warnings specific to it, each list capped.
fn details(result: &SplitSimResult, caveats: &[String]) -> Vec<String> {
    let of = |severity: BlockerSeverity| {
        result
            .blockers
            .iter()
            .filter(move |b| b.severity == severity)
            .map(blocker_line)
    };
    let notes = result
        .coverage
        .notes
        .iter()
        .filter(|n| !caveats.contains(n))
        .map(|n| format!("WARNING {n}"));
    let mut out = capped(of(BlockerSeverity::Hard).collect());
    out.extend(capped(of(BlockerSeverity::Warning).chain(notes).collect()));
    out
}

fn capped(mut lines: Vec<String>) -> Vec<String> {
    if lines.len() > MAX_LISTED {
        let more = lines.len() - MAX_LISTED;
        lines.truncate(MAX_LISTED);
        lines.push(format!("(+{more} more)"));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_word_leaves_ordinary_arguments_untouched() {
        let arg = "server=server.go,server_test.go,a-b/c.go";
        assert_eq!(shell_word(arg), arg);
    }

    #[test]
    fn shell_word_quotes_metacharacters_and_escapes_control_characters() {
        assert_eq!(shell_word("a=b;id;$(id).go"), "'a=b;id;$(id).go'");
        assert_eq!(shell_word("a=it's.go"), r"'a=it'\''s.go'");
        assert_eq!(shell_word("a=x\ny\x1b'\\.go"), r"$'a=x\x0ay\x1b\'\\.go'");
        assert_eq!(shell_word("a=\u{85}.go"), r"$'a=\xc2\x85.go'");
    }

    /// The real contract: a shell reads each word back as exactly the original argument.
    #[cfg(unix)]
    #[test]
    fn shell_word_round_trips_through_bash() {
        let args = [
            "plain=a.go,b.go",
            "b;id;$(id)=b;id;$(id).go",
            "q=it's \"quoted\" `id` &|<>*?~#!.go",
            "n=line\nbreak\ttab\x1b[31m'\\.go",
            "u=caf\u{e9}\u{85}.go",
        ];
        let words: Vec<_> = args.iter().map(|a| shell_word(a)).collect();
        let out = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("printf '%s\\0' {}", words.join(" \\\n")))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let read: Vec<&[u8]> = out.stdout.split(|b| *b == 0).collect();
        let mut expected: Vec<&[u8]> = args.iter().map(|a| a.as_bytes()).collect();
        expected.push(b"");
        assert_eq!(read, expected);
    }
}
