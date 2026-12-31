//! Python arm of the pull-up engine (`pull_up_common`): bodies are delimited by indentation,
//! not braces, so the brace-based normaliser cannot read them.

/// Bodies shorter than this many non-blank, non-comment lines are too generic to flag.
const MIN_BODY_LINES: usize = 2;

/// Code characters of each line with string contents and comments blanked, so a `#`, quote or
/// bracket inside a string default cannot hide or fake the header's closing `:`. Triple-quoted
/// strings carry across lines.
fn code_only(slice: &[String]) -> Vec<String> {
    let mut open: Option<(char, bool)> = None; // (quote char, triple)
    slice
        .iter()
        .map(|line| {
            let cs: Vec<char> = line.chars().collect();
            let mut out = String::new();
            let mut i = 0;
            while i < cs.len() {
                let c = cs[i];
                if let Some((q, triple)) = open {
                    if c == '\\' {
                        i += 2;
                        continue;
                    }
                    if c == q && (!triple || cs[i..].starts_with(&[q, q, q])) {
                        i += if triple { 3 } else { 1 };
                        open = None;
                        continue;
                    }
                    i += 1;
                } else if c == '#' {
                    break;
                } else if c == '"' || c == '\'' {
                    let triple = cs[i..].starts_with(&[c, c, c]);
                    open = Some((c, triple));
                    i += if triple { 3 } else { 1 };
                } else {
                    out.push(c);
                    i += 1;
                }
            }
            // A single-quoted string cannot span lines (barring a trailing backslash).
            if matches!(open, Some((_, false))) && !line.trim_end().ends_with('\\') {
                open = None;
            }
            out
        })
        .collect()
}

/// Index of the line that ends the `def` header: the first line at paren depth 0 ending in `:`.
fn header_end(slice: &[String]) -> Option<usize> {
    let mut depth = 0i32;
    for (i, code) in code_only(slice).iter().enumerate() {
        for c in code.chars() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
        }
        if depth <= 0 && code.trim_end().ends_with(':') {
            return Some(i);
        }
    }
    None
}

/// What the parameter text cannot show but pulling up would change: decorators (the symbol's
/// line is the `def`, so they sit in `before`) and `async`. Only single-line decorators count.
pub(crate) fn header_kind(before: &[String], slice: &[String]) -> String {
    let mut kind: Vec<String> = before
        .iter()
        .rev()
        .map(|l| l.trim())
        .take_while(|t| t.starts_with('@'))
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    kind.reverse();
    if slice
        .first()
        .is_some_and(|l| l.trim_start().starts_with("async "))
    {
        kind.push("async".to_string());
    }
    kind.join(" ")
}

/// The body lines after the header with the common indent removed but relative indentation kept
/// (it is the block structure), inner whitespace collapsed, comment lines and blanks dropped.
/// `None` for a one-line `def f(): ...` or a body under [`MIN_BODY_LINES`].
pub(crate) fn normalise_body(slice: &[String]) -> Option<String> {
    let start = header_end(slice)? + 1;
    let lines: Vec<(usize, String)> = slice[start..]
        .iter()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|l| {
            let indent = l.len() - l.trim_start().len();
            let text = l.split_whitespace().collect::<Vec<_>>().join(" ");
            (indent, text)
        })
        .collect();
    let base = lines.iter().map(|(i, _)| *i).min()?;
    if lines.len() < MIN_BODY_LINES {
        return None;
    }
    let body: Vec<String> = lines
        .iter()
        .map(|(i, t)| format!("{}{t}", " ".repeat(i - base)))
        .collect();
    Some(body.join("\n"))
}

/// A body that cannot move to the base class unchanged: `super()` would bind to the base's own
/// parent, and a `__private` name is mangled with the defining class.
pub(crate) fn is_pullable(body: &str) -> bool {
    !body.contains("super(") && !has_mangled_name(body)
}

fn has_mangled_name(body: &str) -> bool {
    body.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|t| t.starts_with("__") && !t.ends_with("__") && t.len() > 2)
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    fn lines(src: &str) -> Vec<String> {
        src.lines().map(str::to_string).collect()
    }

    #[test]
    fn normalise_body_should_KeepRelativeIndent_When_BodyNests() {
        let a = lines("    def f(self):\n        if x:\n            y()\n        z()");
        let b = lines("def f(self):\n    if x:\n        y()\n    z()");
        let flat = lines("    def f(self):\n        if x:\n        y()\n        z()");
        assert_eq!(normalise_body(&a), normalise_body(&b));
        assert_ne!(
            normalise_body(&a),
            normalise_body(&flat),
            "indent is structure"
        );
        assert_eq!(normalise_body(&a).unwrap(), "if x:\n    y()\nz()");
    }

    #[test]
    fn normalise_body_should_SkipMultiLineHeaderAndComments_When_Present() {
        let s = lines(
            "    def f(\n        self,\n        a: int = (1),\n    ) -> int:  # why\n        # note\n\n        a = 1\n        return a",
        );
        assert_eq!(normalise_body(&s).unwrap(), "a = 1\nreturn a");
    }

    #[test]
    fn normalise_body_should_NotEndHeaderAtColonInsideParens_When_DefaultSpansLines() {
        let s = lines("def f(self, d={\n    'a':\n        1,\n}):\n    x = 1\n    return x");
        assert_eq!(normalise_body(&s).unwrap(), "x = 1\nreturn x");
    }

    #[test]
    fn normalise_body_should_ReturnNone_When_BodyTooShortOrOneLine() {
        assert_eq!(normalise_body(&lines("def f(self): return 1")), None);
        assert_eq!(normalise_body(&lines("def f(self):\n    return 1")), None);
        assert_eq!(
            normalise_body(&lines("def f(self):\n    # c\n    return 1")),
            None
        );
        assert_eq!(normalise_body(&lines("def f(self)")), None);
    }

    #[test]
    fn is_pullable_should_RejectSuperAndMangledNames_When_BodyUsesThem() {
        assert!(!is_pullable("super().f()\nx()"));
        assert!(!is_pullable("self.__secret = 1\nx()"));
        assert!(is_pullable("self.__init__()\nself.__class__"));
        assert!(is_pullable("a = 1\nreturn a"));
        assert!(is_pullable("self._x = 1\nreturn __name__"));
    }
}
