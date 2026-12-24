use std::path::Path;

use super::*;
use crate::arch_model::{ArchModel, PruneConfig, build_model};
use crate::scip::encode;
use crate::test_dir::TestDir;

fn range(line: u32, start: u32, end: u32) -> scip::Range {
    scip::Range {
        start: (line, start),
        end: (line, end),
    }
}

fn reference(line: u32, column: u32, len: u32, symbol: &str) -> Vec<u8> {
    encode::occurrence(range(line, column, column + len), symbol, 0, None)
}

/// A one-line definition whose body spans the whole line.
fn definition(line: u32, column: u32, len: u32, symbol: &str) -> Vec<u8> {
    let body = range(line, 0, 200);
    encode::occurrence(
        range(line, column, column + len),
        symbol,
        scip::ROLE_DEFINITION,
        Some(body),
    )
}

struct Repo {
    dir: TestDir,
    files: Vec<(PathBuf, String)>,
}

impl Repo {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = TestDir::new("kibitzer-scip-");
        let config = dir.join(".kibitzer");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(
            config.join("inspect.json"),
            r#"{"architecture":{"scip":["index.scip"]}}"#,
        )
        .unwrap();
        let files = files
            .iter()
            .map(|(name, source)| {
                let path = dir.join(name);
                std::fs::write(&path, source).unwrap();
                (path, source.to_string())
            })
            .collect();
        Self { dir, files }
    }

    fn index(&self, project_root: &str, documents: &[Vec<u8>]) {
        let bytes = encode::index(project_root, documents);
        std::fs::write(self.dir.join("index.scip"), bytes).unwrap();
    }

    fn own_root(&self) -> String {
        format!("file://{}", self.dir.display())
    }

    fn model(&self) -> ArchModel {
        let paths: Vec<PathBuf> = self.files.iter().map(|f| f.0.clone()).collect();
        let graph = crate::import_graph::build(&self.dir, &paths).unwrap();
        let prune = PruneConfig {
            include_private: true,
        };
        build_model(&self.dir, &self.files, &graph, &prune).unwrap()
    }
}

/// `(caller name, callee name or raw text, resolved, source)`.
fn edges(model: &ArchModel) -> Vec<(String, String, bool, EdgeSource)> {
    let name = |id: &str| id.rsplit("::").next().unwrap().to_string();
    model
        .call_edges
        .iter()
        .map(|e| (name(&e.from), name(&e.to), e.resolved, e.source))
        .collect()
}

fn row(from: &str, to: &str, resolved: bool) -> (String, String, bool, EdgeSource) {
    (from.into(), to.into(), resolved, EdgeSource::Scip)
}

const RUST: &str = "pub fn a() { let é = b(); S.d::<u8>(); external(); let f = b; }\npub fn b() {}\npub struct S;\nimpl S { pub fn d(&self) {} }\n";

fn rust_document() -> Vec<u8> {
    let column = |needle: &str| RUST.find(needle).unwrap() as u32;
    encode::document(
        "lib.rs",
        scip::ENCODING_UTF8,
        &[
            reference(0, column("d::<"), 1, "p S#d()."),
            definition(0, 7, 1, "p a()."),
            // UTF-8 byte columns: the two-byte `é` precedes this call.
            reference(0, column("b()"), 1, "p b()."),
            reference(0, column("external"), 8, "std external()."),
            reference(0, column("b; }"), 1, "p b()."),
            definition(1, 7, 1, "p b()."),
            definition(3, 16, 1, "p S#d()."),
        ],
    )
}

#[test]
fn should_attribute_each_call_on_one_line_when_rust_index_covers_it() {
    let repo = Repo::new(&[("lib.rs", RUST)]);
    repo.index(&repo.own_root(), &[rust_document()]);
    let model = repo.model();
    assert_eq!(
        edges(&model),
        vec![
            row("a", "b", true),
            row("a", "S.d", true),
            row("a", "external", false),
        ]
    );
    assert!(model.call_edges[2].external);
}

#[test]
fn should_change_nothing_when_artifact_is_missing_or_empty() {
    let repo = Repo::new(&[("lib.rs", RUST)]);
    assert!(
        repo.model()
            .call_edges
            .iter()
            .all(|e| e.source != EdgeSource::Scip)
    );
    let (overlay, warnings) = Overlay::load(&repo.dir, &[repo.dir.join("index.scip")], &repo.files);
    assert!(overlay.is_none());
    assert!(warnings[0].contains("skipping"), "{warnings:?}");

    repo.index(&repo.own_root(), &[]);
    let (overlay, warnings) = Overlay::load(&repo.dir, &[repo.dir.join("index.scip")], &repo.files);
    assert!(overlay.is_none() && warnings.is_empty(), "{warnings:?}");
}

#[test]
fn should_warn_and_skip_when_project_root_is_elsewhere() {
    let repo = Repo::new(&[("lib.rs", RUST)]);
    repo.index("file:///", &[rust_document()]);
    let (overlay, warnings) = Overlay::load(&repo.dir, &[repo.dir.join("index.scip")], &repo.files);
    assert!(overlay.is_none());
    assert!(warnings[0].contains("project_root"), "{warnings:?}");
}

