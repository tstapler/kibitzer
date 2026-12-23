//! The marker-fenced steering block `kibitzer install` writes into an agent instruction file
//! (CLAUDE.md / AGENTS.md / GEMINI.md), so agents and subagents that never see MCP guidance
//! still learn how to react to a finding. Pure text transforms; file I/O lives in `install.rs`.
//!
//! The markers deliberately avoid the `kibitzer:` prefix, which the inline-ignore scanner
//! treats as a directive family and would flag as malformed.

use anyhow::{Result, bail};

const START: &str = "<!-- kibitzer-steering-start -->";
const END: &str = "<!-- kibitzer-steering-end -->";

/// First line of a file `kibitzer install` created, so uninstall can tell it from a
/// pre-existing (possibly empty) file and delete only what install made.
const CREATED: &str = "<!-- kibitzer-created-file -->";

/// Full content install writes when it creates an instruction file.
pub fn created_file_content() -> String {
    format!("{CREATED}\n{}\n", render_block())
}

/// `text` without the created-file marker line (leading `\n`/`\r\n` ending included).
pub fn strip_created_marker(text: &str) -> &str {
    text.strip_prefix(CREATED)
        .map(|rest| {
            rest.strip_prefix("\r\n")
                .or_else(|| rest.strip_prefix('\n'))
                .unwrap_or(rest)
        })
        .unwrap_or(text)
}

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

/// Byte offsets `(line_start, line_end_without_eol)` of every line that is exactly `marker`
/// (an optional trailing `\r` allowed). Inline or prose mentions do not count.
fn marker_lines(text: &str, marker: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    for line in text.split('\n') {
        let content = line.strip_suffix('\r').unwrap_or(line);
        if content == marker {
            out.push((pos, pos + content.len()));
        }
        pos += line.len() + 1;
    }
    out
}

/// Byte range of the block (start marker line through end marker line), `None` when absent.
/// Markers count only when alone on their line, so prose mentioning them is left untouched.
/// Errors on a half-written or duplicated block rather than guessing which text to replace.
fn find_block(text: &str) -> Result<Option<(usize, usize)>> {
    let starts = marker_lines(text, START);
    let ends = marker_lines(text, END);
    match (starts.as_slice(), ends.as_slice()) {
        ([], []) => Ok(None),
        ([(s, _)], [(_, e)]) => {
            if e < s {
                bail!("kibitzer steering end marker precedes its start marker");
            }
            Ok(Some((*s, *e)))
        }
        _ => bail!(
            "found {} start and {} end kibitzer steering markers on their own lines; expected \
             exactly one pair. Fix or delete them by hand",
            starts.len(),
            ends.len()
        ),
    }
}

/// Line ending of `text`: that of its first line break (CRLF or LF), so a stray
/// mixed ending later in the file does not flip the whole file.
fn eol_of(text: &str) -> &'static str {
    match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// `text` with the block added (appended after a blank line) or, when already present,
/// replaced in place. Text outside the markers is never altered; the block uses the file's
/// line ending. A file without a final newline gets a block without one, so [`remove`] can
/// tell the two apart.
pub fn upsert(text: &str) -> Result<String> {
    let eol = eol_of(text);
    let block = render_block().replace('\n', eol);
    if let Some((s, e)) = find_block(text)? {
        return Ok(format!("{}{block}{}", &text[..s], &text[e..]));
    }
    let mut out = text.to_string();
    if out.is_empty() {
        out.push_str(&block);
        out.push_str(eol);
    } else if out.ends_with('\n') {
        out.push_str(eol);
        out.push_str(&block);
        out.push_str(eol);
    } else {
        out.push_str(eol);
        out.push_str(eol);
        out.push_str(&block);
    }
    Ok(out)
}

/// `text` without the block, or `None` when there is no block to remove. Also drops the
/// separator [`upsert`] put before it, so install then uninstall round-trips the file.
pub fn remove(text: &str) -> Result<Option<String>> {
    let Some((s, e)) = find_block(text)? else {
        return Ok(None);
    };
    let eol = eol_of(text);
    let sep = format!("{eol}{eol}");
    let mut before = text[..s].to_string();
    let mut after = &text[e..];
    let had_final_eol = after.starts_with(eol);
    after = after.strip_prefix(eol).unwrap_or(after);
    if before.ends_with(&sep) && after.is_empty() {
        let cut = if had_final_eol { eol.len() } else { sep.len() };
        before.truncate(before.len() - cut);
    } else if (before.is_empty() || before.ends_with(&sep)) && after.starts_with(eol) {
        after = &after[eol.len()..];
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
    fn a_stray_crlf_in_a_mostly_lf_file_round_trips_byte_for_byte() {
        let original = "# rules\nline two\r\nline three\nline four\n";
        let with_block = upsert(original).unwrap();
        assert!(!with_block.contains("\r\n\r\n"));
        assert_eq!(with_block.matches("\r\n").count(), 1);
        assert_eq!(remove(&with_block).unwrap().unwrap(), original);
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
        for original in [
            "",
            "# Project\n",
            "# Project\n\nmore\n",
            "x",
            "x\n\n",
            "# P\r\nline\r\n",
            "# P\r\nline",
        ] {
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
    fn inline_marker_mentions_survive_install_and_uninstall_byte_for_byte() {
        let original = format!("doc: {START} then {END} x\n\nuse `{START}` to open\n- {END}\n");
        let installed = upsert(&original).unwrap();
        assert!(installed.starts_with(&original));
        assert!(installed.ends_with(&format!("{}\n", render_block())));
        assert_eq!(remove(&installed).unwrap().unwrap(), original);
        assert_eq!(remove(&original).unwrap(), None);
    }

    #[test]
    fn inline_mentions_do_not_make_a_real_block_ambiguous() {
        let text = format!("see {START} and {END}\n\n{}\n", render_block());
        let out = upsert(&text).unwrap();
        assert_eq!(out, text);
        assert_eq!(
            remove(&text).unwrap().unwrap(),
            format!("see {START} and {END}\n")
        );
    }

    #[test]
    fn a_block_with_crlf_markers_is_found() {
        let text = format!("a\r\n\r\n{}\r\n", render_block().replace('\n', "\r\n"));
        assert_eq!(remove(&text).unwrap().unwrap(), "a\r\n");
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
