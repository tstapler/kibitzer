//! Exercises the real `kibitzer install` / `uninstall` binary against a temp project,
//! covering the steering block's end-to-end contract.
#![allow(non_snake_case)]

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::process::{Command, Output};
use test_dir::TestDir;

fn kibitzer(dir: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn install_should_WriteBlockAndHooks_ThenUninstallRestoreOriginals() {
    let dir = TestDir::new("kibitzer-cli-steer-");
    std::fs::write(dir.join("CLAUDE.md"), "# rules\n").unwrap();

    assert!(kibitzer(&dir, &["install"]).status.success());
    let md = std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap();
    assert!(md.starts_with("# rules\n\n") && md.contains("report_false_positive"));
    assert!(dir.join(".claude/settings.json").exists());

    // Rerun is a no-op for the block.
    assert!(kibitzer(&dir, &["install"]).status.success());
    assert_eq!(std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(), md);

    assert!(kibitzer(&dir, &["uninstall"]).status.success());
    assert_eq!(
        std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
        "# rules\n"
    );
    assert!(
        !dir.join(".claude/settings.json").exists(),
        "empty settings left behind"
    );
    assert!(!dir.join(".claude").exists(), "empty .claude left behind");
}

#[test]
fn install_should_SkipBlock_When_NoSteeringFlagGiven() {
    let dir = TestDir::new("kibitzer-cli-steer-");
    assert!(
        kibitzer(&dir, &["install", "--no-steering"])
            .status
            .success()
    );
    assert!(!dir.join("CLAUDE.md").exists());
    assert!(dir.join(".claude/settings.json").exists());
}

#[test]
fn install_should_FailWithoutTouchingText_When_BlockMarkersAreHalfWritten() {
    let dir = TestDir::new("kibitzer-cli-steer-");
    let broken = "keep\n<!-- kibitzer-steering-start -->\nno end\n";
    std::fs::write(dir.join("CLAUDE.md"), broken).unwrap();
    assert!(!kibitzer(&dir, &["install"]).status.success());
    assert_eq!(
        std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
        broken
    );
    assert!(
        !dir.join(".claude/settings.json").exists(),
        "failed steering must not leave the hooks half-installed"
    );
}

#[cfg(unix)]
#[test]
fn uninstall_should_CleanSymlinkTarget_When_InstructionFileIsSymlink() {
    let dir = TestDir::new("kibitzer-cli-steer-");
    std::fs::write(dir.join("real.md"), "").unwrap();
    std::os::unix::fs::symlink("real.md", dir.join("CLAUDE.md")).unwrap();
    assert!(kibitzer(&dir, &["install"]).status.success());
    assert!(
        std::fs::read_to_string(dir.join("real.md"))
            .unwrap()
            .contains("kibitzer-steering-start")
    );
    assert!(kibitzer(&dir, &["uninstall"]).status.success());
    assert!(
        std::fs::symlink_metadata(dir.join("CLAUDE.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(dir.join("real.md")).unwrap(), "");
}

#[test]
fn install_should_RoundTripBytes_When_FileHasNoTrailingNewlineOrUsesCrlf() {
    for original in ["x", "# P\r\nline\r\n", "# P\r\nline"] {
        let dir = TestDir::new("kibitzer-cli-steer-");
        std::fs::write(dir.join("CLAUDE.md"), original).unwrap();
        assert!(kibitzer(&dir, &["install"]).status.success());
        let md = std::fs::read(dir.join("CLAUDE.md")).unwrap();
        if original.contains("\r\n") {
            let lf_only = md
                .iter()
                .enumerate()
                .any(|(i, b)| *b == b'\n' && (i == 0 || md[i - 1] != b'\r'));
            assert!(
                !lf_only,
                "mixed line endings: {:?}",
                String::from_utf8_lossy(&md)
            );
        }
        assert!(kibitzer(&dir, &["uninstall"]).status.success());
        assert_eq!(
            std::fs::read(dir.join("CLAUDE.md")).unwrap(),
            original.as_bytes()
        );
    }
}
