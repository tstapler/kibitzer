//! The oracle gate (plan Story 3.4.1): the resident model equals a full rebuild after every
//! step, both when changes are announced (`apply_file_change`) and when the sweep has to find
//! them on its own.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::time::Instant;

use anyhow::Result;

use crate::arch_assemble::read_files;
use crate::arch_model::{ArchModel, PruneConfig, SymbolKind};
use crate::arch_model_oracle::{
    ALL_OPS, AppliedChange, Applier, Built, ChangeKind, Dialect, MutationOp, Workspace, full_build,
    run_oracle,
};
use crate::arch_resident::{SweepError, Worktree};
use crate::arch_state::{ApplyOutcome, FileChange, ModelState};

fn load(root: &Path, paths: &[PathBuf]) -> ModelState {
    let read = read_files(paths).unwrap();
    ModelState::load(root, &read.readable, &read.unreadable_js).unwrap()
}

fn built(state: &mut ModelState, include_private: bool) -> Result<Built> {
    Ok(Built {
        model: (*state.model(include_private)).clone(),
        graph: state.import_graph(),
    })
}

/// The canonical diff ignores order; the patch must also reproduce a fresh assemble exactly.
fn exact(ws: &Workspace, got: Built, include_private: bool) -> Result<Built> {
    if let Ok(want) = full_build(ws, include_private) {
        assert_eq!(
            got.model, want.model,
            "patched model is not the assembled one"
        );
    }
    Ok(got)
}

/// Feeds each announced change to `apply_file_change`; reloads when told to. The forced sweep
/// announces out-of-band writes (ops that report no change).
#[derive(Default)]
struct Announced {
    state: Option<ModelState>,
    seen: BTreeMap<String, String>,
}

impl Announced {
    fn state(&mut self, ws: &Workspace) -> &mut ModelState {
        if self.state.is_none() {
            self.seen = ws.files.clone();
        }
        self.state
            .get_or_insert_with(|| load(ws.root(), &ws.paths()))
    }

    fn announce(&mut self, ws: &Workspace, rel: &str, kind: ChangeKind) {
        let path = ws.root().join(rel);
        let change = match kind {
            ChangeKind::Deleted => {
                self.seen.remove(rel);
                FileChange::Deleted
            }
            ChangeKind::Upserted => {
                let source = std::fs::read_to_string(&path).unwrap();
                self.seen.insert(rel.to_string(), source.clone());
                FileChange::Upserted(source)
            }
        };
        if let ApplyOutcome::RebuildRequired(_) = self.state(ws).apply_file_change(&path, change) {
            self.state = None;
        }
    }
}

impl Applier for Announced {
    fn prime(&mut self, ws: &Workspace) {
        // Assemble both prunes up front, so every op below goes through the patch.
        let state = self.state(ws);
        state.model(false);
        state.model(true);
    }
    fn apply(&mut self, ws: &Workspace, changes: &[AppliedChange]) {
        if self.state.is_none() {
            // Rebuilt from the current tree, so the changes are already in it.
            self.state(ws);
            return;
        }
        for change in changes {
            if self.state.is_none() {
                return;
            }
            self.announce(ws, &change.rel, change.kind);
        }
    }
    fn sweep(&mut self, ws: &Workspace) {
        let missed: Vec<String> = ws
            .files
            .iter()
            .filter(|(rel, content)| self.seen.get(*rel) != Some(content))
            .map(|(rel, _)| rel.clone())
            .collect();
        for rel in missed {
            self.announce(ws, &rel, ChangeKind::Upserted);
        }
    }
    fn build(&mut self, ws: &Workspace, include_private: bool) -> Result<Built> {
        exact(ws, built(self.state(ws), include_private)?, include_private)
    }
}

/// Ignores the announcements: the registry's sweep has to notice every change.
struct Swept {
    tree: Option<Worktree>,
}

