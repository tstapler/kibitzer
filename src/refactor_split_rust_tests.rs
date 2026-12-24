use super::*;
use crate::arch_model::{ModelCache, load_cached_model};
use crate::refactor_split::{RefactorPlan, apply, plan_split, revert, simulate_split, verify};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::Arc;

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).to_string()
}

const UTIL: &str = r#"use std::collections::HashMap;

/// Counts words.
#[derive(Debug, Default)]
pub struct Counter {
    counts: HashMap<String, usize>,
    pub total: usize,
}

impl Counter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, w: &str) {
        *self.counts.entry(w.to_string()).or_insert(0) += 1;
        self.total += 1;
    }

    fn distinct(&self) -> usize {
        self.counts.len()
    }

    pub fn report(&self) -> String {
        format!("{} of {}", self.distinct(), self.total)
    }
}

fn normalize(w: &str) -> String {
    w.to_lowercase()
}

pub fn count_words(text: &str) -> Counter {
    let mut c = Counter::new();
    for w in text.split_whitespace() {
        c.add(&normalize(w));
    }
    c
}

pub fn distinct_words(text: &str) -> usize {
    count_words(text).distinct()
}
"#;

/// Crate whose `util` module holds a `Counter` type plus free functions that use it.
fn fixture() -> crate::test_dir::TestDir {
    let dir = crate::test_dir::TestDir::new("kibitzer-split-rust-");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let w = |p: &str, c: &str| std::fs::write(dir.join(p), c).unwrap();
    w(
        "Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    w("src/util.rs", UTIL);
    w(
        "src/main.rs",
        "mod util;\n\nfn main() {\n    let c = util::count_words(\"a b a\");\n    println!(\"{} {}\", c.report(), util::distinct_words(\"x y\"));\n}\n",
    );
    w(".gitignore", "target\nCargo.lock\n");
    run_git(&dir, &["init", "-q"]);
    run_git(&dir, &["add", "-A"]);
    run_git(&dir, &["commit", "-q", "-m", "init"]);
    dir
}

fn model(dir: &Path) -> ArchModel {
    let cache = ModelCache::new();
    Arc::try_unwrap(load_cached_model(&cache, dir, true).unwrap()).unwrap_or_else(|a| (*a).clone())
}

fn counter_group() -> Vec<PartitionGroup> {
    vec![PartitionGroup {
        name: "counter".into(),
        symbols: vec!["Counter".into()],
    }]
}

fn package_key(m: &ArchModel) -> String {
    m.packages
        .keys()
        .find(|k| k.ends_with("::util"))
        .expect("util module")
        .clone()
}

#[test]
fn simulate_accepts_a_one_way_split_and_rejects_bad_partitions() {
    let dir = fixture();
    let m = model(&dir);
    let pkg = package_key(&m);
    let ok = simulate_split(&m, &pkg, &counter_group());
    assert!(ok.feasible, "{}", ok.blocker);

    let unknown = simulate_split(
        &m,
        &pkg,
        &[PartitionGroup {
            name: "x".into(),
            symbols: vec!["Nope".into()],
        }],
    );
    assert!(!unknown.feasible && unknown.blocker.contains("Nope"));

    let keyword = simulate_split(
        &m,
        &pkg,
        &[PartitionGroup {
            name: "match".into(),
            symbols: vec!["Counter".into()],
        }],
    );
    assert!(!keyword.feasible && keyword.blocker.contains("keyword"));

    let collision = simulate_split(
        &m,
        &pkg,
        &[PartitionGroup {
            name: "normalize".into(),
            symbols: vec!["Counter".into()],
        }],
    );
    assert!(!collision.feasible && collision.blocker.contains("collides"));
}

#[test]
fn simulate_blocks_mutual_dependency_between_parts() {
    let dir = fixture();
    // `normalize` stays behind but `Counter::add` is made to call it, and `count_words` uses Counter.
    let util = UTIL.replace(
        "*self.counts",
        "let _ = normalize(w);\n        *self.counts",
    );
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    let m = model(&dir);
    let sim = simulate_split(&m, &package_key(&m), &counter_group());
    assert!(!sim.feasible, "{sim:?}");
    assert_eq!(sim.violations_introduced, 1);
    assert!(sim.blocker.contains("normalize"), "{}", sim.blocker);
}

#[test]
fn plan_moves_the_type_and_keeps_old_paths_working() {
    let dir = fixture();
    let m = model(&dir);
    let plan = plan_split(&m, &dir, &package_key(&m), &counter_group()).unwrap();
    let child = plan
        .edits
        .iter()
        .find(|e| e.file == "src/util/counter.rs")
        .expect("child module file");
    let child_src = child.content.as_deref().unwrap();
    assert!(
        child_src.contains("use std::collections::HashMap;"),
        "{child_src}"
    );
    assert!(child_src.contains("/// Counts words."), "{child_src}");
    assert!(child_src.contains("pub(super) fn distinct"), "{child_src}");
    assert!(
        !child_src.contains("pub(super) counts"),
        "a private field no other part touches stays private:\n{child_src}"
    );
    let rest = plan
        .edits
        .iter()
        .find(|e| e.file == "src/util.rs")
        .unwrap()
        .content
        .clone()
        .unwrap();
    assert!(
        rest.contains("mod counter;") && rest.contains("pub use self::counter::Counter;"),
        "{rest}"
    );
    assert!(!rest.contains("pub struct Counter"), "{rest}");
    assert_eq!(plan.verification_steps.len(), 1);
    assert!(plan.verification_steps[0].starts_with("cargo check"));
    assert!(
        plan.exported_surface_changes
            .iter()
            .any(|s| s.contains("distinct")),
        "{:?}",
        plan.exported_surface_changes
    );
}

#[test]
fn apply_verify_and_revert_round_trip_with_cargo_check() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let dir = fixture();
    let m = model(&dir);
    let p = plan_split(&m, &dir, &package_key(&m), &counter_group()).unwrap();

    let out = apply(&dir, &p.plan_id).unwrap();
    assert!(
        out.applied && !out.rolled_back,
        "{}",
        out.verification.output
    );
    assert!(!out.verification.skipped, "cargo check must actually run");
    assert!(dir.join("src/util/counter.rs").is_file());
    assert!(
        std::fs::read_to_string(dir.join("src/util.rs"))
            .unwrap()
            .contains("mod counter;")
    );
    let again = verify(&dir, &p.plan_id).unwrap();
    assert!(again.passed && !again.skipped, "{}", again.output);

    let reverted = revert(&dir, &p.plan_id).unwrap();
    assert!(!reverted.files.is_empty());
    assert_eq!(
        std::fs::read_to_string(dir.join("src/util.rs")).unwrap(),
        UTIL
    );
    assert!(!dir.join("src/util/counter.rs").exists());
    assert!(run_git(&dir, &["status", "--porcelain"]).trim().is_empty());
}

