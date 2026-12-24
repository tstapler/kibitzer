//! Rust arm of `split_package` (docs/refactor-tools.md, "Rust modules"): moves named top-level
//! items out of one Rust module file into new child modules, keeping every old path working.
//!
//! A Rust "package" in the model is one module (`crate::util`) backed by one file. A partition
//! group becomes `<module dir>/<group>.rs`; the original file keeps the remainder plus
//! `mod <group>;` and `use`/`pub use` re-exports, so importers never need rewriting. Items are
//! cut by tree-sitter byte range (attributes and doc comments travel with them); `impl` blocks
//! follow the type they implement. References between parts are found by identifier name, not
//! by type resolution, so a local variable that shadows a moved name can add a spurious
//! dependency; `cargo check` (the plan's verification step) is the backstop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser};

use crate::arch_model::ArchModel;
use crate::architecture_checks::find_cycles;
use crate::import_graph::{ImportEdge, ImportGraph};
use crate::node_kind::RustKind;
use crate::refactor_split::{PartitionGroup, PlannedEdit, RefactorError, SimulationResult};

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv",
    "try", "typeof", "unsized", "virtual", "yield",
];

/// A module part name becomes a file stem and a `mod` identifier.
fn valid_rust_ident(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && name != "_"
        && !RUST_KEYWORDS.contains(&name)
}

/// The single `.rs` file behind `package`, or `None` when it is not a Rust module.
pub fn module_file(model: &ArchModel, package: &str) -> Option<PathBuf> {
    let pkg = model.packages.get(package)?;
    match pkg.files.as_slice() {
        [f] if f.extension().is_some_and(|e| e == "rs") => Some(f.clone()),
        _ => None,
    }
}

/// Why `file` cannot host child modules: only `src/` modules whose children live where cargo
/// does not auto-discover them as targets are supported.
fn layout_error(file: &Path) -> Option<&'static str> {
    let comps: Vec<_> = file
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if !comps.iter().any(|c| c == "src") {
        return Some(
            "only modules under a crate's src/ directory can be split (not benches, examples, tests or build scripts)",
        );
    }
    let parent_is_bin = comps.len() >= 2 && comps[comps.len() - 2] == "bin";
    if parent_is_bin && !matches!(stem, "mod" | "main") {
        return Some(
            "a src/bin/<name>.rs binary root cannot take child modules beside it without creating new binary targets",
        );
    }
    None
}

/// Why `file`'s `mod` declaration (or any ancestor's) sits under a `cfg`: `cargo check` on the
/// default feature set and host target never compiles such a module, so verification would pass
/// vacuously. Textual scan of the parent files; `None` when no gate is found.
fn cfg_gate_error(repo: &Path, file: &Path) -> Option<String> {
    let has_inner_cfg = |p: &Path| {
        std::fs::read_to_string(repo.join(p))
            .is_ok_and(|t| t.lines().any(|l| l.trim_start().starts_with("#![cfg(")))
    };
    if has_inner_cfg(file) {
        return Some(format!(
            "{} has an inner #![cfg(..)] attribute; cargo check would not compile it, so the split cannot be verified",
            file.display()
        ));
    }
    let mut current = file.to_path_buf();
    loop {
        let stem = current.file_stem()?.to_str()?.to_string();
        let dir = current.parent()?.to_path_buf();
        let (name, container, parents): (String, PathBuf, Vec<PathBuf>) =
            if matches!(stem.as_str(), "mod") {
                let name = dir.file_name()?.to_str()?.to_string();
                let up = dir.parent()?.to_path_buf();
                (
                    name,
                    up.clone(),
                    vec![up.join("mod.rs"), up.join("lib.rs"), up.join("main.rs")],
                )
            } else if matches!(stem.as_str(), "lib" | "main") {
                return None;
            } else {
                (
                    stem,
                    dir.clone(),
                    vec![
                        dir.with_extension("rs"),
                        dir.join("mod.rs"),
                        dir.join("lib.rs"),
                        dir.join("main.rs"),
                    ],
                )
            };
        let found = parents
            .into_iter()
            .find_map(|p| {
                let t = std::fs::read_to_string(repo.join(&p)).ok()?;
                declaration_gate(&t, &name).map(|g| (p, g))
            })
            .or_else(|| inline_mod_declaration(repo, &container, &name));
        let (parent, gated) = found?;
        if gated {
            return Some(format!(
                "module `{name}` is declared under a cfg-gated `mod` in {}; cargo check would not compile it, so the split cannot be verified",
                parent.display()
            ));
        }
        if has_inner_cfg(&parent) {
            return Some(format!(
                "{} has an inner #![cfg(..)] attribute; cargo check would not compile it, so the split cannot be verified",
                parent.display()
            ));
        }
        current = parent;
    }
}

/// Finds `mod name;` nested inside an inline `mod <container dir name> { .. }` in an ancestor
/// module file; `gated` when any enclosing inline `mod` carries `#[cfg(..)]`.
fn inline_mod_declaration(repo: &Path, container: &Path, name: &str) -> Option<(PathBuf, bool)> {
    let container_name = container.file_name()?.to_str()?;
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .ok()?;
    for anc in container.ancestors() {
        let mut files = vec![anc.join("lib.rs"), anc.join("main.rs"), anc.join("mod.rs")];
        if anc.file_name().is_some() {
            files.push(anc.with_extension("rs"));
        }
        for f in files {
            let Ok(t) = std::fs::read_to_string(repo.join(&f)) else {
                continue;
            };
            let Some(tree) = parser.parse(&t, None) else {
                continue;
            };
            if let Some(g) = find_inline_decl(tree.root_node(), &t, container_name, name, false) {
                return Some((f, g));
            }
        }
    }
    None
}

fn find_inline_decl(
    node: Node,
    src: &str,
    container: &str,
    name: &str,
    gated: bool,
) -> Option<bool> {
    let mut c = node.walk();
    for ch in node.children(&mut c) {
        if ch.kind() != "mod_item" {
            if let Some(g) = find_inline_decl(ch, src, container, name, gated) {
                return Some(g);
            }
            continue;
        }
        let Some(body) = ch.child_by_field_name("body") else {
            continue;
        };
        let mut attrs = String::new();
        let mut prev = ch.prev_sibling();
        while let Some(p) = prev {
            match p.kind() {
                "attribute_item" => attrs.push_str(text(p, src)),
                "line_comment" | "block_comment" => {}
                _ => break,
            }
            prev = p.prev_sibling();
        }
        let inner_gated = gated || contains_cfg_attr(&attrs);
        let mod_name = ch.child_by_field_name("name").map(|n| text(n, src));
        let mut bc = body.walk();
        let declares = body.children(&mut bc).any(|d| {
            d.kind() == "mod_item"
                && d.child_by_field_name("body").is_none()
                && d.child_by_field_name("name")
                    .is_some_and(|n| text(n, src) == name)
        });
        if declares && mod_name == Some(container) {
            return Some(inner_gated);
        }
        if let Some(g) = find_inline_decl(body, src, container, name, inner_gated) {
            return Some(g);
        }
    }
    None
}

