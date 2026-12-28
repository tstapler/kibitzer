//! Rust production-code predicates (`RustProdContext`, ADR-005): tree-based `cfg(test)` and
//! `#[test]` detection, path exclusion and generated-file markers. A leaf module: it imports
//! nothing from `checkers` or `arch_model`, so checkers and `symbol_extract` can both use it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Component, Path};
use std::sync::Mutex;
use std::time::Duration;

use tree_sitter::Node;

use crate::node_kind::RustKind;

/// How far down a file the generated-code markers are looked for. Protobuf outputs put the
/// marker after a license block (line 22 in terraform's `tfplugin5.pb.go`, 34 in kubernetes'
/// cri-api); 60 leaves headroom.
pub(crate) const GENERATED_HEADER_LINES: usize = 60;

/// Bounds `cfg(all(all(..)))` recursion on adversarial input.
const MAX_CFG_DEPTH: usize = 16;

/// Per-file size cap for Rust checks (Task 1.7b). Equals `checker::MAX_NATIVE_CHECK_BYTES`
/// (pinned by a test), the read-time cap the live hook already applies.
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;

/// Nesting-depth cap for tree walks. Calibrated on the corpus (`docs/backtesting.md`,
/// "Untrusted-input caps"): real code stays far below it, recursive walks stay inside a
/// 2 MiB test-thread stack at it.
pub const MAX_TREE_DEPTH: usize = 512;

/// Per-file wall-time cap, applied to the parse (hard abort) and to each checker run
/// (post-hoc: a checker cannot be preempted, so an over-cap run has its findings dropped).
pub const FILE_TIME_CAP: Duration = Duration::from_secs(10);

#[cfg(test)]
thread_local! {
    static TIME_CAP_OVERRIDE: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// [`FILE_TIME_CAP`], or a per-thread override in tests so the time path is reachable.
pub fn file_time_cap() -> Duration {
    #[cfg(test)]
    if let Some(cap) = TIME_CAP_OVERRIDE.with(|c| c.get()) {
        return cap;
    }
    FILE_TIME_CAP
}

#[cfg(test)]
pub fn set_time_cap_override(cap: Option<Duration>) {
    TIME_CAP_OVERRIDE.with(|c| c.set(cap));
}

/// Which untrusted-input cap a Rust file exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustCap {
    Size,
    Depth,
    Time,
}

impl RustCap {
    pub fn label(self) -> &'static str {
        match self {
            RustCap::Size => "size",
            RustCap::Depth => "depth",
            RustCap::Time => "time",
        }
    }
}

/// Error form of [`RustCap`], so `GrammarCache::parse` can refuse a file and callers
/// downcast it to skip with a note instead of failing the run.
#[derive(Debug)]
pub struct RustCapExceeded(pub RustCap);

impl std::fmt::Display for RustCapExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rust {} cap exceeded", self.0.label())
    }
}

impl std::error::Error for RustCapExceeded {}

/// The `note:` line for a file skipped by `cap`.
pub fn skip_note(file: &Path, cap: RustCap) -> String {
    let scope = if file.extension().is_some_and(|e| e == "rs") {
        " for Rust checks"
    } else {
        ""
    };
    format!(
        "note: {} skipped{scope}: {} cap exceeded",
        file.display(),
        cap.label()
    )
}

thread_local! {
    static SKIP_NOTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static SKIP_CAPS: RefCell<Vec<RustCap>> = const { RefCell::new(Vec::new()) };
}

/// Bounds `SKIP_CAPS` for a thread that never drains it (the daemon).
const MAX_PENDING_SKIP_CAPS: usize = 64;

