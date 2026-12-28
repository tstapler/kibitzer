use crate::config::ResidentConfig;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use super::*;
use crate::arch_model::build_model_from_files;
use crate::test_dir::TestDir;

struct Repo {
    dir: TestDir,
    root: PathBuf,
}

impl Repo {
    fn new() -> Self {
        let dir = TestDir::new("kibitzer-resident-");
        let root = dir.canonicalize().unwrap().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let repo = Self { dir, root };
        repo.git(&["init", "-q"]);
        repo.write("go.mod", "module example.com/m\n\ngo 1.21\n");
        repo.write("a/a.go", "package a\n\nfunc Run() {}\n");
        repo.write(
            "b/b.go",
            "package b\n\nimport \"example.com/m/a\"\n\nfunc Use() { a.Run() }\n",
        );
        repo
    }

    fn git(&self, args: &[&str]) {
        let mut cmd = crate::git_cmd::git_command(&self.root);
        cmd.args(args);
        assert!(cmd.output().unwrap().status.success(), "git {args:?}");
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn registry(&self) -> Arc<ArchRegistry> {
        Arc::new(ArchRegistry::new(Markers::at(
            self.dir.join("markers.json"),
        )))
    }

    fn full(&self) -> ArchModel {
        let files = walk(&self.root).unwrap();
        build_model_from_files(
            &self.root,
            &files,
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap()
    }
}

fn on() -> ResidentConfig {
    ResidentConfig {
        incremental: true,
        ..ResidentConfig::default()
    }
}

fn ask(registry: &Arc<ArchRegistry>, repo: &Repo, config: &ResidentConfig) -> Lookup<ArchModel> {
    registry.lookup(&repo.root, true, config, Clone::clone)
}

/// Queries until the slot has warmed.
fn warm(registry: &Arc<ArchRegistry>, repo: &Repo) -> ArchModel {
    let give_up = Instant::now() + Duration::from_secs(20);
    loop {
        match ask(registry, repo, &on()) {
            Lookup::Answer(model) => return model,
            Lookup::NoAnswerYet if Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(5));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn answer(registry: &Arc<ArchRegistry>, repo: &Repo) -> ArchModel {
    match ask(registry, repo, &on()) {
        Lookup::Answer(model) => model,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn cold_slot_should_answer_no_answer_yet_then_equal_a_full_build() {
    let repo = Repo::new();
    let registry = repo.registry();
    assert_eq!(ask(&registry, &repo, &on()), Lookup::NoAnswerYet);
    assert_eq!(warm(&registry, &repo), repo.full());
}

#[test]
fn disabled_config_should_skip_and_build_nothing() {
    let repo = Repo::new();
    let registry = repo.registry();
    let got = ask(&registry, &repo, &ResidentConfig::default());
    assert!(matches!(got, Lookup::Skipped(SkipReason::Disabled { .. })));
    assert!(registry.report().slots.is_empty());
}

#[test]
fn out_of_band_writes_should_be_seen_by_the_next_query() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);

    // A second writer adds a twin of `Run`, rewrites a file in the same tick with the same
    // length, moves a call target and deletes a file. No sweep is forced.
    repo.write("c/c.go", "package c\n\nfunc Run() {}\n");
    assert_eq!(answer(&registry, &repo), repo.full());
    repo.write("a/a.go", "package a\n\nfunc Ran() {}\n");
    assert_eq!(answer(&registry, &repo), repo.full());
    std::fs::rename(repo.root.join("a/a.go"), repo.root.join("a/z.go")).unwrap();
    assert_eq!(answer(&registry, &repo), repo.full());
    std::fs::remove_file(repo.root.join("c/c.go")).unwrap();
    assert_eq!(answer(&registry, &repo), repo.full());
    repo.write("a/z.go", "package a\n\nfunc (\n");
    assert_eq!(answer(&registry, &repo), repo.full());
}

#[test]
fn go_mod_edit_should_rebuild_in_the_background() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    repo.write("go.mod", "module example.com/renamed\n\ngo 1.21\n");
    assert_eq!(ask(&registry, &repo, &on()), Lookup::NoAnswerYet);
    assert_eq!(warm(&registry, &repo), repo.full());
}

#[test]
fn a_busy_slot_should_answer_deadline_exceeded_and_stay_usable() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    let slot = Arc::clone(lock(&registry.inner).slots.get(&repo.root).unwrap());
    let held = lock(&slot.cell);
    let config = ResidentConfig {
        query_deadline_ms: 5,
        ..on()
    };
    for _ in 0..BREAKER_LIMIT + 1 {
        assert_eq!(
            ask(&registry, &repo, &config),
            Lookup::Skipped(SkipReason::DeadlineExceeded),
            "waiting on a busy slot must not open the circuit"
        );
    }
    drop(held);
    assert_eq!(answer(&registry, &repo), repo.full());
}

#[test]
fn parallel_queries_should_all_complete_and_the_newest_tree_should_win() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    let config = ResidentConfig {
        query_deadline_ms: 10_000,
        ..on()
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let (registry, repo, config) = (&registry, &repo, &config);
                scope.spawn(move || {
                    repo.write(&format!("p{i}/p.go"), "package p\n\nfunc P() {}\n");
                    matches!(ask(registry, repo, config), Lookup::Answer(_))
                })
            })
            .collect();
        for handle in handles {
            assert!(handle.join().unwrap(), "a query starved");
        }
    });
    assert_eq!(answer(&registry, &repo), repo.full());
}

