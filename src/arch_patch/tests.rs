//! Each scenario edits one file at a time and requires the patched model to equal a fresh
//! assemble of the same facts, exactly, for both prunes.

use std::path::PathBuf;

use super::*;
use crate::arch_assemble::{path_ordered, read_files};
use crate::arch_model::build_model_from_files;
use crate::arch_state::{ApplyOutcome, FileChange, ModelState, RebuildReason};
use crate::test_dir::TestDir;

struct Tree {
    _dir: TestDir,
    root: PathBuf,
    /// The files on disk, for a full build that owes nothing to the state under test.
    paths: BTreeSet<PathBuf>,
    state: ModelState,
}

impl Tree {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = TestDir::new("kibitzer-patch-");
        let root = dir.canonicalize().unwrap();
        let mut paths = Vec::new();
        for (rel, content) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            paths.push(path);
        }
        let read = read_files(&path_ordered(&root, &paths)).unwrap();
        let mut state = ModelState::load(&root, &read.readable, &read.unreadable_js).unwrap();
        state.model(false);
        state.model(true);
        Self {
            _dir: dir,
            root,
            paths: paths.into_iter().collect(),
            state,
        }
    }

    /// Writes (or with `None`, deletes) one file and checks the patched models.
    fn change(&mut self, rel: &str, content: Option<&str>) -> PatchStats {
        let path = self.root.join(rel);
        let change = match content {
            Some(content) => {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, content).unwrap();
                self.paths.insert(path.clone());
                FileChange::Upserted(content.to_string())
            }
            None => {
                std::fs::remove_file(&path).unwrap();
                self.paths.remove(&path);
                FileChange::Deleted
            }
        };
        let outcome = self.state.apply_file_change(&path, change);
        assert!(
            matches!(outcome, ApplyOutcome::Applied { .. }),
            "{outcome:?}"
        );
        let stats = self.state.last_patch.clone();
        self.assert_equals_full_build(rel);
        stats
    }

    fn assert_equals_full_build(&mut self, rel: &str) {
        let files: Vec<PathBuf> = self.paths.iter().cloned().collect();
        let files = path_ordered(&self.root, &files);
        for include_private in [false, true] {
            let got = self.state.model(include_private);
            let prune = PruneConfig { include_private };
            let want = build_model_from_files(&self.root, &files, &prune).unwrap();
            assert_eq!(*got, want, "{rel}, include_private {include_private}");
        }
    }
}

const MOD: (&str, &str) = ("go.mod", "module example.com/m\n\ngo 1.21\n");

#[test]
fn a_body_edit_should_resolve_only_that_file_and_dirty_no_name() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/a.go", "package a\n\nfunc Run() {}\n"),
        ("a/b.go", "package a\n\nfunc Use() { Run() }\n"),
    ]);
    let stats = tree.change("a/a.go", Some("package a\n\nfunc Run() { _ = 1 }\n"));
    assert_eq!(stats.names_dirty, BTreeSet::new());
    assert_eq!(stats.files_resolved, 1);
}

#[test]
fn a_new_symbol_should_re_resolve_only_the_files_that_call_its_name() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/a.go", "package a\n\nfunc Run() {}\n"),
        ("b/b.go", "package b\n\nfunc Use() { Run() }\n"),
        ("c/c.go", "package c\n\nfunc Other() { Use() }\n"),
    ]);
    let stats = tree.change("d/d.go", Some("package d\n\nfunc Run() {}\n"));
    assert_eq!(stats.names_dirty, BTreeSet::from(["Run".to_string()]));
    assert_eq!(stats.files_resolved, 2, "d.go and b.go");
    tree.change("d/d.go", None);
}

#[test]
fn a_shared_id_should_survive_while_another_file_defines_it() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/x_linux.go", "package a\n\nfunc Run() {}\n"),
        ("a/x_windows.go", "package a\n\nfunc Run() {}\n"),
        ("b/b.go", "package b\n\nfunc Use() { Run() }\n"),
    ]);
    tree.change("a/x_linux.go", None);
    tree.change("a/x_windows.go", Some("package a\n\nfunc Other() {}\n"));
}

#[test]
fn a_field_change_should_reach_accesses_in_other_files() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/t.go", "package a\n\ntype T struct{ n int }\n"),
        (
            "a/use.go",
            "package a\n\nfunc (t *T) Get() int { return t.n + t.m }\n",
        ),
    ]);
    tree.change("a/t.go", Some("package a\n\ntype T struct{ m int }\n"));
    tree.change("a/t.go", Some("package a\n\ntype T struct{ n, m int }\n"));
    tree.change("a/t.go", None);
}