/// `Some(gated)` when `text` declares `mod name;`; `gated` when a `#[cfg(..)]` attribute applies
/// to it. Attributes may span lines, share the line with `mod`, or be separated from it by comments.
fn declaration_gate(text: &str, name: &str) -> Option<bool> {
    let lines: Vec<String> = text.lines().map(strip_line_comment).collect();
    let mut found = None;
    for (i, line) in lines.iter().enumerate() {
        let (attrs, rest) = split_leading_attrs(line.trim());
        if is_mod_decl(rest, name) {
            found = Some((i, attrs));
            break;
        }
    }
    let (idx, same_line_attrs) = found?;
    let mut attrs = same_line_attrs;
    for line in lines[..idx].iter().rev() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.ends_with(';') || t.ends_with('{') || t.ends_with('}') {
            break;
        }
        attrs.insert_str(0, &format!("{t}\n"));
    }
    Some(contains_cfg_attr(&attrs))
}

fn strip_line_comment(line: &str) -> String {
    line.find("//").map_or(line, |i| &line[..i]).to_string()
}

fn is_mod_decl(line: &str, name: &str) -> bool {
    let l = line.strip_prefix("pub").map_or(line, |r| {
        let r = r.trim_start();
        if r.starts_with('(') {
            r.split_once(')').map_or(r, |x| x.1).trim_start()
        } else {
            r
        }
    });
    l.strip_prefix("mod ")
        .and_then(|r| r.trim_end().strip_suffix(';'))
        .is_some_and(|n| n.trim() == name)
}