/// Caps recorded on this thread since the last drain, so a run's dispatch record can count
/// skipped files without re-parsing them (Task 1.8c).
pub fn drain_skip_caps() -> Vec<RustCap> {
    SKIP_CAPS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Records and prints the skip note once per (file, cap) per process; a file is visited by
/// many checkers, one line is enough. Notes also collect per thread for tests.
pub fn record_skip(file: &Path, cap: RustCap) {
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let note = skip_note(file, cap);
    SKIP_NOTES.with(|n| n.borrow_mut().push(note.clone()));
    SKIP_CAPS.with(|c| {
        let mut caps = c.borrow_mut();
        if caps.len() < MAX_PENDING_SKIP_CAPS {
            caps.push(cap);
        }
    });
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.get_or_insert_with(HashSet::new).insert(note.clone()) {
        eprintln!("{note}");
    }
}

/// Drains the notes recorded on this thread.
#[cfg(test)]
pub fn take_skip_notes() -> Vec<String> {
    SKIP_NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

/// True when `source` is over the per-file size cap.
pub fn exceeds_size_cap(source: &str) -> bool {
    source.len() > MAX_FILE_BYTES
}

/// Deepest nesting level under `root` (survey and tests only).
#[cfg(test)]
pub fn tree_depth(root: Node) -> usize {
    let mut cursor = root.walk();
    let (mut depth, mut max) = (0usize, 0usize);
    loop {
        if cursor.goto_first_child() {
            depth += 1;
            max = max.max(depth);
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return max;
            }
            depth -= 1;
        }
    }
}

/// True when the tree under `root` nests deeper than `max_depth`. Iterative, so the
/// check itself survives the input it guards against.
pub fn exceeds_depth(root: Node, max_depth: usize) -> bool {
    let mut cursor = root.walk();
    let mut depth = 0usize;
    loop {
        if cursor.goto_first_child() {
            depth += 1;
            if depth > max_depth {
                return true;
            }
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
            depth -= 1;
        }
    }
}

/// True if a `//` or `#` comment line in the header reads `Code generated ... DO NOT EDIT.`
/// (the form Go tooling standardized on, <https://go.dev/s/generatedcode>, reused by
/// generators for other comment languages).
pub fn has_code_generated_header(source: &str) -> bool {
    source.lines().take(GENERATED_HEADER_LINES).any(|line| {
        let trimmed = line.trim_start();
        let after_comment = trimmed
            .strip_prefix("//")
            .or_else(|| trimmed.strip_prefix('#'));
        after_comment.is_some_and(|rest| {
            let rest = rest.trim_start();
            rest.starts_with("Code generated ") && rest.trim_end().ends_with("DO NOT EDIT.")
        })
    })
}

/// True if the header carries a Rust generator marker (`@generated`, `automatically
/// generated`) or the cross-language `Code generated ... DO NOT EDIT.` line.
pub fn is_generated_rust(source: &str) -> bool {
    has_code_generated_header(source)
        || source.lines().take(GENERATED_HEADER_LINES).any(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with("//") && {
                let lower = trimmed.to_ascii_lowercase();
                lower.contains("@generated") || lower.contains("automatically generated")
            }
        })
}

/// False for Cargo's non-production targets: `tests/`, `benches/`, `examples/` directories
/// and `build.rs`. Expects a repo-relative path, since an ancestor directory named `tests`
/// outside the repo would match too.
#[allow(dead_code)] // first consumers land in later Epic 1 stories
pub fn is_production_path(path: &Path) -> bool {
    if path.file_name().is_some_and(|f| f == "build.rs") {
        return false;
    }
    !path.components().any(
        |c| matches!(c, Component::Normal(n) if n == "tests" || n == "benches" || n == "examples"),
    )
}

/// Decides whether a node of one parsed Rust file is production code (not `cfg(test)`
/// or `#[test]`). Build once per file: the file-level `#![cfg(test)]` verdict is cached.
pub struct RustProdContext<'a> {
    src: &'a [u8],
    file_is_test: bool,
}

impl<'a> RustProdContext<'a> {
    /// `any_node` may be any node of the file; its root is used.
    pub fn new(any_node: Node, src: &'a [u8]) -> Self {
        let mut root = any_node;
        while let Some(p) = root.parent() {
            root = p;
        }
        let mut cursor = root.walk();
        let file_is_test = root
            .named_children(&mut cursor)
            .any(|c| RustKind::of(c) == RustKind::InnerAttributeItem && is_test_attribute(c, src));
        Self { src, file_is_test }
    }

    pub fn is_production(&self, node: Node) -> bool {
        !self.file_is_test && !in_test_item(node, self.src)
    }
}

/// A node on, or inside, an item preceded by a test attribute (`#[cfg(test)]`,
/// `#[cfg(all(test, ..))]`, `#[test]`, `#[tokio::test]`). Doc comments and other
/// attributes between the test attribute and the item are skipped.
fn in_test_item(node: Node, src: &[u8]) -> bool {
    let mut cur = Some(node);
    while let Some(n) = cur {
        let mut sib = n.prev_named_sibling();
        while let Some(s) = sib {
            if is_test_attribute(s, src) {
                return true;
            }
            let kind = RustKind::of(s);
            if !matches!(
                kind,
                RustKind::AttributeItem | RustKind::LineComment | RustKind::BlockComment
            ) {
                break;
            }
            sib = s.prev_named_sibling();
        }
        cur = n.parent();
    }
    false
}

