//! Public-API compatibility diff: extracts the externally visible symbols of a source file in
//! each supported language, compares the working-tree version to its merge-base version, and
//! classifies each difference as breaking or additive-but-review-needed. Tree-sitter plus
//! `git show` only; no compiler or build. Scope and limits: docs/api-compat-check.md.

mod base;
mod ecmascript;
mod go;
mod java;
mod kotlin;
mod promotion;
mod python;
mod rust;

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::checker::Language;

pub(crate) use base::{base_source, baseline_fingerprint};

/// Which declarations an extractor yields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// The externally visible API.
    Public,
    /// Every declaration, private ones included, to tell a promotion from a new symbol.
    All,
}

/// How risky a change to a public symbol is for its callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChangeKind {
    /// Existing callers or implementers can stop compiling or change behavior.
    Breaking,
    /// Existing callers still work, but the contract grew and needs explicit intent.
    Additive,
}

impl ChangeKind {
    fn label(self) -> &'static str {
        match self {
            ChangeKind::Breaking => "breaking",
            ChangeKind::Additive => "additive (review needed)",
        }
    }
}

/// One parameter of a public callable; `optional` covers defaults, variadics and `?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Param {
    pub text: String,
    pub optional: bool,
}

/// An externally visible declaration, reduced to what a compatibility diff needs.
#[derive(Debug, Clone)]
pub(crate) struct PublicSymbol {
    /// Identity across versions, e.g. `Server.Start` or `default`.
    pub key: String,
    /// Human noun for messages: `function`, `method`, `type`, `field`, ...
    pub kind: &'static str,
    /// Whitespace-normalized declaration header shown as before/after.
    pub signature: String,
    /// The signature without keyword modifiers, when they are not part of the contract: a
    /// modifier-only change then compares equal. `None` compares the whole signature.
    pub bare: Option<String>,
    pub params: Option<Vec<Param>>,
    pub ret: Option<String>,
    pub line: usize,
    /// Key of the owning type for members; a member of a brand-new type is never reported.
    pub parent: Option<String>,
    /// Dynamically typed languages: an annotation added to an unannotated return is no break.
    pub lenient_ret: bool,
    /// Kotlin: an omitted return/property type is inferred, so adding or dropping an explicit
    /// one is no change.
    pub infer_ret: bool,
    /// Property text up to the name, to tell "only the explicit type moved" from a real change.
    pub untyped: Option<String>,
    /// Classification when this member appears where the base had none (`None` = ignore).
    pub on_add: Option<ChangeKind>,
    /// JS/TS local binding, when the exported name differs (`export default x`, `a as b`).
    pub local: Option<String>,
}

impl PublicSymbol {
    pub(crate) fn new(key: String, kind: &'static str, signature: String, line: usize) -> Self {
        Self {
            key,
            kind,
            signature,
            bare: None,
            params: None,
            ret: None,
            line,
            parent: None,
            lenient_ret: false,
            infer_ret: false,
            untyped: None,
            on_add: None,
            local: None,
        }
    }

    pub(crate) fn callable(mut self, params: Vec<Param>, ret: Option<String>) -> Self {
        self.params = Some(params);
        self.ret = ret;
        self
    }

    pub(crate) fn bare(mut self, bare: String) -> Self {
        self.bare = Some(bare);
        self
    }

    /// Text compared across versions; `signature` stays the display form.
    fn comparable(&self) -> &str {
        self.bare.as_deref().unwrap_or(&self.signature)
    }

    pub(crate) fn lenient_ret(mut self) -> Self {
        self.lenient_ret = true;
        self
    }

    pub(crate) fn infer_ret(mut self) -> Self {
        self.infer_ret = true;
        self
    }

    pub(crate) fn untyped(mut self, text: String) -> Self {
        self.untyped = Some(text);
        self
    }

    pub(crate) fn member_of(mut self, parent: &str, on_add: Option<ChangeKind>) -> Self {
        self.parent = Some(parent.to_string());
        self.on_add = on_add;
        self
    }
}

