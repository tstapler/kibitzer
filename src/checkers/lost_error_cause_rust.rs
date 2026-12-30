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
                findings.push(crate::error_idiom::finding(
                    line,
                    messages.build(&FindingParts {
                        check: NAME,
                        symbol: &symbol,
                        line,
                        problem: "`.map_err` discards the source error",
                        fix: "keep the cause: make it the new error's `source` (or use `?` with a `From` impl), or add `.context(..)`/`wrap_err(..)` with anyhow/eyre; if the callee's error is unit, opaque or message-only there is no cause, so add `kibitzer:ignore lost-error-cause-rust -- <why>`",
                    }),
                ));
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
    if declares_no_cause(arg, source)
        || surfaces_existing_error(arg, source)
        || echoes_rejected_input(arg, source)
        || carries_no_cause(receiver, arg, call, source)
    {
        return None;
    }
    let symbol = format!("`.map_err({})`", one_line(text(arg, source), SNIPPET_MAX));
    Some((field.start_position().row + 1, symbol))
}

/// `.map_err(|_| err)` with an error-named variable swaps in an error that was already in hand (a
/// first failure kept over a fallback's), so the dropped one is a secondary error by design.
fn surfaces_existing_error(closure: Node, source: &str) -> bool {
    const ERROR_NAMES: &[&str] = &[
        "e",
        "err",
        "error",
        "cause",
        "source",
        "original",
        "first_err",
        "first_error",
    ];
    closure
        .child_by_field_name("body")
        .is_some_and(|b| b.kind() == "identifier" && ERROR_NAMES.contains(&text(b, source)))
}

/// `.map_err(|_| Cow::Borrowed(path))` makes the rejected input the error; there is no cause to chain.
fn echoes_rejected_input(closure: Node, source: &str) -> bool {
    closure
        .child_by_field_name("body")
        .filter(|b| b.kind() == "call_expression")
        .and_then(|b| b.child_by_field_name("function"))
        .is_some_and(|f| {
            matches!(
                text(f, source).replace("std::borrow::", "").as_str(),
                "Cow::Borrowed" | "Cow::Owned"
            )
        })
}

/// A closure that returns `()`/`{}` or `unreachable!()` is a declared decision to carry nothing.
fn declares_no_cause(closure: Node, source: &str) -> bool {
    closure
        .child_by_field_name("body")
        .is_some_and(|body| is_nothing(body, source))
}

/// `()`, `{}`, or `unreachable!()` (bare or path-qualified, bare or braced).
fn is_nothing(node: Node, source: &str) -> bool {
    match node.kind() {
        "unit_expression" => true,
        "block" | "expression_statement" => {
            let mut real = (0..node.named_child_count() as u32)
                .filter_map(|i| node.named_child(i))
                .filter(|n| !is_comment(*n));
            match (real.next(), real.next()) {
                (None, _) => true,
                (Some(only), None) => is_nothing(only, source),
                _ => false,
            }
        }
        "macro_invocation" => node
            .child_by_field_name("macro")
            .is_some_and(|m| text(m, source).rsplit("::").next() == Some("unreachable")),
        _ => false,
    }
}

fn is_comment(node: Node) -> bool {
    matches!(node.kind(), "line_comment" | "block_comment")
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

/// Whole-word search outside comments and literals, plus inline captures inside string literals
/// (`format!("{e}")`), so the text `"error parsing config"` is not a use of `error`.
fn mentions(body: &str, name: &str) -> bool {
    let scanned = scan(body);
    scanned
        .strings
        .iter()
        .any(|lit| format_captures(lit).iter().any(|c| c == name))
        || scanned
            .code
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| word == name)
}

/// Source with comments, string literals (plain, raw, byte), and char literals blanked to spaces
/// (byte offsets are preserved), plus the inner text of each string literal. A lifetime (`'a`) is
/// code, and so is a `'"'` char literal's quote, which is not the start of a string.
struct Scanned {
    code: String,
    strings: Vec<String>,
}

fn scan(src: &str) -> Scanned {
    let b = src.as_bytes();
    let is_ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut code = String::with_capacity(src.len());
    let mut strings = Vec::new();
    let blank = |code: &mut String, n: usize| code.extend(std::iter::repeat_n(' ', n));
    let mut i = 0;
    while i < b.len() {
        let prev_ident = i > 0 && is_ident(b[i - 1]);
        let raw_start =
            b[i] == b'r' && (!prev_ident || (b[i - 1] == b'b' && (i < 2 || !is_ident(b[i - 2]))));
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            let end = src[i..].find('\n').map_or(b.len(), |n| i + n);
            blank(&mut code, end - i);
            i = end;
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            let (mut depth, mut j) = (0usize, i);
            while j < b.len() {
                if b[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            blank(&mut code, j - i);
            i = j;
        } else if b[i] == b'"' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let j = j.min(b.len());
            strings.push(src[i + 1..j].to_string());
            let end = (j + 1).min(b.len());
            blank(&mut code, end - i);
            i = end;
        } else if raw_start
            && let hashes = b[i + 1..].iter().take_while(|c| **c == b'#').count()
            && b.get(i + 1 + hashes) == Some(&b'"')
        {
            let open = i + 2 + hashes;
            let mut close = vec![b'"'];
            close.extend(std::iter::repeat_n(b'#', hashes));
            let (inner_end, end) = match b[open..].windows(close.len()).position(|w| w == close) {
                Some(n) => (open + n, open + n + close.len()),
                None => (b.len(), b.len()),
            };
            strings.push(src[open..inner_end].to_string());
            blank(&mut code, end - i);
            i = end;
        } else if b[i] == b'\'' {
            let literal_end = if b.get(i + 1) == Some(&b'\\') {
                let mut j = i + 3;
                while j < b.len() && b[j] != b'\'' {
                    j += 1;
                }
                Some((j + 1).min(b.len()))
            } else {
                src[i + 1..].chars().next().and_then(|c| {
                    (b.get(i + 1 + c.len_utf8()) == Some(&b'\'')).then_some(i + 2 + c.len_utf8())
                })
            };
            if let Some(end) = literal_end {
                blank(&mut code, end - i);
                i = end;
            } else {
                code.push('\'');
                i += 1;
            }
        } else {
            let ch = src[i..].chars().next().unwrap_or(' ');
            code.push(ch);
            i += ch.len_utf8();
        }
    }
    Scanned { code, strings }
}

/// Callees whose error type cannot be a useful `source`: a unit struct or `()`, an opaque
/// message-only type (`signature::Error`, `ring`'s `Unspecified`, `glib::BoolError`,
/// `http::header::ToStrError`, `elliptic_curve::Error`), a variant-only enum
/// (`TryRecvError`, `RecvTimeoutError`), or a poison guard. The check has no type information, so
/// each name is matched by its last path segment and is a judgement about the common callee.
const NO_CAUSE_CALLEES: &[&str] = &[
    "try_unwrap",
    "read",
    "write",
    "timeout",
    "downcast",
    // `Mutex::into_inner` is a poison guard. `BufWriter::into_inner`'s `IntoInnerError` does
    // carry an `io::Error`; that case is missed (known false negative).
    "into_inner",
    "into_string",
    "new_from_slice",
    "new_from_slices",
    "decrypt_padded_mut",
    "decrypt_padded_vec_mut",
    "decrypt_padded_b2b_mut",
    "encrypt_padded_mut",
    "encrypt_padded_vec_mut",
    "encrypt_padded_b2b_mut",
    // AEAD, signature, KEM, RNG and `ring` failures are opaque (`aead::Error`,
    // `signature::Error`, `Unspecified`, `StreamCipherError`, `InvalidLength`).
    "encrypt_in_place",
    "decrypt_in_place",
    "encrypt_in_place_detached",
    "decrypt_in_place_detached",
    "open_in_place",
    "seal_in_place_append_tag",
    "seal_in_place_separate_tag",
    "try_apply_keystream",
    "try_assume_unique_for_key",
    "from_sec1_bytes",
    "validate_public_key",
    // `elliptic_curve::Error` is an opaque unit-like error.
    "to_sec1_der",
    // `Url` accessors that fail with `()`, and `Url::from_*_path` / `to_file_path`.
    "from_file_path",
    "from_directory_path",
    "to_file_path",
    // `http::header::ToStrError` is a message-only unit-like struct.
    // GStreamer reports `BoolError` (message only) and `StateChangeError` (unit-like).
    "pull_sample",
    "pull_preroll",
    "sync_state_with_parent",
    "into_mapped_buffer_readable",
    // Servo's canvas path methods fail with the unit `IndexSizeError`, and the SpiderMonkey
    // bindings it wraps return `Result<_, ()>`.
    "get_typed_array",
    "create_buffer_source",
    "define_dictionary_property",
    "from_jsval",
    // `tokio_util`/`deno_core` cancellation fails with a unit `Canceled`.
    "or_cancel",
];

/// Receiver text hints (lowercased, underscores dropped, so `os_rng` and `OsRng` agree) for the
/// callees whose error is opaque only on certain receivers. The check has no types, so without a
/// hint these fire: `kms.sign(m)`, `signer.sign(m)` and `rng.fill(..)` keep a real cause.
const SIGN_METHODS: &[&str] = &[
    "try_sign",
    "sign",
    "sign_randomized",
    "sign_prehash",
    "sign_prehash_with_rng",
    "sign_ctx",
];
/// The receiver's last identifier must be exactly one of these (`key_pair`, `KeyPair`,
/// `self.signing_key`); `hsm_signing_key` and `kms` are not, since their errors are rich.
const SIGN_KEY_NAMES: &[&str] = &[
    "keypair",
    "signingkey",
    "privatekey",
    "secretkey",
    "expandedkey",
    "ecdsakey",
];
/// A signing key that wraps a real `rsa::Error` / OS error is not opaque.
const SIGN_WRAPPING_HINTS: &[&str] = &["rsa", "pss", "pkcs1"];
const RNG_NAMES: &[&str] = &[
    "threadrng",
    "stdrng",
    "smallrng",
    "chacharng",
    "chacha20rng",
];
const RNG_WRAPPING_HINTS: &[&str] = &["osrng", "getrandom"];