impl Applier for Swept {
    fn prime(&mut self, ws: &Workspace) {
        let mut tree = Worktree::build(ws.root()).unwrap();
        tree.state.model(false);
        tree.state.model(true);
        self.tree = Some(tree);
    }
    fn apply(&mut self, _ws: &Workspace, _changes: &[AppliedChange]) {}
    fn sweep(&mut self, ws: &Workspace) {
        let tree = self
            .tree
            .get_or_insert_with(|| Worktree::build(ws.root()).unwrap());
        match tree.sweep(1.0) {
            Ok(_) => {}
            Err(SweepError::Rebuild(_)) => *tree = Worktree::build(ws.root()).unwrap(),
            Err(SweepError::Io(e)) => panic!("{e}"),
        }
    }
    fn build(&mut self, ws: &Workspace, include_private: bool) -> Result<Built> {
        self.sweep(ws);
        let state = &mut self.tree.as_mut().unwrap().state;
        let got = exact(ws, built(state, include_private)?, include_private)?;
        state.model(!include_private);
        Ok(got)
    }
}

/// Seeds per fixture in a normal `cargo test`; the gate run sets `KIBITZER_ORACLE_SEEDS=200`
/// (plan Story 3.4.1), which takes minutes.
const DEFAULT_SEEDS: u64 = 4;
const STEPS: usize = 8;

fn gate(dialect: Dialect, make: &dyn Fn() -> Box<dyn Applier>) {
    let seeds = std::env::var("KIBITZER_ORACLE_SEEDS")
        .map_or(DEFAULT_SEEDS, |v| v.parse().expect("seed count"));
    for seed in 1..=seeds {
        if let Err(failure) = run_oracle(dialect, seed, STEPS, make) {
            panic!("{dialect:?}: {failure}");
        }
    }
}

fn announced() -> Box<dyn Applier> {
    Box::new(Announced::default())
}

fn swept() -> Box<dyn Applier> {
    Box::new(Swept { tree: None })
}

#[test]
fn oracle_resident_announced_go() {
    gate(Dialect::Go, &announced);
}

#[test]
fn oracle_resident_announced_ts() {
    gate(Dialect::Ts, &announced);
}

#[test]
fn oracle_resident_announced_rust() {
    gate(Dialect::Rust, &announced);
}

#[test]
fn oracle_resident_announced_python() {
    gate(Dialect::Python, &announced);
}

#[test]
fn oracle_resident_announced_java() {
    gate(Dialect::Java, &announced);
}

#[test]
fn oracle_resident_swept_python() {
    gate(Dialect::Python, &swept);
}

#[test]
fn oracle_resident_swept_java() {
    gate(Dialect::Java, &swept);
}

#[test]
fn oracle_resident_swept_go() {
    gate(Dialect::Go, &swept);
}

#[test]
fn oracle_resident_swept_ts() {
    gate(Dialect::Ts, &swept);
}

#[test]
fn oracle_resident_swept_rust() {
    gate(Dialect::Rust, &swept);
}