/// Splits `#[..]` groups off the front of `line`: `(attribute text, remainder)`.
fn split_leading_attrs(line: &str) -> (String, &str) {
    let mut rest = line;
    let mut attrs = String::new();
    while rest.starts_with("#[") {
        let mut depth = 0usize;
        let mut end = None;
        for (i, c) in rest.char_indices() {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        attrs.push_str(&rest[..end]);
        attrs.push('\n');
        rest = rest[end..].trim_start();
    }
    (attrs, rest)
}

/// True when any `#[..]` in `text` is `cfg(..)` itself (not `cfg_attr(..)`).
fn contains_cfg_attr(text: &str) -> bool {
    let mut rest = text;
    while let Some(i) = rest.find("#[") {
        let body = rest[i + 2..].trim_start();
        if body
            .strip_prefix("cfg")
            .is_some_and(|r| r.trim_start().starts_with('('))
        {
            return true;
        }
        rest = &rest[i + 2..];
    }
    false
}

fn fail<T>(code: &'static str, message: impl Into<String>) -> Result<T, RefactorError> {
    Err(RefactorError {
        code,
        message: message.into(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vis {
    Private,
    Public,
    Crate,
}

struct Item {
    /// Byte range including leading attributes and doc comments.
    start: usize,
    end: usize,
    /// Declared name; `None` for an `impl` block.
    name: Option<String>,
    /// The type an `impl` is for, or the item's own name.
    owner: String,
    vis: Vis,
    cfg_gated: bool,
    /// Insert positions (byte offset, text) that widen private members to `pub(super)`,
    /// applied only if the member's name is referenced from another part.
    widen: Vec<(usize, String, String)>,
    idents: Idents,
    /// `self::`/`super::` path rewrites needed once the item lives one module deeper.
    rebase: Vec<(usize, usize, String)>,
    /// A local that shares its name with a `self::name` path in the item.
    shadowed_self: Option<String>,
    /// Offset of the item keyword itself (after attributes and doc comments).
    node_start: usize,
    /// Set when the item's visibility (`pub(super)`, `pub(in ..)`) cannot move to a child module.
    bad_vis: Option<String>,
    /// For a `trait`: its method and associated-const names. Calling one needs the trait in scope.
    trait_members: BTreeSet<String>,
}

struct Parsed {
    source: String,
    items: Vec<Item>,
    /// Named top-level items that stay put, plus `mod` and `use` names, for collision checks.
    taken_names: BTreeSet<String>,
    /// Top-level `use` declarations: (byte range, leaf names, wildcard, text without visibility).
    uses: Vec<UseDecl>,
    /// Identifiers of everything not an item (inline `mod`s, macros); belongs to the remainder.
    loose_idents: Idents,
    /// Names the remainder defines outside item syntax: inline/`mod foo;` modules and
    /// items declared inside top-level macro invocations (`thread_local!`, `lazy_static!`).
    loose_defined: BTreeSet<String>,
}

struct UseDecl {
    /// Bare first path segment (`inner` in `use inner::q;`), for 2018-style relative paths.
    first: Option<String>,
    /// Leading attributes (`#[cfg(..)]`), one per line, so a gated import stays gated.
    attrs: String,
    text: String,
}

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    &src[node.byte_range()]
}

/// Identifiers that can name a top-level item (values and types) and, separately, the ones
/// that can name an inherent method or field.
#[derive(Default)]
struct Idents {
    items: BTreeSet<String>,
    members: BTreeSet<String>,
    /// Names after a `.`: method calls and field accesses, never definitions.
    calls: BTreeSet<String>,
}

fn collect_idents(node: Node, src: &str, out: &mut Idents) {
    match RustKind::of(node) {
        RustKind::Identifier => {
            if !is_fn_definition_name(node) {
                out.items.insert(text(node, src).to_string());
            }
            out.members.insert(text(node, src).to_string());
            // Inside a macro token tree `x.m()` is flat tokens, so `m` is a plain identifier.
            if node.prev_sibling().is_some_and(|s| s.kind() == ".") {
                out.calls.insert(text(node, src).to_string());
            }
        }
        RustKind::TypeIdentifier => {
            if !is_foreign_path_tail(node, src) {
                out.items.insert(text(node, src).to_string());
            }
        }
        RustKind::FieldIdentifier | RustKind::ShorthandFieldIdentifier => {
            out.members.insert(text(node, src).to_string());
            out.calls.insert(text(node, src).to_string());
        }
        _ => {
            if node.kind() == "string_literal" {
                if in_token_tree(node) {
                    format_captures(text(node, src), &mut out.items);
                }
                if in_attribute(node) {
                    attr_string_paths(text(node, src), &mut out.items);
                }
            }
            let mut c = node.walk();
            for child in node.children(&mut c) {
                collect_idents(child, src, out);
            }
        }
    }
}

/// The name of a `fn` is a definition (an inherent method, say), not a mention of a free item.
fn is_fn_definition_name(node: Node) -> bool {
    node.parent().is_some_and(|p| {
        matches!(p.kind(), "function_item" | "function_signature_item")
            && p.child_by_field_name("name") == Some(node)
    })
}

/// The tail of a path qualified by another module (`fmt::Result`) names that module's item,
/// not this file's. `self::`/`crate::` paths still name local items.
fn is_foreign_path_tail(node: Node, src: &str) -> bool {
    node.parent().is_some_and(|p| {
        RustKind::of(p) == RustKind::ScopedTypeIdentifier
            && p.child_by_field_name("name") == Some(node)
            && p.child_by_field_name("path")
                .is_some_and(|path| !matches!(text(path, src), "self" | "crate"))
    })
}

fn in_attribute(node: Node) -> bool {
    let mut cur = node.parent();
    while let Some(p) = cur {
        if matches!(
            RustKind::of(p),
            RustKind::AttributeItem | RustKind::InnerAttributeItem
        ) {
            return true;
        }
        cur = p.parent();
    }
    false
}

/// Leading attributes sit beside the item, not inside it, so their strings are scanned here.
fn collect_attr_strings(node: Node, src: &str, out: &mut BTreeSet<String>) {
    if node.kind() == "string_literal" {
        attr_string_paths(text(node, src), out);
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_attr_strings(child, src, out);
    }
}

/// Serde-style `default = "d"` / `with = "m::f"` name items by string; add each path segment.
/// Over-approximates (any string that parses as a path), which only adds a harmless dependency.
fn attr_string_paths(lit: &str, out: &mut BTreeSet<String>) {
    let body = lit.trim_matches('"');
    for seg in body.split("::") {
        let seg = seg.trim();
        let mut cs = seg.chars();
        if cs.next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && cs.all(|c| c.is_alphanumeric() || c == '_')
        {
            out.insert(seg.to_string());
        }
    }
}

fn in_token_tree(node: Node) -> bool {
    let mut cur = node.parent();
    while let Some(p) = cur {
        if p.kind() == "token_tree" {
            return true;
        }
        cur = p.parent();
    }
    false
}

/// Names a format string reads implicitly: `{name}`, `{name:?}`, `{:w$}`, `{:.prec$}`.
/// Over-approximates for non-format macros, which only adds a harmless dependency.
fn format_captures(lit: &str, out: &mut BTreeSet<String>) {
    let ident_at = |s: &str| -> String {
        s.chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect()
    };
    let mut rest = lit;
    while let Some(i) = rest.find('{') {
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix('{') {
            rest = r;
            continue;
        }
        let end = rest.find('}').unwrap_or(rest.len());
        let spec = &rest[..end];
        let (arg, fmt) = spec.split_once(':').unwrap_or((spec, ""));
        let name = ident_at(arg.trim());
        if name.chars().next().is_some_and(|c| !c.is_ascii_digit()) {
            out.insert(name);
        }
        for (j, _) in fmt.match_indices('$') {
            let before = &fmt[..j];
            let start = before
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map_or(0, |k| k + 1);
            let name = &before[start..];
            if name.chars().next().is_some_and(|c| !c.is_ascii_digit()) {
                out.insert(name.to_string());
            }
        }
        rest = &rest[end..];
    }
}

/// Edits (offset, bytes deleted, replacement) that make `self::`/`super::` paths inside a moved
/// item read correctly one module deeper. Nested inline `mod`s keep their own meaning.
fn collect_rebases(
    node: Node,
    src: &str,
    out: &mut Vec<(usize, usize, String)>,
    shadowed: &mut Option<String>,
) {
    if node.kind() == "mod_item" {
        return;
    }
    if node.child_count() == 0 {
        let word = text(node, src);
        let leftmost = !src[..node.start_byte()].trim_end().ends_with("::");
        let after = src[node.end_byte()..].trim_start();
        if matches!(word, "self" | "super") && leftmost && after.starts_with("::") {
            let next_is_name = after[2..]
                .trim_start()
                .starts_with(|c: char| c.is_alphabetic() || c == '_');
            if word == "self" && next_is_name {
                // `self::b` -> `b`: the dependency pass imports `b` if it lives elsewhere,
                // so this also holds when `b` moves into the same or another group.
                let colons = src.len() - after.len() + 2;
                let name_at = colons + (src[colons..].len() - src[colons..].trim_start().len());
                let name: String = src[name_at..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if shadowed.is_none() && binds_name(item_root(node), src, &name) {
                    *shadowed = Some(name);
                }
                out.push((
                    node.start_byte(),
                    name_at - node.start_byte(),
                    String::new(),
                ));
            } else if word == "self" {
                out.push((node.start_byte(), 4, "super".to_string()));
            } else {
                out.push((node.start_byte(), 0, "super::".to_string()));
            }
        }
        return;
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_rebases(child, src, out, shadowed);
    }
}

fn item_root(node: Node) -> Node {
    let mut cur = node;
    while let Some(p) = cur.parent() {
        if p.parent().is_none() {
            break;
        }
        cur = p;
    }
    cur
}

/// True when `name` is bound as a local (let, parameter, closure parameter, match arm, ...) or
/// declared as an item inside a block within `root`; a bare `name` there would then stop meaning
/// the module item.
fn binds_name(root: Node, src: &str, name: &str) -> bool {
    if root.kind().ends_with("_item")
        && root.parent().is_some_and(|p| p.kind() == "block")
        && root
            .child_by_field_name("name")
            .is_some_and(|n| text(n, src) == name)
    {
        return true;
    }
    if matches!(root.kind(), "const_parameter" | "type_parameter")
        && root
            .child_by_field_name("name")
            .is_some_and(|n| text(n, src) == name)
    {
        return true;
    }
    if RustKind::of(root) == RustKind::Identifier && text(root, src) == name {
        let mut cur = root;
        while let Some(p) = cur.parent() {
            if p.child_by_field_name("pattern") == Some(cur) || p.kind() == "closure_parameters" {
                return true;
            }
            if p.kind() == "parameter" && p.child_by_field_name("pattern").is_none() {
                return true;
            }
            if !(p.kind().ends_with("_pattern") || p.kind() == "match_pattern") {
                return false;
            }
            cur = p;
        }
        return false;
    }
    let mut c = root.walk();
    root.children(&mut c).any(|ch| binds_name(ch, src, name))
}

/// Leaf names a `use` brings into scope (`use a::{b, c as d}` gives `b`, `d`).
fn use_leaves(node: Node, src: &str, leaves: &mut BTreeSet<String>, wildcard: &mut bool) {
    match RustKind::of(node) {
        RustKind::UseWildcard => *wildcard = true,
        RustKind::UseAsClause => {
            if let Some(alias) = node.child_by_field_name("alias") {
                leaves.insert(text(alias, src).to_string());
            }
        }
        RustKind::ScopedIdentifier => {
            if let Some(n) = node.child_by_field_name("name") {
                leaves.insert(text(n, src).to_string());
            }
        }
        RustKind::Identifier | RustKind::TypeIdentifier => {
            leaves.insert(text(node, src).to_string());
        }
        RustKind::ScopedUseList => {
            if let Some(list) = node.child_by_field_name("list") {
                use_leaves(list, src, leaves, wildcard);
            }
        }
        _ => {
            let mut c = node.walk();
            for child in node.children(&mut c) {
                use_leaves(child, src, leaves, wildcard);
            }
        }
    }
}

fn last_row(node: Node, src: &str) -> usize {
    let end = node.end_byte();
    if end > node.start_byte() && src.as_bytes()[end - 1] == b'\n' {
        node.end_position().row.saturating_sub(1)
    } else {
        node.end_position().row
    }
}

fn item_name(node: Node, src: &str) -> Option<String> {
    node.child_by_field_name("name")
        .map(|n| text(n, src).to_string())
}

/// `impl<T> Trait for Wrapper<T>` -> `Wrapper`.
fn impl_target(node: Node, src: &str) -> Option<String> {
    let mut ty = node.child_by_field_name("type")?;
    loop {
        match RustKind::of(ty) {
            RustKind::TypeIdentifier => return Some(text(ty, src).to_string()),
            RustKind::GenericType => ty = ty.child_by_field_name("type")?,
            RustKind::ScopedTypeIdentifier => {
                let name = text(ty.child_by_field_name("name")?, src).to_string();
                // `sub::A` is another module's `A`; only `self::A` names this file's type.
                let local = ty
                    .child_by_field_name("path")
                    .is_some_and(|p| text(p, src) == "self");
                return Some(if local {
                    name
                } else {
                    text(ty, src).to_string()
                });
            }
            _ => return None,
        }
    }
}

fn trait_members(node: Node, src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(body) = node.child_by_field_name("body") else {
        return out;
    };
    let mut c = body.walk();
    for child in body.named_children(&mut c) {
        if matches!(
            child.kind(),
            "function_item" | "function_signature_item" | "const_item"
        ) && let Some(n) = item_name(child, src)
        {
            out.insert(n);
        }
    }
    out
}

fn visibility(node: Node, src: &str) -> Result<Vis, String> {
    let mut c = node.walk();
    let vm = node
        .children(&mut c)
        .find(|n| RustKind::of(*n) == RustKind::VisibilityModifier);
    match vm.map(|n| text(n, src).split_whitespace().collect::<String>()) {
        None => Ok(Vis::Private),
        Some(t) if t == "pub" => Ok(Vis::Public),
        Some(t) if t == "pub(crate)" => Ok(Vis::Crate),
        Some(t) => Err(t),
    }
}

/// First member visibility (`pub(super)`, `pub(in ..)`, `pub(self)`) whose meaning changes one
/// module deeper. Only impl and field lists are searched; function bodies keep relative paths.
fn member_bad_visibility(node: Node, src: &str) -> Option<String> {
    let scoped = |n: Node| {
        let t = text(n, src).split_whitespace().collect::<String>();
        (t != "pub" && t != "pub(crate)").then_some(t)
    };
    let mut c = node.walk();
    for list in node.children(&mut c).filter(|n| {
        matches!(
            RustKind::of(*n),
            RustKind::DeclarationList
                | RustKind::FieldDeclarationList
                | RustKind::OrderedFieldDeclarationList
        )
    }) {
        let mut lc = list.walk();
        for member in list.children(&mut lc) {
            if RustKind::of(member) == RustKind::VisibilityModifier {
                if let Some(t) = scoped(member) {
                    return Some(t);
                }
                continue;
            }
            let mut mc = member.walk();
            for v in member
                .children(&mut mc)
                .filter(|n| RustKind::of(*n) == RustKind::VisibilityModifier)
            {
                if let Some(t) = scoped(v) {
                    return Some(t);
                }
            }
        }
    }
    None
}

/// Private members of an inherent impl or struct that other parts reference.
fn widenable(node: Node, src: &str, out: &mut Vec<(usize, String, String)>) {
    let mut c = node.walk();
    for child in node.children(&mut c) {
        match RustKind::of(child) {
            RustKind::FunctionItem | RustKind::ConstItem | RustKind::FieldDeclaration => {
                let mut cc = child.walk();
                let has_vis = child
                    .children(&mut cc)
                    .any(|n| RustKind::of(n) == RustKind::VisibilityModifier);
                if !has_vis && let Some(name) = item_name(child, src) {
                    out.push((child.start_byte(), name, "pub(super) ".to_string()));
                }
            }
            RustKind::OrderedFieldDeclarationList => {
                // Tuple fields have no name to match; they widen with the struct's own name.
                let mut cc = child.walk();
                let mut has_vis = false;
                for field in child.named_children(&mut cc) {
                    match RustKind::of(field) {
                        RustKind::VisibilityModifier => has_vis = true,
                        RustKind::AttributeItem => {}
                        _ => {
                            if !has_vis {
                                out.push((field.start_byte(), "*".into(), "pub(super) ".into()));
                            }
                            has_vis = false;
                        }
                    }
                }
            }
            RustKind::DeclarationList | RustKind::FieldDeclarationList => {
                widenable(child, src, out)
            }
            _ => {}
        }
    }
}

fn parse(source: String) -> Result<Parsed, RefactorError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|e| RefactorError {
            code: "io",
            message: e.to_string(),
        })?;
    let Some(tree) = parser.parse(&source, None) else {
        return fail("parse_failed", "could not parse the module file");
    };
    let root = tree.root_node();
    if root.has_error() {
        return fail(
            "parse_failed",
            "the module file has syntax errors; fix them before splitting",
        );
    }
    let src = source.as_str();
    let mut items = vec![];
    let mut uses = vec![];
    let mut taken_names = BTreeSet::new();
    let mut loose_idents = Idents::default();
    let mut loose_defined = BTreeSet::new();
    let mut pending: Vec<Node> = vec![];
    let mut prev_item_row: Option<usize> = None;
    let mut c = root.walk();
    for node in root.children(&mut c) {
        let kind = RustKind::of(node);
        if matches!(
            kind,
            RustKind::AttributeItem | RustKind::LineComment | RustKind::BlockComment
        ) {
            // Inner docs and a previous item's same-line trailing comment belong to their own place.
            let inner_doc = kind != RustKind::AttributeItem && {
                let t = text(node, src);
                t.starts_with("//!") || t.starts_with("/*!")
            };
            let trailing = prev_item_row == Some(node.start_position().row);
            if inner_doc || trailing {
                pending.clear();
                continue;
            }
            if let Some(prev) = pending.last()
                && node.start_position().row > last_row(*prev, src) + 1
            {
                pending.clear();
            }
            pending.push(node);
            continue;
        }
        let lead: Vec<Node> = std::mem::take(&mut pending);
        prev_item_row = Some(last_row(node, src));
        let adjacent = lead
            .last()
            .is_some_and(|p| node.start_position().row <= last_row(*p, src) + 1);
        let lead = if adjacent { lead } else { vec![] };
        let (name, owner, inherent) = match kind {
            RustKind::FunctionItem
            | RustKind::StructItem
            | RustKind::EnumItem
            | RustKind::UnionItem
            | RustKind::TraitItem
            | RustKind::TypeItem
            | RustKind::ConstItem
            | RustKind::StaticItem => {
                let Some(n) = item_name(node, src) else {
                    continue;
                };
                (Some(n.clone()), n, false)
            }
            RustKind::ImplItem => {
                let Some(t) = impl_target(node, src) else {
                    collect_idents(node, src, &mut loose_idents);
                    continue;
                };
                (None, t, node.child_by_field_name("trait").is_none())
            }
            RustKind::ModItem => {
                if let Some(n) = item_name(node, src) {
                    taken_names.insert(n.clone());
                    loose_defined.insert(n);
                }
                collect_idents(node, src, &mut loose_idents);
                continue;
            }
            RustKind::UseDeclaration => {
                let mut leaves = BTreeSet::new();
                let mut wildcard = false;
                if let Some(arg) = node.child_by_field_name("argument") {
                    use_leaves(arg, src, &mut leaves, &mut wildcard);
                    taken_names.extend(leaves.iter().cloned());
                    let attrs = lead
                        .iter()
                        .filter(|n| RustKind::of(**n) == RustKind::AttributeItem)
                        .map(|n| format!("{}\n", text(*n, src)))
                        .collect();
                    let t = text(arg, src);
                    let first: String = t
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    uses.push(UseDecl {
                        first: Some(first).filter(|f| !f.is_empty()),
                        attrs,
                        text: rebase_use(arg, src),
                    });
                    // A remainder `use Moved::*;` depends on `Moved` like any other reference.
                    collect_idents(arg, src, &mut loose_idents);
                }
                continue;
            }
            _ => {
                if kind == RustKind::MacroInvocation || node.kind() == "foreign_mod_item" {
                    macro_defined_names(node, src, &mut loose_defined);
                }
                collect_idents(node, src, &mut loose_idents);
                continue;
            }
        };
        let (vis, bad_vis) = match visibility(node, src) {
            Ok(v) => (
                v,
                member_bad_visibility(node, src).map(|t| format!("{t} on a member")),
            ),
            Err(t) => (Vis::Private, Some(t)),
        };
        let cfg_gated = lead
            .iter()
            .any(|n| RustKind::of(*n) == RustKind::AttributeItem && text(*n, src).contains("cfg"));
        let mut widen = vec![];
        if inherent || matches!(kind, RustKind::StructItem) {
            widenable(node, src, &mut widen);
        }
        let mut idents = Idents::default();
        collect_idents(node, src, &mut idents);
        for attr in lead
            .iter()
            .filter(|n| RustKind::of(**n) == RustKind::AttributeItem)
        {
            collect_attr_strings(*attr, src, &mut idents.items);
        }
        let mut rebase = vec![];
        let mut shadowed_self = None;
        collect_rebases(node, src, &mut rebase, &mut shadowed_self);
        let start = lead.first().map_or(node.start_byte(), |n| n.start_byte());
        if let Some(n) = &name {
            taken_names.insert(n.clone());
        }
        items.push(Item {
            start,
            end: node.end_byte(),
            name,
            owner,
            vis,
            cfg_gated,
            widen,
            idents,
            rebase,
            shadowed_self,
            node_start: node.start_byte(),
            bad_vis,
            trait_members: if kind == RustKind::TraitItem {
                trait_members(node, src)
            } else {
                BTreeSet::new()
            },
        });
    }
    // `use inner::q;` names a sibling `mod` relatively; one level deeper it must go via `super`.
    for u in &mut uses {
        if u.first.as_ref().is_some_and(|f| loose_defined.contains(f)) {
            u.text = format!("super::{}", u.text);
        }
    }
    Ok(Parsed {
        source,
        items,
        taken_names,
        uses,
        loose_idents,
        loose_defined,
    })
}

/// Names declared inside a macro body: the identifier after `static`/`fn`/`struct`/... (skipping
/// `ref`/`mut`), which covers `thread_local!` and `lazy_static!` without expanding the macro.
fn macro_defined_names(node: Node, src: &str, out: &mut BTreeSet<String>) {
    fn leaves<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
        if node.child_count() == 0 {
            out.push(node);
        }
        let mut c = node.walk();
        for child in node.children(&mut c) {
            leaves(child, out);
        }
    }
    let mut toks = vec![];
    leaves(node, &mut toks);
    let mut armed = false;
    for t in toks {
        let w = text(t, src);
        match w {
            "static" | "const" | "fn" | "struct" | "enum" | "type" | "trait" | "union" | "mod" => {
                armed = true
            }
            "ref" | "mut" => {}
            _ if armed => {
                if RustKind::of(t) == RustKind::Identifier
                    || RustKind::of(t) == RustKind::TypeIdentifier
                {
                    out.insert(w.to_string());
                }
                armed = false;
            }
            _ => {}
        }
    }
}

/// The `use` argument as it must read inside a child module: `self::` becomes `super::`,
/// `super::` becomes `super::super::`.
fn rebase_use(arg: Node, src: &str) -> String {
    let t = text(arg, src);
    if let Some(rest) = t.strip_prefix("self::") {
        format!("super::{rest}")
    } else if t.starts_with("super::") {
        format!("super::{t}")
    } else {
        t.to_string()
    }
}

/// Where each top-level symbol lives after the split. Index `partition.len()` is the remainder.
struct Plan {
    /// Per part: byte-range indices into `Parsed::items`.
    members: Vec<Vec<usize>>,
    /// Per part: names it defines (kept for diagnostics and tests).
    #[allow(dead_code)]
    defined: Vec<BTreeSet<String>>,
    /// Per part: identifiers it mentions (item names, then member names).
    mentions: Vec<BTreeSet<String>>,
    member_mentions: Vec<BTreeSet<String>>,
    /// Words in descendant module files (`crate::m::child`), which see this module's private
    /// items; only widening and re-export decisions use them, never cycle detection.
    descendant: BTreeSet<String>,
    /// (from part, to part) -> sorted symbol names `from` uses from `to`.
    deps: BTreeMap<(usize, usize), BTreeSet<String>>,
    /// `deps` without edges that exist only because a method name matched a trait's (a guess,
    /// and a module cycle is not a compile error): the cycle check and its message use these.
    cycle_deps: BTreeMap<(usize, usize), BTreeSet<String>>,
}

fn analyze(parsed: &Parsed, partition: &[PartitionGroup]) -> Result<Plan, RefactorError> {
    let mut names = BTreeSet::new();
    let mut owner_part: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, g) in partition.iter().enumerate() {
        if g.name.is_empty() || !names.insert(g.name.as_str()) {
            return fail(
                "bad_partition",
                format!("group name '{}' is empty or duplicated", g.name),
            );
        }
        if !valid_rust_ident(&g.name) {
            return fail(
                "bad_partition",
                format!(
                    "group name '{}' must match [a-z_][a-z0-9_]* and not be a Rust keyword",
                    g.name
                ),
            );
        }
        if parsed.taken_names.contains(&g.name) {
            return fail(
                "name_collision",
                format!(
                    "group name '{}' collides with an item, `mod` or `use` already in the module",
                    g.name
                ),
            );
        }
        if g.symbols.is_empty() {
            return fail(
                "bad_partition",
                format!("group '{}' has no symbols", g.name),
            );
        }
        for s in &g.symbols {
            if owner_part.insert(s.as_str(), i).is_some() {
                return fail(
                    "bad_partition",
                    format!("symbol '{s}' appears in more than one group"),
                );
            }
            if !parsed
                .items
                .iter()
                .any(|it| it.name.as_deref() == Some(s.as_str()))
            {
                return fail(
                    "bad_partition",
                    format!("symbol '{s}' is not a top-level item of this module"),
                );
            }
        }
    }
    let parts = partition.len() + 1;
    let mut members = vec![vec![]; parts];
    for (idx, it) in parsed.items.iter().enumerate() {
        let part = owner_part
            .get(it.owner.as_str())
            .copied()
            .unwrap_or(partition.len());
        if part < partition.len() {
            if it.cfg_gated {
                return fail(
                    "unsupported_item",
                    format!(
                        "'{}' carries a cfg attribute; moving it would need the re-export gated the same way",
                        it.owner
                    ),
                );
            }
            if let Some(name) = &it.shadowed_self {
                return fail(
                    "unsupported_item",
                    format!(
                        "'{}' binds a local named `{name}` and also calls `self::{name}`; rebasing the path to a bare `{name}` would change which one it means",
                        it.owner
                    ),
                );
            }
            if let Some(bad) = &it.bad_vis {
                return fail(
                    "unsupported_visibility",
                    format!(
                        "'{}' has visibility {bad}, which changes meaning in a child module",
                        it.owner
                    ),
                );
            }
        }
        members[part].push(idx);
    }
    let mut defined = vec![BTreeSet::new(); parts];
    let mut mentions = vec![BTreeSet::new(); parts];
    let mut member_mentions = vec![BTreeSet::new(); parts];
    let mut call_mentions = vec![BTreeSet::new(); parts];
    for (p, idxs) in members.iter().enumerate() {
        for &i in idxs {
            let it = &parsed.items[i];
            if let Some(n) = &it.name {
                defined[p].insert(n.clone());
            }
            mentions[p].extend(it.idents.items.iter().cloned());
            member_mentions[p].extend(it.idents.members.iter().cloned());
            call_mentions[p].extend(it.idents.calls.iter().cloned());
        }
    }
    defined[partition.len()].extend(parsed.loose_defined.iter().cloned());
    mentions[partition.len()].extend(parsed.loose_idents.items.iter().cloned());
    member_mentions[partition.len()].extend(parsed.loose_idents.members.iter().cloned());
    call_mentions[partition.len()].extend(parsed.loose_idents.calls.iter().cloned());
    let hard_mentions = mentions.clone();
    // A method call never names its trait, yet needs the trait in scope: treat calling a trait's
    // method from another part as mentioning the trait. Name-only, so it over-approximates;
    // those guessed edges are kept out of `cycle_deps`.
    for (tp, idxs) in members.iter().enumerate() {
        for &i in idxs {
            let it = &parsed.items[i];
            let Some(tn) = it.name.as_ref().filter(|_| !it.trait_members.is_empty()) else {
                continue;
            };
            for p in (0..parts).filter(|p| *p != tp) {
                if !call_mentions[p].is_disjoint(&it.trait_members) {
                    mentions[p].insert(tn.clone());
                }
            }
        }
    }
    let dep_map = |mentions: &[BTreeSet<String>]| {
        let mut deps: BTreeMap<(usize, usize), BTreeSet<String>> = BTreeMap::new();
        for (from, mentioned) in mentions.iter().enumerate() {
            for (to, names) in defined.iter().enumerate().filter(|(to, _)| *to != from) {
                let used: BTreeSet<String> = names.intersection(mentioned).cloned().collect();
                if !used.is_empty() {
                    deps.insert((from, to), used);
                }
            }
        }
        deps
    };
    let deps = dep_map(&mentions);
    let cycle_deps = dep_map(&hard_mentions);
    Ok(Plan {
        members,
        defined,
        mentions,
        member_mentions,
        descendant: BTreeSet::new(),
        deps,
        cycle_deps,
    })
}

/// Every word in the files of modules nested under `package`, read lazily and bounded.
fn descendant_words(model: &ArchModel, repo: &Path, package: &str) -> BTreeSet<String> {
    const MAX_FILE_BYTES: u64 = 2_000_000;
    let prefix = format!("{package}::");
    let mut words = BTreeSet::new();
    for pkg in model
        .packages
        .iter()
        .filter(|(k, _)| k.starts_with(&prefix))
    {
        for file in &pkg.1.files {
            let path = if file.is_absolute() {
                file.clone()
            } else {
                repo.join(file)
            };
            let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_FILE_BYTES);
            let Some(text) = small.then(|| std::fs::read_to_string(&path).ok()).flatten() else {
                continue;
            };
            words.extend(
                text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .filter(|w| !w.is_empty())
                    .map(str::to_string),
            );
        }
    }
    words
}

