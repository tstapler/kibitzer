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
    assert_eq!(
        tree.sweep(1.0).unwrap(),
        Swept {
            changed: 0,
            walked: true
        }
    );
    // Same length and same mtime: only the change time gives it away.
    repo.write("a/a.go", "package a\n\nfunc Ran() {}\n");
    age(&path, old);
    assert_eq!(
        tree.sweep(1.0).unwrap(),
        Swept {
            changed: 1,
            walked: true
        }
    );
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

/// A walk is never cheap enough to repeat, and the interval never elapses on its own.
fn rate_limited() -> Cadence {
    Cadence {
        min_interval: Duration::from_secs(3600),
        cheap_walk: Duration::ZERO,
    }
}

fn age_dirs() {
    std::thread::sleep(crate::arch_fence::RACY_WINDOW + Duration::from_millis(100));
}

fn settled(repo: &Repo) -> Worktree {
    age_dirs();
    let mut tree = Worktree::build(&repo.root).unwrap();
    tree.state.model(true);
    tree
}

fn revalidated(repo: &Repo, tree: &mut Worktree) -> Swept {
    let swept = tree.revalidate(1.0, rate_limited()).unwrap();
    assert_eq!(*tree.state.model(true), repo.full());
    swept
}

#[test]
fn an_unchanged_tree_should_skip_the_walk() {
    let repo = Repo::new();
    let mut tree = settled(&repo);
    assert!(!revalidated(&repo, &mut tree).walked);
}

#[test]
fn a_skipped_walk_should_still_see_edits_deletes_and_new_siblings() {
    let repo = Repo::new();
    let mut tree = settled(&repo);
    repo.write("a/a.go", "package a\n\nfunc Run() {}\nfunc More() {}\n");
    let swept = revalidated(&repo, &mut tree);
    assert_eq!(
        (swept.walked, swept.changed),
        (false, 1),
        "an edit in place"
    );
    repo.write("a/twin.go", "package a\n\nfunc Run() {}\n");
    assert!(
        revalidated(&repo, &mut tree).walked,
        "a new file moves its directory"
    );
    std::fs::remove_file(repo.root.join("a/twin.go")).unwrap();
    assert_eq!(revalidated(&repo, &mut tree).changed, 1, "a delete");
    repo.write("c/new/n.go", "package n\n\nfunc N() {}\n");
    assert!(
        revalidated(&repo, &mut tree).walked,
        "a new directory moves the root"
    );
}

#[test]
fn a_git_operation_should_force_a_walk() {
    let repo = Repo::new();
    let mut tree = settled(&repo);
    repo.git(&["add", "-A"]);
    age_dirs();
    assert!(revalidated(&repo, &mut tree).walked);
}

#[test]
fn a_linked_worktree_should_resolve_its_own_git_dir() {
    let repo = Repo::new();
    repo.git(&["add", "-A"]);
    repo.git(&[
        "-c",
        "user.email=t@example.com",
        "-c",
        "user.name=t",
        "commit",
        "-qm",
        "c",
    ]);
    let linked = repo.dir.canonicalize().unwrap().join("linked");
    repo.git(&["worktree", "add", "-q", linked.to_str().unwrap()]);
    let fence = crate::arch_fence::GitFence::resolve(&linked).unwrap();
    let before = fence.state().unwrap();
    let mut cmd = crate::git_cmd::git_command(&linked);
    cmd.args(["checkout", "-q", "-b", "other"]);
    assert!(cmd.output().unwrap().status.success());
    assert_ne!(fence.state().unwrap(), before);
}

#[test]
fn an_answer_older_than_the_bound_should_be_skipped_as_stale() {
    let repo = Repo::new();
    let registry = repo.registry();
    warm(&registry, &repo);
    let config = ResidentConfig {
        staleness_bound_ms: 0,
        ..on()
    };
    assert!(matches!(
        ask(&registry, &repo, &config),
        Lookup::Skipped(SkipReason::StaleBeyondBound { .. })
    ));
}