#[test]
fn should_warn_and_skip_document_when_source_is_newer_than_artifact() {
    let repo = Repo::new(&[("lib.rs", RUST)]);
    repo.index(&repo.own_root(), &[rust_document()]);
    let later = SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(repo.dir.join("lib.rs"))
        .unwrap()
        .set_modified(later)
        .unwrap();
    let (overlay, warnings) = Overlay::load(&repo.dir, &[repo.dir.join("index.scip")], &repo.files);
    assert!(overlay.is_none());
    assert!(warnings[0].contains("newer than"), "{warnings:?}");
}

const GO: &str = "package p\n\ntype T struct{}\n\nfunc (T) Get() {}\n\ntype U struct{}\n\nfunc (U) Get() {}\n\nfunc Run(t T, u U) {\n\tt.Get(); u.Get()\n\tPrint()\n\tlocal()\n}\n\nfunc Print() {}\n\nfunc local() {}\n";

#[test]
fn should_let_scip_win_when_it_disagrees_with_the_heuristic() {
    let repo = Repo::new(&[("p.go", GO)]);
    let document = encode::document(
        "p.go",
        0,
        &[
            definition(4, 9, 3, "p T#Get()."),
            definition(8, 9, 3, "p U#Get()."),
            reference(11, 3, 3, "p T#Get()."),
            reference(11, 12, 3, "p U#Get()."),
            // The name matches `Print` above, but the index says it is another package's.
            reference(12, 1, 5, "fmt Print()."),
        ],
    );
    repo.index(&repo.own_root(), &[document]);
    let model = repo.model();
    let targets: Vec<&str> = model.call_edges.iter().map(|e| e.to.as_str()).collect();
    assert!(targets[0].ends_with("::T.Get"), "{targets:?}");
    assert!(targets[1].ends_with("::U.Get"), "{targets:?}");
    assert_eq!(targets[2], "Print");
    assert!(!model.call_edges[2].resolved && model.call_edges[2].external);
    // No occurrence for `local()`, so the heuristic edge stays.
    assert_eq!(model.call_edges[3].source, EdgeSource::Heuristic);
    assert!(model.call_edges[3].resolved);
}

#[test]
fn should_convert_utf16_columns_when_the_document_declares_them() {
    let file = FileIndex {
        source: "é😀 f()",
        line_starts: vec![0],
        ..FileIndex::default()
    };
    assert_eq!(file.position((0, 4), scip::ENCODING_UTF16), (1, 7));
    assert_eq!(file.position((0, 3), scip::ENCODING_UTF32), (1, 7));
    assert_eq!(file.position((0, 7), scip::ENCODING_UTF8), (1, 7));
}

#[test]
fn should_place_a_subdirectory_project_root_under_the_repo() {
    let dir = TestDir::new("kibitzer-scip-root-");
    std::fs::create_dir_all(dir.join("web")).unwrap();
    let inside = format!("file://{}/web", dir.display());
    assert_eq!(root_prefix(&dir, &inside), Some(PathBuf::from("web")));
    assert_eq!(
        root_prefix(Path::new(&dir.join("web")), &inside[..inside.len() - 4]),
        None
    );
}

#[test]
fn should_match_the_callee_when_a_chain_is_split_across_lines() {
    let go = "package p\n\ntype T struct{}\n\nfunc (T) A() T { return T{} }\n\nfunc (T) B() {}\n\nfunc Run(t T) {\n\tt.A().\n\t\tB()\n}\n";
    let repo = Repo::new(&[("p.go", go)]);
    let document = encode::document(
        "p.go",
        0,
        &[
            definition(6, 9, 1, "p T#B()."),
            reference(10, 2, 1, "p T#B()."),
        ],
    );
    repo.index(&repo.own_root(), &[document]);
    let model = repo.model();
    let split = model
        .call_edges
        .iter()
        .find(|e| e.to.ends_with('B'))
        .unwrap();
    assert_eq!(split.source, EdgeSource::Scip);
}

#[test]
fn should_ignore_operator_references_that_precede_a_parenthesis() {
    let source = "pub fn a(x: i32) -> i32 { x - (1) }\n";
    let repo = Repo::new(&[("lib.rs", source)]);
    let minus = source.find("- (").unwrap() as u32;
    let document = encode::document(
        "lib.rs",
        scip::ENCODING_UTF8,
        &[
            definition(0, 7, 1, "p a()."),
            reference(0, minus, 1, "core Sub#sub()."),
        ],
    );
    repo.index(&repo.own_root(), &[document]);
    assert!(repo.model().call_edges.is_empty());
}

#[test]
fn should_keep_the_heuristic_edge_when_scip_points_at_a_value_binding() {
    let go = "package p\n\nfunc Print() {}\n\nfunc Run() {\n\tPrint()\n}\n";
    let repo = Repo::new(&[("p.go", go)]);
    let document = encode::document(
        "p.go",
        0,
        &[
            definition(4, 0, 4, "p binding."),
            reference(5, 1, 5, "p binding."),
        ],
    );
    repo.index(&repo.own_root(), &[document]);
    let edge = &repo.model().call_edges[0];
    assert!(edge.resolved && edge.source == EdgeSource::Heuristic);
}