fn part_label(partition: &[PartitionGroup], idx: usize) -> String {
    partition
        .get(idx)
        .map_or_else(|| "the remainder".to_string(), |g| g.name.clone())
}

/// Mutual dependencies between parts: each is a cycle the split would create.
fn cycles(plan: &Plan, partition: &[PartitionGroup], package: &str) -> Vec<Vec<String>> {
    let key = |i: usize| match partition.get(i) {
        Some(g) => format!("{package}::{}", g.name),
        None => package.to_string(),
    };
    let mut graph = ImportGraph::default();
    graph.nodes.extend((0..=partition.len()).map(key));
    for (from, to) in plan.cycle_deps.keys() {
        graph.edges.push(ImportEdge {
            from: key(*from),
            to: key(*to),
            file: PathBuf::new(),
            line: 0,
        });
    }
    find_cycles(&graph)
}

fn read_module(repo: &Path, file: &Path) -> Result<Parsed, RefactorError> {
    let path = if file.is_absolute() {
        file.to_path_buf()
    } else {
        repo.join(file)
    };
    let source = std::fs::read_to_string(&path).map_err(|e| RefactorError {
        code: "io",
        message: format!("reading {}: {e}", path.display()),
    })?;
    parse(source)
}

/// What-if for a Rust module split. Never writes.
pub fn simulate(
    model: &ArchModel,
    package: &str,
    file: &Path,
    partition: &[PartitionGroup],
) -> SimulationResult {
    let infeasible = |blocker: String| SimulationResult {
        feasible: false,
        blocker,
        violations_resolved: 0,
        violations_introduced: 0,
        importers_affected: 0,
        importer_list: vec![],
        importer_list_truncated: false,
    };
    if let Some(why) = layout_error(file.strip_prefix(&model.repo_root).unwrap_or(file)) {
        return infeasible(why.to_string());
    }
    if let Some(why) = cfg_gate_error(
        &model.repo_root,
        file.strip_prefix(&model.repo_root).unwrap_or(file),
    ) {
        return infeasible(why);
    }
    let analyzed = read_module(&model.repo_root, file)
        .and_then(|p| analyze(&p, partition).map(|plan| (p, plan)));
    let (_, plan) = match analyzed {
        Ok(x) => x,
        Err(e) => return infeasible(e.message),
    };
    let found = cycles(&plan, partition, package);
    let importers: BTreeSet<String> = model
        .import_edges
        .iter()
        .filter(|e| e.to == package)
        .map(|e| e.from.clone())
        .collect();
    let blocker = if found.is_empty() {
        String::new()
    } else {
        describe_cycles(&plan, partition, found.len())
    };
    let (importer_list, importer_list_truncated) = {
        let mut v: Vec<String> = importers.iter().cloned().collect();
        let t = v.len() > crate::refactor_split::LIST_CAP;
        v.truncate(crate::refactor_split::LIST_CAP);
        (v, t)
    };
    SimulationResult {
        feasible: found.is_empty(),
        blocker,
        violations_resolved: 0,
        violations_introduced: found.len(),
        importers_affected: importers.len(),
        importer_list,
        importer_list_truncated,
    }
}

