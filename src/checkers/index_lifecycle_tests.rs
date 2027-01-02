//! Lifecycle of the persistent indexes (issue #368), driven through `Checker::check` in
//! scratch index directories: what gets bounded, pruned and swept, and what must survive.
#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::backtest::IndexIsolation;
use crate::checker::{CheckContext, Checker, Finding};
use crate::checkers::duplicate_cross_file_checker::{
    BatchSession, CrossFileDuplicateChecker, discover_repo_root,
};
use crate::checkers::index_store::index_path_in;
use crate::checkers::index_sweep::sweep;
use crate::checkers::introduce_special_case::IntroduceSpecialCaseChecker;
use crate::test_dir::TestDir;

const BLOCK: &str = "func doWork(id string) error {\n\
                     \tconn := openConnection(id)\n\
                     \tdefer conn.Close()\n\
                     \tresult := conn.Fetch(id)\n\
                     \tlog.Printf(\"fetched %v\", result)\n\
                     \treturn conn.Validate(result)\n";

/// The start of a real duplicate index, which the sweep checks before deleting.
const INDEX: &str = "{\"windows\":{},\"files\":{}}";
const DAY: Duration = Duration::from_secs(24 * 3600);

fn index_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("KIBITZER_DUPLICATE_INDEX_DIR").expect("isolated"))
}

fn check(path: &Path) -> Vec<Finding> {
    let source = std::fs::read_to_string(path).unwrap();
    let ctx = CheckContext {
        source: &source,
        tree: None,
    };
    CrossFileDuplicateChecker.check(path, &ctx).unwrap()
}

/// A temp repo holding `names`, each with the shared block.
fn repo(names: &[&str]) -> TestDir {
    let dir = TestDir::new("kibitzer-lifecycle-repo-");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    for name in names {
        std::fs::write(dir.join(name), format!("package p\n\n{BLOCK}")).unwrap();
    }
    dir
}

fn plant(name: &str, content: &str, age: Duration) -> PathBuf {
    std::fs::create_dir_all(index_dir()).unwrap();
    let path = index_dir().join(name);
    std::fs::write(&path, content).unwrap();
    backdate(&path, age);
    path
}

fn backdate(path: &Path, age: Duration) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
}

/// Sweeps without the stamp: tests outside `IndexIsolation` share this process's env, so
/// their checks can claim the hourly sweep first.
fn trigger_sweep() {
    sweep(
        &index_dir(),
        Path::new("/none"),
        SystemTime::now(),
        Duration::from_secs(60),
    );
}

#[test]
fn discover_repo_root_should_ReturnAbsoluteRepo_When_PathIsRelative() {
    let cwd = std::env::current_dir().unwrap();
    assert_eq!(discover_repo_root(Path::new("Cargo.toml")), cwd);
}

#[test]
fn sweep_should_RemoveTempFile_When_ItsWriterIsGone() {
    let _isolation = IndexIsolation::new().unwrap();
    let dead = plant("r-0123456789abcdef.json.tmp.999999999.0", INDEX, DAY);
    let live = plant(
        &format!("r-0123456789abcdef.json.tmp.{}.0", std::process::id()),
        INDEX,
        DAY,
    );
    let fresh = plant(
        "r-0123456789abcdef.json.tmp.999999999.1",
        INDEX,
        Duration::ZERO,
    );
    trigger_sweep();
    assert!(!dead.exists(), "dead writer's temp file");
    assert!(live.exists(), "live writer's temp file");
    assert!(fresh.exists(), "just-written temp file");
}

#[test]
fn sweep_should_RemoveIndex_When_ItsRepoRootIsGone() {
    let _isolation = IndexIsolation::new().unwrap();
    let gone = repo(&["a.go"]);
    check(&gone.join("a.go"));
    let index = index_path_in(&index_dir(), &gone);
    drop(gone);
    trigger_sweep();
    assert!(index.exists(), "only just seen to be missing");
    // The index was last used before it was first seen missing.
    backdate(&index, 3 * DAY);
    backdate(&index.with_extension("json.lock"), 3 * DAY);
    backdate(&index.with_extension("json.missing"), 2 * DAY);
    trigger_sweep();
    assert!(!index.exists());
    assert!(!index.with_extension("json.lock").exists());
}

#[test]
fn sweep_should_KeepIndex_When_ItsLockIsHeld() {
    let _isolation = IndexIsolation::new().unwrap();
    let index = plant("r-0123456789abcdef.json", INDEX, 90 * DAY);
    let lock_path = plant("r-0123456789abcdef.json.lock", "", 90 * DAY);
    let lock = std::fs::File::options()
        .write(true)
        .open(&lock_path)
        .unwrap();
    lock.lock().unwrap();
    trigger_sweep();
    assert!(index.exists() && lock_path.exists());
}

