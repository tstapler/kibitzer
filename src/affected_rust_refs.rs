//! Finds the files a Rust source pulls in from elsewhere (`include!`, `include_str!`,
//! `include_bytes!`, `#[path = "..."]`) with a small tokenizer, so comments, raw strings, line
//! continuations and `concat!` pieces are read the way rustc reads them. A reference whose target
//! cannot be worked out (a macro parameter, an unknown `env!`) is reported as `opaque` so the
//! caller over-approximates instead of dropping it.

/// What one source file references outside itself.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Refs {
    /// Candidate target paths (as written, not yet resolved) and whether each is a module root
    /// (`#[path]`, covers its directory) rather than one file.
    pub literals: Vec<(String, bool)>,
    /// Some `include*!`/`#[path]` could not be resolved to a literal path.
    pub opaque: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Punct(char),
    /// A string literal; `None` when an escape could not be decoded.
    Str(Option<String>),
}

/// Tokens of `text`: comments dropped, string/char literals read, numbers skipped.
fn lex(text: &str) -> Vec<Tok> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i = skip_block_comment(&chars, i);
        } else if c == '"' {
            let (tok, next) = cooked_string(&chars, i + 1);
            out.push(tok);
            i = next;
        } else if c == '\'' {
            i = skip_char_or_lifetime(&chars, i, &mut out);
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if word == "r"
                && chars.get(i) == Some(&'#')
                && chars
                    .get(i + 1)
                    .is_some_and(|c| c.is_alphabetic() || *c == '_')
            {
                // A raw identifier (`r#path`): the same name for our purposes.
                let start = i + 1;
                i = start;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                out.push(Tok::Ident(chars[start..i].iter().collect()));
                continue;
            }
            let raw_capable = matches!(word.as_str(), "r" | "br" | "cr");
            let cooked_capable = matches!(word.as_str(), "b" | "c");
            match chars.get(i) {
                Some('"') if raw_capable || cooked_capable => {
                    let (tok, next) = if raw_capable {
                        raw_string(&chars, i)
                    } else {
                        cooked_string(&chars, i + 1)
                    };
                    out.push(tok);
                    i = next;
                }
                Some('#') if raw_capable && raw_string_ahead(&chars, i) => {
                    let (tok, next) = raw_string(&chars, i);
                    out.push(tok);
                    i = next;
                }
                _ => out.push(Tok::Ident(word)),
            }
        } else if c.is_ascii_digit() {
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
        } else {
            out.push(Tok::Punct(c));
            i += 1;
        }
    }
    out
}

fn skip_block_comment(chars: &[char], start: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    chars.len()
}

/// `'x'`/`'\n'` (skipped) or a lifetime tick (kept as punctuation). Returns the next index.
fn skip_char_or_lifetime(chars: &[char], at: usize, out: &mut Vec<Tok>) -> usize {
    match (chars.get(at + 1), chars.get(at + 2)) {
        (Some('\\'), _) => {
            // Skip the escaped character itself (it may be the quote: `'\''`), then run to the
            // closing quote (`'\u{41}'`, `'\x41'`).
            let mut i = at + 3;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i + 1
        }
        (Some(_), Some('\'')) => at + 3,
        _ => {
            out.push(Tok::Punct('\''));
            at + 1
        }
    }
}

/// Whether `#`s then a `"` start at `at` (a raw string after `r`).
fn raw_string_ahead(chars: &[char], at: usize) -> bool {
    let mut i = at;
    while chars.get(i) == Some(&'#') {
        i += 1;
    }
    chars.get(i) == Some(&'"')
}

/// A raw string whose `#`s/quote start at `at`; no escapes.
fn raw_string(chars: &[char], at: usize) -> (Tok, usize) {
    let mut i = at;
    let mut hashes = 0;
    while chars.get(i) == Some(&'#') {
        hashes += 1;
        i += 1;
    }
    i += 1; // the opening quote
    let start = i;
    while i < chars.len() {
        if chars[i] == '"' && (0..hashes).all(|k| chars.get(i + 1 + k) == Some(&'#')) {
            let body: String = chars[start..i].iter().collect();
            return (Tok::Str(Some(body)), i + 1 + hashes);
        }
        i += 1;
    }
    (Tok::Str(None), chars.len())
}

