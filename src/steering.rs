//! The marker-fenced steering block `kibitzer install` writes into an agent instruction file
//! (CLAUDE.md / AGENTS.md / GEMINI.md), so agents and subagents that never see MCP guidance
//! still learn how to react to a finding. Pure text transforms; file I/O lives in `install.rs`.
//!
//! The markers deliberately avoid the `kibitzer:` prefix, which the inline-ignore scanner
//! treats as a directive family and would flag as malformed.

use anyhow::{Result, bail};

const START: &str = "<!-- kibitzer-steering-start -->";
const END: &str = "<!-- kibitzer-steering-end -->";

/// Instruction files the block is written to, in the order they are looked for.
pub const INSTRUCTION_FILES: [&str; 3] = ["CLAUDE.md", "AGENTS.md", "GEMINI.md"];

/// The fenced block, markers included, without a trailing newline.
pub fn render_block() -> String {
    format!(
        "{START}\n\
## Kibitzer (advisory code checks)\n\
\n\
Kibitzer runs after each Edit/Write and prints findings as `[check-name] message`. Fix a finding when it is real.\n\
\n\
- Acceptable as-is? Add `kibitzer:ignore <check-name> -- <why>` in a comment above the flagged line.\n\
- Finding is wrong? Call the `report_false_positive` MCP tool instead of silently ignoring it.\n\
- Unsure what a check means? Run `kibitzer explain <check-name>`.\n\
\n\
Managed by `kibitzer install`; edits between the markers are overwritten (`--no-steering` opts out, `kibitzer uninstall` removes it).\n\
{END}"
    )
}

/// Byte range of the block (start marker through end marker), `None` when absent. Errors on
/// a half-written or duplicated block rather than guessing which text to replace.
fn find_block(text: &str) -> Result<Option<(usize, usize)>> {
    let starts = text.matches(START).count();
    let ends = text.matches(END).count();
    match (starts, ends) {
        (0, 0) => Ok(None),
        (1, 1) => {
            let s = text.find(START).expect("counted one start marker");
            let e = text.find(END).expect("counted one end marker");
            if e < s {
                bail!("kibitzer steering end marker precedes its start marker");
            }
            Ok(Some((s, e + END.len())))
        }
        _ => bail!(
            "found {starts} start and {ends} end kibitzer steering markers; expected exactly one \
             pair. Fix or delete them by hand"
        ),
    }
}

/// `text` with the block added (appended after a blank line) or, when already present,
/// replaced in place. Text outside the markers is never altered.
pub fn upsert(text: &str) -> Result<String> {
    let block = render_block();
    if let Some((s, e)) = find_block(text)? {
        return Ok(format!("{}{block}{}", &text[..s], &text[e..]));
    }
    let mut out = text.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(&block);
    out.push('\n');
    Ok(out)
}

/// `text` without the block, or `None` when there is no block to remove. Also drops the one
/// blank line [`upsert`] put before it, so install then uninstall round-trips the file.
pub fn remove(text: &str) -> Result<Option<String>> {
    let Some((s, e)) = find_block(text)? else {
        return Ok(None);
    };
    let mut before = text[..s].to_string();
    let mut after = &text[e..];
    after = after.strip_prefix('\n').unwrap_or(after);
    if before.ends_with("\n\n") && after.is_empty() {
        before.pop();
    } else if (before.is_empty() || before.ends_with("\n\n")) && after.starts_with('\n') {
        after = &after[1..];
    }
    Ok(Some(format!("{before}{after}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_stays_within_the_line_budget() {
        let lines = render_block().lines().count();
        assert!(lines <= 15, "block is {lines} lines");
    }

    #[test]
    fn block_names_the_three_agent_actions() {
        let b = render_block();
        assert!(b.contains("kibitzer:ignore"));
        assert!(b.contains("report_false_positive"));
        assert!(b.contains("kibitzer explain"));
    }

    #[test]
    fn upsert_into_empty_text_is_just_the_block() {
        assert_eq!(upsert("").unwrap(), format!("{}\n", render_block()));
    }

    #[test]
    fn upsert_appends_after_existing_text_untouched() {
        let out = upsert("# Project\n\nrules\n").unwrap();
        assert!(out.starts_with("# Project\n\nrules\n\n<!-- kibitzer-steering-start -->"));
        assert!(out.ends_with(&format!("{END}\n")));
    }

    #[test]
    fn upsert_adds_a_missing_trailing_newline_before_the_block() {
        let out = upsert("no newline").unwrap();
        assert!(out.starts_with("no newline\n\n"));
    }

    #[test]
    fn upsert_is_idempotent() {
        let once = upsert("# Project\n").unwrap();
        assert_eq!(upsert(&once).unwrap(), once);
    }

    #[test]
    fn upsert_replaces_a_stale_block_and_keeps_surrounding_text() {
        let stale = format!("top\n\n{START}\nold text\n{END}\n\nbottom\n");
        let out = upsert(&stale).unwrap();
        assert_eq!(out, format!("top\n\n{}\n\nbottom\n", render_block()));
        assert!(!out.contains("old text"));
    }

    #[test]
    fn remove_round_trips_upsert() {
        for original in ["", "# Project\n", "# Project\n\nmore\n"] {
            let installed = upsert(original).unwrap();
            assert_eq!(remove(&installed).unwrap().unwrap(), original);
        }
    }

    #[test]
    fn remove_keeps_text_after_a_mid_file_block() {
        let text = format!("top\n\n{}\n\nbottom\n", render_block());
        assert_eq!(remove(&text).unwrap().unwrap(), "top\n\nbottom\n");
    }

    #[test]
    fn remove_without_a_block_is_none() {
        assert_eq!(remove("# Project\n").unwrap(), None);
    }

    #[test]
    fn half_written_blocks_error_instead_of_guessing() {
        assert!(upsert(&format!("{START}\nno end\n")).is_err());
        assert!(remove(&format!("no start\n{END}\n")).is_err());
        assert!(upsert(&format!("{END}\n{START}\n")).is_err());
        let twice = format!("{}\n{}\n", render_block(), render_block());
        assert!(upsert(&twice).is_err());
    }
}
