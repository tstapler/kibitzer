//! `discarded-result` for the oracle tagger: a test that computes a result and can never fail on it.
//! Two text shapes only: a mismatch that is merely logged, and a name that promises behaviour over a
//! result assigned to `_`. Results that are simply never compared are not recognised.

use std::sync::LazyLock;

use regex::Regex;

use super::oracle_tag::{Scanned, Stmt, classify, split_statements};

/// Words a logged message or its condition uses when it is describing a wrong result.
static COMPLAINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bwant(s|ed)?\b|expect|\bshould\b|mismatch|unexpected|incorrect|\bwrong\b|\btwice\b|duplicate",
    )
    .expect("valid regex")
});
/// Wording that says the logged outcome is tolerated, so logging it is deliberate.
static TOLERATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)as expected|\bexpected[ ,]+(in|when|if|because|without|behaviou?r)|\bexpected\s+error\b|\bexpected to (fail|error)|test env|\bmay\b|\bmight\b|acceptable|not (an? )?(error|failure)|\bis ok\b|\bokay\b")
        .expect("valid regex")
});
/// A log line that narrates a skipped or running case; its "expected" is not a complaint.
static CASE_NOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:skip\w*|running|testing|case|subtest)\b|expected case")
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
static IDENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_]\w*$").expect("valid regex"));
/// Calls that only prepare the environment; a variable bound from one is not the subject's result.
const SETUP: &[&str] = &[
    "Setenv",
    "Unsetenv",
    "Chdir",
    "Mkdir",
    "MkdirAll",
    "Remove",
    "RemoveAll",
];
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
    "Print",
    "Printf",
    "Println",
    "Fprint",
    "Fprintf",
    "Fprintln",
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
            _ => {
                matches!(s.as_str(), "continue" | "break")
                    || ((s == "return" || s.starts_with("return ")) && !s.contains('('))
            }
        });
        if !logged || !only_logs || header.contains("testing.") || header.contains("os.Getenv") {
            return false;
        }
        let message = scanned.literals_in(open, close);
        !TOLERATED.is_match(&message)
            && !CASE_NOTE.is_match(&message)
            && (COMPLAINT.is_match(&message) || COMPLAINT.is_match(header))
    })
}

/// The `{`..`}` byte offsets of the block that follows an `if` header starting at `from`.
fn block_after(code: &str, mut from: usize) -> Option<(usize, usize)> {
    loop {
        let (open, close) = braces_after(code, from)?;
        // `!= [2]int{1, 2} {`: a composite literal in the header, not the block.
        if !code[close + 1..].trim_start().starts_with('{') {
            return Some((open, close));
        }
        from = close + 1;
    }
}

fn braces_after(code: &str, from: usize) -> Option<(usize, usize)> {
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
            // A bound `state := loop.Wait()` is a real result, unlike a bare `_ = cmd.Wait()`.
            // A discarded constructor is a build smoke test, not a dropped result.
            let counts = |callee: &str, routine: &[&str]| {
                !routine.contains(&callee) && !callee.starts_with("New")
            };
            if IDENT.is_match(rhs) {
                callees_bound_to(inner, rhs)
                    .iter()
                    .any(|c| counts(c, SETUP))
            } else {
                outer_callee(rhs).is_some_and(|c| counts(c, HOUSEKEEPING))
            }
        })
}

/// The name of the last call in a chain: `Set` in `cmd.Flags().Set(a, b)`.
fn outer_callee(expr: &str) -> Option<&str> {
    let body = expr.trim_end().strip_suffix(')')?;
    let mut depth = 0i32;
    for (i, c) in body.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' if depth == 0 => {
                let head = &body[..i];
                let start = head
                    .rfind(|c: char| !c.is_alphanumeric() && c != '_')
                    .map_or(0, |at| at + 1);
                return Some(&head[start..]).filter(|n| !n.is_empty());
            }
            '(' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The first callee of every call bound to `var`; only the text up to its `(` has to be on the
/// binding's line, and type arguments (`Parse[int](`) are skipped.
fn callees_bound_to<'a>(inner: &'a str, var: &str) -> Vec<&'a str> {
    let Ok(binding) = Regex::new(&format!(
        r"(?m)^[ \t]*(?:\w+[ \t]*,[ \t]*)*{var}(?:[ \t]*,[ \t]*\w+)*[ \t]*:?=[ \t]*([A-Za-z_][\w.]*)(?:\[[^(\n]*\])?\("
    )) else {
        return Vec::new();
    };
    binding
        .captures_iter(inner)
        .filter_map(|c| c.get(1)?.as_str().rsplit('.').next())
        .collect()
}