/// A reportable difference between two versions of a file's public API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ApiChange {
    /// Key of the changed symbol; `removed` marks a disappearance (Go sibling-file move check).
    pub key: String,
    pub removed: bool,
    pub kind: ChangeKind,
    pub line: usize,
    pub summary: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Whether the API-compat check covers a language; the decision lives in `language_caps` (exhaustive
/// there), this adds the reason for each uncovered language.
pub(crate) fn supports(lang: Language) -> Result<(), &'static str> {
    if crate::language_caps::LanguageCapabilities::for_language(lang).api_compat {
        return Ok(());
    }
    match lang {
        Language::Bash => Err("shell scripts have no declared public API"),
        Language::Go
        | Language::Java
        | Language::Kotlin
        | Language::Rust
        | Language::Python
        | Language::JavaScript
        | Language::TypeScript
        | Language::Tsx => Err("the capability table marks this language uncovered"),
    }
}

/// Check name, language and file globs of every `api-compat-<lang>` checker: the single source
/// for both the checker registry and `default_checks()`, so a tag cannot drift from its name.
pub(crate) const CHECK_SPEC: [(&str, Language, &[&str]); 8] = [
    ("api-compat-go", Language::Go, &["**/*.go"]),
    ("api-compat-rust", Language::Rust, &["**/*.rs"]),
    ("api-compat-python", Language::Python, &["**/*.py"]),
    (
        "api-compat-javascript",
        Language::JavaScript,
        &["**/*.js", "**/*.mjs", "**/*.cjs", "**/*.jsx"],
    ),
    ("api-compat-typescript", Language::TypeScript, &["**/*.ts"]),
    ("api-compat-tsx", Language::Tsx, &["**/*.tsx"]),
    ("api-compat-java", Language::Java, &["**/*.java"]),
    ("api-compat-kotlin", Language::Kotlin, &["**/*.kt"]),
];

/// Languages that are supported (a checker exists) but not in `default_checks()`.
const OPT_IN_LANGUAGES: &[Language] = &[Language::Java, Language::Kotlin];

pub(crate) fn opt_in_languages() -> &'static [Language] {
    OPT_IN_LANGUAGES
}

/// Whether `api-compat-<lang>` is registered in `default_checks()`; supported-but-opt-in
/// languages are reachable by name only.
#[cfg(test)]
pub(crate) fn default_registered(lang: Language) -> bool {
    default_registered_with(lang, OPT_IN_LANGUAGES)
}

pub(crate) fn default_registered_with(lang: Language, opt_in: &[Language]) -> bool {
    supports(lang).is_ok() && !opt_in.contains(&lang)
}

/// Symbols of `source` parsed as `lang`; empty for an unsupported language.
pub(crate) fn extract_symbols(
    lang: Language,
    root: Node,
    source: &str,
    scope: Scope,
) -> Vec<PublicSymbol> {
    match lang {
        Language::Go => go::extract(root, source, scope),
        Language::Rust => rust::extract(root, source, scope),
        Language::Python => python::extract(root, source, scope),
        Language::JavaScript => ecmascript::extract(root, source, false, scope),
        Language::TypeScript | Language::Tsx => ecmascript::extract(root, source, true, scope),
        Language::Java => java::extract(root, source, scope),
        Language::Kotlin => kotlin::extract(root, source, scope),
        Language::Bash => Vec::new(),
    }
}

/// One side of a comparison: a parsed file.
#[derive(Clone, Copy)]
pub(crate) struct Version<'a> {
    pub root: Node<'a>,
    pub source: &'a str,
}

/// A parse error in Java or Kotlin makes the grammar drop or re-parent later declarations, so a
/// diff against it would report them as removed; no verdict is better than a false `breaking`.
/// Java has no well-formed code the grammar rejects, so any error counts. Kotlin wraps some
/// well-formed one-line class bodies in an ERROR node whose children are still the declarations
/// (see `kotlin::members`), so only a top-level error or one inside a body or initializer counts.
fn jvm_tree_is_partial(lang: Language, root: Node) -> bool {
    match lang {
        Language::Java => root.has_error(),
        Language::Kotlin => {
            named_children(root).iter().any(|n| n.is_error()) || error_inside_body(root, false)
        }
        _ => false,
    }
}

fn error_inside_body(node: Node, in_body: bool) -> bool {
    if !node.has_error() {
        return false;
    }
    if in_body && node.is_error() {
        return true;
    }
    let in_body = in_body || matches!(node.kind(), "function_body" | "property_declaration");
    named_children(node)
        .into_iter()
        .any(|c| error_inside_body(c, in_body))
}