#[test]
fn a_split_that_does_not_compile_is_rolled_back() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let dir = fixture();
    let m = model(&dir);
    let p = plan_split(&m, &dir, &package_key(&m), &counter_group()).unwrap();
    // Stands in for a reference the identifier scan cannot see: drop the re-export line.
    let path = {
        let mut p = p.clone();
        let rest = p
            .edits
            .iter_mut()
            .find(|e| e.file == "src/util.rs")
            .unwrap();
        rest.content = rest
            .content
            .as_ref()
            .map(|c| c.replace("pub use self::counter::Counter;\n", ""));
        p
    };
    let json = serde_json::to_string(&path).unwrap();
    let state = run_git(&dir, &["rev-parse", "--git-dir"]);
    let plan_file = dir
        .join(state.trim())
        .join("kibitzer-refactor/plans")
        .join(format!("{}.json", p.plan_id));
    std::fs::write(plan_file, json).unwrap();

    let out = apply(&dir, &p.plan_id).unwrap();
    assert!(
        out.rolled_back && !out.applied,
        "{}",
        out.verification.output
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("src/util.rs")).unwrap(),
        UTIL
    );
    assert!(!dir.join("src/util/counter.rs").exists());
}

#[test]
fn apply_refuses_a_dirty_tree() {
    let dir = fixture();
    let m = model(&dir);
    let p = plan_split(&m, &dir, &package_key(&m), &counter_group()).unwrap();
    std::fs::write(dir.join("notes.txt"), "dirty").unwrap();
    let e = apply(&dir, &p.plan_id).unwrap_err();
    assert_eq!(e.code, "dirty_tree");
    assert_eq!(
        std::fs::read_to_string(dir.join("src/util.rs")).unwrap(),
        UTIL
    );
}

#[test]
fn crate_root_and_mod_rs_children_live_beside_the_file() {
    assert_eq!(
        child_dir(Path::new("src/util.rs")),
        PathBuf::from("src/util")
    );
    assert_eq!(
        child_dir(Path::new("src/util/mod.rs")),
        PathBuf::from("src/util")
    );
    assert_eq!(child_dir(Path::new("src/lib.rs")), PathBuf::from("src"));
}

