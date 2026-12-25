//! `discarded-result` for the oracle tagger: a test that computes a result and can never fail on it.
//! Two text shapes only: a mismatch that is merely logged, and a name that promises behaviour over a
//! result assigned to `_`. Results that are simply never compared are not recognised.

use std::sync::LazyLock;

use regex::Regex;

use super::oracle_tag::{Scanned, Stmt, classify, last_segment, split_statements};

/// Words a logged message or its condition uses when it is describing a wrong result.
static COMPLAINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bwant|expect|\bshould\b|mismatch|unexpected|incorrect|\bwrong\b|\btwice\b|duplicate",
    )
    .expect("valid regex")
});
/// Wording that says the logged outcome is tolerated, so logging it is deliberate.
static TOLERATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)as expected|expected[ ,]+(in|when|if|because|without|behaviou?r)|expected error:|expected to\b|test env|\bmay\b|\bmight\b|acceptable|not (an? )?(error|failure)|\bis ok\b|\bokay\b")
        .expect("valid regex")
});
static IF_KEYWORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bif\b").expect("valid regex"));
static LOG_CALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\w+\.Logf?|(fmt|log)\.Print(f|ln)?)$").expect("valid regex"));
/// Test names that claim a specific outcome.
static PROMISE_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"No[A-Z]|Returns|Empty|Error|[Ss]hould|When|Not[A-Z]|FalsePositive")
        .expect("valid regex")
});
/// Names whose claim is "it survives", which a dropped result does not contradict.
static SURVIVAL_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)panic|crash|race|dead.?lock|block|hang|leak|recurs|concurren|compile|smoke")
        .expect("valid regex")
});
static BLANK_ASSIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t]*_(?:[ \t]*,[ \t]*_)*[ \t]*=[ \t]*([^\n]+)$").expect("valid regex")
});
static CALL_RHS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z_][\w.]*)\(.*\)$").expect("valid regex"));
static IDENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_]\w*$").expect("valid regex"));
/// Callees whose discarded value is routine error suppression, not the subject's result.
const HOUSEKEEPING: &[&str] = &[
    "Close",
    "Remove",
    "RemoveAll",
    "Stop",
    "Shutdown",
    "Write",
    "WriteString",
    "WriteFile",
    "Setenv",
    "Unsetenv",
    "Chdir",
    "Mkdir",
    "MkdirAll",
    "Flush",
    "Sync",
    "Kill",
    "Wait",
    "Cleanup",
    "Set",
    "Add",
];

/// An `if` comparing a result whose whole block is log calls (plus `continue`/`break`/`return`),
/// where the message or condition reads as a complaint and not as a tolerated outcome.
pub(super) fn logs_mismatch(scanned: &Scanned) -> bool {
    let code = &scanned.code;
    IF_KEYWORD.find_iter(code).any(|m| {
        let Some((open, close)) = block_after(code, m.end()) else {
            return false;
        };
        let header = &code[m.end()..open];
        let stmts = split_statements(&code[open + 1..close]);
        let mut logged = false;
        let only_logs = stmts.iter().all(|s| match classify(s) {
            Stmt::Call(c) if LOG_CALL.is_match(&c) => {
                logged = true;
                true
            }
            _ => matches!(s.as_str(), "continue" | "break" | "return"),
        });
        if !logged || !only_logs || header.contains("testing.") || header.contains("os.Getenv") {
            return false;
        }
        let message = scanned.literals_in(open, close);
        !TOLERATED.is_match(&message)
            && (COMPLAINT.is_match(&message) || COMPLAINT.is_match(header))
    })
}

/// The `{`..`}` byte offsets of the block that follows an `if` header starting at `from`.
fn block_after(code: &str, from: usize) -> Option<(usize, usize)> {
    let mut nesting = 0i32;
    let mut open = None;
    for (i, c) in code[from..].char_indices() {
        match c {
            '(' | '[' => nesting += 1,
            ')' | ']' => nesting -= 1,
            '{' if nesting == 0 => {
                open = Some(from + i);
                break;
            }
            '{' => nesting += 1,
            '}' => nesting -= 1,
            _ => {}
        }
    }
    let open = open?;
    let mut depth = 0i32;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, open + i));
                }
            }
            _ => {}
        }
    }
    None
}

/// The test name claims an outcome and a result of a call is assigned to `_`.
pub(super) fn drops_promised_result(name: &str, inner: &str) -> bool {
    PROMISE_NAME.is_match(name)
        && !SURVIVAL_NAME.is_match(name)
        && BLANK_ASSIGN.captures_iter(inner).any(|caps| {
            let rhs = caps[1].trim();
            if let Some(call) = CALL_RHS.captures(rhs) {
                // A discarded constructor is a build smoke test, not a dropped result.
                let callee = last_segment(&call[1]);
                return !HOUSEKEEPING.contains(&callee) && !callee.starts_with("New");
            }
            IDENT.is_match(rhs) && bound_from_call(inner, rhs)
        })
}

fn bound_from_call(inner: &str, var: &str) -> bool {
    Regex::new(&format!(
        r"(?m)^[ \t]*(?:\w+[ \t]*,[ \t]*)*{var}(?:[ \t]*,[ \t]*\w+)*[ \t]*:?=[ \t]*[A-Za-z_][\w.\[\]]*\("
    ))
    .is_ok_and(|re| re.is_match(inner))
}
