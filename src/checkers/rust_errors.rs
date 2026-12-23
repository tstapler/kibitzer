//! Finding-message conventions for the `*-rust` siblings and the Rust-specific model checks
//! (Story 1.9, DoD-P 11). The thirteen day-one checks and every other pre-existing check are
//! exempt: their messages are not routed through here. Task 4.0a extends this file.
//!
//! A finding reads `<check>: <symbol> (line N): <problem>; fix: <fix> (kibitzer explain <check>)`.
//! The first finding of a check in a run also carries the long suppress and docs hint.

// Some helpers are only used by tests until more `*-rust` siblings use this contract.
#![allow(dead_code)]

use std::collections::HashSet;
use std::fmt::Display;

/// Go/Java-only terms that must not appear in Rust prose outside quoted symbols.
/// `package` is the Cargo term when the message mentions Cargo, so it is checked separately.
const GO_JAVA_TERMS: &[&str] = &[
    "interface",
    "struct embedding",
    "if err != nil",
    "subclass",
    "superclass",
    "exception",
];

/// The pieces of one finding.
pub struct FindingParts<'a> {
    pub check: &'a str,
    pub symbol: &'a str,
    pub line: usize,
    pub problem: &'a str,
    pub fix: &'a str,
}

/// The short pointer every finding carries, so a consumer reading findings one by one still
/// has an explanation route.
pub fn explain_pointer(check: &str) -> String {
    format!("(kibitzer explain {check})")
}

/// `34 > 25`: the measured value against the threshold it crossed.
pub fn measured_vs_threshold(measured: impl Display, threshold: impl Display) -> String {
    format!("{measured} > {threshold}")
}

/// Long suppress hint. Whole-repo model checks cannot take `kibitzer:ignore`, so they get the
/// path-scope route instead (verified in Task 1.9g, `docs/suppressing-checks.md`).
pub fn suppress_hint(check: &str) -> String {
    if crate::check_enable::is_model_level(check) && check.ends_with("-rust") {
        format!(
            "disable: `kibitzer check disable {check}`; wrong in general: report_false_positive"
        )
    } else if crate::check_enable::is_model_level(check) {
        format!(
            "suppress for Rust only: add \"!**/*.rs\" to this check's `scope`; wrong in general: report_false_positive ({check})"
        )
    } else {
        format!(
            "suppress this site: `kibitzer:ignore {check} -- <why>` above the line; wrong in general: report_false_positive"
        )
    }
}

/// Tag-pinned false-positive doc URL, or the stable `none yet` text.
pub fn docs_hint(check: &str) -> String {
    crate::explain::false_positive_doc_url(check)
        .map(|url| format!("docs: {url}"))
        .unwrap_or_else(|| "false-positive doc: none yet".to_string())
}

/// Builds finding text and prints the long hint once per check per run.
#[derive(Default)]
pub struct MessageBuilder {
    hinted: HashSet<String>,
}

impl MessageBuilder {
    pub fn build(&mut self, p: &FindingParts) -> String {
        let mut msg = format!(
            "{}: {} (line {}): {}; fix: {} {}",
            p.check,
            p.symbol,
            p.line,
            p.problem,
            p.fix,
            explain_pointer(p.check)
        );
        if self.hinted.insert(p.check.to_string()) {
            msg.push_str(" | ");
            msg.push_str(&suppress_hint(p.check));
            msg.push_str(" | ");
            msg.push_str(&docs_hint(p.check));
        }
        msg
    }
}

/// Text with backticked and double-quoted spans blanked out, so a user type
/// literally named `Interface` is not mistaken for prose.
fn without_quoted(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    let mut open: Option<char> = None;
    for c in msg.chars() {
        match open {
            Some(q) if c == q => open = None,
            Some(_) => {}
            None if c == '`' || c == '"' => open = Some(c),
            None => out.push(c),
        }
    }
    out
}

fn contains_word(haystack: &str, term: &str) -> bool {
    let hay: Vec<char> = haystack.chars().collect();
    let t: Vec<char> = term.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    (0..hay.len().saturating_sub(t.len() - 1)).any(|i| {
        hay[i..i + t.len()] == t[..]
            && (i == 0 || !is_word(hay[i - 1]))
            && (i + t.len() == hay.len() || !is_word(hay[i + t.len()]))
    })
}