#[test]
fn items_with_cfg_or_scoped_visibility_are_refused() {
    let dir = fixture();
    let util =
        format!("#[cfg(test)]\npub struct OnlyTest;\n\npub(super) fn scoped() {{}}\n\n{UTIL}");
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    let m = model(&dir);
    let pkg = package_key(&m);
    let group = |sym: &str| {
        vec![PartitionGroup {
            name: "g".into(),
            symbols: vec![sym.into()],
        }]
    };
    let cfg = plan_split(&m, &dir, &pkg, &group("OnlyTest")).unwrap_err();
    assert_eq!(cfg.code, "infeasible");
    assert!(cfg.message.contains("cfg attribute"), "{}", cfg.message);
    let vis = plan_split(&m, &dir, &pkg, &group("scoped")).unwrap_err();
    assert!(vis.message.contains("pub(super)"), "{}", vis.message);
}

#[test]
fn trait_impls_and_attributes_travel_with_their_type() {
    let dir = fixture();
    let util = format!(
        "{UTIL}\nimpl std::fmt::Display for Counter {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n        write!(f, \"{{}}\", self.total)\n    }}\n}}\n"
    );
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    let m = model(&dir);
    let p = plan_split(&m, &dir, &package_key(&m), &counter_group()).unwrap();
    let child = p
        .edits
        .iter()
        .find(|e| e.file == "src/util/counter.rs")
        .and_then(|e| e.content.clone())
        .unwrap();
    assert!(
        child.contains("impl std::fmt::Display for Counter"),
        "{child}"
    );
    assert!(child.contains("#[derive(Debug, Default)]"), "{child}");
    let rest = &p
        .edits
        .iter()
        .find(|e| e.file == "src/util.rs")
        .unwrap()
        .content;
    assert!(!rest.as_ref().unwrap().contains("Display"));
}

/// Backtest on a real tree: `KIBITZER_RUST_SPLIT_REPO=/path/to/ripgrep cargo test -- --ignored
/// --nocapture backtest_rust_split`. Tries moving each type out of each module on its own,
/// then compiles a sample of the planned splits (`KIBITZER_RUST_SPLIT_SAMPLE`, default 12).
#[test]
#[ignore = "needs a local clone and cargo build time; see docs/refactor-tools.md"]
fn backtest_rust_split_on_repo() {
    let Ok(root) = std::env::var("KIBITZER_RUST_SPLIT_REPO") else {
        return;
    };
    let sample: usize = std::env::var("KIBITZER_RUST_SPLIT_SAMPLE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let repo = PathBuf::from(root).canonicalize().unwrap();
    let m = model(&repo);
    let mut stats = BTreeMap::<String, usize>::new();
    let mut feasible: Vec<(String, String)> = vec![];
    for package in m.packages.keys() {
        let Some(file) = module_file(&m, package) else {
            continue;
        };
        *stats.entry("modules".into()).or_default() += 1;
        let Ok(parsed) = read_module(&repo, &file) else {
            *stats.entry("unparseable".into()).or_default() += 1;
            continue;
        };
        let types: Vec<String> = parsed
            .items
            .iter()
            .filter(|i| i.name.is_some() && !i.cfg_gated)
            .map(|i| i.owner.clone())
            .filter(|n| n.chars().next().is_some_and(|c| c.is_uppercase()))
            .collect();
        for ty in types {
            *stats.entry("candidates".into()).or_default() += 1;
            let part = [PartitionGroup {
                name: "moved_part".into(),
                symbols: vec![ty.clone()],
            }];
            let sim = simulate_split(&m, package, &part);
            if !sim.feasible {
                let why = if sim.blocker.contains("cycle") {
                    "blocked_cycle".to_string()
                } else {
                    format!(
                        "blocked: {}",
                        sim.blocker.chars().take(48).collect::<String>()
                    )
                };
                *stats.entry(why).or_default() += 1;
                continue;
            }
            match plan_edits(&m, &repo, package, &file, &part) {
                Ok(_) => {
                    *stats.entry("planned".into()).or_default() += 1;
                    feasible.push((package.clone(), ty));
                }
                Err(e) => *stats.entry(format!("plan_err_{}", e.code)).or_default() += 1,
            }
        }
    }
    eprintln!("stats: {stats:?}");
    let step = (feasible.len() / sample.max(1)).max(1);
    let picks: Vec<_> = feasible.iter().step_by(step).take(sample).collect();
    let (mut ok, mut baseline_broken, mut bad) = (0, 0, vec![]);
    for (package, ty) in picks {
        let file = module_file(&m, package).unwrap();
        let part = [PartitionGroup {
            name: "moved_part".into(),
            symbols: vec![ty.clone()],
        }];
        let plan = plan_edits(&m, &repo, package, &file, &part).unwrap();
        let mut restore = vec![];
        for e in &plan.edits {
            let path = repo.join(&e.file);
            restore.push((path.clone(), std::fs::read_to_string(&path).ok()));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, e.content.as_deref().unwrap()).unwrap();
        }
        let step = plan.verification_steps[0].replace("--quiet", "--quiet --offline");
        let check = || {
            Command::new("sh")
                .arg("-c")
                .arg(&step)
                .current_dir(&repo)
                .env("CARGO_TARGET_DIR", repo.join("target"))
                .output()
                .unwrap()
        };
        let out = check();
        for (path, original) in restore {
            match original {
                Some(o) => std::fs::write(path, o).unwrap(),
                None => std::fs::remove_file(path).unwrap(),
            }
        }
        if out.status.success() {
            ok += 1;
        } else if !check().status.success() {
            baseline_broken += 1;
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            let first = err.lines().find(|l| l.starts_with("error")).unwrap_or("?");
            bad.push(format!("{package}::{ty}: {first}"));
        }
    }
    eprintln!(
        "compiled ok: {ok}, failed: {}, unbuildable before the split: {baseline_broken}",
        bad.len()
    );
    for b in bad {
        eprintln!("  FAIL {b}");
    }
}

