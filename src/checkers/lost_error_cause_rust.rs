//! `lost-error-cause-rust`: `.map_err(|_| E)` replaces an error without keeping the
//! source error. Exemptions and backtest: docs/lost-error-cause-rust-false-positives.md.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::rust_common::{
    SNIPPET_MAX, callee_last_segment, in_test_code, is_test_path, one_line, strip_await, text,
};
use super::rust_errors::{FindingParts, MessageBuilder};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::rust_syntax::is_generated_rust;
use crate::tree_walk::walk_preorder;

const NAME: &str = "lost-error-cause-rust";

pub struct LostErrorCauseRustChecker;

impl Checker for LostErrorCauseRustChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags `.map_err(|_| E)`, which drops the source error"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Rust)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.rs"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_test_path(file) || is_generated_rust(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("lost-error-cause-rust requires a parsed tree")?;
        let mut messages = MessageBuilder::default();
        let mut findings = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if let Some((line, symbol)) = dropped_cause(node, ctx.source)
                && !in_test_code(node, ctx.source)
            {
                findings.push(Finding {
                    line,
                    message: messages.build(&FindingParts {
                        check: NAME,
                        symbol: &symbol,
                        line,
                        problem: "`.map_err` discards the source error",
                        fix: "keep it as the new error's `source` (or use `?` with a `From` impl)",
                    }),
                });
            }
            true
        });
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(LostErrorCauseRustChecker)])
}

/// `(line of `map_err`, quoted call)` when `call` is `.map_err(closure)` and the closure never
/// reads its parameter.
fn dropped_cause(call: Node, source: &str) -> Option<(usize, String)> {
    if call.kind() != "call_expression" {
        return None;
    }
    let func = call.child_by_field_name("function")?;
    if func.kind() != "field_expression" {
        return None;
    }
    let field = func.child_by_field_name("field")?;
    if text(field, source) != "map_err" {
        return None;
    }
    let arg = call.child_by_field_name("arguments")?.named_child(0)?;
    if arg.kind() != "closure_expression" || !ignores_parameter(arg, source) {
        return None;
    }
    let receiver = strip_await(func.child_by_field_name("value")?);
    // A `()` error type is a declared decision to carry nothing.
    let unit = arg
        .child_by_field_name("body")
        .is_some_and(|b| b.kind() == "unit_expression");
    if unit || carries_no_cause(receiver, source) {
        return None;
    }
    let symbol = format!("`.map_err({})`", one_line(text(arg, source), SNIPPET_MAX));
    Some((field.start_position().row + 1, symbol))
}

fn ignores_parameter(closure: Node, source: &str) -> bool {
    let (Some(params), Some(body)) = (
        closure.child_by_field_name("parameters"),
        closure.child_by_field_name("body"),
    ) else {
        return false;
    };
    let params = text(params, source).trim_matches('|').trim();
    let name = params.split(':').next().unwrap_or("").trim();
    if name == "_" {
        return true;
    }
    // Tuple or struct patterns destructure the error, so they are left alone.
    !name.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !mentions(text(body, source), name)
}

/// Whole-word search, so an inline capture such as `format!("{e}")` counts as a use.
fn mentions(body: &str, name: &str) -> bool {
    body.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == name)
}

/// Callees whose error says nothing beyond "it failed", so dropping it loses nothing.
const NO_CAUSE_CALLEES: &[&str] = &[
    "try_from",
    "try_into",
    "try_unwrap",
    "set",
    "send",
    "try_send",
    "recv",
    "lock",
    "read",
    "write",
    "try_lock",
    "join",
    "timeout",
    "downcast",
    "into_inner",
    "into_string",
    "var",
    "new_from_slice",
    "new_from_slices",
    "decrypt_padded_mut",
    "decrypt_padded_vec_mut",
    "decrypt_padded_b2b_mut",
    "encrypt_padded_mut",
    "encrypt_padded_vec_mut",
    "encrypt_padded_b2b_mut",
    // AEAD, signature and `ring` failures are opaque (`aead::Error`, `signature::Error`, `Unspecified`).
    "encrypt_in_place",
    "decrypt_in_place",
    "encrypt_in_place_detached",
    "decrypt_in_place_detached",
    "open_in_place",
    "seal_in_place_append_tag",
    "seal_in_place_separate_tag",
    "try_sign",
    "sign_prehash_with_rng",
    "sign_ctx",
    "from_sec1_bytes",
    // `Url::from_*_path` fail with `()`.
    "from_file_path",
    "from_directory_path",
];