#[test]
fn sweep_should_RemoveOnlyIndexNamedFiles_When_UnusedForAMonth() {
    let _isolation = IndexIsolation::new().unwrap();
    let old = plant("r-0123456789abcdef.json", INDEX, 90 * DAY);
    let recent = plant("s-0123456789abcdef.json", INDEX, DAY);
    let foreign = plant("package.json", "{}", 90 * DAY);
    trigger_sweep();
    assert!(!old.exists());
    assert!(recent.exists());
    assert!(foreign.exists(), "not an index file");
}

#[test]
fn check_should_ForgetDeletedFiles_When_Live() {
    let _isolation = IndexIsolation::new().unwrap();
    let dir = repo(&["a.go", "b.go", "c.go"]);
    check(&dir.join("a.go"));
    check(&dir.join("b.go"));
    assert_eq!(check(&dir.join("c.go")).len(), 1);

    std::fs::remove_file(dir.join("b.go")).unwrap();
    assert!(check(&dir.join("c.go")).is_empty());
    let raw = std::fs::read_to_string(index_path_in(&index_dir(), &dir)).unwrap();
    assert!(!raw.contains("b.go"), "{raw}");
}

#[test]
fn check_should_BoundTheIndex_When_FallbackGrowsPastItsCap() {
    let _isolation = IndexIsolation::new().unwrap();
    let index = index_path_in(&index_dir(), Path::new("/kibitzer-no-git-root-fallback"));
    let filler = "x".repeat(10_000);
    let mut windows = serde_json::Map::new();
    let mut files = serde_json::Map::new();
    for i in 0..2_000 {
        let (file, text) = (format!("/gone/f{i}.go"), format!("{i}{filler}"));
        windows.insert(text.clone(), serde_json::json!([[file, 0]]));
        files.insert(file, serde_json::json!([text]));
    }
    std::fs::create_dir_all(index_dir()).unwrap();
    let raw = serde_json::json!({"windows": windows, "files": files}).to_string();
    assert!(raw.len() > 32 * 1024 * 1024);
    std::fs::write(&index, raw).unwrap();

    let loose = TestDir::new("kibitzer-lifecycle-loose-");
    std::fs::write(loose.join("a.go"), format!("package p\n\n{BLOCK}")).unwrap();
    check(&loose.join("a.go"));

    let len = std::fs::metadata(&index).unwrap().len();
    assert!(len <= 32 * 1024 * 1024, "{len}");
    assert!(std::fs::read_to_string(&index).unwrap().contains("a.go"));
}

#[test]
fn special_case_should_ForgetDeletedFiles_When_Live() {
    let _isolation = IndexIsolation::new().unwrap();
    let dir = TestDir::new("kibitzer-lifecycle-isc-");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/introduce-special-case/fires");
    let checker = IntroduceSpecialCaseChecker::default();
    let run = |name: &str| {
        let source = std::fs::read_to_string(dir.join(name)).unwrap();
        let tree = crate::test_support::parse_go(&source).unwrap();
        let ctx = CheckContext {
            source: &source,
            tree: Some(&tree),
        };
        checker.check(&dir.join(name), &ctx).unwrap()
    };
    for name in ["a.go", "b.go", "c.go"] {
        std::fs::copy(fixtures.join(name), dir.join(name)).unwrap();
    }
    run("a.go");
    run("b.go");
    assert!(!run("c.go").is_empty());

    std::fs::remove_file(dir.join("a.go")).unwrap();
    std::fs::remove_file(dir.join("b.go")).unwrap();
    assert!(run("c.go").is_empty(), "only one file left");
}

#[test]
fn sweep_should_KeepForeignFiles_When_NamedLikeAnIndex() {
    let _isolation = IndexIsolation::new().unwrap();
    let report = plant("report-0123456789abcdef.json", "{\"total\":1}", 90 * DAY);
    let lock = plant("cargo-0123456789abcdee.json.lock", "not a root", 90 * DAY);
    let versioned = plant(
        "other-0123456789abcddd.json",
        "{\"version\":2,\"name\":\"mine\"}",
        90 * DAY,
    );
    trigger_sweep();
    assert!(report.exists() && lock.exists() && versioned.exists());
    assert!(!report.with_extension("json.lock").exists(), "no litter");
}