#[test]
fn modules_outside_src_or_under_src_bin_are_refused() {
    assert!(layout_error(Path::new("src/util.rs")).is_none());
    assert!(layout_error(Path::new("crates/x/src/bin/main.rs")).is_none());
    assert!(layout_error(Path::new("benches/b.rs")).is_some());
    assert!(layout_error(Path::new("examples/e.rs")).is_some());
    assert!(layout_error(Path::new("src/bin/tool.rs")).is_some());
}

/// Splits `S` out of a one-module crate whose `util.rs` is `util`, then `cargo check`s it.
fn split_s_compiles(util: &str) -> String {
    split_compiles(util, "mod util;\n\nfn main() {}\n", "S")
}

/// Like `split_s_compiles` with a custom `main.rs` and the moved symbol named `symbol`.
fn split_compiles(util: &str, main: &str, symbol: &str) -> String {
    let dir = fixture();
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    std::fs::write(dir.join("src/main.rs"), main).unwrap();
    run_git(&dir, &["commit", "-qam", "custom"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec![symbol.into()],
    }];
    let p = plan_split(&m, &dir, &package_key(&m), &group).unwrap();
    let out = apply(&dir, &p.plan_id).unwrap();
    assert!(
        out.applied && !out.rolled_back,
        "{}",
        out.verification.output
    );
    std::fs::read_to_string(dir.join("src/util/grp.rs")).unwrap()
}

#[test]
fn cfg_gated_use_keeps_its_attribute_in_the_child() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_s_compiles(
        "#[cfg(windows)]\nuse std::os::windows::ffi::OsStrExt;\n\npub struct S;\n",
    );
    assert!(
        child.contains("#[cfg(windows)]\nuse std::os::windows::ffi::OsStrExt;"),
        "{child}"
    );
}

#[test]
fn names_from_inline_mods_and_macros_are_imported_by_moved_items() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_s_compiles(
        "use std::cell::Cell;\n\nmod inner {\n    pub fn q() -> i32 {\n        1\n    }\n}\n\nthread_local! {\n    static T: Cell<i32> = Cell::new(0);\n}\n\npub struct S;\n\nimpl S {\n    pub fn f(&self) -> i32 {\n        T.with(|t| t.get()) + inner::q()\n    }\n}\n",
    );
    assert!(child.contains("inner") && child.contains("T"), "{child}");
}

#[test]
fn extern_block_names_are_imported_by_moved_items() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_compiles(
        "extern \"C\" {\n    fn abs(x: i32) -> i32;\n}\n\npub fn s() -> i32 {\n    unsafe { abs(-1) }\n}\n",
        "mod util;\n\nfn main() {\n    let _ = util::s();\n}\n",
        "s",
    );
    assert!(child.contains("abs"), "{child}");
}

#[test]
fn module_declared_under_a_cfg_gate_is_refused() {
    let dir = fixture();
    std::fs::write(dir.join("src/util.rs"), "pub struct S;\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "#[cfg(feature = \"nope\")]\nmod util;\n\nfn main() {}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "gated"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["S".into()],
    }];
    let err = plan_split(&m, &dir, &package_key(&m), &group).unwrap_err();
    assert!(err.message.contains("cfg-gated"), "{}", err.message);
}

#[test]
fn inner_cfg_on_an_ancestor_module_file_is_refused() {
    let dir = fixture();
    std::fs::remove_file(dir.join("src/util.rs")).unwrap();
    std::fs::create_dir_all(dir.join("src/util")).unwrap();
    std::fs::write(
        dir.join("src/util.rs"),
        "#![cfg(feature = \"nope\")]\nmod inner;\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/util/inner.rs"), "pub struct S;\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "mod util;\n\nfn main() {}\n").unwrap();
    run_git(&dir, &["add", "-A"]);
    run_git(&dir, &["commit", "-qm", "inner cfg ancestor"]);
    let m = model(&dir);
    let key = m
        .packages
        .keys()
        .find(|k| k.ends_with("::util::inner"))
        .expect("inner module")
        .clone();
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["S".into()],
    }];
    let err = plan_split(&m, &dir, &key, &group).unwrap_err();
    assert!(err.message.contains("inner #![cfg"), "{}", err.message);
}