/// Every reportable change from `base` to `head`. `siblings` yields the keys declared in the
/// other files of a Go package; it is only called when there is a removal or a promotion.
pub(crate) fn compare(
    lang: Language,
    base: Version,
    head: Version,
    siblings: impl FnOnce() -> HashSet<String>,
) -> Vec<ApiChange> {
    if jvm_tree_is_partial(lang, base.root) || jvm_tree_is_partial(lang, head.root) {
        return Vec::new();
    }
    let public = |v: Version| extract_symbols(lang, v.root, v.source, Scope::Public);
    let (base_public, head_public) = (public(base), public(head));
    let mut changes = diff_symbols(&base_public, &head_public);

    let inventory = promotion::base_is_reliable(lang, base.root, base.source).then(|| {
        let all = |v: Version| extract_symbols(lang, v.root, v.source, Scope::All);
        let mut known = base_public.clone();
        if matches!(
            lang,
            Language::JavaScript | Language::TypeScript | Language::Tsx
        ) {
            let ts = lang != Language::JavaScript;
            known.extend(ecmascript::default_export_members(
                base.root,
                base.source,
                ts,
            ));
        }
        (known, all(base), all(head))
    });
    let promote = |moved: &HashSet<String>| match &inventory {
        Some((known, base_all, head_all)) => {
            promotion::promotions(lang, known, base_all, &head_public, head_all, moved)
        }
        None => Vec::new(),
    };
    let mut promoted = promote(&HashSet::new());
    // Siblings only ever suppress a finding, so parse the package only when there is one.
    if lang == Language::Go && (!promoted.is_empty() || changes.iter().any(|c| c.removed)) {
        let moved = siblings();
        changes.retain(|c| !(c.removed && moved.contains(&c.key)));
        promoted = promote(&moved);
    }
    promotion::merge(&mut changes, promoted);
    changes
}

pub(crate) const REMEDIATION_BREAKING: &str = "preserve the public contract, keep a deprecated alias or compatible shim, or document and version the intentional break";
pub(crate) const REMEDIATION_ADDITIVE: &str = "keep the original signature and move specialized behavior behind a private helper, or document the intentional API change";

/// Differences between `base` and `head` public symbols. New top-level symbols are not reported.
pub(crate) fn diff_symbols(base: &[PublicSymbol], head: &[PublicSymbol]) -> Vec<ApiChange> {
    let group = |syms: &[PublicSymbol]| -> HashMap<String, Vec<usize>> {
        let mut map: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, s) in syms.iter().enumerate() {
            map.entry(s.key.clone()).or_default().push(i);
        }
        map
    };
    let (base_g, head_g) = (group(base), group(head));
    let added: Vec<&PublicSymbol> = head
        .iter()
        .filter(|s| !base_g.contains_key(&s.key))
        .collect();
    let shapes = shape_index(&added);
    let mut changes = Vec::new();
    for old in base {
        let heads = head_g.get(&old.key);
        let Some(heads) = heads else {
            // A removed type already reports; do not repeat it per member.
            let owner_gone = old
                .parent
                .as_deref()
                .is_some_and(|p| !head_g.contains_key(p));
            if !owner_gone {
                changes.push(removed_change(old, &shapes));
            }
            continue;
        };
        if base_g[&old.key].len() == 1 && heads.len() == 1 {
            changes.extend(changed_signature(old, &head[heads[0]]));
        } else if !heads
            .iter()
            .any(|&i| head[i].comparable() == old.comparable())
        {
            // Overloads, `cfg` variants or per-type impls share a key: pairing them is
            // meaningless, so only a declaration that vanished is a change.
            changes.push(ApiChange {
                key: old.key.clone(),
                removed: false,
                kind: ChangeKind::Breaking,
                line: head[heads[0]].line,
                summary: format!(
                    "{} `{}` has several declarations and one was changed or removed",
                    old.kind, old.key
                ),
                before: Some(old.signature.clone()),
                after: None,
            });
        }
    }
    for new in added {
        let Some(kind) = new.on_add else { continue };
        let parent_is_old = new
            .parent
            .as_deref()
            .is_some_and(|p| base_g.contains_key(p));
        if parent_is_old {
            changes.push(ApiChange {
                key: new.key.clone(),
                removed: false,
                kind,
                line: new.line,
                summary: format!(
                    "{} `{}` added to an existing public type",
                    new.kind, new.key
                ),
                before: None,
                after: Some(new.signature.clone()),
            });
        }
    }
    changes
}

