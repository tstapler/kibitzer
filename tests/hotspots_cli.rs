use std::process::Command;

#[test]
fn top_level_hotspots_ranks_rust_files_like_architecture_hotspots() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("lib.rs"), "fn f(a: bool) { if a {} }\n").unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "lib.rs"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "x",
        ],
    ] {
        let status = Command::new("git")
            .args(args)
            .current_dir(repo.path())
            .status();
        assert!(status.unwrap().success());
    }
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
            .args(args)
            .arg(repo.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let short = run(&["hotspots"]);
    assert!(short.contains("lib.rs"), "{short}");
    assert_eq!(short, run(&["architecture", "hotspots", "--path"]));
}