fn gated_decl_is_refused(main_rs: &str, expect_refused: bool) {
    let dir = fixture();
    std::fs::write(dir.join("src/util.rs"), "pub struct S;\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), main_rs).unwrap();
    run_git(&dir, &["commit", "-qam", "gated"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["S".into()],
    }];
    let res = plan_split(&m, &dir, &package_key(&m), &group);
    let refused = res
        .as_ref()
        .err()
        .is_some_and(|e| e.message.contains("cfg-gated"));
    assert_eq!(
        refused,
        expect_refused,
        "{main_rs:?}: {:?}",
        res.err().map(|e| e.message)
    );
}

#[test]
fn cfg_gate_shapes_are_all_refused() {
    for src in [
        "#[cfg(any(\n    feature = \"nope\",\n    feature = \"nope2\"\n))]\nmod util;\n\nfn main() {}\n",
        "#[cfg(feature = \"nope\")]\n/// docs\nmod util;\n\nfn main() {}\n",
        "#[cfg(feature = \"nope\")]\n// c\nmod util;\n\nfn main() {}\n",
        "#[cfg(feature = \"nope\")] mod util;\n\nfn main() {}\n",
    ] {
        gated_decl_is_refused(src, true);
    }
}

#[test]
fn cfg_attr_is_not_a_cfg_gate() {
    gated_decl_is_refused(
        "#[cfg_attr(docsrs, doc(cfg(unix)))]\nmod util;\n\nfn main() {}\n",
        false,
    );
}

#[test]
fn self_and_super_paths_in_moved_bodies_are_rebased() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_compiles(
        "pub fn a() -> u8 {\n    super::top() + self::b() + <u8 as super::Tr>::K\n}\n\npub fn b() -> u8 {\n    2\n}\n",
        "mod util;\n\npub trait Tr {\n    const K: u8;\n}\n\nimpl Tr for u8 {\n    const K: u8 = 3;\n}\n\nfn top() -> u8 {\n    1\n}\n\nfn main() {\n    let _ = util::a();\n}\n",
        "a",
    );
    assert!(child.contains("super::super::top()"), "{child}");
    assert!(
        child.contains("use super::{b};") && !child.contains("self::b"),
        "{child}"
    );
}

#[test]
fn format_string_captures_count_as_references() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let util = "const LIMIT: u8 = 3;\n\npub fn show() {\n    println!(\"{LIMIT} {{ESC}}\");\n}\n";
    let child = split_compiles(
        util,
        "mod util;\n\nfn main() {\n    util::show();\n}\n",
        "LIMIT",
    );
    assert!(child.contains("pub(super) const LIMIT"), "{child}");
}

#[test]
fn format_captures_parse_names_and_width_args() {
    let mut out = BTreeSet::new();
    format_captures("\"{a} {b:?} {{c}} {:>w$} {0} {:.p$}\"", &mut out);
    let got: Vec<&str> = out.iter().map(String::as_str).collect();
    assert_eq!(got, ["a", "b", "p", "w"]);
}

#[test]
fn self_qualified_reference_between_moved_items_compiles() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let util = "pub fn a() -> u8 {\n    self::b()\n}\n\nfn b() -> u8 {\n    2\n}\n";
    let main = "mod util;\n\nfn main() {\n    let _ = util::a();\n}\n";
    for groups in [
        vec![PartitionGroup {
            name: "grp".into(),
            symbols: vec!["a".into(), "b".into()],
        }],
        vec![
            PartitionGroup {
                name: "ga".into(),
                symbols: vec!["a".into()],
            },
            PartitionGroup {
                name: "gb".into(),
                symbols: vec!["b".into()],
            },
        ],
    ] {
        let dir = fixture();
        std::fs::write(dir.join("src/util.rs"), util).unwrap();
        std::fs::write(dir.join("src/main.rs"), main).unwrap();
        run_git(&dir, &["commit", "-qam", "custom"]);
        let m = model(&dir);
        let p = plan_split(&m, &dir, &package_key(&m), &groups).unwrap();
        let out = apply(&dir, &p.plan_id).unwrap();
        assert!(
            out.applied && !out.rolled_back,
            "{}",
            out.verification.output
        );
    }
}