/// Newly added callables by (kind, owner, parameters, return), for the rename hint in O(1).
fn shape_index<'a>(added: &[&'a PublicSymbol]) -> HashMap<String, &'a PublicSymbol> {
    let mut map = HashMap::new();
    for n in added {
        if let Some(k) = shape_key(n) {
            map.entry(k).or_insert(*n);
        }
    }
    map
}

fn shape_key(s: &PublicSymbol) -> Option<String> {
    let params = s.params.as_ref().filter(|p| !p.is_empty())?;
    Some(format!("{}|{:?}|{params:?}|{:?}", s.kind, s.parent, s.ret))
}

fn removed_change(old: &PublicSymbol, shapes: &HashMap<String, &PublicSymbol>) -> ApiChange {
    let rename = shape_key(old).and_then(|k| shapes.get(&k));
    let summary = match rename {
        Some(n) => format!(
            "{} `{}` is gone, likely renamed to `{}` (or no longer public)",
            old.kind, old.key, n.key
        ),
        None => format!(
            "{} `{}` was removed or is no longer public",
            old.kind, old.key
        ),
    };
    ApiChange {
        key: old.key.clone(),
        removed: true,
        kind: ChangeKind::Breaking,
        line: 1,
        summary,
        before: Some(old.signature.clone()),
        after: None,
    }
}

fn changed_signature(old: &PublicSymbol, new: &PublicSymbol) -> Option<ApiChange> {
    if old.comparable() == new.comparable() {
        return None;
    }
    // A const turned into a re-export (or back) keeps the name importable.
    let value_like = |k: &str| matches!(k, "constant" | "re-export");
    if old.kind != new.kind && value_like(old.kind) && value_like(new.kind) {
        return None;
    }
    let only_explicit_type_moved = old.untyped.is_some()
        && old.untyped == new.untyped
        && old.ret.is_none() != new.ret.is_none();
    if only_explicit_type_moved {
        return None;
    }
    let (kind, summary) = match (&old.params, &new.params) {
        (Some(op), Some(np)) => classify_callable(old, new, op, np)?,
        _ => (
            ChangeKind::Breaking,
            format!("{} `{}` declaration changed", old.kind, old.key),
        ),
    };
    Some(ApiChange {
        key: new.key.clone(),
        removed: false,
        kind,
        line: new.line,
        summary,
        before: Some(old.signature.clone()),
        after: Some(new.signature.clone()),
    })
}

/// `new` is `old` made optional: same text once `?` and a default value are dropped.
fn loosened(old: &Param, new: &Param) -> bool {
    let bare = |p: &Param| {
        let t = p.text.replace('?', "");
        t.split('=').next().unwrap_or(&t).trim().to_string()
    };
    new.optional && !old.optional && bare(old) == bare(new)
}

fn classify_callable(
    old: &PublicSymbol,
    new: &PublicSymbol,
    op: &[Param],
    np: &[Param],
) -> Option<(ChangeKind, String)> {
    let name = &old.key;
    let ret_same = old.ret == new.ret
        || (old.lenient_ret && old.ret.is_none())
        || (old.infer_ret && old.ret.is_none())
        || (new.infer_ret && new.ret.is_none());
    if op == np && ret_same {
        return None; // cosmetic: binding modes, whitespace, destructured names
    }
    let prefix_kept = np.len() > op.len() && np[..op.len()] == *op;
    if prefix_kept && ret_same && np[op.len()..].iter().all(|p| p.optional) {
        return Some((
            ChangeKind::Additive,
            format!("{} `{name}` gained an optional parameter", old.kind),
        ));
    }
    if op.len() == np.len() && ret_same && op.iter().zip(np).all(|(o, n)| o == n || loosened(o, n))
    {
        return Some((
            ChangeKind::Additive,
            format!("{} `{name}` made a parameter optional", old.kind),
        ));
    }
    let what = if op == np {
        "return type changed"
    } else if prefix_kept && ret_same {
        "gained a required parameter"
    } else if np.len() < op.len() && op[..np.len()] == *np {
        "lost a parameter"
    } else {
        "parameters changed"
    };
    Some((
        ChangeKind::Breaking,
        format!("{} `{name}` {what}", old.kind),
    ))
}