/// A call receiver split into lowercase identifier tokens (`hsm_signing_key`, `HsmSigningKey`
/// and `hsmSigningKey` all give `hsm`, `signing`, `key`; `HKDF_SHA256` gives `hkdf`, `sha`, `256`),
/// so a hint matches a whole word and not a substring (`recv` is not `cv`, `monkey_patch` is not
/// `key`, `combiner` is not `bin`).
struct Receiver {
    /// Tokens of the whole receiver text.
    all: Vec<String>,
    /// Tokens of the nearest named place (`self.thread.take().unwrap()` gives `thread`).
    last: Vec<String>,
    /// The nearest name is a `SCREAMING_CASE` item, which is a `static` (a `OnceLock` when `set`).
    screaming: bool,
}

/// Methods that hand back (a guard on) the same value, so the receiver's name is the one before them.
const PASS_THROUGH_METHODS: &[&str] = &[
    "unwrap",
    "expect",
    "clone",
    "lock",
    "borrow",
    "borrow_mut",
    "as_ref",
    "as_mut",
    "take",
    "read",
    "write",
    "deref",
    "deref_mut",
];

impl Receiver {
    fn new(node: Option<Node>, source: &str) -> Self {
        Receiver {
            all: node.map_or_else(Vec::new, |n| tokens(text(n, source))),
            last: node.map_or_else(Vec::new, |n| tokens(nearest_name(n, source))),
            screaming: node.is_some_and(|n| {
                let name = nearest_name(n, source);
                name.len() > 1
                    && name.chars().any(|c| c.is_ascii_uppercase())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            }),
        }
    }

    fn last_has(&self, hints: &[&str]) -> bool {
        self.last.iter().any(|t| hints.contains(&t.as_str()))
    }

    fn all_have(&self, hints: &[&str]) -> bool {
        self.all.iter().any(|t| hints.contains(&t.as_str()))
    }

    /// The nearest name as a whole equals one of `names` (`key_pair` is `keypair`).
    fn last_is(&self, names: &[&str]) -> bool {
        names.contains(&self.last.concat().as_str())
    }
}

/// The name a receiver expression stands for, walking through parentheses, `*`, `&`, `?`, `.await`,
/// indexing and [`PASS_THROUGH_METHODS`]: `self.rxs[0]`, `(*rx)` and `self.rx.lock().await` give
/// `rxs`, `rx` and `rx`; `thread::spawn(f)` and `key.expanded_key()` give `spawn` and `expanded_key`.
fn nearest_name<'a>(node: Node, source: &'a str) -> &'a str {
    let mut node = node;
    loop {
        let next = match node.kind() {
            "parenthesized_expression"
            | "try_expression"
            | "await_expression"
            | "unary_expression"
            | "reference_expression"
            | "index_expression" => node.named_child(0),
            "field_expression" => {
                return node
                    .child_by_field_name("field")
                    .map_or("", |f| text(f, source));
            }
            "scoped_identifier" => {
                return node
                    .child_by_field_name("name")
                    .map_or("", |f| text(f, source));
            }
            "generic_function" => node.child_by_field_name("function"),
            "call_expression" => {
                let Some(func) = node.child_by_field_name("function") else {
                    return "";
                };
                let func_value = (func.kind() == "field_expression")
                    .then(|| {
                        let name = func
                            .child_by_field_name("field")
                            .map_or("", |f| text(f, source));
                        PASS_THROUGH_METHODS
                            .contains(&name)
                            .then(|| func.child_by_field_name("value"))
                            .flatten()
                    })
                    .flatten();
                match func_value {
                    Some(v) => Some(v),
                    None => Some(func),
                }
            }
            _ => return text(node, source),
        };
        match next {
            Some(n) if n.id() != node.id() => node = n,
            _ => return text(node, source),
        }
    }
}

/// Lowercase word tokens of `text`, split at non-alphanumerics, `camelCase` and acronym ends
/// (`HTTPServer` is `http`, `server`) and letter/digit boundaries (`tx1` is `tx`, `1`).
fn tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if let Some(&prev) = i.checked_sub(1).and_then(|p| chars.get(p))
            && prev.is_alphanumeric()
        {
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            let boundary = (c.is_uppercase()
                && (prev.is_lowercase() || (prev.is_uppercase() && next_lower)))
                || (c.is_ascii_digit() != prev.is_ascii_digit());
            if boundary {
                out.push(std::mem::take(&mut cur));
            }
        }
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether `source` has a `use` item whose path starts at one of `roots` and ends in `ty` or a glob
/// (`use secp256k1::PublicKey;`, `use bitcoin::secp256k1::{PublicKey, Secp256k1};`, `use secp256k1::*;`).
fn imported_from(source: &str, ty: &str, roots: &[&str]) -> bool {
    use_paths(source).iter().any(|path| {
        let mut segs = path.split("::");
        segs.next().is_some_and(|r| roots.contains(&r))
            && path
                .rsplit("::")
                .next()
                .is_some_and(|last| last == ty || last == "*")
    })
}

/// Whether `source` has a `use` item that imports `name` from exactly the module `module`
/// (`use crate::cron::Schedule;`, `use crate::cron::{Schedule, X};` or `use crate::cron::*;`, not
/// `crate::cron::other::Schedule` and not a commented-out copy).
fn imports_from_module(source: &str, module: &str, name: &str) -> bool {
    use_paths(source).iter().any(|path| {
        path.strip_prefix(module)
            .and_then(|rest| rest.strip_prefix("::"))
            .is_some_and(|rest| rest == name || rest == "*")
    })
}

/// Every path a `use` item in `source` imports, with groups expanded and aliases dropped
/// (`use a::{b, c::d as e};` gives `a::b` and `a::c::d`). Comments and string literals are
/// ignored, and `use` must be a whole word at the start of an item.
fn use_paths(source: &str) -> Vec<String> {
    let code = scan(source).code;
    let bytes = code.as_bytes();
    let is_ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(n) = code[from..].find("use") {
        let at = from + n;
        from = at + 3;
        let word = (at == 0 || !is_ident(bytes[at - 1]))
            && bytes.get(at + 3).is_none_or(|c| !is_ident(*c));
        if !word {
            continue;
        }
        let before = code[..at].trim_end();
        let item_start = before.is_empty()
            || before.ends_with([';', '{', '}', ']', ')'])
            || before.ends_with("pub")
                && !before[..before.len() - 3].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let Some(end) = code[from..].find(';') else {
            break;
        };
        if item_start {
            let toks = use_tokens(&code[from..from + end]);
            let mut pos = 0;
            parse_use_tree(&toks, &mut pos, "", &mut out);
        }
        from += end + 1;
    }
    out
}

fn use_tokens(body: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            toks.push(std::mem::take(&mut cur));
        }
        match c {
            ':' if chars.peek() == Some(&':') => {
                chars.next();
                toks.push("::".into());
            }
            '{' | '}' | ',' | '*' => toks.push(c.to_string()),
            _ => {}
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    toks
}

fn parse_use_tree(t: &[String], pos: &mut usize, prefix: &str, out: &mut Vec<String>) {
    let join = |path: &str, seg: &str| {
        if path.is_empty() {
            seg.to_string()
        } else {
            format!("{path}::{seg}")
        }
    };
    let mut path = prefix.to_string();
    loop {
        match t.get(*pos).map(String::as_str) {
            Some("::") => *pos += 1,
            Some("{") => {
                *pos += 1;
                loop {
                    let before = *pos;
                    parse_use_tree(t, pos, &path, out);
                    match t.get(*pos).map(String::as_str) {
                        Some(",") => *pos += 1,
                        Some("}") => {
                            *pos += 1;
                            break;
                        }
                        _ if *pos == before => break,
                        _ => {}
                    }
                }
                return;
            }
            Some("*") => {
                *pos += 1;
                out.push(join(&path, "*"));
                return;
            }
            Some(id) if id != "," && id != "}" => {
                *pos += 1;
                if !(id == "self" && !path.is_empty()) {
                    path = join(&path, id);
                }
                match t.get(*pos).map(String::as_str) {
                    Some("::") => {}
                    Some("as") => {
                        *pos += 2;
                        out.push(path);
                        return;
                    }
                    _ => {
                        out.push(path);
                        return;
                    }
                }
            }
            _ => return,
        }
    }
}

/// Callees exempt only when the receiver text, argument count or type path shows the
/// opaque/unit/poison error type they are exempt for. `Some(true/false)` is a final answer;
/// `None` means the name is not gated.
fn gated_exemption(
    name: &str,
    arg_count: usize,
    recv: &Receiver,
    type_name: Option<&str>,
) -> Option<bool> {
    let exempt = match name {
        n if SIGN_METHODS.contains(&n) => {
            recv.last_is(SIGN_KEY_NAMES) && !recv.all_have(SIGN_WRAPPING_HINTS)
        }
        "try_fill_bytes" | "fill" => recv.last_is(RNG_NAMES) && !recv.all_have(RNG_WRAPPING_HINTS),
        // Zero-argument `join` is `JoinHandle::join` (a panic payload, not an `Error`).
        "join" => recv.last_has(&["handle", "thread", "worker", "jh", "spawn"]),
        // `Receiver::recv()` fails with the unit `RecvError`; broadcast's `Lagged`, `ipc-channel`'s
        // `IpcError` and a socket's I/O error are not unit.
        "recv" => {
            arg_count == 0
                && recv.last_has(&["rx", "rxs", "receiver", "receivers"])
                && !recv.all_have(&["broadcast", "bcast", "ipc", "zmq", "sock", "socket"])
        }
        // `Sender::send` fails with `SendError(value)` (the rejected value); `request.send()`,
        // `mailer.send(msg)` and `socket.send(buf)` do not.
        "send" => {
            arg_count <= 1
                && recv.last_has(&[
                    "tx", "txs", "sender", "senders", "chan", "chans", "channel", "channels",
                ])
                && !recv.all_have(&["ipc"])
        }
        // `OnceCell::set(v)` fails with the rejected value.
        "set" => {
            arg_count == 1
                && (recv.screaming || recv.last_has(&["once", "cell", "oncecell", "oncelock"]))
        }
        // `Mutex::lock()` fails with a poison error; `File::lock()` fails with an enum.
        "lock" => arg_count == 0 && !recv.all_have(&["file", "fd", "flock"]),
        // `Condvar::wait*` fails with a `PoisonError`; `proc.wait(flags)` and `job.wait(1)` do not.
        "wait" => arg_count == 1 && recv.last_has(&["cond", "cv", "condvar", "cvar"]),
        "wait_timeout" | "wait_while" | "wait_timeout_while" => {
            arg_count >= 2 && recv.last_has(&["cond", "cv", "condvar", "cvar"])
        }
        // `Reflect::take()` hands the rejected value back as `Err(Box<dyn Reflect>)`.
        "take" if arg_count == 0 => recv.last_has(&["reflect"]),
        // GStreamer `encoded()` fails with a message-only `BoolError`.
        "encoded" => arg_count == 0 && recv.last_has(&["stream", "media"]),
        // HKDF `expand(info, okm)` fails with `InvalidLength`; `tmpl.expand(ctx)` does not.
        "expand" => {
            arg_count == 2
                && (recv.last_has(&["hkdf", "hk", "kdf", "prk"]) || type_name == Some("Hkdf"))
        }
        // `http::HeaderValue::to_str`; `CStr::to_str`'s `Utf8Error` has an offset.
        "to_str" => recv.all_have(&["header", "headers", "hdr", "hdrs"]),
        "set_username" | "set_password" | "set_ip_host" | "set_port" | "set_scheme"
        | "path_segments_mut" => recv.all_have(&["url"]),
        "set_state" => recv.last_has(&["pipeline", "element", "playbin", "pipe", "bin"]),
        "encapsulate" | "decapsulate" | "decapsulate_slice" => {
            recv.last_has(&["key"]) || recv.last_is(&["ek", "dk"])
        }
        "link_many" => type_name == Some("Element"),
        "arc" | "arc_to" | "ellipse" => recv.last_has(&["path", "canvas", "ctx", "context"]),
        // SpiderMonkey's `has_own_property(cx, obj, name)` returns `Result<_, ()>`.
        "has_own_property" => arg_count == 3,
        _ => return None,
    };
    Some(exempt)
}