fn is_test_attribute(item: Node, src: &[u8]) -> bool {
    let kind = RustKind::of(item);
    if !matches!(kind, RustKind::AttributeItem | RustKind::InnerAttributeItem) {
        return false;
    }
    let mut cursor = item.walk();
    let Some(attr) = item
        .named_children(&mut cursor)
        .find(|c| RustKind::of(*c) == RustKind::Attribute)
    else {
        return false;
    };
    let Some(path) = attr.named_child(0).and_then(|p| p.utf8_text(src).ok()) else {
        return false;
    };
    let path: String = path.chars().filter(|c| !c.is_whitespace()).collect();
    let args = attr.child_by_field_name("arguments");
    if path == "cfg" {
        return args.is_some_and(|a| {
            split_args(a)
                .first()
                .is_some_and(|p| requires_test(p, src, 0))
        });
    }
    kind == RustKind::AttributeItem && path.rsplit("::").next() == Some("test")
}

/// Splits a `token_tree` such as `(test, feature = "x")` into its comma-separated groups.
/// The `,` is an anonymous token with no `RustKind` variant, so it is compared by string.
fn split_args(tt: Node) -> Vec<Vec<Node>> {
    let mut groups = vec![Vec::new()];
    let mut cursor = tt.walk();
    let children: Vec<Node> = tt.children(&mut cursor).collect();
    let inner = children
        .get(1..children.len().saturating_sub(1))
        .unwrap_or(&[]);
    for c in inner {
        if !c.is_named() && c.kind() == "," {
            groups.push(Vec::new());
        } else {
            groups.last_mut().expect("seeded non-empty").push(*c);
        }
    }
    groups.retain(|g| !g.is_empty());
    groups
}