#[test]
fn an_embed_change_should_move_promoted_accesses_in_other_files() {
    let base = "package a\n\ntype Base struct{ n int }\n\ntype Alt struct{ n int }\n";
    let mut tree = Tree::new(&[
        MOD,
        ("a/base.go", base),
        ("a/t.go", "package a\n\ntype T struct{ Base }\n"),
        (
            "a/use.go",
            "package a\n\nfunc (t *T) Get() int { return t.n }\n",
        ),
    ]);
    tree.change("a/t.go", Some("package a\n\ntype T struct{ Alt }\n"));
    tree.change("a/t.go", Some("package a\n\ntype T struct{}\n"));
}

#[test]
fn a_package_clause_change_should_update_aliases_and_type_edges_in_importers() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/a.go", "package a\n\ntype Base struct{}\n"),
        (
            "b/b.go",
            "package b\n\nimport \"example.com/m/a\"\n\ntype T struct{ a.Base }\n",
        ),
    ]);
    tree.change("a/a.go", Some("package renamed\n\ntype Base struct{}\n"));
    tree.change("a/a.go", None);
    tree.change("a/a.go", Some("package a\n\ntype Base struct{}\n"));
}

#[test]
fn a_type_that_becomes_an_interface_should_change_edge_kinds_elsewhere() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/a.go", "package a\n\ntype Base struct{}\n"),
        ("b/b.go", "package b\n\ntype T struct{ Base }\n"),
    ]);
    tree.change("a/a.go", Some("package a\n\ntype Base interface{ M() }\n"));
}

#[test]
fn a_value_reference_should_mark_the_function_used_from_another_file() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/a.go", "package a\n\nfunc handler() {}\n"),
        ("a/b.go", "package a\n\nfunc Use() {}\n"),
    ]);
    let used = "package a\n\nfunc Use() { register(handler) }\n";
    tree.change("a/b.go", Some(used));
    tree.change("a/b.go", None);
}

#[test]
fn a_rust_descendant_reference_should_mark_the_ancestor_function_used() {
    let mut tree = Tree::new(&[
        (
            "Cargo.toml",
            "[package]\nname = \"m\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", "mod sub;\npub fn handler() {}\n"),
        ("src/sub.rs", "pub fn go() {}\n"),
    ]);
    let used = "pub fn go() { register(handler) }\n";
    tree.change("src/sub.rs", Some(used));
    tree.change("src/sub.rs", None);
}

#[test]
fn a_python_base_change_should_re_resolve_calls_in_importers() {
    let mut tree = Tree::new(&[
        ("pkg/__init__.py", ""),
        (
            "pkg/base.py",
            "class Base:\n    def go(self):\n        pass\n",
        ),
        (
            "pkg/use.py",
            "from pkg.base import Base\n\n\nclass T(Base):\n    def run(self):\n        self.go()\n",
        ),
    ]);
    tree.change("pkg/base.py", Some("class Base:\n    pass\n"));
    tree.change(
        "pkg/base.py",
        Some("class Base:\n    def go(self):\n        pass\n"),
    );
    tree.change("pkg/base.py", None);
}

#[test]
fn skipped_files_should_keep_the_counts_and_lists_in_order() {
    let mut tree = Tree::new(&[
        MOD,
        ("a/a.go", "package a\n\nfunc a1() {}\n"),
        ("a/b.go", "package a\n\nfunc b1() {}\n"),
        ("a/c.go", "package a\n\nfunc c1() {}\n"),
    ]);
    tree.change("a/b.go", Some("package a\n\nfunc (\n"));
    tree.change("a/a.go", Some("package a\n\nfunc (\n"));
    tree.change(
        "a/c.go",
        Some("// Code generated by x. DO NOT EDIT.\npackage a\n"),
    );
    tree.change("a/b.go", Some("package a\n\nfunc b1() {}\nfunc b2() {}\n"));
    tree.change("a/a.go", None);
}

/// Applies a change while `missing` is renamed away, as a rename-style save or checkout does.
/// The state still holds `missing`'s facts, and nothing announces it, so the patched model must
/// already be right once it is back.
fn change_while_missing(tree: &mut Tree, missing: &str, rel: &str, content: &str) {
    let (from, away) = (tree.root.join(missing), tree.root.join("away"));
    std::fs::rename(&from, &away).unwrap();
    let path = tree.root.join(rel);
    std::fs::write(&path, content).unwrap();
    for include_private in [false, true] {
        tree.state.model(include_private);
    }
    tree.state
        .apply_file_change(&path, FileChange::Upserted(content.to_string()));
    std::fs::rename(&away, &from).unwrap();
    tree.assert_equals_full_build(rel);
}