/// Crates whose key types have their own distinguishing error enums (`secp256k1::PublicKey::from_slice`),
/// whether the path names them or a `use` item imports the type from them.
const NON_RUSTCRYPTO_KEY_CRATES: &[&str] = &[
    "secp256k1",
    "openssl",
    "bitcoin",
    "libp2p",
    "ssh_key",
    "pgp",
    "iroh",
    "iroh_base",
];

/// Whether `ty` in a call to `callee` belongs to a crate in [`NON_RUSTCRYPTO_KEY_CRATES`], by the call
/// path or by a `use` item.
fn foreign_key_type(callee: &str, ty: &str, source: &str) -> bool {
    callee
        .split("::")
        .any(|seg| NON_RUSTCRYPTO_KEY_CRATES.contains(&seg.trim()))
        || imported_from(source, ty, NON_RUSTCRYPTO_KEY_CRATES)
}

/// `..32`, `4..8`, `..=7` and `i..i + 4`: a range whose length is a literal.
fn fixed_size_range(index: &str) -> bool {
    let compact: String = index.chars().filter(|c| !c.is_whitespace()).collect();
    let Some((start, end)) = compact.split_once("..") else {
        return false;
    };
    let end = end.strip_prefix('=').unwrap_or(end);
    let int = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '_');
    if int(end) && (start.is_empty() || int(start)) {
        return true;
    }
    !start.is_empty()
        && end
            .strip_prefix(start)
            .and_then(|r| r.strip_prefix('+'))
            .is_some_and(int)
}

/// `[u8; 32]`, `&[u8; 32]`.
fn is_array_type(ty: &str) -> bool {
    let ty = ty.trim().trim_start_matches('&').trim();
    ty.starts_with('[') && ty.contains(';') && ty.ends_with(']')
}

/// `Type::from_bytes`/`from_slice` whose `Type` is an elliptic-curve or signature key type with an
/// opaque error (`elliptic_curve::Error`, `signature::Error`, `sec1::Error::PointEncoding`).
/// `postcard::from_bytes`, `serde_json::from_slice` and `BitString::from_bytes` are not in it.
const OPAQUE_KEY_TYPES: &[&str] = &[
    "EncodedPoint",
    "SecretKey",
    "PublicKey",
    "SigningKey",
    "VerifyingKey",
    "Signature",
];

/// Types whose fallible constructors and methods fail with `ring`/`aws-lc`'s `Unspecified` or
/// `KeyRejected` (a fixed message, no cause). A `*_der`/`*_pem` decoder is not covered: the
/// RustCrypto `ml-kem` decoders return a `spki`/`pkcs8` error with detail.
const OPAQUE_ERROR_TYPES: &[&str] = &[
    "UnboundKey",
    "EncapsulationKey",
    "DecapsulationKey",
    "Ed25519KeyPair",
    "EcdsaKeyPair",
    "RsaKeyPair",
];

/// `dsa`'s `from_components` constructors fail with the opaque `signature::Error`; `rsa`'s
/// `RsaPrivateKey::from_components` fails with a real `rsa::Error` and is not listed.
const DSA_COMPONENT_TYPES: &[&str] = &["Components", "VerifyingKey", "SigningKey"];

/// `(type, import path)` of `FromStr` targets whose error is a unit struct. The type name alone is
/// not enough (`cron::Schedule`'s error is richer), so the file must `use` the type from this module.
const UNIT_ERROR_PARSE_TARGETS: &[(&str, &str)] = &[("Schedule", "crate::cron")];

/// `ResourceTable` lookups fail with a variant-only `ResourceError`.
const RESOURCE_TABLE_CALLEES: &[&str] = &["get", "take", "take_any", "close"];

/// Callees whose error is a plain `ParseIntError`/`Utf8Error`-style type that names no more than
/// the input; when the replacement already interpolates that input nothing is lost.
const INPUT_ECHO_CALLEES: &[&str] = &["parse", "from_utf8"];

/// `AddrParseError` is a message-only struct.
const ADDR_TYPES: &[&str] = &[
    "Ipv4Addr",
    "Ipv6Addr",
    "IpAddr",
    "SocketAddr",
    "SocketAddrV4",
    "SocketAddrV6",
];

fn carries_no_cause(receiver: Node, closure: Node, call: Node, source: &str) -> bool {
    // `.map(..)` transforms only the Ok value, so the error is the inner call's.
    let peeled = peel_unsafe(peel_ok_map(receiver, source));
    let direct_receiver_is_call = peeled.id() == receiver.id();
    let receiver = peeled;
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
    let ftext = text(func, source);
    let name = callee_last_segment(ftext);
    let args = receiver.child_by_field_name("arguments");
    let arg_count = args.map_or(0, |a| a.named_child_count());
    let value_node = method_value(func);
    let value = value_node.map_or("", |v| text(v, source));
    // `read`/`write`/`join` are a lock, a pipe or a thread only without arguments; with them
    // they are I/O or `Url::join`, whose `ParseError` is real. `JoinHandle::join`'s `Err` is a
    // panic payload (`Box<dyn Any + Send>`), which is not an `Error` and cannot be a `source`.
    if matches!(name, "read" | "write" | "join") && arg_count > 0 {
        return false;
    }
    let type_name = type_segment(ftext);
    // `TryFromIntError` is a unit struct; `Config::try_from`, `Url::try_from` and the like are not.
    match name {
        "try_from" => {
            // `v8::Local::<T>::try_from(v)` fails with a `DataError` the replacement usually restates.
            if ftext.starts_with("v8::Local") || ftext.starts_with("Local") {
                return true;
            }
            let full_type = ftext.strip_suffix("::try_from").unwrap_or("");
            return primitive_target(full_type)
                // rustls' `ServerName::try_from` fails with the unit `InvalidDnsNameError`.
                || type_name == Some("ServerName")
                || type_name.is_some_and(|t| {
                    OPAQUE_KEY_TYPES.contains(&t) && !foreign_key_type(ftext, t, source)
                });
        }
        // `[u8; N]::try_from(slice)` fails with the unit `TryFromSliceError`, as does a fixed-size
        // range index (`buf[..32].try_into()`); an integer target fails with the unit
        // `TryFromIntError`. A `v8::Local` target fails with a restated `DataError`.
        "try_into" => {
            let slice_source = method_value(func).is_some_and(|v| {
                v.kind() == "index_expression"
                    && v.named_child(1)
                        .is_some_and(|i| fixed_size_range(text(i, source)))
            });
            let target = direct_receiver_is_call
                .then(|| direct_let_type(call))
                .flatten()
                .map(|t| text(t, source).trim());
            return slice_source
                || target.is_some_and(|t| {
                    primitive_target(t)
                        || is_array_type(t)
                        || t.starts_with("v8::Local")
                        || t.starts_with("Local<")
                });
        }
        _ => {}
    }
    let recv = Receiver::new(value_node, source);
    if let Some(exempt) = gated_exemption(name, arg_count, &recv, type_name) {
        return exempt;
    }
    if type_name.is_some_and(|t| OPAQUE_ERROR_TYPES.contains(&t))
        && !name.ends_with("_der")
        && !name.ends_with("_pem")
    {
        return true;
    }
    if name == "from_components" && type_name.is_some_and(|t| DSA_COMPONENT_TYPES.contains(&t)) {
        return true;
    }
    // `ecdsa::Signature::from_der` fails with the opaque `signature::Error`.
    if name == "from_der" && type_name == Some("Signature") {
        return true;
    }
    if matches!(name, "from_bytes" | "from_slice") {
        let Some(t) = type_name.filter(|t| OPAQUE_KEY_TYPES.contains(t)) else {
            return false;
        };
        return !foreign_key_type(ftext, t, source);
    }
    if RESOURCE_TABLE_CALLEES.contains(&name) {
        return value.contains("resource_table");
    }
    if matches!(name, "parse" | "from_str")
        && (parses_address(func, call, source, direct_receiver_is_call)
            || parses_unit_error_type(func, source))
    {
        return true;
    }
    // `hickory`'s `Name::from_utf8` and similar are not `str::from_utf8`.
    let plain = match name {
        "from_utf8" => matches!(type_segment(ftext), Some("str" | "String")),
        "parse" => parses_std_primitive(func, receiver, call, direct_receiver_is_call, source),
        _ => true,
    };
    if plain && INPUT_ECHO_CALLEES.contains(&name) && echoes_input(receiver, closure, source) {
        return true;
    }
    NO_CAUSE_CALLEES.contains(&name)
}

/// The receiver of a method call, looking through a turbofish.
fn method_value(func: Node) -> Option<Node> {
    let func = if func.kind() == "generic_function" {
        func.child_by_field_name("function")?
    } else {
        func
    };
    func.child_by_field_name("value")
}