/// One-line report for a change; single-line because findings render as `file:line: message`.
pub(crate) fn format_finding(check: &str, change: &ApiChange) -> String {
    let mut msg = format!("[{check}] {}: {}", change.kind.label(), change.summary);
    if let Some(before) = &change.before {
        msg.push_str(&format!(" | before: `{}`", normalize(before)));
    }
    if let Some(after) = &change.after {
        msg.push_str(&format!(" | after: `{}`", normalize(after)));
    }
    let remedy = match change.kind {
        ChangeKind::Breaking => REMEDIATION_BREAKING,
        ChangeKind::Additive => REMEDIATION_ADDITIVE,
    };
    msg.push_str(&format!(
        " | A public API change needs explicit compatibility intent: {remedy}."
    ));
    msg
}

// ---- shared tree-sitter helpers -------------------------------------------------------

pub(crate) fn text<'a>(node: Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// `node`'s text with every comment inside it removed and whitespace collapsed, so a comment
/// edit inside a multi-line declaration is not a signature change.
pub(crate) fn clean(node: Node, source: &str) -> String {
    clean_range(node, node.end_byte(), source)
}

fn clean_range(node: Node, end: usize, source: &str) -> String {
    clean_between(node, node.start_byte(), end, source)
}

/// `source[start..end]` inside `node` with its comments removed and whitespace collapsed.
pub(crate) fn clean_between(node: Node, start: usize, end: usize, source: &str) -> String {
    let mut spans = Vec::new();
    crate::tree_walk::walk_preorder(node, &mut |n| {
        let is_comment = n.kind().contains("comment");
        if is_comment {
            spans.push((n.start_byte(), n.end_byte()));
        }
        !is_comment
    });
    let mut out = String::new();
    let mut at = start;
    for (from, stop) in spans.into_iter().filter(|(s, e)| *s < end && *e > start) {
        out.push_str(source.get(at..from.max(at)).unwrap_or(""));
        at = stop.min(end).max(at);
    }
    out.push_str(source.get(at..end).unwrap_or(""));
    normalize(&out)
}

/// The `modifiers` child of a Java or Kotlin declaration.
pub(crate) fn modifiers_node(node: Node) -> Option<Node> {
    named_children(node)
        .into_iter()
        .find(|c| c.kind() == "modifiers")
}

/// The text of a node's `name` field.
pub(crate) fn name_of<'a>(node: Node, src: &'a str) -> Option<&'a str> {
    node.child_by_field_name("name").map(|n| text(n, src))
}

/// Replaces each declared type-parameter name by its position, so renaming `T` to `U` is not a
/// change callers can see. Whole identifiers only.
pub(crate) fn canonical_generics(text: &str, names: &[String]) -> String {
    if names.is_empty() {
        return text.to_string();
    }
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(is_ident) {
        out.push_str(&rest[..start]);
        let word_len = rest[start..]
            .find(|c: char| !is_ident(c))
            .unwrap_or(rest.len() - start);
        let word = &rest[start..start + word_len];
        match names.iter().position(|n| n == word) {
            Some(i) => out.push_str(&format!("#{i}")),
            None => out.push_str(word),
        }
        rest = &rest[start + word_len..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalized source text from the start of `node` up to the start of its `stop` field
/// (the whole node when it has none), without a trailing `;` or `:`.
pub(crate) fn header(node: Node, source: &str, stop: &str) -> String {
    let end = node
        .child_by_field_name(stop)
        .map_or(node.end_byte(), |n| n.start_byte());
    clean_range(node, end, source)
        .trim_end_matches([';', ':', '{', '=', ' '])
        .to_string()
}

pub(crate) fn line_of(node: Node) -> usize {
    node.start_position().row + 1
}

pub(crate) fn named_children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|c| !c.kind().contains("comment"))
        .collect()
}

#[cfg(test)]
mod jvm_tests;
#[cfg(test)]
mod tests;
