//! `rust-error-context`: a `?` on a known-foreign fallible call (fs, parse, process) inside an
//! anyhow-returning function with no `.context(..)`/`.map_err(..)`, so the error carries no hint of
//! what was attempted. Rules, limits and backtest: docs/rust-error-context-false-positives.md.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use super::rust_common::{
    SNIPPET_MAX, callee_last_segment, in_test_code, is_test_path, one_line, strip_await, text,
};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};
use crate::tree_walk::walk_preorder;

const NAME: &str = "rust-error-context";
/// Calls whose errors come from the OS or a parser and carry no operand (path, input): the `?`
/// that most needs `.context(..)`. A project-internal call is not flagged: its error is built
/// with a message, and per-file analysis cannot tell which internal calls are bare.
const FOREIGN_FALLIBLE: &[&str] = &[
    "read",
    "read_to_string",
    "read_to_end",
    "read_line",
    "read_dir",
    "read_exact",
    "write",
    "write_all",
    "open",
    "create",
    "create_dir",
    "create_dir_all",
    "remove_file",
    "remove_dir",
    "remove_dir_all",
    "copy",
    "rename",
    "metadata",
    "canonicalize",
    "current_dir",
    "current_exe",
    "set_nonblocking",
    "parse",
    "from_str",
    "from_utf8",
    "connect",
    "bind",
    "accept",
    "spawn",
    "output",
    "status",
    "wait",
    "set_permissions",
    "from_reader",
    "from_slice",
    "to_string_pretty",
    "to_vec",
    "to_writer",
    "send_to",
    "recv_from",
    "try_from",
    "try_into",
    "from_env",
    "var",
];
const CONTEXT_METHODS: &[&str] = &[
    "context",
    "with_context",
    "wrap_err",
    "wrap_err_with",
    "map_err",
    "ok_or",
    "ok_or_else",
    "ok_or_eyre",
];

/// Names shared with project methods (`self.connect()`, `cmd.spawn(state, ..)`): flagged only when
/// the receiver text looks like an IO object, so an unknown receiver stays silent.
const NEEDS_IO_RECEIVER: &[&str] = &[
    "read",
    "write",
    "open",
    "create",
    "connect",
    "bind",
    "accept",
    "spawn",
    "output",
    "status",
    "wait",
    "metadata",
    "copy",
    "rename",
    "remove_file",
    "remove_dir",
    "remove_dir_all",
    "create_dir",
    "create_dir_all",
    "read_dir",
    "write_all",
    "read_to_string",
    "read_to_end",
    "read_line",
    "read_exact",
    "set_permissions",
    "canonicalize",
    "set_nonblocking",
    "send_to",
    "recv_from",
    "try_into",
    "try_from",
];
const IO_RECEIVER_HINTS: &[&str] = &[
    "file", "path", "fs", "stream", "socket", "listener", "child", "process", "command", "cmd",
    "stdin", "reader", "writer", "dir", "pipe", "tcp", "udp", "sock", "builder",
];
/// Methods whose std form takes no arguments: `x.parse(arg)` is a project method.
const NO_ARGS_IN_STD: &[&str] = &["spawn", "output", "status", "wait", "parse"];
/// `s.parse::<T>()` is std's only when `T` is a primitive; a bare `.parse()` is often a project `FromStr`.
const PRIMITIVE_TYPES: &[&str] = &[
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32",
    "f64", "bool", "char",
];
/// Receiver words that mean a terminal: failing to write to one needs no "while doing X" context.
const TERMINAL_WORDS: &[&str] = &["stdout", "stderr", "tty", "term", "terminal"];

/// Errors with no operand to name: serialising an in-memory value (any `to_*` except a writer
/// sink), or reading process state.
fn has_no_operand(last: &str) -> bool {
    (last.starts_with("to_") && !last.starts_with("to_writer")) || last.starts_with("current_")
}

pub struct RustErrorContextChecker;