fn describe_cycles(plan: &Plan, partition: &[PartitionGroup], n: usize) -> String {
    let mut parts = vec![];
    for ((from, to), used) in &plan.cycle_deps {
        if from < to
            && let Some(back) = plan.cycle_deps.get(&(*to, *from))
        {
            parts.push(format!(
                "{} uses {:?} from {}, which uses {:?} back",
                part_label(partition, *from),
                used,
                part_label(partition, *to),
                back
            ));
        }
    }
    format!(
        "partition introduces {n} new module cycle(s): {}",
        parts.join("; ")
    )
}

/// The directory child modules of `file` live in.
fn child_dir(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or(Path::new(""));
    match file.file_stem().and_then(|s| s.to_str()) {
        Some("mod" | "lib" | "main") => parent.to_path_buf(),
        Some(stem) => parent.join(stem),
        None => parent.to_path_buf(),
    }
}

fn apply_insertions(src: &str, range: (usize, usize), ins: &[(usize, usize, String)]) -> String {
    let mut out = String::new();
    let mut at = range.0;
    let mut sorted: Vec<&(usize, usize, String)> = ins.iter().collect();
    sorted.sort_by_key(|(pos, _, _)| *pos);
    for (pos, del, text) in sorted {
        out.push_str(&src[at..*pos]);
        out.push_str(text);
        at = *pos + del;
    }
    out.push_str(&src[at..range.1]);
    out
}