/// True when the cfg predicate can only hold in a test build: `test`, or `all(..)` with a
/// requiring member. `any(..)` needs every member to require it; `not(..)` never does.
fn requires_test(pred: &[Node], src: &[u8], depth: usize) -> bool {
    if depth > MAX_CFG_DEPTH {
        return false;
    }
    match pred {
        [id] if RustKind::of(*id) == RustKind::Identifier => id.utf8_text(src) == Ok("test"),
        [id, tt]
            if RustKind::of(*id) == RustKind::Identifier
                && RustKind::of(*tt) == RustKind::TokenTree =>
        {
            let members = split_args(*tt);
            match id.utf8_text(src) {
                Ok("all") => members.iter().any(|m| requires_test(m, src, depth + 1)),
                Ok("any") => {
                    !members.is_empty() && members.iter().all(|m| requires_test(m, src, depth + 1))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    fn parse(src: &str) -> tree_sitter::Tree {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .unwrap();
        parser.parse(src, None).unwrap()
    }

    /// Whether the first node whose text is `needle` is production code.
    fn production_at(src: &str, needle: &str) -> bool {
        let tree = parse(src);
        let offset = src.find(needle).expect("needle in source");
        let node = tree
            .root_node()
            .descendant_for_byte_range(offset, offset + needle.len())
            .unwrap();
        RustProdContext::new(node, src.as_bytes()).is_production(node)
    }

    #[test]
    fn is_production_should_BeFalse_When_CfgAllTestAndTrueWhenCfgAnyTest() {
        assert!(!production_at(
            "#[cfg(all(test, feature = \"x\"))] mod t { fn f() { 1000; } }",
            "1000"
        ));
        assert!(production_at("#[cfg(any(test, unix))] fn g() { 7; }", "7"));
    }

    #[test]
    fn is_production_should_BeFalse_When_CfgTestShapesVary() {
        assert!(!production_at("#[cfg(test)]\nmod t { fn f() { 9; } }", "9"));
        assert!(!production_at("#[cfg( test )] fn f() { 9; }", "9"));
        assert!(!production_at(
            "#[cfg(all(unix, all(test)))] fn f() { 9; }",
            "9"
        ));
        assert!(!production_at("#[cfg(any(test, test))] fn f() { 9; }", "9"));
        assert!(production_at("#[cfg(not(test))] fn f() { 9; }", "9"));
        assert!(production_at(
            "#[cfg(feature = \"test\")] fn f() { 9; }",
            "9"
        ));
        assert!(production_at("#[cfg(unix)] fn f() { 9; }", "9"));
    }

    #[test]
    fn is_production_should_BeFalse_When_TestFnOrInnerCfgTestOrDocCommentBetween() {
        assert!(!production_at("#[test]\nfn t() { 9; }", "9"));
        assert!(!production_at("#[tokio::test]\nasync fn t() { 9; }", "9"));
        assert!(!production_at(
            "#[cfg(test)]\n/// docs\n#[allow(dead_code)]\nfn t() { 9; }",
            "9"
        ));
        assert!(!production_at("#![cfg(test)]\nfn t() { 9; }", "9"));
        assert!(production_at("#[inline]\nfn t() { 9; }", "9"));
        assert!(production_at("fn t() { 9; }\n#[cfg(test)] mod m {}", "9"));
    }

    #[test]
    fn is_production_should_NotOverflowOrHang_When_CfgNestedPastDepthCap() {
        let nested = format!("{}test{}", "all(".repeat(2000), ")".repeat(2000));
        let src = format!("#[cfg({nested})] fn f() {{ 9; }}");
        assert!(production_at(&src, "9"));
    }

    /// Task 1.7a benchmark: `RustProdContext` on a servo-sized file (the largest servo `.rs`
    /// is 294,558 bytes, see docs/backtesting.md "Untrusted-input caps"). The bound is loose
    /// on purpose (debug build, shared CI); the measured release time is recorded in the doc.
    #[test]
    fn rust_prod_context_should_Finish_When_ServoSizedFile() {
        let mut src = String::new();
        let mut i = 0;
        while src.len() < 300_000 {
            src.push_str(&format!(
                "#[derive(Debug)]\npub struct S{i} {{ a: u32 }}\nimpl S{i} {{ fn f(&self) -> u32 {{ self.a + {i} }} }}\n\
                 #[cfg(test)]\nmod t{i} {{ #[test] fn t() {{ assert_eq!(1, 1); }} }}\n"
            ));
            i += 1;
        }
        let tree = parse(&src);
        let start = std::time::Instant::now();
        let ctx = RustProdContext::new(tree.root_node(), src.as_bytes());
        let mut stack = vec![tree.root_node()];
        let (mut nodes, mut prod) = (0usize, 0usize);
        while let Some(n) = stack.pop() {
            nodes += 1;
            prod += usize::from(ctx.is_production(n));
            let mut c = n.walk();
            stack.extend(n.named_children(&mut c));
        }
        let elapsed = start.elapsed();
        eprintln!("RustProdContext: {nodes} nodes ({prod} production) in {elapsed:?}");
        assert!(prod > 0 && prod < nodes);
        assert!(elapsed < std::time::Duration::from_secs(30), "{elapsed:?}");
    }

    #[test]
    fn is_production_path_should_BeFalse_When_TestsBenchesExamplesBuildRs() {
        for p in [
            "crates/a/tests/it.rs",
            "crates/a/benches/b.rs",
            "examples/e.rs",
            "build.rs",
            "crates/a/build.rs",
        ] {
            assert!(!is_production_path(Path::new(p)), "{p}");
        }
        assert!(is_production_path(Path::new("crates/a/src/lib.rs")));
        assert!(is_production_path(Path::new("src/testsuite.rs")));
    }

    #[test]
    fn is_generated_rust_should_BeTrue_When_AtGeneratedMarkerOnLine1() {
        assert!(is_generated_rust(
            "// This file is @generated by prost-build.\nfn f() {}\n"
        ));
        assert!(is_generated_rust(
            "// Automatically generated by the Perfect Hash Function crate.\n"
        ));
        assert!(is_generated_rust(
            "// Code generated by protoc-gen-x. DO NOT EDIT.\n"
        ));
        assert!(!is_generated_rust("// An ordinary header.\nfn f() {}\n"));
        assert!(!is_generated_rust("fn f() { let s = \"@generated\"; }\n"));
    }

    #[test]
    fn rust_syntax_should_ImportNothingFromCheckersOrArchModel_When_LeafAudited() {
        let src = include_str!("rust_syntax.rs");
        let prod = src
            .split("#[cfg(test)]\n#[allow(non_snake_case)]")
            .next()
            .unwrap();
        for line in prod.lines().filter(|l| l.trim_start().starts_with("use ")) {
            assert!(
                !line.contains("checkers") && !line.contains("arch_model"),
                "leaf module must not import: {line}"
            );
        }
    }
}