#[test]
fn relative_use_of_a_sibling_mod_is_rebased() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_s_compiles(
        "mod inner {\n    pub fn q() -> u8 {\n        1\n    }\n}\nuse inner::q;\n\npub struct S;\n\nimpl S {\n    pub fn f(&self) -> u8 {\n        q()\n    }\n}\n",
    );
    assert!(child.contains("use super::inner::q;"), "{child}");
}

#[test]
fn moved_private_trait_stays_in_scope_for_the_remainder() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let util = "trait Speak {\n    fn speak(&self) -> u8;\n}\n\npub struct S;\n\nimpl Speak for S {\n    fn speak(&self) -> u8 {\n        1\n    }\n}\n\npub fn g() -> u8 {\n    S.speak()\n}\n";
    let dir = fixture();
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod util;\n\nfn main() {\n    let _ = util::g();\n}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "custom"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["Speak".into(), "S".into()],
    }];
    let p = plan_split(&m, &dir, &package_key(&m), &group).unwrap();
    let out = apply(&dir, &p.plan_id).unwrap();
    assert!(
        out.applied && !out.rolled_back,
        "{}",
        out.verification.output
    );
}

#[test]
fn private_associated_const_used_by_remainder_is_widened() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_s_compiles(
        "pub struct S;\n\nimpl S {\n    const MAX: usize = 3;\n}\n\npub fn user() -> usize {\n    S::MAX\n}\n",
    );
    assert!(child.contains("pub(super) const MAX"), "{child}");
}

#[test]
fn remainder_glob_use_of_moved_enum_counts_as_a_dependency() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let util = "use Shape::*;\n\nenum Shape {\n    Sq,\n    Ci,\n}\n\npub fn f(s: u8) -> u8 {\n    let v = if s == 0 { Sq } else { Ci };\n    match v {\n        Sq => 1,\n        Ci => 2,\n    }\n}\n";
    split_compiles(
        util,
        "mod util;\n\nfn main() {\n    let _ = util::f(0);\n}\n",
        "Shape",
    );
}

#[test]
fn bare_use_of_a_remainder_item_is_rebased_into_the_child() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let util = "pub enum Kind {\n    A,\n    B,\n}\n\nuse Kind::*;\n\npub fn h() -> u8 {\n    3\n}\n\npub fn g(k: Kind) -> u8 {\n    match k {\n        A => 1,\n        B => 2,\n    }\n}\n";
    let child = split_compiles(
        util,
        "mod util;\n\nfn main() {\n    let _ = (util::h(), util::g(util::Kind::A));\n}\n",
        "h",
    );
    assert!(child.contains("use super::Kind::*;"), "{child}");
}

#[test]
fn bare_use_of_an_item_moved_into_a_sibling_group_is_rebased() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let dir = fixture();
    let util = "pub enum Kind {\n    A,\n    B,\n}\n\nuse Kind::*;\n\npub fn h() -> u8 {\n    3\n}\n\npub fn g(k: Kind) -> u8 {\n    match k {\n        A => 1,\n        B => 2,\n    }\n}\n";
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod util;\n\nfn main() {\n    let _ = (util::h(), util::g(util::Kind::A));\n}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "custom"]);
    let m = model(&dir);
    let groups = vec![
        PartitionGroup {
            name: "kinds".into(),
            symbols: vec!["Kind".into()],
        },
        PartitionGroup {
            name: "hh".into(),
            symbols: vec!["h".into()],
        },
    ];
    let p = plan_split(&m, &dir, &package_key(&m), &groups).unwrap();
    let out = apply(&dir, &p.plan_id).unwrap();
    assert!(
        out.applied && !out.rolled_back,
        "{}",
        out.verification.output
    );
}

#[test]
fn moved_item_with_scoped_member_visibility_is_refused() {
    let dir = fixture();
    let util = "pub struct S;\n\nimpl S {\n    pub(super) fn f() -> u8 {\n        1\n    }\n}\n\npub struct T {\n    pub(super) x: u8,\n}\n\npub fn g() {}\n";
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    let m = model(&dir);
    let pkg = package_key(&m);
    for sym in ["S", "T"] {
        let group = vec![PartitionGroup {
            name: "grp".into(),
            symbols: vec![sym.into()],
        }];
        let sim = simulate_split(&m, &pkg, &group);
        assert!(!sim.feasible, "{sym}: {}", sim.blocker);
        let err = plan_split(&m, &dir, &pkg, &group).unwrap_err();
        assert!(err.message.contains("pub(super)"), "{}", err.message);
    }
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["g".into()],
    }];
    assert!(simulate_split(&m, &pkg, &group).feasible);
}