impl Checker for RustErrorContextChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags a `?` in an anyhow-returning Rust function that adds no `.context()`"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Rust)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.rs"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_test_path(file) {
            return Ok(Vec::new());
        }
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for RustErrorContextChecker {
    fn name(&self) -> &'static str {
        NAME
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let imports_result = imports_anyhow_result(source);
        let anyhow_fns = same_file_anyhow_fns(tree.root_node(), source, imports_result);
        let file_fns = same_file_fns(tree.root_node(), source);
        // fs_err and walkdir errors already name the path, and the receiver type is unknown.
        let (path_aware, path_aliases) = path_naming_crates(tree.root_node(), source);
        let known = Known {
            anyhow_fns: &anyhow_fns,
            file_fns: &file_fns,
            path_aware,
            path_aliases: &path_aliases,
        };
        let mut sites = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if node.kind() == "try_expression"
                && let Some(site) = check_try(node, source, imports_result, &known)
            {
                sites.push(site);
            }
            true
        });
        sites
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(RustErrorContextChecker)])
}

fn imports_anyhow_result(source: &str) -> bool {
    source.lines().any(|l| {
        let l = l.trim();
        l.starts_with("use ")
            && (l.contains("anyhow::Result")
                || l.contains("eyre::Result")
                || (l.contains("anyhow::{") && l.contains("Result")))
    })
}

fn is_anyhow_return(func: Node, source: &str, imports_result: bool) -> bool {
    let Some(ty) = func.child_by_field_name("return_type") else {
        return false;
    };
    let ty = text(ty, source);
    if ty.contains("anyhow::") || ty.contains("eyre::") {
        return true;
    }
    // `Result<T>` with a single type argument and an imported anyhow `Result`.
    imports_result && ty.starts_with("Result<") && !top_level_comma(&ty["Result<".len()..])
}

fn top_level_comma(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            ',' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

struct Known<'a> {
    anyhow_fns: &'a HashSet<String>,
    file_fns: &'a HashSet<String>,
    path_aware: bool,
    path_aliases: &'a HashSet<String>,
}

const PATH_NAMING_CRATES: &[&str] = &["fs_err", "walkdir"];

/// Whether the code (not comments or strings) names `fs_err`/`walkdir`, and any `use .. as alias` for them.
fn path_naming_crates(root: Node, source: &str) -> (bool, HashSet<String>) {
    let mut found = false;
    let mut aliases = HashSet::new();
    walk_preorder(root, &mut |n| {
        let kind = n.kind();
        if matches!(
            kind,
            "use_declaration" | "scoped_identifier" | "scoped_type_identifier"
        ) {
            let t = text(n, source);
            let hit = PATH_NAMING_CRATES.iter().any(|c| {
                t.split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                    .any(|w| w == *c)
            });
            if hit {
                found = true;
                if kind == "use_declaration" {
                    let words: Vec<&str> = t
                        .split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                        .filter(|w| !w.is_empty())
                        .collect();
                    for pair in words.windows(2) {
                        if pair[0] == "as" {
                            aliases.insert(pair[1].to_string());
                        }
                    }
                }
            }
        }
        true
    });
    (found, aliases)
}

fn check_try(node: Node, source: &str, imports_result: bool, known: &Known) -> Option<Site> {
    let mut cur = node.parent();
    let func = loop {
        let n = cur?;
        match n.kind() {
            "closure_expression" | "async_block" => return None,
            "function_item" => break n,
            _ => cur = n.parent(),
        }
    };
    if !is_anyhow_return(func, source, imports_result) || in_test_code(node, source) {
        return None;
    }
    let operand = node.named_child(0)?;
    if has_context(operand, source)
        || calls_same_file_anyhow_fn(operand, source, known.anyhow_fns)
        || is_project_or_path_aware_call(operand, func, source, known)
        || !is_foreign_fallible(operand, source)
    {
        return None;
    }
    Some(Site::at(
        node,
        format!(
            "`{}?` propagates an anyhow error with no context — add `.context(\"what failed\")` or `.with_context(|| ..)`",
            one_line(text(operand, source), SNIPPET_MAX)
        ),
    ))
}