/// The path segment before the callee name: `EncodedPoint` in `p256::EncodedPoint::from_bytes`,
/// ignoring generic arguments.
fn type_segment(callee: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut segments = Vec::new();
    let mut start = 0;
    for (i, c) in callee.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ':' if depth == 0 && callee[i..].starts_with("::") => {
                segments.push(&callee[start..i]);
                start = i + 2;
            }
            _ => {}
        }
    }
    // `Type::<G>::name` leaves the generic arguments as their own segment.
    segments
        .into_iter()
        .rev()
        .find(|s| !s.starts_with('<'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// The top-level type of `ty` without references, or `None` when it has generic arguments
/// (`Config<IpAddr>`), so only a bare path such as `std::net::IpAddr` remains.
fn bare_type(ty: &str) -> Option<&str> {
    let ty = ty.trim().trim_start_matches('&').trim();
    let ty = ty.strip_prefix("mut ").unwrap_or(ty).trim();
    if ty.is_empty() || ty.contains(['<', '(', '[', ',']) {
        return None;
    }
    ty.rsplit("::").next()
}

fn turbofish_type<'a>(func: Node, source: &'a str) -> Option<&'a str> {
    if func.kind() != "generic_function" {
        return None;
    }
    let args = text(func.child_by_field_name("type_arguments")?, source);
    Some(args.trim().trim_start_matches('<').trim_end_matches('>'))
}

/// The annotated type of the `let` this expression initializes directly, looking only through
/// `?`, parentheses and `.await`, so a nested call or a `.into()` chain does not count.
fn direct_let_type<'a>(call: Node<'a>) -> Option<Node<'a>> {
    let mut node = call;
    loop {
        let parent = node.parent()?;
        match parent.kind() {
            "try_expression" | "parenthesized_expression" | "await_expression" => node = parent,
            "let_declaration" => {
                let value = parent.child_by_field_name("value")?;
                return (value.id() == node.id())
                    .then(|| parent.child_by_field_name("type"))
                    .flatten();
            }
            _ => return None,
        }
    }
}

/// `.parse::<Schedule>()` or `Schedule::from_str(s)` for a unit-struct-error target imported by the file.
fn parses_unit_error_type(func: Node, source: &str) -> bool {
    let target = if let Some(t) = turbofish_type(func, source) {
        bare_type(t)
    } else if func.kind() == "scoped_identifier" {
        type_segment(text(func, source))
    } else {
        None
    };
    target.is_some_and(|t| {
        UNIT_ERROR_PARSE_TARGETS
            .iter()
            .any(|(name, module)| *name == t && imports_from_module(source, module, name))
    })
}

/// `.parse::<Ipv4Addr>()`, `IpAddr::from_str(s)` or `let a: IpAddr = s.parse()?`: the error is
/// `AddrParseError`. The address type must be the whole target type of this very call.
fn parses_address(func: Node, call: Node, source: &str, direct: bool) -> bool {
    let is_addr = |t: &str| bare_type(t).is_some_and(|t| ADDR_TYPES.contains(&t));
    if let Some(t) = turbofish_type(func, source) {
        return is_addr(t);
    }
    if func.kind() == "scoped_identifier" {
        return type_segment(text(func, source)).is_some_and(|t| ADDR_TYPES.contains(&t));
    }
    direct && direct_let_type(call).is_some_and(|t| is_addr(text(t, source)))
}

const PRIMITIVE_PARSE_TARGETS: &[&str] = &[
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "f32",
    "f64",
    "bool",
    "char",
    "NonZeroU8",
    "NonZeroU16",
    "NonZeroU32",
    "NonZeroU64",
    "NonZeroU128",
    "NonZeroUsize",
    "NonZeroI8",
    "NonZeroI16",
    "NonZeroI32",
    "NonZeroI64",
    "NonZeroI128",
    "NonZeroIsize",
];

/// A primitive (`u16`) or a `NonZero*` type under `std::num`/`core::num` (or bare); `other::NonZeroU32`
/// is a user type that happens to share the name.
fn primitive_target(ty: &str) -> bool {
    let ty = ty.trim().trim_start_matches('&').trim();
    let ty = ty.strip_prefix("mut ").unwrap_or(ty).trim();
    if ty.is_empty() || ty.contains(['<', '(', '[', ',']) {
        return false;
    }
    match ty.rsplit_once("::") {
        None => PRIMITIVE_PARSE_TARGETS.contains(&ty),
        Some((prefix, last)) => {
            last.starts_with("NonZero")
                && PRIMITIVE_PARSE_TARGETS.contains(&last)
                && matches!(
                    prefix,
                    "std::num" | "core::num" | "num" | "::std::num" | "::core::num"
                )
        }
    }
}

/// True for the zero-argument `str::parse` method into a primitive (`ParseIntError`-style): not
/// `parser.parse(input)`, `DateTime::parse(s)` or `s.parse::<Uuid>()`.
fn parses_std_primitive(
    func: Node,
    receiver: Node,
    call: Node,
    direct: bool,
    source: &str,
) -> bool {
    let method = if func.kind() == "generic_function" {
        func.child_by_field_name("function")
    } else {
        Some(func)
    };
    if method.is_none_or(|m| m.kind() != "field_expression") {
        return false;
    }
    if receiver
        .child_by_field_name("arguments")
        .is_some_and(|a| a.named_child_count() > 0)
    {
        return false;
    }
    match turbofish_type(func, source) {
        Some(t) => primitive_target(t),
        None => direct
            .then(|| direct_let_type(call))
            .flatten()
            .is_none_or(|t| primitive_target(text(t, source))),
    }
}

/// True when the replacement value (the closure's tail expression, not statements before it)
/// names a variable that was passed to `parse`/`from_utf8`, so the replacement error already
/// carries the input the plain parse error would have described.
fn echoes_input(receiver: Node, closure: Node, source: &str) -> bool {
    let Some(body) = closure.child_by_field_name("body") else {
        return false;
    };
    let value = match body.kind() {
        "block" => match (0..body.named_child_count() as u32)
            .rev()
            .filter_map(|i| body.named_child(i))
            .find(|n| !is_comment(*n))
        {
            Some(tail)
                if tail.kind() != "expression_statement"
                    || !text(tail, source).trim_end().ends_with(';') =>
            {
                text(tail, source)
            }
            _ => return false,
        },
        _ => text(body, source),
    };
    let echoed = variables(value, true);
    let mut inputs = Vec::new();
    if let Some(func) = receiver.child_by_field_name("function")
        && let Some(v) = method_value(func)
    {
        inputs.push(without_index_brackets(text(v, source)));
    }
    if let Some(args) = receiver.child_by_field_name("arguments") {
        inputs.push(without_index_brackets(text(args, source)));
    }
    inputs
        .iter()
        .flat_map(|t| variables(t, false))
        .any(|v| echoed.contains(&v))
}