#[test]
fn three_panics_should_open_the_circuit_and_persist_it() {
    let repo = Repo::new();
    let registry = repo.registry();
    for _ in 0..3 {
        warm(&registry, &repo);
        registry.panic_next.store(true, Ordering::SeqCst);
        assert_eq!(
            ask(&registry, &repo, &on()),
            Lookup::Skipped(SkipReason::Panicked)
        );
    }
    let after_restart = repo.registry();
    let got = ask(&after_restart, &repo, &on());
    assert_eq!(
        got,
        Lookup::Skipped(SkipReason::Disabled {
            cause: "circuit open".to_string()
        })
    );
}

#[test]
fn an_injected_divergence_should_disable_the_repo_across_restarts() {
    let repo = Repo::new();
    let registry = repo.registry();
    let mut stale = warm(&registry, &repo);
    stale.call_edges.clear();
    let snapshot = Worktree::build(&repo.root).unwrap().snapshot();
    registry.compare_with_full_build(&repo.root, true, &stale, &snapshot);
    assert_eq!(registry.report().oracle_divergences, 1);
    assert!(registry.report().slots.is_empty());
    let got = ask(&repo.registry(), &repo, &on());
    assert_eq!(
        got,
        Lookup::Skipped(SkipReason::Disabled {
            cause: "oracle divergence".to_string()
        })
    );
}

#[test]
fn the_oracle_should_accept_a_correct_model_and_run_on_early_updates() {
    let repo = Repo::new();
    let registry = repo.registry();
    let model = warm(&registry, &repo);
    let snapshot = Worktree::build(&repo.root).unwrap().snapshot();
    registry.compare_with_full_build(&repo.root, true, &model, &snapshot);
    let report = registry.report();
    assert_eq!((report.oracle_runs, report.oracle_divergences), (1, 0));

    let limits = Limits::from_config(&on());
    assert!(sample_due(1, limits) && sample_due(50, limits));
    assert!(!sample_due(51, limits) && sample_due(100, limits));
}

#[test]
fn the_oracle_should_discard_a_comparison_when_the_worktree_moved_on() {
    let repo = Repo::new();
    let registry = repo.registry();
    let model = warm(&registry, &repo);
    let snapshot = Worktree::build(&repo.root).unwrap().snapshot();
    repo.write("c/c.go", "package c\n\nfunc Run() {}\n");
    registry.compare_with_full_build(&repo.root, true, &model, &snapshot);
    let report = registry.report();
    assert_eq!((report.oracle_runs, report.oracle_divergences), (0, 0));
}

#[test]
fn many_unreadable_files_should_not_look_like_a_bulk_change() {
    let repo = Repo::new();
    for i in 0..BULK_MIN_FILES + 10 {
        std::fs::write(repo.root.join(format!("blob{i}.bin")), [0xff, 0xfe, 0]).unwrap();
    }
    let registry = repo.registry();
    warm(&registry, &repo);
    assert_eq!(answer(&registry, &repo), repo.full());
}

#[test]
fn size_estimate_over_budget_should_skip_before_building() {
    let repo = Repo::new();
    let registry = repo.registry();
    let config = ResidentConfig {
        resident_budget_mb: 0,
        ..on()
    };
    assert!(matches!(
        ask(&registry, &repo, &config),
        Lookup::Skipped(SkipReason::TooLarge { .. })
    ));
    assert!(registry.report().slots.is_empty());
}

#[test]
fn warmup_cap_of_zero_should_answer_warmup_busy() {
    let repo = Repo::new();
    let config = ResidentConfig {
        warmup_concurrency: 0,
        ..on()
    };
    assert_eq!(
        ask(&repo.registry(), &repo, &config),
        Lookup::Skipped(SkipReason::WarmupBusy)
    );
}