#[test]
fn batch_finish_should_SaveDeletionsAndSweep() {
    let _isolation = IndexIsolation::new().unwrap();
    let dir = repo(&["a.go", "b.go", "c.go"]);
    for name in ["a.go", "b.go", "c.go"] {
        check(&dir.join(name));
    }
    std::fs::remove_file(dir.join("b.go")).unwrap();
    let stamp = index_dir().join(".last-sweep");

    let session = BatchSession::begin();
    check(&dir.join("c.go"));
    let _ = std::fs::remove_file(&stamp);
    session.finish().unwrap();

    let raw = std::fs::read_to_string(index_path_in(&index_dir(), &dir)).unwrap();
    assert!(!raw.contains("b.go") && raw.contains("a.go"), "{raw}");
    assert!(stamp.exists(), "a batch sweeps once it has saved");
}

#[test]
fn check_should_Sweep_When_ItHasSaved() {
    let _isolation = IndexIsolation::new().unwrap();
    let dir = repo(&["a.go"]);
    check(&dir.join("a.go"));
    assert!(index_dir().join(".last-sweep").exists());
}

fn special_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("KIBITZER_SPECIAL_CASE_INDEX_DIR").expect("isolated"))
}

const NIL_CHECK: &str = "package p\n\nfunc f(s *Service) {\n\tif s == nil {\n\t\tprintln()\n\t} else {\n\t\ts.Run()\n\t}\n}\n";

fn special_check(path: &Path) -> Vec<Finding> {
    let source = std::fs::read_to_string(path).unwrap();
    let tree = crate::test_support::parse_go(&source).unwrap();
    let ctx = CheckContext {
        source: &source,
        tree: Some(&tree),
    };
    IntroduceSpecialCaseChecker::default()
        .check(path, &ctx)
        .unwrap()
}

#[test]
fn special_case_should_TakeTheLockAndSweep() {
    let _isolation = IndexIsolation::new().unwrap();
    let dir = repo(&[]);
    let file = dir.join("a.go");
    std::fs::write(&file, NIL_CHECK).unwrap();
    let lock_path = index_path_in(&special_dir(), &dir).with_extension("json.lock");
    std::fs::create_dir_all(special_dir()).unwrap();
    let lock = std::fs::File::create(&lock_path).unwrap();
    lock.lock().unwrap();

    let (done, waited) = std::sync::mpsc::channel();
    let checking = std::thread::spawn(move || {
        special_check(&file);
        let _ = done.send(());
        dir
    });
    assert!(
        waited.recv_timeout(Duration::from_secs(1)).is_err(),
        "the check must wait for the lock"
    );
    lock.unlock().unwrap();
    checking.join().unwrap();
    assert!(special_dir().join(".last-sweep").exists());
}

#[test]
fn special_case_should_BoundTheIndex_When_ItGrowsPastItsCap() {
    let _isolation = IndexIsolation::new().unwrap();
    let index = index_path_in(&special_dir(), Path::new("/kibitzer-no-git-root-fallback"));
    let filler = "x".repeat(10_000);
    let mut occurrences = serde_json::Map::new();
    let mut files = serde_json::Map::new();
    for i in 0..2_000 {
        let (file, ty) = (format!("/gone/f{i}.go"), format!("{i}{filler}"));
        occurrences.insert(ty.clone(), serde_json::json!([[file, 1]]));
        files.insert(file, serde_json::json!([ty]));
    }
    std::fs::create_dir_all(special_dir()).unwrap();
    let raw = serde_json::json!({"version": 1, "occurrences": occurrences, "files": files});
    std::fs::write(&index, raw.to_string()).unwrap();

    let loose = TestDir::new("kibitzer-lifecycle-loose-isc-");
    std::fs::write(loose.join("a.go"), NIL_CHECK).unwrap();
    special_check(&loose.join("a.go"));

    let len = std::fs::metadata(&index).unwrap().len();
    assert!(len <= 32 * 1024 * 1024, "{len}");
}

#[test]
fn special_case_should_NotIndexTestFiles() {
    let _isolation = IndexIsolation::new().unwrap();
    let dir = repo(&[]);
    for name in ["a.go", "b.go", "c_test.go"] {
        std::fs::write(dir.join(name), NIL_CHECK).unwrap();
    }
    special_check(&dir.join("a.go"));
    special_check(&dir.join("b.go"));
    assert!(special_check(&dir.join("c_test.go")).is_empty());
    let raw = std::fs::read_to_string(index_path_in(&special_dir(), &dir)).unwrap();
    assert!(!raw.contains("c_test.go"), "{raw}");
    assert_eq!(special_check(&dir.join("a.go")).len(), 0, "two files");
}