/// Go/Java-only terms found in `msg` prose (word boundaries, quoted spans ignored). The word
/// `package` is allowed when the message is about Cargo.
pub fn vocabulary_violations(msg: &str) -> Vec<&'static str> {
    let prose = without_quoted(msg).to_lowercase();
    let mut found: Vec<&'static str> = GO_JAVA_TERMS
        .iter()
        .copied()
        .filter(|t| contains_word(&prose, t))
        .collect();
    if contains_word(&prose, "package") && !prose.contains("cargo") {
        found.push("package");
    }
    found
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    fn parts<'a>(check: &'a str, problem: &'a str) -> FindingParts<'a> {
        FindingParts {
            check,
            symbol: "parse_args",
            line: 42,
            problem,
            fix: "extract a helper",
        }
    }

    #[test]
    fn build_should_CarryCheckSymbolLineFixAndPointer_When_AnyFinding() {
        let msg = MessageBuilder::default().build(&parts("file-complexity-rust", "too complex"));
        for needle in [
            "file-complexity-rust:",
            "parse_args",
            "line 42",
            "fix: extract a helper",
            "(kibitzer explain file-complexity-rust)",
        ] {
            assert!(msg.contains(needle), "{needle} missing from {msg}");
        }
    }

    #[test]
    fn build_should_PrintLongHintOnce_When_FiveFindingsOfOneCheck() {
        let mut b = MessageBuilder::default();
        let msgs: Vec<String> = (0..5)
            .map(|_| b.build(&parts("file-complexity-rust", "too complex")))
            .collect();
        assert!(msgs[0].contains("kibitzer:ignore file-complexity-rust"));
        assert_eq!(
            msgs.iter()
                .filter(|m| m.contains("kibitzer:ignore"))
                .count(),
            1
        );
        assert!(
            msgs.iter()
                .all(|m| m.contains("(kibitzer explain file-complexity-rust)"))
        );
    }

    #[test]
    fn build_should_HintAgainPerCheck_When_SecondCheckAppears() {
        let mut b = MessageBuilder::default();
        b.build(&parts("file-complexity-rust", "x"));
        assert!(
            b.build(&parts("primitive-obsession-rust", "x"))
                .contains("kibitzer:ignore")
        );
    }

    #[test]
    fn suppress_hint_should_NameScopeRoute_When_CheckIsModelLevel() {
        let hint = suppress_hint("parameter-object");
        assert!(hint.contains("!**/*.rs"), "{hint}");
        assert!(!hint.contains("kibitzer:ignore"), "{hint}");
    }

    #[test]
    fn suppress_hint_should_NameDisableRoute_When_CheckIsARustModelCheck() {
        let hint = suppress_hint("parameter-object-rust");
        assert!(
            hint.contains("check disable parameter-object-rust"),
            "{hint}"
        );
        assert!(
            !hint.contains("!**/*.rs") && !hint.contains("kibitzer:ignore"),
            "{hint}"
        );
    }

    #[test]
    fn docs_hint_should_SayNoneYet_When_CheckHasNoFalsePositiveDoc() {
        assert_eq!(docs_hint("lcom-rust"), "false-positive doc: none yet");
        assert!(docs_hint("duplicate-code").contains("/blob/v"));
    }

    #[test]
    fn measured_vs_threshold_should_ShowBothNumbers_When_Over() {
        assert_eq!(measured_vs_threshold(34, 25), "34 > 25");
    }

    #[test]
    fn vocabulary_should_Fail_When_BareGoJavaTermInProse() {
        for bad in [
            "this interface has too many methods",
            "struct embedding hides the field",
            "uses if err != nil style",
            "the subclass overrides it",
            "a superclass method",
            "throws an exception",
            "move this package into a module",
        ] {
            assert!(!vocabulary_violations(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn vocabulary_should_Pass_When_RustVocabularyOrQuotedSymbolOrCargoPackage() {
        for ok in [
            "trait `Interface` is large; split the trait",
            "type \"Exception\" shadows nothing",
            "the Cargo package declares no edition",
            "module has too many items; interfaces_total is a field name in `interfaces_total`",
        ] {
            assert!(vocabulary_violations(ok).is_empty(), "{ok}");
        }
    }

    #[test]
    fn vocabulary_should_MatchWholeWordsOnly_When_TermIsSubstring() {
        assert!(vocabulary_violations("the interfacing layer").is_empty());
    }

    /// Messages every `*-rust` sibling and Rust model check emits on the Rust fixtures. Empty of
    /// pre-existing checks (exempt); each ported story adds its own.
    fn contract_corpus() -> Vec<String> {
        let mut b = MessageBuilder::default();
        vec![
            b.build(&parts("file-complexity-rust", "complexity 34 > 25")),
            b.build(&parts("parameter-object", "5 parameters travel together")),
            b.build(&parts(
                "lost-error-cause-rust",
                "`.map_err` discards the source error",
            )),
            b.build(&parts(
                "bulk-fetch-linear-scan-rust",
                "everything is fetched, then searched",
            )),
            b.build(&parts(
                "table-driven-test-candidate-rust",
                "3 tests differ only in literals",
            )),
        ]
    }

    /// The day-one checks are exempt from the vocabulary contract: their fixture output must
    /// stay byte-identical (golden recorded from the pre-1.9 build, which also matched the
    /// HEAD release binary for `syntax-rules-rust` and `comment-quality-rust`).
    #[test]
    fn day_one_checks_should_KeepOutputByteIdentical_When_ExemptFromContract() {
        assert_eq!(
            crate::rust_parity::day_one_messages(),
            include_str!("../rust_parity/day_one_messages.golden"),
            "a day-one check's message changed; they are exempt, so revert the change"
        );
    }

    #[test]
    fn contract_corpus_should_HaveNoGoJavaVocabulary_When_Scanned() {
        for msg in contract_corpus() {
            assert!(vocabulary_violations(&msg).is_empty(), "{msg}");
        }
    }
}