/// Nearest `Cargo.toml` at or above `file`'s directory, repo-relative, for the verification step.
fn manifest_for(repo: &Path, file_rel: &Path) -> Option<PathBuf> {
    let mut dir = file_rel.parent();
    while let Some(d) = dir {
        let candidate = d.join("Cargo.toml");
        if repo.join(&candidate).is_file() {
            return Some(candidate);
        }
        dir = if d.as_os_str().is_empty() {
            None
        } else {
            d.parent()
        };
    }
    None
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub struct RustSplit {
    pub edits: Vec<PlannedEdit>,
    pub surface: Vec<String>,
    pub verification_steps: Vec<String>,
}

/// Builds the edits for splitting `package` (backed by `file`, repo-relative or absolute).
pub fn plan_edits(
    model: &ArchModel,
    repo: &Path,
    package: &str,
    file: &Path,
    partition: &[PartitionGroup],
) -> Result<RustSplit, RefactorError> {
    if let Some(why) = layout_error(file.strip_prefix(repo).unwrap_or(file)) {
        return fail("unsupported_module", why);
    }
    if let Some(why) = cfg_gate_error(repo, file.strip_prefix(repo).unwrap_or(file)) {
        return fail("unsupported_module", why);
    }
    let parsed = read_module(repo, file)?;
    let mut plan = analyze(&parsed, partition)?;
    plan.descendant = descendant_words(model, repo, package);
    let found = cycles(&plan, partition, package);
    if !found.is_empty() {
        return fail("infeasible", describe_cycles(&plan, partition, found.len()));
    }
    let rel = file.strip_prefix(repo).unwrap_or(file).to_path_buf();
    let rel = rel.strip_prefix("./").unwrap_or(&rel).to_path_buf();
    let src = parsed.source.as_str();
    let remainder = partition.len();
    let dir = child_dir(&rel);
    let mut edits = vec![];
    let mut surface = vec![];
    let mut cuts: Vec<(usize, usize)> = vec![];
    let mut reexports: Vec<(Vis, String, String)> = vec![];
    let mut mods = vec![];
    for (gi, g) in partition.iter().enumerate() {
        let dest = dir.join(format!("{}.rs", g.name));
        let dest_s = dest.to_string_lossy().to_string();
        if repo.join(&dest).exists() {
            return fail("dest_exists", format!("{dest_s} already exists"));
        }
        let mut header = String::new();
        let mut body = vec![];
        for &i in &plan.members[gi] {
            let it = &parsed.items[i];
            // A member is widened only when another part mentions its name.
            let others_mention = |name: &str| {
                plan.descendant.contains(name)
                    || (0..=remainder)
                        .filter(|p| *p != gi)
                        .any(|p| plan.mentions[p].contains(name))
            };
            let others_mention_member = |name: &str| {
                plan.descendant.contains(name)
                    || (0..=remainder)
                        .filter(|p| *p != gi)
                        .any(|p| plan.member_mentions[p].contains(name))
            };
            let mut ins: Vec<(usize, usize, String)> = it.rebase.clone();
            if let Some(name) = &it.name {
                let widen_top = it.vis == Vis::Private && others_mention(name);
                if widen_top {
                    ins.push((it.node_start, 0, "pub(super) ".to_string()));
                    surface.push(format!("`{name}` widened from private to pub(super)"));
                }
            }
            for (pos, member, text) in &it.widen {
                let used = if member == "*" {
                    others_mention(&it.owner)
                } else {
                    others_mention_member(member)
                };
                if used {
                    ins.push((*pos, 0, text.clone()));
                    surface.push(format!(
                        "member `{}.{member}` widened from private to pub(super)",
                        it.owner
                    ));
                }
            }
            body.push(apply_insertions(src, (it.start, it.end), &ins));
            cuts.push((it.start, it.end));
        }
        // Every parent `use` is copied: a trait imported only for its methods (`.context()`)
        // leaves no identifier to match, so unused ones are silenced instead of pruned.
        // A bare 2018-relative `use Item::*;` names a parent item; one level down it needs `super::`
        // unless this child defines the item itself.
        let own: BTreeSet<&str> = plan.members[gi]
            .iter()
            .filter_map(|&i| parsed.items[i].name.as_deref())
            .collect();
        let top_items: BTreeSet<&str> = parsed
            .items
            .iter()
            .filter_map(|it| it.name.as_deref())
            .collect();
        for u in &parsed.uses {
            let relative_item = u.first.as_deref().is_some_and(|f| {
                top_items.contains(f) && !own.contains(f) && !parsed.loose_defined.contains(f)
            });
            let text = if relative_item {
                format!("super::{}", u.text)
            } else {
                u.text.clone()
            };
            header.push_str(&format!("{}use {text};\n", u.attrs));
        }
        if !parsed.uses.is_empty() {
            header.insert_str(0, "#![allow(unused_imports)]\n");
        }
        for ((from, to), used) in &plan.deps {
            if *from != gi {
                continue;
            }
            let names: Vec<&String> = used.iter().collect();
            let path = if *to == remainder {
                "super".to_string()
            } else {
                format!("super::{}", partition[*to].name)
            };
            header.push_str(&format!(
                "use {path}::{{{}}};\n",
                names
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let mut content = header;
        if !content.is_empty() {
            content.push('\n');
        }
        content.push_str(&body.join("\n\n"));
        content.push('\n');
        edits.push(PlannedEdit {
            file: dest_s.clone(),
            kind: "write".into(),
            description: format!("move {:?} into module {}", g.symbols, g.name),
            content: Some(content),
            original: None,
        });
        mods.push(g.name.clone());
        let used_by_remainder = plan.deps.get(&(remainder, gi));
        for &i in &plan.members[gi] {
            let it = &parsed.items[i];
            let Some(name) = &it.name else { continue };
            let from_remainder = used_by_remainder.is_some_and(|u| u.contains(name))
                || plan.descendant.contains(name);
            if it.vis != Vis::Private || from_remainder {
                reexports.push((it.vis, g.name.clone(), name.clone()));
            }
        }
        surface.push(format!(
            "symbols {:?} move to module {package}::{}",
            g.symbols, g.name
        ));
    }
    let new_source = rebuild_remainder(src, &cuts, &mods, &reexports);
    let rel_s = rel.to_string_lossy().to_string();
    edits.push(PlannedEdit {
        file: rel_s.clone(),
        kind: "write".into(),
        description: format!(
            "keep the remainder of {rel_s}; declare and re-export the new modules"
        ),
        content: Some(new_source),
        original: Some(parsed.source.clone()),
    });
    let verification_steps = match manifest_for(repo, &rel) {
        Some(m) => vec![format!(
            "cargo check --quiet --all-targets --manifest-path {}",
            shell_quote(&m.to_string_lossy())
        )],
        None => vec![],
    };
    Ok(RustSplit {
        edits,
        surface,
        verification_steps,
    })
}

fn rebuild_remainder(
    src: &str,
    cuts: &[(usize, usize)],
    mods: &[String],
    reexports: &[(Vis, String, String)],
) -> String {
    let mut sorted = cuts.to_vec();
    sorted.sort_unstable();
    let mut out = String::new();
    let mut at = 0;
    for (start, end) in sorted {
        out.push_str(&src[at..start]);
        // Swallow the blank lines that separated the removed item from its neighbour.
        let mut e = end;
        while src[e..].starts_with('\n') {
            e += 1;
        }
        at = e;
    }
    out.push_str(&src[at..]);
    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push('\n');
    for m in mods {
        out.push_str(&format!("mod {m};\n"));
    }
    for m in mods {
        for (vis, prefix) in [
            (Vis::Private, ""),
            (Vis::Public, "pub "),
            (Vis::Crate, "pub(crate) "),
        ] {
            let names: Vec<&str> = reexports
                .iter()
                .filter(|(v, g, _)| *v == vis && g == m)
                .map(|(_, _, n)| n.as_str())
                .collect();
            match names.as_slice() {
                [] => {}
                [one] => out.push_str(&format!("{prefix}use self::{m}::{one};\n")),
                many => out.push_str(&format!(
                    "{prefix}use self::{m}::{{{}}};\n",
                    many.join(", ")
                )),
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "refactor_split_rust_tests.rs"]
mod tests;