/// A cooked string starting just after its opening quote.
fn cooked_string(chars: &[char], start: usize) -> (Tok, usize) {
    let mut body = String::new();
    let mut ok = true;
    let mut i = start;
    while i < chars.len() {
        match chars[i] {
            '"' => return (Tok::Str(ok.then_some(body)), i + 1),
            '\\' => {
                i += 1;
                match chars.get(i) {
                    Some('n') => body.push('\n'),
                    Some('r') => body.push('\r'),
                    Some('t') => body.push('\t'),
                    Some('0') => body.push('\0'),
                    Some(c @ ('\\' | '"' | '\'')) => body.push(*c),
                    Some('\n' | '\r') => {
                        while chars.get(i + 1).is_some_and(|c| c.is_whitespace()) {
                            i += 1;
                        }
                    }
                    Some('x') => {
                        let hex: String = chars[i + 1..chars.len().min(i + 3)].iter().collect();
                        match u8::from_str_radix(&hex, 16) {
                            Ok(b) => body.push(char::from(b)),
                            Err(_) => ok = false,
                        }
                        i += 2;
                    }
                    Some('u') if chars.get(i + 1) == Some(&'{') => {
                        let close = chars[i..].iter().position(|c| *c == '}').map(|p| i + p);
                        let decoded = close.and_then(|close| {
                            let hex: String =
                                chars[i + 2..close].iter().filter(|c| **c != '_').collect();
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        });
                        match (decoded, close) {
                            (Some(ch), Some(close)) => {
                                body.push(ch);
                                i = close;
                            }
                            _ => ok = false,
                        }
                    }
                    _ => ok = false,
                }
                i += 1;
            }
            c => {
                body.push(c);
                i += 1;
            }
        }
    }
    (Tok::Str(None), chars.len())
}

fn is_open(t: &Tok) -> bool {
    matches!(t, Tok::Punct('(' | '[' | '{'))
}

fn is_close(t: &Tok) -> bool {
    matches!(t, Tok::Punct(')' | ']' | '}'))
}

/// Tokens strictly inside the delimiter group opened at `toks[open]`, and the index after it.
fn group(toks: &[Tok], open: usize) -> (&[Tok], usize) {
    let mut depth = 0usize;
    for (k, t) in toks.iter().enumerate().skip(open) {
        if is_open(t) {
            depth += 1;
        } else if is_close(t) {
            depth -= 1;
            if depth == 0 {
                return (&toks[open + 1..k], k + 1);
            }
        }
    }
    (&toks[open + 1..], toks.len())
}

/// Result of evaluating an `include*!` argument list.
enum Include {
    /// Joined literal pieces (`CARGO_MANIFEST_DIR` contributes nothing: paths resolve against the
    /// crate dir as well).
    Path {
        whole: String,
        pieces: Vec<String>,
    },
    /// Names a build-output file (`env!("OUT_DIR")`): never a repo file.
    BuildOutput,
    Opaque {
        pieces: Vec<String>,
    },
}

fn eval_include_args(args: &[Tok]) -> Include {
    let mut pieces = Vec::new();
    let mut opaque = false;
    let mut build_output = false;
    let mut k = 0;
    while k < args.len() {
        match &args[k] {
            Tok::Str(Some(s)) => pieces.push(s.clone()),
            Tok::Str(None) => opaque = true,
            Tok::Ident(name) if name == "concat" => {}
            Tok::Ident(name) if name == "env" && args.get(k + 1) == Some(&Tok::Punct('!')) => {
                let (inner, next) = if args.get(k + 2).is_some_and(is_open) {
                    group(args, k + 2)
                } else {
                    (&[][..], k + 2)
                };
                match inner.first() {
                    Some(Tok::Str(Some(v))) if v == "CARGO_MANIFEST_DIR" => {}
                    Some(Tok::Str(Some(v))) if v == "OUT_DIR" => build_output = true,
                    _ => opaque = true,
                }
                k = next;
                continue;
            }
            Tok::Ident(_) => opaque = true,
            Tok::Punct('$') => opaque = true,
            Tok::Punct(_) => {}
        }
        k += 1;
    }
    if opaque || (pieces.is_empty() && !build_output) {
        Include::Opaque { pieces }
    } else if build_output {
        Include::BuildOutput
    } else {
        Include::Path {
            whole: pieces.concat(),
            pieces,
        }
    }
}