#[test]
fn plan_lists_importers_but_edits_only_the_module_files() {
    let dir = fixture();
    std::fs::write(
        dir.join("src/other.rs"),
        "use crate::util::Counter;\n\npub fn n() -> usize {\n    Counter::new().total\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod other;\nmod util;\n\nfn main() {\n    let _ = other::n();\n}\n",
    )
    .unwrap();
    run_git(&dir, &["add", "-A"]);
    run_git(&dir, &["commit", "-qm", "other"]);
    let m = model(&dir);
    let p = plan_split(&m, &dir, &package_key(&m), &counter_group()).unwrap();
    assert!(
        p.importers_touched.iter().any(|i| i.ends_with("other")),
        "{:?}",
        p.importers_touched
    );
    assert!(
        p.edits.iter().all(|e| !e.file.ends_with("other.rs")),
        "{:?}",
        p.edits.iter().map(|e| &e.file).collect::<Vec<_>>()
    );
}

fn parsed_item<'a>(p: &'a Parsed, name: &str) -> &'a Item {
    p.items
        .iter()
        .find(|i| i.name.as_deref() == Some(name))
        .unwrap()
}

#[test]
fn inner_docs_and_trailing_comments_do_not_travel_with_the_next_item() {
    let src = "//! Module docs\npub struct S;\npub fn a() {} // keep a\npub fn b() {}\n";
    let p = parse(src.to_string()).unwrap();
    let s = parsed_item(&p, "S");
    assert_eq!(&src[s.start..s.end], "pub struct S;");
    let b = parsed_item(&p, "b");
    assert_eq!(&src[b.start..b.end], "pub fn b() {}");
    let blk = "/*! Inner */\npub struct S;\n";
    let p = parse(blk.to_string()).unwrap();
    assert_eq!(parsed_item(&p, "S").start, blk.find("pub").unwrap());
}

#[test]
fn outer_docs_still_travel_with_their_item() {
    let src = "pub fn a() {} // keep a\n/// doc b\n#[inline]\npub fn b() {}\n";
    let p = parse(src.to_string()).unwrap();
    let b = parsed_item(&p, "b");
    assert_eq!(&src[b.start..b.end], "/// doc b\n#[inline]\npub fn b() {}");
}

#[test]
fn split_with_module_docs_compiles_and_keeps_them() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let child = split_s_compiles(
        "//! Module docs\npub struct S;\nuse std::fmt::Debug;\npub fn f<T: Debug>(_t: T) {}\n",
    );
    assert!(!child.contains("Module docs"), "{child}");
}

#[test]
fn names_in_attribute_strings_count_as_references() {
    let src = "pub fn d() -> u32 { 1 }\n\n#[derive(Default)]\n#[serde(default = \"d\", with = \"m::w\")]\npub struct S { pub a: u32 }\n";
    let p = parse(src.to_string()).unwrap();
    let s = parsed_item(&p, "S");
    assert!(s.idents.items.contains("d"), "{:?}", s.idents.items);
    assert!(s.idents.items.contains("w") && s.idents.items.contains("m"));
    let d = parsed_item(&p, "d");
    assert!(!d.idents.items.contains("w"));
}

fn plan_with(util: &str, symbol: &str) -> Result<RefactorPlan, RefactorError> {
    let dir = fixture();
    std::fs::write(dir.join("src/util.rs"), util).unwrap();
    std::fs::write(dir.join("src/main.rs"), "mod util;\n\nfn main() {}\n").unwrap();
    run_git(&dir, &["commit", "-qam", "custom"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec![symbol.into()],
    }];
    plan_split(&m, &dir, &package_key(&m), &group)
}

#[test]
fn inherent_method_definition_does_not_mention_a_same_named_trait() {
    let util = "pub trait V {\n    fn name(&self) -> u8;\n}\n\npub struct S;\n\nimpl S {\n    pub fn name(&self) -> u8 {\n        1\n    }\n}\n\npub fn g() -> u8 {\n    S.name()\n}\n";
    let p = plan_with(util, "S");
    assert!(p.is_ok(), "{:?}", p.err().map(|e| e.message));
}

#[test]
fn method_call_on_a_foreign_type_does_not_create_a_cycle_with_a_same_named_trait() {
    let util = "pub trait Sized2 {\n    fn len(&self) -> usize {\n        helper()\n    }\n}\n\nfn helper() -> usize {\n    0\n}\n\npub fn g() -> usize {\n    vec![1u8].len()\n}\n";
    let p = plan_with(util, "Sized2");
    assert!(p.is_ok(), "{:?}", p.err().map(|e| e.message));
}

#[test]
fn trait_method_called_inside_a_macro_imports_the_trait() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let util = "pub trait Desc {\n    fn describe(&self) -> String;\n}\n\nimpl Desc for u8 {\n    fn describe(&self) -> String {\n        String::new()\n    }\n}\n\npub fn show() {\n    let x = 5u8;\n    println!(\"{}\", x.describe());\n}\n";
    let child = split_compiles(util, "mod util;\n\nfn main() {}\n", "show");
    assert!(child.contains("Desc"), "{child}");
}