fn carries_no_cause(receiver: Node, source: &str) -> bool {
    // `.map(..)` transforms only the Ok value, so the error is the inner call's.
    let receiver = peel_ok_map(receiver, source);
    // An awaited `oneshot::Receiver` (conventionally `..rx`) fails only with a unit error.
    if matches!(receiver.kind(), "identifier" | "field_expression")
        && text(receiver, source).ends_with("rx")
    {
        return true;
    }
    if receiver.kind() != "call_expression" {
        return false;
    }
    let Some(func) = receiver.child_by_field_name("function") else {
        return false;
    };
    let name = callee_last_segment(text(func, source));
    // `read`/`write` are lock acquisitions only without arguments; with them they are I/O.
    if matches!(name, "read" | "write" | "set")
        && receiver
            .child_by_field_name("arguments")
            .is_some_and(|a| a.named_child_count() > 0)
    {
        return name == "set";
    }
    NO_CAUSE_CALLEES.contains(&name)
}

fn peel_ok_map<'a>(mut node: Node<'a>, source: &str) -> Node<'a> {
    while node.kind() == "call_expression" {
        let Some(func) = node.child_by_field_name("function") else {
            break;
        };
        let inner = func.child_by_field_name("value");
        let is_map = func.kind() == "field_expression"
            && func
                .child_by_field_name("field")
                .is_some_and(|f| text(f, source) == "map");
        match inner {
            Some(inner) if is_map => node = strip_await(inner),
            _ => break,
        }
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> Vec<Finding> {
        crate::test_support::check_rust_source(&LostErrorCauseRustChecker, src).unwrap()
    }

    #[test]
    fn lost_error_cause_flags_a_wildcard_closure() {
        let f = run(
            "fn f() -> Result<(), E> {\n    g()\n        .map_err(|_| E::Bad)?;\n    Ok(())\n}",
        );
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, 3);
        assert!(f[0].message.contains(".map_err(|_| E::Bad)"));
    }

    #[test]
    fn lost_error_cause_flags_an_unused_named_parameter() {
        assert_eq!(run("fn f() { g().map_err(|_e| E::Bad); }").len(), 1);
        assert_eq!(run("fn f() { g().map_err(|e: Error| E::Bad); }").len(), 1);
    }

    #[test]
    fn lost_error_cause_is_silent_when_the_source_is_kept() {
        for src in [
            "fn f() { g().map_err(|e| E::from(e)); }",
            "fn f() { g().map_err(E::Io); }",
            "fn f() { g().map_err(|e| anyhow!(\"bad: {e}\")); }",
            "fn f() { g().map_err(|e| E::Msg(format!(\"{e:?}\"))); }",
            "fn f() { g().map_err(|(a, _)| a); }",
            "fn f() { g().context(\"x\"); }",
        ] {
            assert!(run(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn lost_error_cause_is_silent_on_errors_with_no_cause() {
        for src in [
            "fn f() { u8::try_from(x).map_err(|_| E::Range); }",
            "fn f() { tx.send(1).map_err(|_| E::Closed); }",
            "async fn f() { timeout(d, g()).await.map_err(|_| E::Timeout); }",
            "fn f() { m.lock().map_err(|_| E::Poisoned); }",
            "fn f() { cell.set(v).map_err(|_| E::Twice); }",
            "fn f() { g().map_err(|_| ()); }",
            "fn f() { std::env::var(\"X\").map_err(|_| E::Unset); }",
            "fn f() { Rc::try_unwrap(x).map_err(|_| E::InUse); }",
            "async fn f() { resp_rx.await.map_err(|_| E::Closed); }",
            "fn f() { key.open_in_place(n, a, &mut b).map_err(|_| E::Failed); }",
            "fn f() { m.lock().map(|g| *g).map_err(|_| E::Poisoned); }",
            "fn f() { h.join().map_err(|_| E::Panicked); }",
            "fn f() { sk.try_sign(m).map_err(|_| E::Sign); }",
            "fn f() { Url::from_file_path(p).map_err(|_| E::Path); }",
            "fn f() { P256VerifyingKey::from_sec1_bytes(b).map_err(|_| E::Key); }",
        ] {
            assert!(run(src).is_empty(), "{src}");
        }
        assert_eq!(
            run("fn f() { file.read(&mut b).map_err(|_| E::Io); }").len(),
            1
        );
    }

    #[test]
    fn lost_error_cause_skips_tokio_tests_and_test_paths() {
        let src = "async fn t() { g().map_err(|_| E); }";
        assert!(run(&format!("#[tokio::test]\n{src}")).is_empty());
        let at = |path| crate::checker::run_checker_configured(NAME, Path::new(path), src, None);
        assert_eq!(at("src/a.rs").unwrap().len(), 1, "control");
        assert!(at("tests/a.rs").unwrap().is_empty());
    }

    #[test]
    fn lost_error_cause_is_silent_on_a_turbofish_downcast() {
        assert!(run("fn f(x: B) { x.downcast::<std::io::Error>().map_err(|_| E); }").is_empty());
    }

    #[test]
    fn lost_error_cause_skips_test_code_and_generated_files() {
        assert!(run("#[cfg(test)]\nmod t { fn h() { g().map_err(|_| E); } }").is_empty());
        assert!(run("#[test]\nfn t() { g().map_err(|_| E); }").is_empty());
        assert!(run("// @generated\nfn f() { g().map_err(|_| E); }").is_empty());
    }
}