/// The out-of-line `mod x;` declarations in `text`, each as the chain of enclosing inline module
/// names plus the declared name (`mod a { mod b; }` gives `["a", "b"]`): rustc resolves a child
/// module file below one directory per inline module.
pub(crate) fn module_decls(text: &str) -> Vec<Vec<String>> {
    let toks = lex(text);
    let mut decls = Vec::new();
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Punct('{') => depth += 1,
            Tok::Punct('}') => {
                if stack.last().is_some_and(|(_, d)| *d == depth) {
                    stack.pop();
                }
                depth = depth.saturating_sub(1);
            }
            Tok::Ident(kw) if kw == "mod" => {
                if let (Some(Tok::Ident(name)), Some(next)) = (toks.get(i + 1), toks.get(i + 2)) {
                    match next {
                        Tok::Punct(';') => {
                            let mut chain: Vec<String> =
                                stack.iter().map(|(n, _)| n.clone()).collect();
                            chain.push(name.clone());
                            decls.push(chain);
                        }
                        Tok::Punct('{') => {
                            // The `{` is counted on the next iteration; its depth is `depth + 1`.
                            stack.push((name.clone(), depth + 1));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    decls
}

/// Every file reference in `text`, as written (callers drop the ones that stay inside the
/// referencing crate).
pub(crate) fn scan(text: &str) -> Refs {
    let toks = lex(text);
    let mut refs = Refs::default();
    let mut i = 0;
    let mut depth = 0usize;
    // Brace depths at which an inline `mod name {` body was opened.
    let mut inline_mods: Vec<(usize, String)> = Vec::new();
    while i < toks.len() {
        match &toks[i] {
            Tok::Punct('{') => {
                depth += 1;
                let is_mod = i >= 2
                    && matches!(&toks[i - 1], Tok::Ident(_))
                    && toks[i - 2] == Tok::Ident("mod".into());
                if let (true, Tok::Ident(n)) = (is_mod, &toks[i.saturating_sub(1)]) {
                    inline_mods.push((depth, n.clone()));
                }
            }
            Tok::Punct('}') => {
                if inline_mods.last().is_some_and(|(d, _)| *d == depth) {
                    inline_mods.pop();
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        let Tok::Ident(name) = &toks[i] else {
            i += 1;
            continue;
        };
        if matches!(name.as_str(), "include" | "include_str" | "include_bytes")
            && toks.get(i + 1) == Some(&Tok::Punct('!'))
            && toks.get(i + 2).is_some_and(is_open)
        {
            let (args, next) = group(&toks, i + 2);
            match eval_include_args(args) {
                Include::Path { whole, pieces } => {
                    if pieces.len() > 1 {
                        refs.literals.push((whole, false));
                    }
                    refs.literals.extend(pieces.into_iter().map(|p| (p, false)));
                }
                Include::BuildOutput => {}
                Include::Opaque { pieces } => {
                    refs.opaque = true;
                    refs.literals.extend(pieces.into_iter().map(|p| (p, false)));
                }
            }
            i = next;
            continue;
        }
        if name == "path" && toks.get(i + 1) == Some(&Tok::Punct('=')) {
            let attr_start = i
                .checked_sub(1)
                .and_then(|p| toks.get(p))
                .is_some_and(|t| matches!(t, Tok::Punct('[')));
            let after_sep = i
                .checked_sub(1)
                .and_then(|p| toks.get(p))
                .is_some_and(|t| matches!(t, Tok::Punct(',' | '(')));
            match toks.get(i + 2) {
                Some(Tok::Str(Some(v))) if attr_start || after_sep => {
                    refs.literals.push((v.clone(), true));
                }
                Some(Tok::Str(None)) if attr_start || after_sep => refs.opaque = true,
                Some(_) if attr_start => refs.opaque = true,
                // `cfg_attr(.., path = $p)` in a macro; a named format argument (`path = x`) is not.
                Some(Tok::Punct('$')) if after_sep => refs.opaque = true,
                _ => {}
            }
            // rustc resolves a `#[path]` inside an inline `mod x { .. }` against `<dir>/x/`.
            if !inline_mods.is_empty() && (attr_start || after_sep) {
                refs.opaque = true;
                // The literal as written is relative to the file; also report it below the
                // inline directories (right for a crate root or `#[path]`-loaded file).
                if let Some(Tok::Str(Some(v))) = toks.get(i + 2) {
                    let chain: Vec<&str> = inline_mods.iter().map(|(_, n)| n.as_str()).collect();
                    refs.literals
                        .push((format!("{}/{v}", chain.join("/")), true));
                }
            }
        }
        i += 1;
    }
    refs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lits(src: &str) -> Vec<(String, bool)> {
        scan(src).literals
    }

    #[test]
    fn finds_path_and_include_references_with_dotdot() {
        let src = "#[path = \"../../a/src/shared.rs\"]\nmod shared;\nconst D: &str = include_str!(\"../../a/data.txt\");\nconst E: &[u8] = include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../a/b.bin\"));\ninclude!(\"inner.rs\");\nlet file_path = \"../nope\";\n";
        let got = lits(src);
        assert!(
            got.contains(&("../../a/src/shared.rs".into(), true)),
            "{got:?}"
        );
        assert!(got.contains(&("../../a/data.txt".into(), false)), "{got:?}");
        assert!(got.contains(&("/../a/b.bin".into(), false)), "{got:?}");
        assert!(!got.iter().any(|(l, _)| l == "../nope"), "{got:?}");
        assert!(!scan(src).opaque);
    }

    #[test]
    fn manifest_dir_anchor_is_not_a_path_piece_so_double_dotdot_survives() {
        let got = lits(
            "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/..\", \"/../shared/data.txt\"));",
        );
        assert!(
            got.contains(&("/../../shared/data.txt".into(), false)),
            "{got:?}"
        );
        let single =
            lits("include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../shared/d.txt\"));");
        assert!(
            single.contains(&("/../shared/d.txt".into(), false)),
            "{single:?}"
        );
    }

    #[test]
    fn odd_spellings_are_read() {
        for src in [
            "include_str /* c */ !(\"../x\");",
            "include_str\n!\n(\n\"../x\"\n);",
            "include_str ! [\"../x\"];",
            "include_str!(\n  // note\n  \"../x\"\n)",
            "include_str!(r\"../x\")",
            "include_str!(r#\"../x\"#)",
            "include_str!(\"..\\\n    /x\")",
            "include_str!(\"\\u{2e}./x\")",
            "include_str!(\"\\x2e./x\")",
        ] {
            let got = lits(src);
            assert!(
                got.iter().any(|(l, w)| l.ends_with("../x") && !*w),
                "{src:?} -> {got:?}"
            );
        }
        for src in [
            "#[path = r\"../x.rs\"] mod m;",
            "#[path = r#\"../x.rs\"#] mod m;",
            "#[path =\n  \"../x.rs\"] mod m;",
            "#[path /* c */ = \"../x.rs\"] mod m;",
            "#[cfg_attr(unix, path = \"../x.rs\")] mod m;",
            "#[path = \"../x\\\n.rs\"] mod m;",
        ] {
            let got = lits(src);
            assert!(
                got.iter().any(|(l, w)| l.starts_with("../x") && *w),
                "{src:?} -> {got:?}"
            );
        }
    }

    #[test]
    fn unresolvable_arguments_are_opaque() {
        for src in [
            "macro_rules! inc { ($p:literal) => { include_str!($p) } }",
            "include_str!(PATH);",
            "include_str!(some_macro!(\"../x\"));",
            "include_str!(env!(\"SOME_DIR\"));",
            "include_bytes!(concat!(env!(\"MY_ROOT\"), \"/../x\"));",
            "include!(f());",
            "#[path = concat!(\"..\", \"/x.rs\")] mod m;",
            "#[path = \"\\q\"] mod m;",
        ] {
            assert!(scan(src).opaque, "{src}");
        }
        for src in [
            "include_str!(\"../x\");",
            "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../x\"));",
            "include!(concat!(env!(\"OUT_DIR\"), \"/gen.rs\"));",
            "let path = other; let p = x.path = 3;",
            "// include_str!(foo)\n/* include_str!(bar) */ \"include_str!(baz)\"",
        ] {
            assert!(!scan(src).opaque, "{src}");
        }
    }

    #[test]
    fn comments_strings_and_lifetimes_do_not_confuse_the_lexer() {
        let src = "fn f<'a>(x: &'a str) { let c = '\"'; let d = '\\''; } // \"\nconst D: &str = include_str!(\"../x\"); /* /* nested */ \"../y\" */";
        let got = lits(src);
        assert_eq!(got, [("../x".to_string(), false)]);
        assert_eq!(
            lits("include_str!(\"after ../ the close\"); \"../nope\""),
            [("after ../ the close".to_string(), false)]
        );
    }

    #[test]
    fn literals_after_the_macro_close_are_not_part_of_it() {
        let got = lits("include_str!(\"a.txt\"); let p = \"../nope\";");
        assert_eq!(got, [("a.txt".to_string(), false)]);
    }

    #[test]
    fn char_literals_with_escapes_do_not_swallow_the_next_string() {
        // Every pair/triple of char, lifetime and string fragments, with several separators,
        // followed by a real include: the include must always be found and nothing opaque.
        let fragments = [
            "'\\''",
            "'\"'",
            "'a'",
            "<'a>",
            "b'\\''",
            "'\\\\'",
            "'\\u{41}'",
            "'\\x41'",
            "'\\n'",
            "\"s\"",
            "r\"x\"",
            "'static",
            "b'x'",
            "'\u{e9}'",
        ];
        for sep in [" ", ",", "|", ""] {
            for a in fragments {
                for b in fragments {
                    for c in fragments {
                        if sep.is_empty() && (a.ends_with('a') || a == "'static" || b == "'static")
                        {
                            continue;
                        }
                        let src = format!(
                            "x = [{a}{sep}{b}{sep}{c}]; pub const D: &str = include_str!(\"../../shared/data.txt\");"
                        );
                        let got = scan(&src);
                        assert!(
                            got.literals
                                .contains(&("../../shared/data.txt".into(), false)),
                            "{src}: {got:?}"
                        );
                        assert!(!got.opaque, "{src}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_reported_char_literal_shapes() {
        for src in [
            r#"matches!(c,'\''|'"') ;
pub const D:&str=include_str!("../../shared/data.txt");"#,
            r#"let t = ['\'','"'];
pub const D:&str=include_str!("../../shared/data.txt");"#,
        ] {
            assert!(
                lits(src).contains(&("../../shared/data.txt".into(), false)),
                "{src}"
            );
        }
    }

    #[test]
    fn raw_identifier_path_attributes_and_cfg_attr_are_read() {
        for src in [
            "#[r#path = \"../x.rs\"] mod m;",
            "#[cfg_attr(unix, r#path = \"../x.rs\")] mod m;",
        ] {
            assert!(lits(src).contains(&("../x.rs".into(), true)), "{src}");
        }
    }

    #[test]
    fn an_unresolvable_path_after_a_cfg_attr_separator_is_opaque() {
        assert!(
            scan("macro_rules! m { ($p:literal) => { #[cfg_attr(unix, path = $p)] mod x; } }")
                .opaque
        );
        assert!(scan("#[path = $p] mod x;").opaque);
        // A named format argument is not an attribute.
        assert!(!scan("println!(\"{path}\", path = p.display(), n = 1);").opaque);
    }

    #[test]
    fn an_undecodable_string_in_a_path_attribute_is_opaque_in_every_position() {
        assert!(scan("#[path = \"\\q\"] mod m;").opaque);
        assert!(scan("#[cfg_attr(unix, path = \"\\q\")] mod m;").opaque);
    }

    #[test]
    fn a_path_attribute_inside_an_inline_module_is_opaque_but_a_plain_one_is_not() {
        let inline = scan("mod x { #[path = \"../../../shared/m.rs\"] mod m; }");
        assert!(inline.opaque);
        assert!(
            inline
                .literals
                .contains(&("../../../shared/m.rs".into(), true))
        );
        assert!(!scan("mod x { fn f() {} }\n#[path = \"../m.rs\"] mod m;").opaque);
        assert!(!scan("#[path = \"../m.rs\"] mod m; mod y { }").opaque);
    }

    #[test]
    fn module_decls_follow_inline_module_nesting() {
        let src =
            "mod a;\nmod b { mod c; mod d { mod e; } fn f() { } mod g; }\nmod h;\n// mod no;\n";
        assert_eq!(
            module_decls(src),
            [
                vec!["a"],
                vec!["b", "c"],
                vec!["b", "d", "e"],
                vec!["b", "g"],
                vec!["h"]
            ]
        );
        assert!(module_decls("fn main() {}").is_empty());
    }
}