#[test]
fn impl_for_another_modules_same_named_type_stays_put() {
    let util = "pub struct A;\n\npub mod sub {\n    pub struct A;\n}\n\nimpl Default for sub::A {\n    fn default() -> Self {\n        sub::A\n    }\n}\n\npub fn f() -> A {\n    A\n}\n";
    let p = plan_with(util, "A");
    assert!(p.is_ok(), "{:?}", p.err().map(|e| e.message));
}

#[test]
fn self_path_shadowed_by_local_binding_is_refused() {
    let dir = fixture();
    std::fs::write(
        dir.join("src/util.rs"),
        "fn helper() -> i32 {\n    1\n}\n\npub fn f() -> i32 {\n    let helper = || 5;\n    helper() + self::helper()\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod util;\n\nfn main() {\n    let _ = util::f();\n}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "custom"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["f".into()],
    }];
    let err = plan_split(&m, &dir, &package_key(&m), &group).unwrap_err();
    assert!(
        err.message.contains("binds a local named `helper`"),
        "{}",
        err.message
    );
}

#[test]
fn self_path_shadowed_by_nested_item_is_refused() {
    let dir = fixture();
    std::fs::write(
        dir.join("src/util.rs"),
        "fn helper() -> i32 {\n    1\n}\n\npub fn f() -> i32 {\n    fn helper() -> i32 {\n        2\n    }\n    self::helper() + helper()\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod util;\n\nfn main() {\n    let _ = util::f();\n}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "custom"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["f".into()],
    }];
    let err = plan_split(&m, &dir, &package_key(&m), &group).unwrap_err();
    assert!(err.message.contains("`helper`"), "{}", err.message);
}

#[test]
fn simulate_refuses_a_cfg_gated_module_like_plan() {
    let dir = fixture();
    std::fs::write(dir.join("src/util.rs"), "pub struct S;\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "#[cfg(feature = \"nope\")]\nmod util;\n\nfn main() {}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "gated"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["S".into()],
    }];
    let sim = simulate_split(&m, &package_key(&m), &group);
    assert!(!sim.feasible, "{sim:?}");
    assert!(sim.blocker.contains("cfg-gated"), "{}", sim.blocker);
}

#[test]
fn inherent_method_definition_does_not_mention_a_same_named_free_fn() {
    let util = "pub struct S;\n\nimpl S {\n    pub fn new() -> S {\n        S\n    }\n}\n\npub fn new() -> S {\n    S::new()\n}\n";
    let p = plan_with(util, "S");
    assert!(p.is_ok(), "{:?}", p.err().map(|e| e.message));
}

#[test]
fn qualified_foreign_type_path_does_not_mention_a_same_named_local_alias() {
    let util = "use std::fmt;\n\npub struct S;\n\nimpl fmt::Display for S {\n    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {\n        write!(f, \"s\")\n    }\n}\n\npub type Result<T> = std::result::Result<T, String>;\n\npub fn g() -> Result<S> {\n    Ok(S)\n}\n";
    let p = plan_with(util, "S");
    assert!(p.is_ok(), "{:?}", p.err().map(|e| e.message));
}

#[test]
fn self_path_shadowed_by_const_generic_is_refused() {
    let dir = fixture();
    std::fs::write(
        dir.join("src/util.rs"),
        "const N: usize = 1;\n\npub fn f<const N: usize>() -> usize {\n    N + self::N\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod util;\n\nfn main() {\n    let _ = util::f::<2>();\n}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "constgen"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["f".into()],
    }];
    let err = plan_split(&m, &dir, &package_key(&m), &group).unwrap_err();
    assert!(
        err.message.contains("binds a local named `N`"),
        "{}",
        err.message
    );
}

#[test]
fn module_under_a_cfg_gated_inline_mod_is_refused() {
    let dir = fixture();
    std::fs::create_dir_all(dir.join("src/plat")).unwrap();
    std::fs::write(dir.join("src/plat/util.rs"), "pub struct S;\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "#[cfg(windows)]\nmod plat {\n    pub mod util;\n}\n\nfn main() {}\n",
    )
    .unwrap();
    run_git(&dir, &["commit", "-qam", "inline gated"]);
    let m = model(&dir);
    let group = vec![PartitionGroup {
        name: "grp".into(),
        symbols: vec!["S".into()],
    }];
    let err = plan_split(&m, &dir, &package_key(&m), &group).unwrap_err();
    assert!(err.message.contains("cfg-gated"), "{}", err.message);
}