#[test]
fn prewarm_should_build_before_the_first_query_and_record_time_to_first_answer() {
    let repo = Repo::new();
    let registry = repo.registry();
    registry.prewarm(&repo.root, &repo.root.join("a/a.go"), &on());
    let give_up = Instant::now() + Duration::from_secs(20);
    while registry
        .report()
        .slots
        .first()
        .is_none_or(|s| s.state != "ready")
    {
        assert!(Instant::now() < give_up);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(registry.report().slots[0].first_answer_ms, None);
    assert!(matches!(ask(&registry, &repo, &on()), Lookup::Answer(_)));
    assert!(registry.report().slots[0].first_answer_ms.is_some());
}

#[test]
fn prewarm_should_ignore_unsupported_files_and_a_repo_that_is_off() {
    let repo = Repo::new();
    let registry = repo.registry();
    registry.prewarm(&repo.root, &repo.root.join("notes.md"), &on());
    registry.prewarm(
        &repo.root,
        &repo.root.join("a/a.go"),
        &ResidentConfig::default(),
    );
    assert!(registry.report().slots.is_empty());
}

#[test]
fn a_repo_without_supported_source_should_get_no_slot() {
    let repo = Repo::new();
    std::fs::remove_file(repo.root.join("a/a.go")).unwrap();
    std::fs::remove_file(repo.root.join("b/b.go")).unwrap();
    repo.write("run.sh", "echo hi\n");
    let registry = repo.registry();
    assert_eq!(
        ask(&registry, &repo, &on()),
        Lookup::Skipped(SkipReason::UnsupportedLanguage)
    );
    assert!(registry.report().slots.is_empty());
}

/// Plan Task 4.3.1e: a second process rewrites the call target while the walk is rate limited.
#[test]
fn a_second_writer_should_never_leave_a_stale_target_or_a_stale_unique_edge() {
    let repo = Repo::new();
    let mut tree = settled(&repo);
    let before = tree.state.model(true);
    assert!(before.call_edges.iter().any(|e| e.resolved));
    let script = "mv a/a.go a/moved.go && printf 'package b\\n\\nfunc Run() {}\\n' > b/twin.go";
    let done = std::process::Command::new("sh")
        .args(["-c", script])
        .current_dir(&repo.root)
        .status()
        .unwrap();
    assert!(done.success());
    revalidated(&repo, &mut tree);
    let model = tree.state.model(true);
    let files = model.packages.values().flat_map(|p| &p.files);
    assert!(files.into_iter().all(|f| !f.ends_with("a/a.go")));
}

#[test]
fn an_ignore_file_edit_should_force_a_walk() {
    let repo = Repo::new();
    repo.write(".gitignore", "x\n");
    let mut tree = settled(&repo);
    repo.write(".gitignore", "a/a.go\n");
    assert!(revalidated(&repo, &mut tree).walked);
}

#[test]
fn an_interval_longer_than_the_bound_should_walk_before_the_bound() {
    let config = ResidentConfig {
        sweep_min_interval_ms: 60_000,
        staleness_bound_ms: 15_000,
        ..on()
    };
    let limits = Limits::from_config(&config);
    assert_eq!(limits.cadence.min_interval, limits.staleness_bound / 2);
}

#[test]
fn a_repo_that_got_no_slot_should_not_be_prewarmed_again_at_once() {
    let repo = Repo::new();
    let registry = repo.registry();
    let busy = ResidentConfig {
        warmup_concurrency: 0,
        ..on()
    };
    let file = repo.root.join("a/a.go");
    registry.prewarm(&repo.root, &file, &busy);
    registry.prewarm(&repo.root, &file, &on());
    assert!(registry.report().slots.is_empty());
}

#[test]
fn an_elapsed_interval_or_a_cheap_walk_should_walk_again() {
    let repo = Repo::new();
    let mut tree = settled(&repo);
    let elapsed = Cadence {
        min_interval: Duration::from_millis(1),
        ..rate_limited()
    };
    std::thread::sleep(Duration::from_millis(5));
    assert!(tree.revalidate(1.0, elapsed).unwrap().walked);
    let cheap = Cadence {
        cheap_walk: Duration::from_secs(3600),
        ..rate_limited()
    };
    assert!(tree.revalidate(1.0, cheap).unwrap().walked);
}