#[test]
fn a_slot_over_budget_should_be_dropped_and_not_rewarmed() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    let slot = Arc::clone(lock(&registry.inner).slots.get(&repo.root).unwrap());
    let budget = 16;
    slot.budget.store(budget << 20, Ordering::SeqCst);
    slot.bytes.store(usize::MAX, Ordering::SeqCst);
    registry.enforce_budget(&repo.root);
    let same = ResidentConfig {
        resident_budget_mb: budget,
        ..on()
    };
    assert_eq!(
        ask(&registry, &repo, &same),
        Lookup::Skipped(SkipReason::OverBudget)
    );
    assert_eq!(
        warm(&registry, &repo),
        repo.full(),
        "a raised budget retries"
    );
}

#[test]
fn idle_slots_should_be_evicted() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    registry.evict_idle(Instant::now());
    assert_eq!(registry.report().slots.len(), 1);
    registry.evict_idle(Instant::now() + Duration::from_secs(3600));
    assert!(registry.report().slots.is_empty());
}

#[test]
fn untrusted_repo_roots_should_create_no_slot() {
    let repo = Repo::new();
    let registry = repo.registry();
    for root in [PathBuf::from("relative"), repo.root.join("a")] {
        let got = registry.lookup(&root, true, &on(), |_| ());
        assert!(matches!(got, Lookup::Skipped(SkipReason::Untrusted { .. })));
    }
    assert!(registry.report().slots.is_empty());
}

#[test]
fn a_symlink_leaving_the_repo_should_not_enter_the_model() {
    let repo = Repo::new();
    let outside = repo.dir.join("outside.go");
    std::fs::write(&outside, "package a\n\nfunc Leak() {}\n").unwrap();
    std::os::unix::fs::symlink(&outside, repo.root.join("a/leak.go")).unwrap();
    let model = warm(&repo.registry(), &repo);
    assert!(
        model
            .packages
            .values()
            .all(|p| { p.symbols.iter().all(|s| s.name != "Leak") })
    );
}

#[test]
fn a_thousand_apply_revert_cycles_should_keep_the_size_flat() {
    let repo = Repo::new();
    let mut tree = Worktree::build(&repo.root).unwrap();
    let path = repo.root.join("a/a.go");
    let original = std::fs::read_to_string(&path).unwrap();
    let edited = format!("{original}\nfunc Extra() {{ Run() }}\n");
    tree.state.model(true);
    let before = tree.state.approx_bytes();
    for _ in 0..1000 {
        for source in [&edited, &original] {
            tree.state
                .apply_file_change(&path, FileChange::Upserted(source.clone()));
            tree.state.model(true);
        }
    }
    assert_eq!(tree.state.approx_bytes(), before);
}

/// Sets a file's mtime well outside the racy window.
fn age(path: &Path, old: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

#[test]
fn a_same_length_rewrite_of_an_old_file_should_be_applied_in_place() {
    let repo = Repo::new();
    let path = repo.root.join("a/a.go");
    let old = SystemTime::now() - Duration::from_secs(3600);
    for file in ["go.mod", "a/a.go", "b/b.go"] {
        age(&repo.root.join(file), old);
    }
    let mut tree = Worktree::build(&repo.root).unwrap();
    assert_eq!(tree.sweep(1.0).unwrap(), Swept { changed: 0 });
    // Same length and same mtime: only the change time gives it away.
    repo.write("a/a.go", "package a\n\nfunc Ran() {}\n");
    age(&path, old);
    assert_eq!(tree.sweep(1.0).unwrap(), Swept { changed: 1 });
    assert_eq!(*tree.state.model(true), repo.full());
}

#[test]
fn a_query_after_an_edit_should_run_the_oracle() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    repo.write("c/c.go", "package c\n\nfunc C() {}\n");
    answer(&registry, &repo);
    let give_up = Instant::now() + Duration::from_secs(20);
    while registry.report().oracle_runs == 0 || registry.oracle_busy.load(Ordering::SeqCst) {
        assert!(Instant::now() < give_up, "the oracle never ran");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(registry.report().oracle_divergences, 0);
}

#[test]
fn a_bulk_change_should_rebuild_in_the_background() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    for i in 0..BULK_MIN_FILES + 1 {
        repo.write(&format!("bulk/f{i}.go"), "package bulk\n");
    }
    assert_eq!(ask(&registry, &repo, &on()), Lookup::NoAnswerYet);
    assert_eq!(warm(&registry, &repo), repo.full());
}