/// Names of this file's functions that already return an anyhow error: their errors are built
/// with a message, so `?` on a call to one is not a context-free foreign error.
fn same_file_anyhow_fns(root: Node, source: &str, imports_result: bool) -> HashSet<String> {
    let mut names = HashSet::new();
    walk_preorder(root, &mut |node| {
        if node.kind() == "function_item"
            && is_anyhow_return(node, source, imports_result)
            && let Some(n) = node.child_by_field_name("name")
        {
            names.insert(text(n, source).to_string());
        }
        true
    });
    names
}

fn same_file_fns(root: Node, source: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    walk_preorder(root, &mut |node| {
        if node.kind() == "function_item"
            && let Some(n) = node.child_by_field_name("name")
        {
            names.insert(text(n, source).to_string());
        }
        true
    });
    names
}

/// The callee is project code (a same-file fn, `self.f()`, a parameter or local closure) or comes
/// from a crate whose errors already name the path, or reads the terminal's stdin.
fn is_project_or_path_aware_call(operand: Node, func: Node, source: &str, known: &Known) -> bool {
    let operand = strip_await(operand);
    let Some(callee) = operand
        .child_by_field_name("function")
        .filter(|_| operand.kind() == "call_expression")
    else {
        return false;
    };
    let text = text(callee, source);
    let last = callee_last_segment(text);
    let is_method = callee.kind() == "field_expression";
    if text.contains("stdin()") {
        return true;
    }
    if known
        .path_aliases
        .iter()
        .any(|a| text.starts_with(&format!("{a}::")))
    {
        return true;
    }
    if known.path_aware && !text.starts_with("std::") && (is_method || !text.contains("::")) {
        return true;
    }
    match callee.kind() {
        "identifier" => known.file_fns.contains(text) || is_local_binding(func, text, source),
        "scoped_identifier" => text.starts_with("Self::") && known.file_fns.contains(last),
        "field_expression" => {
            text.starts_with("self.") && !text[5..].contains('.') && known.file_fns.contains(last)
        }
        _ => false,
    }
}

fn is_local_binding(func: Node, name: &str, source: &str) -> bool {
    let mut found = false;
    walk_preorder(func, &mut |n| {
        if matches!(n.kind(), "parameter" | "let_declaration")
            && let Some(p) = n.child_by_field_name("pattern")
            && text(p, source).trim_start_matches("mut ").trim() == name
        {
            found = true;
        }
        !found
    });
    found
}

fn calls_same_file_anyhow_fn(operand: Node, source: &str, names: &HashSet<String>) -> bool {
    let operand = strip_await(operand);
    let Some(func) = operand
        .child_by_field_name("function")
        .filter(|_| operand.kind() == "call_expression")
    else {
        return false;
    };
    let callee = text(func, source);
    names.contains(callee_last_segment(callee))
}

fn is_foreign_fallible(operand: Node, source: &str) -> bool {
    let operand = strip_await(operand);
    let Some(func) = operand
        .child_by_field_name("function")
        .filter(|_| operand.kind() == "call_expression")
    else {
        return false;
    };
    // `x.parse::<T>()`: look through the turbofish to the method.
    let func = if func.kind() == "generic_function" {
        func.child_by_field_name("function").unwrap_or(func)
    } else {
        func
    };
    let callee = text(func, source);
    let last = callee_last_segment(callee);
    let foreign_path = [
        "std::",
        "serde_json::",
        "toml::",
        "serde_yaml::",
        "tokio::fs::",
        "tokio::process::",
    ]
    .iter()
    .any(|p| callee.starts_with(p));
    let is_method = func.kind() == "field_expression";
    // A bare path call like `index::read(..)` is project code that merely shares a name.
    let known_name = FOREIGN_FALLIBLE.contains(&last)
        && (is_method || !callee.contains("::"))
        && (!is_method || plausible_std_method(operand, func, last, source));
    // Failing to write to the terminal needs no "while doing X" context.
    let to_terminal = is_method && {
        callee
            .to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| TERMINAL_WORDS.contains(&w))
    };
    let no_operand = has_no_operand(last);
    (known_name || foreign_path) && !to_terminal && !no_operand
}