/// `buf[..n]` becomes `buf[]`: the bounds are not the input.
fn without_index_brackets(expr: &str) -> String {
    let mut depth = 0usize;
    let mut out = String::new();
    for c in expr.chars() {
        match c {
            '[' => {
                depth += 1;
                out.push(c);
            }
            ']' => {
                depth = depth.saturating_sub(1);
                out.push(c);
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Identifiers in `expr` that are plain variables: not method or field names (`.x`, but `..x` is a
/// range bound), function or path names, macro names, keywords, `.len()`-style size projections
/// (which do not echo the value) or string-literal text. With `captures`, inline format captures
/// (`"{s}"`) inside string literals count.
fn variables(expr: &str, captures: bool) -> Vec<String> {
    const KEYWORDS: &[&str] = &["mut", "as", "ref", "crate", "super", "true", "false"];
    const SIZE_PROJECTIONS: &[&str] = &[".len(", ".is_empty(", ".capacity("];
    let scanned = scan(expr);
    let expr = scanned.code.as_str();
    let bytes = expr.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &expr[start..i];
            let rest = &expr[i..];
            let before = &expr[..start];
            if word == "self" && !before.ends_with('.') {
                // `self.field` is one variable; `self.method(..)` is not; bare `self` is.
                let field: String = rest
                    .strip_prefix('.')
                    .unwrap_or("")
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let after = &rest[(1 + field.len()).min(rest.len())..];
                if field.is_empty() {
                    out.push("self".to_string());
                } else if !after.starts_with(['(', '!', ':']) {
                    out.push(format!("self.{field}"));
                }
                continue;
            }
            let is_member = before.ends_with('.') && !before.ends_with("..");
            let is_name = rest.starts_with(['(', '!', ':']) || is_member;
            let projected = SIZE_PROJECTIONS.iter().any(|p| rest.starts_with(p));
            if !is_name && !projected && !KEYWORDS.contains(&word) {
                out.push(word.to_string());
            }
        } else {
            i += 1;
        }
    }
    if captures {
        out.extend(scanned.strings.iter().flat_map(|lit| format_captures(lit)));
    }
    out
}

/// Names captured inline by a format string: `{s}` and `{s:?}`, not `{{` or `{0}`.
fn format_captures(lit: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = lit;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        if let Some(stripped) = rest.strip_prefix('{') {
            rest = stripped;
            continue;
        }
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if name
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
        {
            out.push(name);
        }
    }
    out
}

/// `unsafe { x.f() }` is its inner expression.
fn peel_unsafe(node: Node) -> Node {
    if node.kind() == "unsafe_block"
        && let Some(block) = node.named_child(0)
        && block.named_child_count() == 1
        && let Some(inner) = block.named_child(0)
    {
        return inner;
    }
    node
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

    fn silent(src: &str) {
        assert!(run(src).is_empty(), "{src}");
    }

    fn flagged(src: &str) {
        assert_eq!(run(src).len(), 1, "{src}");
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
            "fn f() { g().map_err(|_| {}); }",
            "fn f() { g().map_err(|_| unreachable!()); }",
            "fn f() { Rc::try_unwrap(x).map_err(|_| E::InUse); }",
            "async fn f() { resp_rx.await.map_err(|_| E::Closed); }",
            "fn f() { m.lock().map(|g| *g).map_err(|_| E::Poisoned); }",
            "fn f() { handle.join().map_err(|_| E::Panicked); }",
            "fn f() { rx.recv().map_err(|_| E::Closed); }",
        ] {
            silent(src);
        }
        flagged("fn f() { file.read(&mut b).map_err(|_| E::Io); }");
    }

    #[test]
    fn lost_error_cause_is_silent_on_every_opaque_callee() {
        for callee in [
            "key.open_in_place(n, a, &mut b)",
            "c.encrypt_padded_mut::<P>(&mut b, n)",
            "c.encrypt_padded_vec_mut::<P>(m)",
            "c.encrypt_padded_b2b_mut::<P>(m, &mut b)",
            "c.decrypt_padded_mut::<P>(&mut b)",
            "c.decrypt_padded_vec_mut::<P>(m)",
            "c.decrypt_padded_b2b_mut::<P>(m, &mut b)",
            "a.encrypt_in_place(n, ad, &mut b)",
            "a.decrypt_in_place(n, ad, &mut b)",
            "a.encrypt_in_place_detached(n, ad, &mut b)",
            "a.decrypt_in_place_detached(n, ad, &mut b, t)",
            "k.seal_in_place_append_tag(n, ad, &mut b)",
            "k.seal_in_place_separate_tag(n, ad, &mut b)",
            "signing_key.try_sign(m)",
            "signing_key.sign_prehash(d)",
            "signing_key.sign_prehash_with_rng(r, d)",
            "signing_key.sign_ctx(m, c)",
            "Url::from_file_path(p)",
            "Url::from_directory_path(p)",
            "u.to_file_path()",
            "P256VerifyingKey::from_sec1_bytes(b)",
            "C::validate_public_key(k, p)",
            "p256::EncodedPoint::from_bytes(&d)",
            "elliptic_curve::SecretKey::<k256::Secp256k1>::from_slice(&d)",
            "ed25519_dalek::VerifyingKey::from_bytes(&d)",
            "p521::ecdsa::SigningKey::from_bytes(&d)",
            "Hkdf::expand(i, &mut o)",
            "c.try_apply_keystream(&mut b)",
            "AwsNonce::try_assume_unique_for_key(n)",
            "thread_rng.fill(&mut key)",
            "thread_rng.try_fill_bytes(&mut b)",
            "ek.encapsulate()",
            "dk.decapsulate(ct)",
            "dk.decapsulate_slice(ct)",
            "url.set_username(n)",
            "url.set_password(n)",
            "url.set_ip_host(a)",
            "url.set_port(p)",
            "url.set_scheme(s)",
            "url.path_segments_mut()",
            "header.to_str()",
            "s.pull_sample()",
            "s.pull_preroll()",
            "gst::Element::link_many(&e)",
            "e.sync_state_with_parent()",
            "pipeline.set_state(St::Playing)",
            "b.into_mapped_buffer_readable()",
            "fut.or_cancel(&token)",
            "state.resource_table.get::<R>(rid)",
            "state.resource_table.take::<R>(rid)",
            "state.resource_table.take_any(rid)",
            "s.parse::<Ipv4Addr>()",
            "s.parse::<std::net::IpAddr>()",
            "m.into_inner()",
            "path.arc(x, y, r, a, b, c)",
            "path.arc_to(x1, y1, x2, y2, r)",
            "path.ellipse(x, y, rx, ry, rot, a, b, c)",
            "a.get_typed_array()",
            "create_buffer_source::<T>(cx, &b, d)",
            "define_dictionary_property(cx, o, p, v)",
            "has_own_property(cx, o, p)",
            "Vec::<T>::from_jsval(cx, v, ())",
        ] {
            silent(&format!("fn f() {{ {callee}.map_err(|_| E::X); }}"));
        }
        silent("fn f() { let a: Ipv6Addr = s.parse().map_err(|_| E::X)?; }");
    }

    #[test]
    fn lost_error_cause_still_flags_errors_that_carry_a_cause() {
        for callee in [
            "pkcs8::PrivateKeyInfo::from_der(b)",
            "SecretKey::from_pkcs8_der(b)",
            "serde_json::from_slice(b)",
            "serde_json::from_str(s)",
            "postcard::from_bytes(b)",
            "BitString::from_bytes(b)",
            "syn::parse_str::<syn::Path>(s)",
            "std::fs::read_to_string(p)",
            "fs::read(p)",
            "base64.decode(k)",
            "argon2.hash_password_into(p, s, &mut o)",
            "h.send_request(r)",
            "s.parse::<u16>()",
            "rsa_key.try_sign(m)",
            "rsa_key.sign_prehash(d)",
            "OsRng.try_fill_bytes(&mut b)",
            "state.table.get::<R>(rid)",
        ] {
            flagged(&format!("fn f() {{ {callee}.map_err(|_| E::X); }}"));
        }
    }

    #[test]
    fn lost_error_cause_url_join_has_a_parse_error_and_is_flagged() {
        flagged("fn f(base: &Url) -> Result<Url, E> { base.join(\"x\").map_err(|_| E::BadUrl) }");
        flagged("fn f() { Url::join(&base, \"x\").map_err(|_| E::BadUrl); }");
        silent("fn f() { handle.join().map_err(|_| E::Panicked); }");
    }

    #[test]
    fn lost_error_cause_is_silent_when_the_replacement_echoes_the_parsed_input() {
        for src in [
            "fn f(s: &str) { s.parse::<u16>().map_err(|_| E::Port(s.to_string())); }",
            "fn f(s: &str) { s.parse::<u16>().map_err(|_| format!(\"bad port {s}\")); }",
            "fn f(b: &[u8]) { std::str::from_utf8(b).map_err(|_| E::Utf8(b.to_vec())); }",
            "fn f(v: Vec<u8>) { String::from_utf8(v.clone()).map_err(|_| E::Utf8(v)); }",
        ] {
            silent(src);
        }
        flagged("fn f(q: &str) { Name::from_utf8(q).map_err(|_| E::Dns(q.to_string())); }");
        flagged("fn f(s: &str) { s.parse::<u16>().map_err(|_| E::Port); }");
        flagged("fn f(b: &[u8]) { std::str::from_utf8(b).map_err(|_| E::Utf8(len)); }");
        // The method name alone is not an input.
        flagged("fn f(s: &str) { s.parse::<u16>().map_err(|_| E::parse()); }");
        // Only the plain-parse callees get the echo exemption.
        flagged("fn f(k: &[u8]) { PrivateKeyInfo::from_der(k).map_err(|_| E::Key(k.len())); }");
    }

    #[test]
    fn lost_error_cause_message_names_the_actionable_options() {
        let f = run("fn f() { g().map_err(|_| E::Bad); }");
        let msg = &f[0].message;
        for want in [
            "source",
            ".context(",
            "wrap_err(",
            "kibitzer:ignore lost-error-cause-rust",
        ] {
            assert!(msg.contains(want), "{want} in {msg}");
        }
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

    #[test]
    fn lost_error_cause_address_exemption_needs_the_address_to_be_the_parsed_type() {
        for src in [
            "fn f() { let a: IpAddr = s.parse().map_err(|_| E::X)?; }",
            "fn f() { let a: &SocketAddr = s.parse().map_err(|_| E::X)?; }",
            "fn f() { let a: SocketAddrV4 = s.parse().map_err(|_| E::X)?; }",
            "fn f() { let a = s.parse::<SocketAddrV6>().map_err(|_| E::X); }",
            "fn f() { let a = Ipv4Addr::from_str(s).map_err(|_| E::X); }",
        ] {
            silent(src);
        }
        for src in [
            // h01: a different parse followed by a conversion into the annotated type
            "fn f() { let a: SocketAddr = s.parse::<u16>().map_err(|_| E::X)?.into(); }",
            // h02/h03: the parse is a nested argument
            "fn f() { let a: IpAddr = make(s.parse::<u16>().map_err(|_| E::X)?); }",
            "fn f() { let a: Ipv4Addr = Ipv4Addr::new(s.parse::<u8>().map_err(|_| E::X)?, 0, 0, 0); }",
            // h04 and g11: the address is only a generic argument
            "fn f() { let a: Config<IpAddr> = toml::from_str(s).map_err(|_| E::X)?; }",
            "fn f() { let a: Wrapper<IpAddr> = s.parse().map_err(|_| E::X)?; }",
            "fn f() { let a = s.parse::<Wrapper<IpAddr>>().map_err(|_| E::X); }",
            // an Ok-value transform makes the annotation describe something else
            "fn f() { let a: IpAddr = s.parse().map(conv).map_err(|_| E::X)?; }",
            // h05
            "fn f() { let a = s.parse::<u16>().map_err(|_| E::X); }",
        ] {
            flagged(src);
        }
    }

    #[test]
    fn lost_error_cause_recv_family_is_exempt_only_for_channel_forms() {
        silent("fn f() { rx.recv().map_err(|_| E::X); }");
        // Fieldless enums that tell empty/timed out from disconnected are a real cause.
        flagged("fn f() { rx.try_recv().map_err(|_| E::X); }");
        flagged("fn f() { rx.recv_timeout(d).map_err(|_| E::X); }");
        flagged("fn f() { std::env::var(\"X\").map_err(|_| E::Unset); }");
        flagged("fn f() { sock.try_recv(&mut buf).map_err(|_| E::X); }");
        flagged("fn f() { sock.recv(&mut buf).map_err(|_| E::X); }");
        flagged("fn f() { sock.recv_timeout(d, &mut buf).map_err(|_| E::X); }");
    }

    #[test]
    fn lost_error_cause_rng_hints_decide_consistently() {
        silent("fn f() { thread_rng.fill(&mut b).map_err(|_| E::Rng); }");
        silent("fn f() { thread_rng.try_fill_bytes(&mut b).map_err(|_| E::Rng); }");
        // A bare `rng` may hold an `OsRng`, whose `getrandom::Error` is a real cause.
        flagged("fn f() { let rng = OsRng; rng.fill(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { rng.try_fill_bytes(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { getrandom::fill(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { getrandom::getrandom(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { reader.fill(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { os_rng.try_fill_bytes(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { rand::rngs::OsRng.try_fill_bytes(&mut b).map_err(|_| E::Rng); }");
        flagged("fn f() { OsRng.fill(&mut b).map_err(|_| E::Rng); }");
    }

    #[test]
    fn lost_error_cause_rsa_hints_keep_signing_findings() {
        for recv in ["pss_key", "pkcs1_key", "rsa_key"] {
            flagged(&format!(
                "fn f() {{ {recv}.try_sign(m).map_err(|_| E::X); }}"
            ));
        }
        silent("fn f() { ecdsa_key.try_sign(m).map_err(|_| E::X); }");
    }

    #[test]
    fn lost_error_cause_input_echo_needs_the_input_in_the_replacement_value() {
        silent("fn f(s: &str) { s.parse::<u16>().map_err(|_| E::P(s.to_string())); }");
        silent("fn f(s: &str) { s.parse().map_err(|_| E::P(s)); }");
        silent("fn f(s: &str) { let a: u8 = s.parse().map_err(|_| format!(\"bad {s:?}\"))?; }");
        // fx21: the input appears only in a statement before the tail value
        flagged(
            "fn f(s: &str) { s.parse::<u16>().map_err(|_| { log::error!(\"bad {s}\"); E::X }); }",
        );
        // string-literal text is not a variable
        flagged("fn f(s: &str) { s.parse::<u16>().map_err(|_| E::Bad(\"s\")); }");
        // g09, g10, fx20: not a std parse (arguments, or a literal input)
        flagged("fn f() { \"abc\".parse::<u8>().map_err(|_| E::Bad(\"abc\")); }");
        flagged("fn f() { parser.parse(&mut ctx, input).map_err(|_| E::Bad(ctx)); }");
        flagged("fn f() { parser.parse(input).map_err(|_| E::S(input.to_string())); }");
        // fx22/g28/g30/fx24: user and library targets keep a real cause
        flagged("fn f() { s.parse::<Config>().map_err(|_| E::Cfg(s.to_string())); }");
        flagged("fn f() { s.parse::<Uuid>().map_err(|_| E::X(s)); }");
        flagged("fn f() { DateTime::parse(s).map_err(|_| E::X(s)); }");
        flagged("fn f() { let c: Config = s.parse().map_err(|_| E::Cfg(s.to_string()))?; }");
        // fx25/fx23: only the length of the input is not an echo
        flagged("fn f() { std::str::from_utf8(b).map_err(|_| E::Utf8(b.len())); }");
        // an `if`/`match` tail (no semicolon) is the value; a trailing `;` statement is not
        silent(
            "fn f(p: &str) { p.parse::<u16>().map_err(|_| { if p.contains(':') { E::A } else { E::B(p.to_string()) } }); }",
        );
        silent("fn f(s: &str) { s.parse::<NonZeroUsize>().map_err(|_| E::J(s.to_string())); }");
        flagged("fn f(p: &str) { p.parse::<u16>().map_err(|_| { E::B(p.to_string()); }); }");
        // g08: a slice bound is not the input; `..n` is a variable, not a method `.n`
        flagged("fn f() { std::str::from_utf8(&buf[..n]).map_err(|_| E::Utf8(n)); }");
        silent("fn f() { std::str::from_utf8(&buf[..n]).map_err(|_| E::Utf8(buf.to_vec())); }");
        assert_eq!(variables("&buf[..n]", false), ["buf", "n"]);
    }

    #[test]
    fn lost_error_cause_is_silent_on_opaque_ring_rustcrypto_and_unit_errors() {
        for src in [
            "fn f() { key_pair.sign(d, &mut o).map_err(|_| E::X); }",
            "fn f() { signing_key.sign_randomized(m, c, &mut rng).map_err(|_| E::X); }",
            "fn f() { UnboundKey::new(&A, k).map_err(|_| E::X); }",
            "fn f() { kem::EncapsulationKey::new(a, k).map_err(|_| E::X); }",
            "fn f() { Ed25519KeyPair::from_seed_unchecked(s).map_err(|_| E::X); }",
            "fn f() { RsaKeyPair::from_pkcs8(d).map_err(|_| E::X); }",
            "fn f() { p256::ecdsa::Signature::from_der(s).map_err(|_| E::X); }",
            "fn f() { dsa::Components::from_components(p, q, g).map_err(|_| E::X); }",
            "fn f() { dsa::VerifyingKey::from_components(c, y).map_err(|_| E::X); }",
            "fn f() { dsa::SigningKey::from_components(v, x).map_err(|_| E::X); }",
            "fn f() { kem::DecapsulationKey::new(a, k).map_err(|_| E::X); }",
            "fn f() { key.to_sec1_der().map_err(|_| E::X); }",
            "use crate::cron::Schedule;\nfn f() { s.parse::<Schedule>().map_err(|_| E::X); }",
            "use crate::cron::Schedule;\nfn f() { Schedule::from_str(s).map_err(|_| E::X); }",
            "fn f() { stream.encoded().map_err(|_| E::X); }",
            "fn f() { reflect_value.take().map_err(|_| E::X); }",
            "fn f() { cv.wait(guard).map_err(|_| E::P); }",
            "fn f() { cv.wait_timeout(guard, d).map_err(|_| E::P); }",
            "fn f() { cv.wait_while(guard, |s| *s).map_err(|_| E::P); }",
            "fn f() { cv.wait_timeout_while(g, d, |s| *s).map_err(|_| E::P); }",
        ] {
            silent(src);
        }
        // Neighbouring shapes keep their cause.
        flagged("fn f() { child.wait().map_err(|_| E::X); }");
        flagged("fn f() { rsa_key.sign(m).map_err(|_| E::X); }");
        flagged("fn f() { Certificate::from_der(s).map_err(|_| E::X); }");
        flagged("fn f() { PrivateKeyInfo::from_der(s).map_err(|_| E::X); }");
        flagged("fn f() { s.parse::<Uuid>().map_err(|_| E::X); }");
        flagged("fn f() { v.take(1).map_err(|_| E::X); }");
        flagged("fn f() { cv.wait_timeout(d).map_err(|_| E::X); }");
        flagged("fn f() { Foo::new(k).map_err(|_| E::X); }");
        // Recall guards: these were hidden by first-cut type-wide / name-only exemptions.
        flagged("fn f() { RsaPrivateKey::from_components(n, e, d, p).map_err(|_| E::X); }");
        flagged("fn f() { EncapsulationKey::from_public_key_der(k).map_err(|_| E::X); }");
        flagged("fn f() { DecapsulationKey::from_pkcs8_der(k).map_err(|_| E::X); }");
        flagged("fn f() { EncapsulationKey::from_public_key_pem(k).map_err(|_| E::X); }");
        flagged("fn f() { Foo::from_components(a).map_err(|_| E::X); }");
        flagged("fn f() { x.encoded(1).map_err(|_| E::X); }");
    }

    #[test]
    fn lost_error_cause_is_silent_when_an_existing_error_is_surfaced() {
        silent("fn f() { match a() { Ok(v) => v, Err(error) => b().map_err(|_| error)? } }");
        silent("fn f() { b().map_err(|_| err); }");
        flagged("fn f() { b().map_err(|_| Err); }");
        flagged("fn f() { b().map_err(|_| make()); }");
        flagged("fn f() { b().map_err(|_| E::err); }");
    }

    #[test]
    fn lost_error_cause_key_lookups_keep_their_distinguishing_errors() {
        // bevy's `get_entity`, `get_entity_mut` and `get_mut_by_id` return fieldless enums that tell
        // the failure modes apart; echoing the key in the replacement does not keep that.
        for src in [
            "fn f() { w.get_entity(e).map_err(|_| E::Missing(e)); }",
            "fn f() { get_entity_mut(w, p).map_err(|_| E::Missing(p)); }",
            "fn f() { unsafe { c.get_mut_by_id(id) }.map_err(|_| E::Missing(id)); }",
            "fn f() { unsafe { c.get_mut_assume_mutable_by_id(id) }.map_err(|_| E::M(id)); }",
            "fn f() { repo.get_by_id(id).map_err(|_| E::NotFound(id)); }",
        ] {
            flagged(src);
        }
    }

    #[test]
    fn lost_error_cause_signing_is_exempt_only_on_key_like_receivers() {
        silent("fn f() { unsafe { signing_key.sign(m) }.map_err(|_| E::X); }");
        silent("fn f() { private_key.expanded_key().sign_randomized(m, c, r).map_err(|_| E::X); }");
        silent("fn f() { ecdsa_key.sign_prehash(d).map_err(|_| E::X); }");
        for src in [
            "async fn f() { kms.sign(m).await.map_err(|_| E::X); }",
            "fn f() { jsonwebtoken_key.sign(a).map_err(|_| E::X); }",
            "fn f() { gpg.sign(m).map_err(|_| E::X); }",
            "fn f() { signer.sign(m).map_err(|_| E::X); }",
            "fn f() { key.sign(a, b, c, d).map_err(|_| E::X); }",
            "fn f() { rsa_signing_key.sign(m).map_err(|_| E::X); }",
            "fn f() { signer.try_sign(m).map_err(|_| E::X); }",
        ] {
            flagged(src);
        }
    }

    #[test]
    fn lost_error_cause_name_only_exemptions_need_a_receiver_or_argument_shape() {
        for src in [
            "fn f() { reflect_value.take().map_err(|_| E::X); }",
            "fn f() { stream.encoded().map_err(|_| E::X); }",
            "fn f() { cond.wait(guard).map_err(|_| E::X); }",
            "fn f() { cv.wait_while(guard, |s| *s).map_err(|_| E::X); }",
            "fn f() { thread_handle.join().map_err(|_| E::X); }",
            "fn f() { rx.recv().map_err(|_| E::X); }",
            "fn f() { hk.expand(info, &mut okm).map_err(|_| E::X); }",
            "fn f() { header.to_str().map_err(|_| E::X); }",
            "fn f() { url.set_port(p).map_err(|_| E::X); }",
            "fn f() { pipeline.set_state(s).map_err(|_| E::X); }",
            "fn f() { dk.decapsulate(ct).map_err(|_| E::X); }",
            "fn f() { path.arc(a, b, c, d, e, f).map_err(|_| E::X); }",
            "fn f() { has_own_property(cx, o, p).map_err(|_| E::X); }",
        ] {
            silent(src);
        }
        for src in [
            "fn f() { v.take().map_err(|_| E::X); }",
            "fn f() { thing.encoded().map_err(|_| E::X); }",
            "fn f() { proc.wait(WaitFlags::X).map_err(|_| E::X); }",
            "fn f() { job.wait(1).map_err(|_| E::X); }",
            "fn f() { job.wait_while(a, b).map_err(|_| E::X); }",
            "fn f() { pool.join().map_err(|_| E::X); }",
            "fn f() { sock.recv().map_err(|_| E::X); }",
            "fn f() { broadcast_rx.recv().map_err(|_| E::X); }",
            "fn f() { tmpl.expand(ctx).map_err(|_| E::X); }",
            "fn f() { shellexpand::expand(s).map_err(|_| E::X); }",
            "fn f() { cstr.to_str().map_err(|_| E::X); }",
            "fn f() { u.set_port(p).map_err(|_| E::X); }",
            "fn f() { player.set_state(s).map_err(|_| E::X); }",
            "fn f() { kem.decapsulate(ct).map_err(|_| E::X); }",
            "fn f() { turtle.arc(1).map_err(|_| E::X); }",
            "fn f() { has_own_property(a).map_err(|_| E::X); }",
            "fn f() { Foo::link_many(&e).map_err(|_| E::X); }",
        ] {
            flagged(src);
        }
    }

    #[test]
    fn lost_error_cause_try_variants_distinguish_failures_and_fire() {
        flagged("fn f() { tx.try_send(v).map_err(|_| E::X); }");
        flagged("fn f() { m.try_lock().map_err(|_| E::X); }");
        silent("fn f() { tx.send(v).map_err(|_| E::X); }");
        silent("fn f() { m.lock().map_err(|_| E::X); }");
    }

    #[test]
    fn lost_error_cause_foreign_key_crates_and_schedule_types_keep_their_cause() {
        flagged("fn f() { s.parse::<Schedule>().map_err(|_| E::X); }");
        flagged("use my::Schedule;\nfn f() { Schedule::from_str(s).map_err(|_| E::X); }");
        flagged("fn f() { secp256k1::PublicKey::from_slice(b).map_err(|_| E::X); }");
        flagged("fn f() { bitcoin::secp256k1::SecretKey::from_slice(b).map_err(|_| E::X); }");
        silent("fn f() { p256::PublicKey::from_sec1_bytes(b).map_err(|_| E::X); }");
        silent("fn f() { k256::SecretKey::from_slice(b).map_err(|_| E::X); }");
        silent("fn f() { SigningKey::from_bytes(b).map_err(|_| E::X); }");
    }

    #[test]
    fn lost_error_cause_surfaced_errors_must_be_error_named() {
        for src in [
            "fn f() { let msg = format!(\"x\"); g().map_err(|_| msg); }",
            "fn f() { g().map_err(|_| message); }",
            "fn f() { g().map_err(|_| error_msg); }",
            "fn f() { g().map_err(|_| default_err); }",
        ] {
            flagged(src);
        }
        for src in [
            "fn f() { g().map_err(|_| e); }",
            "fn f() { g().map_err(|_| error); }",
            "fn f() { g().map_err(|_| first_err); }",
        ] {
            silent(src);
        }
    }

    #[test]
    fn lost_error_cause_declares_no_cause_is_consistent_across_macro_forms() {
        for src in [
            "fn f() { g().map_err(|_| unreachable!()); }",
            "fn f() { g().map_err(|_| { unreachable!() }); }",
            "fn f() { g().map_err(|_| std::unreachable!()); }",
            "fn f() { g().map_err(|_| { core::unreachable!(\"x\"); }); }",
            "fn f() { g().map_err(|_| { () }); }",
        ] {
            silent(src);
        }
        flagged("fn f() { g().map_err(|_| { log(); unreachable!() }); }");
        flagged("fn f() { g().map_err(|_| panic!()); }");
    }

    #[test]
    fn lost_error_cause_an_empty_or_comment_only_block_declares_no_cause() {
        silent("fn f() { g().map_err(|_| { }); }");
        silent("fn f() { g().map_err(|_| { /* nothing to keep */ }); }");
        silent("fn f() { g().map_err(|_| {\n    // nothing to keep\n}); }");
        flagged("fn f() { g().map_err(|_| { /* c */ E::X }); }");
    }

    #[test]
    fn lost_error_cause_echo_survives_a_trailing_comment_after_the_tail() {
        silent(
            "fn f(s: &str) { s.parse::<u16>().map_err(|_| {\n    E::P(s.to_string()) // why\n}); }",
        );
        silent(
            "fn f(s: &str) { s.parse::<u16>().map_err(|_| {\n    E::P(s.to_string())\n    /* why */\n}); }",
        );
        flagged("fn f(s: &str) { s.parse::<u16>().map_err(|_| {\n    E::P(1) // s\n}); }");
        flagged(
            "fn f(s: &str) { s.parse::<u16>().map_err(|_| {\n    E::P(s.to_string());\n    // why\n}); }",
        );
    }

    #[test]
    fn lost_error_cause_echo_matches_a_self_field_input() {
        silent("fn f(&self) { self.raw.parse::<u16>().map_err(|_| E::P(self.raw.clone())); }");
        silent(
            "fn f(&self) { std::str::from_utf8(&self.buf).map_err(|_| E::U(self.buf.clone())); }",
        );
        flagged("fn f(&self) { self.raw.parse::<u16>().map_err(|_| E::P(self.other.clone())); }");
        flagged("fn f(&self) { self.raw.parse::<u16>().map_err(|_| E::P(self.name())); }");
        assert_eq!(variables("self.a.b + self.c()", false), ["self.a"]);
        assert_eq!(variables("self", false), ["self"]);
    }

    #[test]
    fn lost_error_cause_path_qualified_nonzero_targets_keep_the_echo_exemption() {
        silent(
            "fn f(s: &str) { s.parse::<std::num::NonZeroU32>().map_err(|_| E::J(s.to_string())); }",
        );
        silent("fn f(s: &str) { s.parse::<core::num::NonZeroUsize>().map_err(|_| E::J(s)); }");
        flagged("fn f(s: &str) { s.parse::<std::net::Foo>().map_err(|_| E::J(s.to_string())); }");
        flagged(
            "fn f(s: &str) { s.parse::<other::NonZeroU32>().map_err(|_| E::J(s.to_string())); }",
        );
        flagged("fn f(s: &str) { s.parse::<foo::u32>().map_err(|_| E::J(s.to_string())); }");
    }

    fn all(srcs: &[&str], expect_silent: bool) {
        for src in srcs {
            if expect_silent {
                silent(src);
            } else {
                flagged(src);
            }
        }
    }

    #[test]
    fn lost_error_cause_send_set_lock_and_try_from_need_a_shape() {
        all(
            &[
                "fn f() { tx.send(v).map_err(|_| E::X); }",
                "fn f() { self.sender.send(v).map_err(|_| E::X); }",
                "fn f() { resp_tx.send(1).map_err(|_| E::X); }",
                "fn f() { cell.set(v).map_err(|_| E::X); }",
                "fn f() { self.once_cell.set(v).map_err(|_| E::X); }",
                "fn f() { m.lock().map_err(|_| E::X); }",
                "fn f() { self.state.lock().map_err(|_| E::X); }",
                "fn f() { u8::try_from(x).map_err(|_| E::X); }",
                "fn f() { NonZeroU32::try_from(x).map_err(|_| E::X); }",
                "fn f() { let a: u8 = x.try_into().map_err(|_| E::X)?; }",
                "fn f() { let a: [u8; 32] = s.try_into().map_err(|_| E::X)?; }",
                "fn f() { let a = buf[..32].try_into().map_err(|_| E::X)?; }",
                "fn f() { rsa::pkcs1v15::Signature::try_from(b).map_err(|_| E::X); }",
                "fn f() { Signature::try_from(b).map_err(|_| E::X); }",
                "fn f() { p256::ecdsa::VerifyingKey::try_from(b).map_err(|_| E::X); }",
            ],
            true,
        );
        all(
            &[
                "fn f() { client.send().map_err(|_| E::X); }",
                "fn f() { req.send().map_err(|_| E::X); }",
                "fn f() { socket.send(buf).map_err(|_| E::X); }",
                "fn f() { mailer.send(msg).map_err(|_| E::X); }",
                "fn f() { tx.send(a, b).map_err(|_| E::X); }",
                "fn f() { cfg.set(v).map_err(|_| E::X); }",
                "fn f() { x.set().map_err(|_| E::X); }",
                "fn f() { cell.set(a, b).map_err(|_| E::X); }",
                "fn f() { file.lock().map_err(|_| E::X); }",
                "fn f() { lock_file.lock().map_err(|_| E::X); }",
                "fn f() { Config::try_from(x).map_err(|_| E::X); }",
                "fn f() { Url::try_from(s).map_err(|_| E::X); }",
                "fn f() { Duration::try_from(x).map_err(|_| E::X); }",
                "fn f() { let a: Config = x.try_into().map_err(|_| E::X)?; }",
                "fn f() { x.try_into().map_err(|_| E::X); }",
                "fn f() { let a = s.try_into().map_err(|_| E::X)?; }",
                "fn f() { let a = s.as_str().try_into().map_err(|_| E::X)?; }",
                "fn f() { v.get(1).try_into().map_err(|_| E::X); }",
                "fn f() { let a = Key(x.as_slice().try_into().map_err(|_| E::X)?); }",
                "use secp256k1::PublicKey;\nfn f() { PublicKey::try_from(b).map_err(|_| E::X); }",
            ],
            false,
        );
    }

    #[test]
    fn lost_error_cause_expand_and_to_str_need_a_receiver_shape() {
        all(
            &[
                "fn f() { hk.expand(i, &mut o).map_err(|_| E::X); }",
                "fn f() { Hkdf::<Sha256>::expand(i, &mut o).map_err(|_| E::X); }",
                "fn f() { header.to_str().map_err(|_| E::X); }",
            ],
            true,
        );
        all(
            &[
                "fn f() { tmpl.expand(a, b).map_err(|_| E::X); }",
                "fn f() { shell.expand(a, b).map_err(|_| E::X); }",
                "fn f() { cstr.to_str().map_err(|_| E::X); }",
                "fn f() { value.to_str().map_err(|_| E::X); }",
            ],
            false,
        );
    }

    #[test]
    fn lost_error_cause_receiver_hints_match_whole_words() {
        all(
            &[
                "fn f() { self.signing_key.sign(m).map_err(|_| E::X); }",
                "fn f() { signingKey.sign(m).map_err(|_| E::X); }",
                "fn f() { rand::thread_rng().fill(&mut b).map_err(|_| E::X); }",
                "fn f() { chacha_rng.fill(&mut b).map_err(|_| E::X); }",
                "fn f() { self.cv.wait(g).map_err(|_| E::X); }",
                "fn f() { self.pipeline.set_state(s).map_err(|_| E::X); }",
                "fn f() { self.rx.recv().map_err(|_| E::X); }",
            ],
            true,
        );
        all(
            &[
                "fn f() { recv.wait(g).map_err(|_| E::X); }",
                "fn f() { second.wait(g).map_err(|_| E::X); }",
                "fn f() { combiner.set_state(s).map_err(|_| E::X); }",
                "fn f() { binding.set_state(s).map_err(|_| E::X); }",
                "fn f() { monkey_patch.encapsulate(ct).map_err(|_| E::X); }",
                "fn f() { ipc_rx.recv().map_err(|_| E::X); }",
                "fn f() { hsm_signing_key.sign(m).map_err(|_| E::X); }",
                "fn f() { chacha20_provider.fill(&mut b).map_err(|_| E::X); }",
            ],
            false,
        );
    }

    #[test]
    fn lost_error_cause_imports_decide_schedule_and_foreign_key_types() {
        let call = "fn f() { s.parse::<Schedule>().map_err(|_| E::X); }";
        silent(&format!("use crate::cron::{{Schedule, X}};\n{call}"));
        silent(&format!("use crate::cron::Schedule;\n{call}"));
        flagged(&format!("// use crate::cron::Schedule;\n{call}"));
        flagged(&format!("/* use crate::cron::Schedule; */\n{call}"));
        flagged(&format!("use other::cron::Schedule;\n{call}"));
        flagged(call);
        let key = "fn f() { PublicKey::from_slice(b).map_err(|_| E::X); }";
        flagged(&format!("use secp256k1::PublicKey;\n{key}"));
        flagged(&format!(
            "use bitcoin::secp256k1::{{PublicKey, Secp256k1}};\n{key}"
        ));
        flagged(&format!("use iroh_base::PublicKey;\n{key}"));
        silent(&format!("use p256::PublicKey;\n{key}"));
        silent(&format!("// use secp256k1::PublicKey;\n{key}"));
        silent(key);
    }

    #[test]
    fn lost_error_cause_string_literal_text_is_not_a_use_of_the_parameter() {
        flagged("fn f() { g().map_err(|error| E::Msg(\"error parsing config\")); }");
        flagged("fn f() { g().map_err(|e| E::Msg(\"e is bad\")); }");
        silent("fn f() { g().map_err(|error| E::Msg(format!(\"bad: {error}\"))); }");
        silent("fn f() { g().map_err(|e| E::from(e)); }");
        silent("fn f() { g().map_err(|e| E::Msg(\"x\".into(), e)); }");
    }
    fn m(recv_call: &str) -> String {
        format!("fn f() {{ {recv_call}.map_err(|_| E::X); }}")
    }

    #[test]
    fn lost_error_cause_receiver_hints_walk_through_chains() {
        let silent_calls = [
            "self.thread.take().unwrap().join()",
            "rx.lock().unwrap().recv()",
            "self.rx.borrow_mut().recv()",
            "self.rx.lock().await.recv()",
            "(*rx).recv()",
            "self.rxs[0].recv()",
            "receivers[i].recv()",
            "self.tx.clone().send(v)",
            "self.tx.lock().unwrap().send(v)",
            "self.txs[0].send(v)",
            "self.pipeline.lock().unwrap().set_state(s)",
            "self.key_pair.lock().unwrap().sign(m)",
            "thread::spawn(f).join()",
            "path.arc(a, b, c, d, e)",
            "self.canvas.borrow().ellipse(a, b, c, d, e, f, g)",
        ];
        for c in silent_calls {
            silent(&m(c));
        }
        let flagged_calls = [
            "self.client.lock().unwrap().send(v)",
            "self.sock.lock().unwrap().recv()",
            "self.mailer.clone().send(v)",
            "self.items.lock().unwrap().join()",
            "self.table[0].send(v)",
            "self.state.lock().unwrap().set_state(s)",
            "self.key_ring.lock().unwrap().sign(m)",
            "self.doc.borrow().arc(a, b, c, d, e)",
        ];
        for c in flagged_calls {
            flagged(&m(c));
        }
    }

    #[test]
    fn lost_error_cause_to_str_accepts_plural_and_ancestor_headers() {
        for c in [
            "headers.get(K).unwrap().to_str()",
            "hdrs.get(K).unwrap().to_str()",
            "parts.headers.get(K).unwrap().to_str()",
            "res.headers()[\"x\"].to_str()",
        ] {
            silent(&m(c));
        }
        for c in ["cstr.to_str()", "parts.uri.to_str()", "heading.to_str()"] {
            flagged(&m(c));
        }
    }

    #[test]
    fn lost_error_cause_tokens_split_acronyms_and_digits() {
        assert_eq!(tokens("TX"), ["tx"]);
        assert_eq!(tokens("HKDF_SHA256"), ["hkdf", "sha", "256"]);
        assert_eq!(tokens("HTTPServer"), ["http", "server"]);
        assert_eq!(tokens("tx1"), ["tx", "1"]);
        assert_eq!(tokens("pipeline1"), ["pipeline", "1"]);
        assert_eq!(tokens("hsmSigningKey"), ["hsm", "signing", "key"]);
        for c in [
            "TX.send(v)",
            "CHANNEL.send(v)",
            "SENDER.send(v)",
            "tx1.send(v)",
            "rx2.recv()",
            "ONCE.set(v)",
            "COND.wait(g)",
            "cv1.wait(g)",
            "HKDF.expand(a, b)",
            "hk2.expand(a, b)",
            "PIPELINE.set_state(s)",
            "pipeline1.set_state(s)",
            "handle1.join()",
        ] {
            silent(&m(c));
        }
        for c in [
            "TXN.send(v)",
            "monkey1.sign(m)",
            "RECVR.recv()",
            "cvs.wait(g)",
        ] {
            flagged(&m(c));
        }
    }

    #[test]
    fn lost_error_cause_literals_are_not_code() {
        flagged("fn f() { g().map_err(|e| E::Msg('\"', \"e\")); }");
        silent("fn f() { g().map_err(|e| E::Msg('\"', e)); }");
        flagged("fn f() { g().map_err(|e| E::Msg(r\"C:\\\", \"e\")); }");
        silent("fn f() { g().map_err(|e| E::Msg(r\"C:\\\", e)); }");
        flagged("fn f<'a>() { g().map_err(|e| E::Msg(r#\"say \"e\"\"#)); }");
        silent("fn f<'a>() { g().map_err(|e| E::Msg(r#\"x\"#, e)); }");
        silent("fn f() { g().map_err(|e| E::Msg(format!(r#\"{e}\"#))); }");
    }

    #[test]
    fn lost_error_cause_use_scanner_is_strict() {
        let call = "fn f() { s.parse::<Schedule>().map_err(|_| E::X); }";
        silent(&format!("use crate::cron::Schedule as S;\n{call}"));
        silent(&format!("pub use crate::cron::Schedule;\n{call}"));
        silent(&format!("use crate::cron::*;\n{call}"));
        silent(&format!(
            "let in_use = 1; use crate::cron::Schedule;\n{call}"
        ));
        silent(&format!(
            "const G: &str = \"**/*.rs\";\nuse crate::cron::Schedule;\n{call}"
        ));
        flagged(&format!(
            "const G: &str = r#\"\nuse crate::cron::Schedule;\n\"#;\n{call}"
        ));
        flagged(&format!(
            "const G: &str = \"use crate::cron::Schedule;\";\n{call}"
        ));
        flagged(&format!("use crate::cron::other::Schedule;\n{call}"));
        flagged(&format!("use crate::cron::{{X, other::Schedule}};\n{call}"));
        flagged(&format!("use crate::cronx::Schedule;\n{call}"));
        let key = "fn f() { PublicKey::from_slice(b).map_err(|_| E::X); }";
        flagged(&format!("use secp256k1::*;\n{key}"));
        flagged(&format!(
            "use bitcoin::secp256k1::{{self, PublicKey}};\n{key}"
        ));
        silent(&format!("use p256::*;\n{key}"));
    }

    #[test]
    fn lost_error_cause_send_excludes_ipc() {
        flagged(&m("ipc_sender.send(v)"));
        flagged(&m("self.ipc_tx.send(v)"));
        silent(&m("self.tx.send(v)"));
    }

    #[test]
    fn lost_error_cause_static_set_and_server_name_are_exempt() {
        silent(&m("TERMINATE_CALLBACK.set(f)"));
        silent(&m("OTEL_GLOBALS.set(g)"));
        silent(&m("ServerName::try_from(host.to_string())"));
        flagged(&m("Config.set(f)"));
        flagged(&m("CONFIG.set(a, b)"));
        flagged(&m("settings.set(f)"));
        flagged(&m("Name::try_from(host.to_string())"));
    }

    #[test]
    fn lost_error_cause_try_into_needs_a_fixed_size_or_primitive_target() {
        silent("fn f() { let a = buf[..32].try_into().map_err(|_| E::X)?; }");
        silent("fn f() { let a = buf[4..8].try_into().map_err(|_| E::X)?; }");
        silent("fn f() { let a = buf[i..i + 4].try_into().map_err(|_| E::X)?; }");
        silent("fn f() { let a = buf[..=7].try_into().map_err(|_| E::X)?; }");
        flagged("fn f() { let a = buf[a..b].try_into().map_err(|_| E::X)?; }");
        flagged("fn f() { let a = Key(x.as_slice().try_into().map_err(|_| E::X)?); }");
        flagged("fn f() { let a = Key(x.as_bytes().try_into().map_err(|_| E::X)?); }");
        flagged("fn f() { let a = Key(x.as_ref().try_into().map_err(|_| E::X)?); }");
        silent("fn f() { let a: [u8; 4] = x.as_slice().try_into().map_err(|_| E::X)?; }");
        silent("fn f() { let a: u32 = x.as_ref().try_into().map_err(|_| E::X)?; }");
        flagged("fn f() { let a: Key = x.as_slice().try_into().map_err(|_| E::X)?; }");
    }

    #[test]
    fn lost_error_cause_try_from_checks_the_whole_type_path() {
        silent(&m("std::num::NonZeroU32::try_from(x)"));
        silent(&m("core::num::NonZeroU8::try_from(x)"));
        flagged(&m("mycrate::NonZeroU32::try_from(x)"));
        flagged(&m("other::u8::try_from(x)"));
        silent(&m("u8::try_from(x)"));
    }

    #[test]
    fn lost_error_cause_v8_local_conversions_are_exempt() {
        silent(&m("v8::Local::<v8::Object>::try_from(x)"));
        silent("fn f() { let o: v8::Local<v8::Object> = v.try_into().map_err(|_| E::X)?; }");
        flagged(&m("Value::<v8::Object>::try_from(x)"));
        flagged("fn f() { let o: Object = v.try_into().map_err(|_| E::X)?; }");
    }

    #[test]
    fn lost_error_cause_cow_echo_of_the_rejected_input_is_exempt() {
        silent("fn f() { g().map_err(|_| Cow::Borrowed(path)); }");
        silent("fn f() { g().map_err(|_| Cow::Owned(path.to_owned())); }");
        flagged("fn f() { g().map_err(|_| Cow::from(path)); }");
        flagged("fn f() { g().map_err(|_| Other::Borrowed(path)); }");
    }
}