/// The order-dependent passes of the build and the model field each one decides.
fn pass_outputs(m: &ArchModel) -> [(&'static str, String); 7] {
    let json = |v: serde_json::Value| v.to_string();
    let kinds: Vec<_> = m.type_edges.iter().map(|e| (&e.to, e.kind)).collect();
    let layout: Vec<_> = m
        .packages
        .values()
        .map(|p| {
            (
                &p.path,
                &p.files,
                p.symbols.iter().map(|s| &s.id).collect::<Vec<_>>(),
            )
        })
        .collect();
    let aliases: BTreeMap<_, BTreeMap<_, _>> = m
        .file_import_aliases
        .iter()
        .map(|(f, a)| (f, a.iter().collect()))
        .collect();
    [
        ("package_short_names", json(serde_json::json!(aliases))),
        (
            "struct_field_types",
            json(serde_json::json!(m.struct_field_types)),
        ),
        ("by_package_kind", json(serde_json::json!(kinds))),
        (
            "promoted_field_parent",
            format!("{:?}", m.promoted_field_accesses),
        ),
        (
            "pruned_symbol_ids",
            json(serde_json::json!(m.pruning.pruned_symbol_ids)),
        ),
        ("package_and_edge_order", json(serde_json::json!(layout))),
        ("import_edges", format!("{:?}", m.import_edges)),
    ]
}

/// Plan Task 3.4.1d: every order-dependent pass is changed by some oracle step, so a zero-diff
/// run has actually exercised it. Measured from outputs, not declared per op.
#[test]
fn oracle_resident_should_exercise_every_order_dependent_pass() {
    let mut exercised: HashMap<&str, usize> = HashMap::new();
    for dialect in [Dialect::Go, Dialect::Ts, Dialect::Rust] {
        for kind in ALL_OPS {
            for pick in 0..16 {
                let mut ws = Workspace::from_fixture(dialect);
                for include_private in [false, true] {
                    let before = full_build(&ws, include_private).unwrap().model;
                    let mut ws2 = Workspace::from_fixture(dialect);
                    ws2.apply(MutationOp { kind, pick });
                    let Ok(mut after) = full_build(&ws2, include_private) else {
                        continue;
                    };
                    // The two workspaces live in different temp directories.
                    let rebase = |s: String| s.replace(&ws2.root().display().to_string(), "ROOT");
                    let before_root = ws.root().display().to_string();
                    after.model.repo_root = PathBuf::new();
                    for ((pass, old), (_, new)) in pass_outputs(&before)
                        .into_iter()
                        .zip(pass_outputs(&after.model))
                    {
                        let changed = old.replace(&before_root, "ROOT") != rebase(new);
                        *exercised.entry(pass).or_default() += usize::from(changed);
                    }
                }
                ws.apply(MutationOp { kind, pick });
            }
        }
    }
    println!("pass coverage (steps that changed each pass's output): {exercised:?}");
    let empty = Workspace::from_fixture(Dialect::Go);
    for (pass, _) in pass_outputs(&full_build(&empty, true).unwrap().model) {
        assert!(
            exercised.get(pass).copied().unwrap_or(0) > 0,
            "{pass}: {exercised:?}"
        );
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let mut cmd = crate::git_cmd::git_command(root);
    cmd.args(args);
    let out = crate::git_cmd::bounded_output(cmd, Duration::from_secs(60)).expect("git timed out");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// How many files define each function or method name.
fn name_counts(model: &ArchModel) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for symbol in model.packages.values().flat_map(|p| &p.symbols) {
        if matches!(symbol.kind, SymbolKind::Function | SymbolKind::Method) {
            *counts.entry(symbol.name.clone()).or_default() += 1;
        }
    }
    counts
}

fn nearest_rank(sorted: &[u128], pct: usize) -> u128 {
    sorted[(sorted.len() * pct).div_ceil(100).max(1) - 1]
}

/// Plan Task 2.1.1d: walks a repo's history and compares the swept model with a full build
/// after every commit. Run by `scripts/arch-oracle-replay.sh`, which points it at a throwaway
/// clone (it checks commits out).
#[test]
#[ignore = "needs KIBITZER_REPLAY_CLONE; run through scripts/arch-oracle-replay.sh"]
fn replay_history() {
    let clone = PathBuf::from(std::env::var("KIBITZER_REPLAY_CLONE").expect("clone path"));
    let subdir = std::env::var("KIBITZER_REPLAY_SUBDIR").unwrap_or_default();
    let commits: usize =
        std::env::var("KIBITZER_REPLAY_COMMITS").map_or(50, |v| v.parse().expect("commit count"));
    let range = format!("-n{}", commits + 1);
    let mut log = vec!["log", "--first-parent", &range, "--format=%H"];
    if !subdir.is_empty() {
        log.extend(["--", &subdir]);
    }
    let mut shas: Vec<String> = git(&clone, &log).lines().map(str::to_string).collect();
    shas.reverse();
    git(&clone, &["checkout", "-q", &shas[0]]);
    let root = if subdir.is_empty() {
        clone.clone()
    } else {
        clone.join(&subdir)
    };

    let mut tree = Worktree::build(&root).unwrap();
    let (mut steps, mut rebuilds, mut same_name_commits, mut applied) = (0, 0, 0, 0);
    let (mut patched, mut reassembled) = (0, 0);
    let (mut update_ms, mut full_ms) = (Vec::new(), Vec::new());
    let mut names = name_counts(&tree.state.model(true));
    tree.state.model(false);
    for sha in &shas[1..] {
        git(&clone, &["checkout", "-q", sha]);
        let start = Instant::now();
        match tree.sweep(1.0) {
            Ok(swept) => {
                applied += swept.changed;
                if swept.changed > crate::arch_resident::PATCH_LIMIT {
                    reassembled += 1;
                } else if swept.changed > 0 {
                    patched += 1;
                }
            }
            Err(SweepError::Rebuild(_)) => {
                rebuilds += 1;
                tree = Worktree::build(&root).unwrap();
                tree.state.model(false);
                tree.state.model(true);
            }
            Err(SweepError::Io(e)) => panic!("{sha}: {e}"),
        }
        let served = tree.state.model(true);
        update_ms.push(start.elapsed().as_millis());

        let files = crate::check::walk_and_collect_files(&root).unwrap();
        for include_private in [true, false] {
            let start = Instant::now();
            let full = crate::arch_model::build_model_from_files(
                &root,
                &files,
                &PruneConfig { include_private },
            )
            .unwrap();
            if include_private {
                full_ms.push(start.elapsed().as_millis());
            }
            assert!(
                *tree.state.model(include_private) == full,
                "divergence at {sha} include_private={include_private}"
            );
        }
        let now = name_counts(&served);
        let changed_shared_name = names.iter().chain(&now).any(|(name, _)| {
            let (a, b) = (
                names.get(name).copied().unwrap_or(0),
                now.get(name).copied().unwrap_or(0),
            );
            a != b && a.max(b) > 1
        });
        same_name_commits += usize::from(changed_shared_name);
        names = now;
        steps += 1;
    }
    update_ms.sort_unstable();
    full_ms.sort_unstable();
    println!(
        "replay: {steps} commits matched ({patched} patched, {reassembled} reassembled, \
         {rebuilds} rebuilt), {applied} files re-read, \
         {same_name_commits} commits changed a shared function name; update p50 \
         {} ms p95 {} ms; full build p50 {} ms p95 {} ms",
        nearest_rank(&update_ms, 50),
        nearest_rank(&update_ms, 95),
        nearest_rank(&full_ms, 50),
        nearest_rank(&full_ms, 95),
    );
}

#[test]
fn a_body_edit_should_be_applied_without_a_rebuild() {
    for dialect in [
        Dialect::Go,
        Dialect::Ts,
        Dialect::Rust,
        Dialect::Python,
        Dialect::Java,
    ] {
        let ws = Workspace::from_fixture(dialect);
        let paths = ws.paths();
        let mut state = load(ws.root(), &paths);
        let path = paths
            .iter()
            .find(|p| p.extension().is_some_and(|e| e != "mod" && e != "toml"))
            .unwrap();
        let mut source = std::fs::read_to_string(path).unwrap();
        source.push_str("\n// edited\n");
        assert!(matches!(
            state.apply_file_change(path, FileChange::Upserted(source)),
            ApplyOutcome::Applied { .. }
        ));
        let mut tree = Worktree::build(ws.root()).unwrap();
        std::fs::write(path, "\n").unwrap();
        assert_eq!(tree.sweep(1.0).unwrap().changed, 1, "{dialect:?}");
    }
}