fn plausible_std_method(call: Node, func: Node, name: &str, source: &str) -> bool {
    let arg_count = call
        .child_by_field_name("arguments")
        .map_or(0, |a| a.named_child_count());
    if NO_ARGS_IN_STD.contains(&name)
        && arg_count > 0
        && !text(func, source).to_ascii_lowercase().contains("thread")
    {
        return false;
    }
    if name == "parse" && !text(func, source).is_empty() {
        let t = text(call, source);
        let primitive = t
            .split_once("parse::<")
            .and_then(|(_, r)| r.split_once('>'))
            .is_some_and(|(ty, _)| PRIMITIVE_TYPES.contains(&ty.trim()));
        return primitive;
    }
    if !NEEDS_IO_RECEIVER.contains(&name) {
        return true;
    }
    let receiver = func
        .child_by_field_name("value")
        .map_or(String::new(), |v| text(v, source).to_ascii_lowercase());
    IO_RECEIVER_HINTS.iter().any(|h| receiver.contains(h))
}

/// The chain ends in a context-adding method (looking through a trailing `.await`).
fn has_context(operand: Node, source: &str) -> bool {
    let operand = strip_await(operand);
    if operand.kind() != "call_expression" {
        return false;
    }
    let Some(func) = operand.child_by_field_name("function") else {
        return false;
    };
    func.kind() == "field_expression"
        && func
            .child_by_field_name("field")
            .is_some_and(|f| CONTEXT_METHODS.contains(&text(f, source)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> Vec<Finding> {
        crate::test_support::check_rust_source(&RustErrorContextChecker, src).unwrap()
    }

    #[test]
    fn flags_bare_question_mark_in_anyhow_fn() {
        let f = run("fn f() -> anyhow::Result<()> { std::fs::read(\"x\")?; Ok(()) }");
        assert_eq!(f.len(), 1);
        assert!(f[0].message.contains("context"));
    }

    #[test]
    fn reports_the_try_expression_line() {
        let f = run(
            "fn f() -> anyhow::Result<()> {\n    let a = 1;\n    std::fs::read(\"x\")?;\n    Ok(())\n}",
        );
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, 3);
    }

    #[test]
    fn skips_files_under_test_paths() {
        let src = "fn f() -> anyhow::Result<()> { std::fs::read(\"x\")?; Ok(()) }";
        let tree = crate::checker::GrammarCache::new()
            .parse(Language::Rust, src)
            .unwrap();
        let ctx = CheckContext {
            source: src,
            tree: Some(&tree),
        };
        let at = |p: &str| {
            RustErrorContextChecker
                .check(Path::new(p), &ctx)
                .unwrap()
                .len()
        };
        assert_eq!(at("src/lib.rs"), 1);
        assert_eq!(at("tests/it.rs"), 0);
    }

    /// Each suppressor must beat a `std::fs::read("x")?` that would otherwise fire; the bare
    /// control proves the operand really is one the checker flags.
    #[test]
    fn context_adding_chains_suppress_a_flagged_operand() {
        let wrap = |op: &str| format!("fn f() -> anyhow::Result<()> {{ {op}?; Ok(()) }}");
        assert_eq!(run(&wrap("std::fs::read(\"x\")")).len(), 1, "control");
        for op in [
            "std::fs::read(\"x\").context(\"read\")",
            "std::fs::read(\"x\").with_context(|| \"read\")",
            "std::fs::read(\"x\").map_err(|e| MyErr::from(e))",
            "std::fs::read(\"x\").ok_or(MyErr)",
        ] {
            assert!(run(&wrap(op)).is_empty(), "{op} should be accepted");
        }
    }

    #[test]
    fn awaited_context_is_accepted() {
        let wrap = |op: &str| format!("async fn f() -> anyhow::Result<()> {{ {op}?; Ok(()) }}");
        assert_eq!(
            run(&wrap("tokio::fs::read(\"x\").await")).len(),
            1,
            "control"
        );
        assert!(run(&wrap("tokio::fs::read(\"x\").await.context(\"x\")")).is_empty());
        assert!(run(&wrap("tokio::fs::read(\"x\").context(\"y\").await")).is_empty());
    }

    #[test]
    fn calls_to_same_file_anyhow_functions_are_skipped() {
        assert!(run("fn g() -> anyhow::Result<()> { bail!(\"x\") }\nfn f() -> anyhow::Result<()> { g()?; Ok(()) }").is_empty());
    }

    #[test]
    fn project_internal_calls_are_not_flagged() {
        assert!(
            run("fn f() -> anyhow::Result<()> { args.searcher()?; helper(x)?; Ok(()) }").is_empty()
        );
    }

    #[test]
    fn same_named_project_paths_and_terminal_writes_are_not_flagged() {
        assert!(run("fn f() -> anyhow::Result<()> { index::read(&a)?; stdout.write_all(b\"x\")?; Ok(()) }").is_empty());
        assert_eq!(
            run("fn f() -> anyhow::Result<()> { file.write_all(b\"x\")?; Ok(()) }").len(),
            1
        );
    }

    #[test]
    fn typed_error_functions_are_skipped() {
        assert!(run("fn f() -> Result<(), MyError> { read()?; Ok(()) }").is_empty());
    }

    #[test]
    fn bare_result_alias_counts_only_with_an_anyhow_import() {
        let body = "fn f() -> Result<()> { read()?; Ok(()) }";
        assert!(run(body).is_empty());
        assert_eq!(run(&format!("use anyhow::Result;\n{body}")).len(), 1);
    }

    #[test]
    fn closures_and_tests_are_skipped() {
        assert!(
            run(
                "fn f() -> anyhow::Result<()> { let c = || -> Result<()> { read()?; Ok(()) }; c() }"
            )
            .is_empty()
        );
        assert!(run("#[test]\nfn t() -> anyhow::Result<()> { read()?; Ok(()) }").is_empty());
    }

    fn wrap(body: &str) -> String {
        format!("use anyhow::Result;\nfn f(connect: F) -> Result<()> {{ {body} Ok(()) }}")
    }

    #[test]
    fn closure_parameters_locals_and_same_file_fns_are_project_calls() {
        assert!(run(&wrap("connect(a)?;")).is_empty(), "parameter");
        assert!(
            run(&wrap("let open = || x(); open()?;")).is_empty(),
            "local"
        );
        let src = "use anyhow::Result;\nstruct S;\nimpl S { fn connect(&self) -> std::result::Result<(), E> { Ok(()) }\n  fn g(&self) -> Result<()> { self.connect()?; Self::connect(&self)?; Ok(()) } }";
        assert!(run(src).is_empty(), "self method");
        assert_eq!(
            run(&wrap("read(a)?;")).len(),
            1,
            "control: unknown bare read still fires"
        );
    }

    #[test]
    fn path_naming_crates_and_stdin_are_silent() {
        assert_eq!(
            run(&wrap("file.read_to_string(&mut s)?;")).len(),
            1,
            "control"
        );
        assert!(
            run(&format!(
                "use fs_err::File;\n{}",
                wrap("file.read_to_string(&mut s)?;")
            ))
            .is_empty()
        );
        assert!(
            run(&format!(
                "use walkdir::WalkDir;\n{}",
                wrap("entry.metadata()?;")
            ))
            .is_empty()
        );
        assert!(run(&wrap("std::io::stdin().read_line(&mut s)?;")).is_empty());
        assert_eq!(
            run(&format!(
                "use fs_err::File;\n{}",
                wrap("std::fs::read(p)?;")
            ))
            .len(),
            1,
            "explicit std path"
        );
    }

    #[test]
    fn in_memory_serialisation_and_process_state_have_nothing_to_name() {
        for quiet in [
            "serde_json::to_string(&v)?;",
            "serde_json::to_value(&v)?;",
            "serde_json::to_vec(&v)?;",
            "std::env::current_exe()?;",
            "std::env::current_dir()?;",
        ] {
            assert!(run(&wrap(quiet)).is_empty(), "{quiet}");
        }
        assert_eq!(
            run(&wrap("serde_json::from_slice(&b)?;")).len(),
            1,
            "parsing still fires"
        );
        assert_eq!(
            run(&wrap("serde_json::to_writer(f, &v)?;")).len(),
            1,
            "io still fires"
        );
    }

    #[test]
    fn ambiguous_method_names_need_an_io_looking_receiver_and_std_arity() {
        for hit in [
            "file.metadata()?;",
            "child.wait()?;",
            "cmd.output()?;",
            "listener.accept()?;",
            "s.parse::<u32>()?;",
        ] {
            assert_eq!(run(&wrap(hit)).len(), 1, "{hit}");
        }
        for miss in [
            "cmd.spawn(state, stack)?;",
            "self.connection.write(q)?;",
            "p.process(x)?;",
            "tls.connect(d, s)?;",
            "x.parse(arg)?;",
            "entry.metadata()?;",
        ] {
            assert!(run(&wrap(miss)).is_empty(), "{miss}");
        }
    }

    #[test]
    fn std_named_methods_on_unknown_receivers_are_project_code() {
        for miss in [
            "tx.remove_file(p)?;",
            "self.fs.remove_dir(p)?;".replace("self.fs", "tx").as_str(),
            "tx.create_dir_all(p)?;",
            "lock.read()?;",
            "lock.write_all(b)?;",
            "name.parse()?;",
            "name.parse::<Version>()?;",
            "x.try_into()?;",
            "socket.flush()?;",
        ] {
            assert!(run(&wrap(miss)).is_empty(), "{miss}");
        }
        for hit in [
            "file.write_all(b)?;",
            "std::fs::remove_file(p)?;",
            "path.try_into()?;",
            "reader.read_to_string(&mut s)?;",
        ] {
            assert_eq!(run(&wrap(hit)).len(), 1, "{hit}");
        }
    }

    #[test]
    fn any_in_memory_serialisation_and_terminal_receivers_are_silent() {
        for miss in [
            "toml::to_string(&v)?;",
            "toml::to_string_pretty(&v)?;",
            "serde_yaml::to_string(&v)?;",
            "serde_json::to_string(&v)?;",
            "tty.write_all(b)?;",
            "self.term.write_all(b)?;",
            "terminal.flush()?;",
        ] {
            assert!(run(&wrap(miss)).is_empty(), "{miss}");
        }
        assert_eq!(run(&wrap("serde_json::to_writer(f, &v)?;")).len(), 1);
    }

    #[test]
    fn path_naming_crates_are_detected_in_code_only() {
        let body = "fn f() -> anyhow::Result<()> { file.read_to_string(&mut s)?; Ok(()) }";
        for quiet in [
            format!("use fs_err::File;\n{body}"),
            format!("use walkdir::WalkDir;\n{body}"),
            format!("use fs_err as fs;\n{body}"),
        ] {
            assert!(run(&quiet).is_empty(), "{quiet}");
        }
        for loud in [
            format!("// we do not use fs_err here\n{body}"),
            format!("const DOC: &str = \"walkdir\";\n{body}"),
        ] {
            assert_eq!(run(&loud).len(), 1, "{loud}");
        }
        let aliased =
            "use fs_err as fs;\nfn f() -> anyhow::Result<()> { fs::read(\"x\")?; Ok(()) }";
        assert!(run(aliased).is_empty());
    }
}