#[test]
fn a_ts_import_edge_should_survive_its_target_being_briefly_missing() {
    let mut tree = Tree::new(&[
        ("a.ts", "export const x = 1;\n"),
        ("lib/b.ts", "export function b() {}\n"),
    ]);
    change_while_missing(
        &mut tree,
        "lib/b.ts",
        "a.ts",
        "import { b } from './lib/b';\nexport const x = b();\n",
    );
    assert!(!tree.state.model(true).import_edges.is_empty());
}

#[test]
fn a_python_relative_import_edge_should_survive_its_target_being_briefly_missing() {
    let mut tree = Tree::new(&[
        ("pkg/__init__.py", ""),
        ("pkg/a.py", "x = 1\n"),
        ("pkg/sub/__init__.py", ""),
        ("pkg/sub/m.py", "def f():\n    pass\n"),
    ]);
    change_while_missing(&mut tree, "pkg/sub", "pkg/a.py", "from .sub import m\n");
    assert!(!tree.state.model(true).import_edges.is_empty());
}

#[cfg(unix)]
#[test]
fn an_import_through_a_symlinked_directory_should_survive_its_target_being_briefly_missing() {
    let mut tree = Tree::new(&[
        ("a.ts", "export const x = 1;\n"),
        ("real/b.ts", "export function b() {}\n"),
    ]);
    std::os::unix::fs::symlink("real", tree.root.join("link")).unwrap();
    change_while_missing(
        &mut tree,
        "real/b.ts",
        "a.ts",
        "import { b } from './link/b';\nexport const x = b();\n",
    );
    assert!(!tree.state.model(true).import_edges.is_empty());
}

#[test]
fn a_python_file_reread_without_its_init_should_ask_for_a_rebuild() {
    let mut tree = Tree::new(&[("pkg/__init__.py", ""), ("pkg/a.py", "x = 1\n")]);
    std::fs::remove_file(tree.root.join("pkg/__init__.py")).unwrap();
    let outcome = tree.state.apply_file_change(
        &tree.root.join("pkg/a.py"),
        FileChange::Upserted("x = 2\n".to_string()),
    );
    assert_eq!(
        outcome,
        ApplyOutcome::RebuildRequired(RebuildReason::ManifestChanged)
    );
}

#[test]
fn a_python_root_package_should_not_ask_for_a_rebuild() {
    let mut tree = Tree::new(&[
        ("__init__.py", ""),
        ("b.py", "x = 1\n"),
        ("pkg/__init__.py", ""),
        ("pkg/a.py", "x = 1\n"),
    ]);
    tree.change("pkg/a.py", Some("x = 2\n"));
    tree.change("b.py", Some("x = 2\n"));
}

#[test]
fn a_java_visibility_change_should_re_resolve_calls_in_other_files() {
    let util = "package p;\n\npublic class S {\n    public static void trim() {}\n}\n";
    let main = "package p;\n\npublic class Main {\n    void run() { S.trim(); }\n}\n";
    let mut tree = Tree::new(&[("p/S.java", util), ("p/Main.java", main)]);
    let hidden = util.replace("public static", "private static");
    tree.change("p/S.java", Some(&hidden));
    tree.change("p/S.java", Some(util));
}

#[test]
fn a_java_target_change_should_re_resolve_calls_in_other_files() {
    let util =
        "package com.acme.util;\n\npublic class Strings {\n    public static void trim() {}\n}\n";
    let mut tree = Tree::new(&[
        ("com/acme/util/Strings.java", util),
        (
            "com/acme/app/Main.java",
            "package com.acme.app;\n\nimport com.acme.util.Strings;\n\npublic class Main {\n    void run() { Strings.trim(); }\n}\n",
        ),
    ]);
    assert!(tree.state.model(true).call_edges.iter().any(|e| e.resolved));
    let other = util.replace("class Strings", "class Other");
    tree.change("com/acme/util/Strings.java", Some(&other));
    assert!(
        tree.state
            .model(true)
            .call_edges
            .iter()
            .all(|e| !e.resolved)
    );
    tree.change("com/acme/util/Strings.java", Some(util));
    tree.change("com/acme/util/Strings.java", None);
}
