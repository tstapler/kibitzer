//! Private-to-public promotions: a declaration hidden at the merge base that is part of the
//! public API now. A name that did not exist at all is a new symbol and is not reported.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::{ApiChange, ChangeKind, PublicSymbol, ecmascript, python};
use crate::checker::Language;

const DEFAULT_EXPORT: &str = "default export";

/// False when part of the base API is invisible to the extractor (CommonJS, a runtime-built
/// `__all__`), so "was not public" cannot be trusted.
pub(super) fn base_is_reliable(lang: Language, root: Node, source: &str) -> bool {
    match lang {
        Language::JavaScript | Language::TypeScript | Language::Tsx => {
            !ecmascript::has_commonjs_exports(root, source)
        }
        Language::Python => !python::dunder_all_is_partial(root, source),
        _ => true,
    }
}

/// Symbols keyed by the name they are declared under, so `default.x` and `Foo.x` compare equal.
struct Named<'a> {
    symbol: &'a PublicSymbol,
    id: String,
}

fn named(symbols: &[PublicSymbol]) -> Vec<Named<'_>> {
    let owners: HashMap<&str, &str> = symbols
        .iter()
        .filter_map(|s| Some((s.key.as_str(), s.local.as_deref()?)))
        .collect();
    symbols
        .iter()
        .map(|symbol| {
            let renamed_owner = symbol.parent.as_deref().and_then(|p| {
                let member = symbol.key.strip_prefix(p)?;
                Some(format!("{}{member}", owners.get(p)?))
            });
            let id = renamed_owner
                .or_else(|| symbol.local.clone())
                .unwrap_or_else(|| symbol.key.clone());
            Named { symbol, id }
        })
        .collect()
}

/// `(owner including its separator, leaf)` of a key such as `a::b::c` or `T.x`.
fn split(id: &str) -> (&str, &str) {
    let at = id
        .rfind("::")
        .map(|i| i + 2)
        .max(id.rfind('.').map(|i| i + 1))
        .unwrap_or(0);
    id.split_at(at)
}

/// A leaf name with the language's private-marking convention removed.
fn fold(lang: Language, leaf: &str) -> String {
    match lang {
        Language::Go => leaf.to_lowercase(),
        Language::Rust => leaf.to_string(),
        Language::Python if leaf.starts_with("__") && leaf.ends_with("__") => leaf.to_string(),
        _ => {
            let (stat, name) = leaf
                .strip_prefix("static ")
                .map_or(("", leaf), |n| ("static ", n));
            format!("{stat}{}", name.trim_start_matches(['_', '#']))
        }
    }
}

/// Lookups are indexed: a file can promote tens of thousands of names at once.
struct Matcher<'n, 'a> {
    lang: Language,
    base_ids: HashSet<(&'n str, &'a str)>,
    /// Base ids and exported keys, whatever their kind.
    base_names: HashSet<&'n str>,
    base_public_ids: HashSet<&'n str>,
    head_public_ids: HashSet<&'n str>,
    /// Hidden base declarations by owner and folded leaf.
    hidden: HashMap<(&'n str, String), Vec<&'n Named<'a>>>,
    /// Every name still declared, so a kept private original is not read as renamed.
    declared_now: HashSet<String>,
}

impl<'n, 'a> Matcher<'n, 'a> {
    fn new(lang: Language, base_public: &'n [Named<'a>], head_public: &'n [Named<'a>]) -> Self {
        let ids = |s: &'n [Named<'a>]| s.iter().map(|n| n.id.as_str()).collect::<HashSet<_>>();
        let base_public_ids = ids(base_public);
        let mut base_names = base_public_ids.clone();
        base_names.extend(base_public.iter().map(|n| n.symbol.key.as_str()));
        Matcher {
            lang,
            base_ids: base_public
                .iter()
                .map(|n| (n.id.as_str(), n.symbol.kind))
                .collect(),
            base_names,
            base_public_ids,
            head_public_ids: ids(head_public),
            hidden: HashMap::new(),
            declared_now: HashSet::new(),
        }
    }

    fn public_at_base(&self, head: &Named) -> bool {
        if matches!(
            self.lang,
            Language::JavaScript | Language::TypeScript | Language::Tsx
        ) {
            // Exported under any name or kind counts: `export default x` is `x` exported.
            self.base_names.contains(head.id.as_str())
        } else {
            self.base_ids
                .contains(&(head.id.as_str(), head.symbol.kind))
        }
    }

    fn hide(&mut self, declaration: &'n Named<'a>) {
        let (owner, leaf) = split(&declaration.id);
        self.hidden
            .entry((owner, fold(self.lang, leaf)))
            .or_default()
            .push(declaration);
    }

    /// The hidden base declaration `head` was promoted from.
    fn source_of(&self, head: &Named) -> Option<&'n Named<'a>> {
        let (owner, leaf) = split(&head.id);
        let kind = head.symbol.kind;
        let mut first_lower = leaf.to_string();
        if let Some(c) = first_lower.get_mut(0..1) {
            c.make_ascii_lowercase();
        }
        let mut fallback = None;
        for h in self.hidden.get(&(owner, fold(self.lang, leaf)))? {
            let h_leaf = split(&h.id).1;
            let matches = (h.symbol.kind == kind || kind == DEFAULT_EXPORT)
                && (h_leaf == leaf || !self.declared_now.contains(&h.id));
            if !matches {
                continue;
            }
            if h_leaf == first_lower {
                return Some(h);
            }
            fallback.get_or_insert(*h);
        }
        fallback
    }

    /// Whether an enclosing type or module is itself newly public, which already says it all.
    fn owner_newly_public(&self, id: &str) -> bool {
        let (mut owner, _) = split(id);
        while !owner.is_empty() {
            let name = owner.trim_end_matches([':', '.']);
            if self.head_public_ids.contains(name) && !self.base_public_ids.contains(name) {
                return true;
            }
            owner = split(name).0;
        }
        false
    }
}

fn change(
    lang: Language,
    from: &PublicSymbol,
    from_id: &str,
    to: &PublicSymbol,
    to_id: &str,
) -> ApiChange {
    // Java package-private and Kotlin internal/protected are hidden but not private.
    let was = if matches!(lang, Language::Java | Language::Kotlin) {
        "not public"
    } else {
        "private"
    };
    let renamed = if from_id == to_id {
        String::new()
    } else {
        format!(" as `{to_id}`")
    };
    ApiChange {
        key: to.key.clone(),
        removed: false,
        kind: ChangeKind::Additive,
        line: to.line,
        summary: format!(
            "{} `{from_id}` was {was} and is now public{renamed}",
            from.kind
        ),
        before: Some(from.signature.clone()),
        after: Some(to.signature.clone()),
    }
}

/// One change per head symbol that was declared, but not public, at the base.
pub(super) fn promotions(
    lang: Language,
    base_public: &[PublicSymbol],
    base_all: &[PublicSymbol],
    head_public: &[PublicSymbol],
    head_all: &[PublicSymbol],
    sibling_keys: &HashSet<String>,
) -> Vec<ApiChange> {
    let (base_public, base_all) = (named(base_public), named(base_all));
    let head_public = named(head_public);
    let mut matcher = Matcher::new(lang, &base_public, &head_public);
    matcher.declared_now = named(head_all).into_iter().map(|n| n.id).collect();
    matcher.declared_now.extend(sibling_keys.iter().cloned());
    for declaration in &base_all {
        if !matcher.public_at_base(declaration) {
            matcher.hide(declaration);
        }
    }
    let mut seen = HashSet::new();
    head_public
        .iter()
        .filter(|h| !matcher.public_at_base(h) && !matcher.owner_newly_public(&h.id))
        .filter_map(|h| {
            let from = matcher.source_of(h)?;
            seen.insert(h.symbol.key.clone())
                .then(|| change(lang, from.symbol, &from.id, h.symbol, &h.id))
        })
        .collect()
}

/// Adds `promoted` to `changes`, keeping one finding per symbol.
pub(super) fn merge(changes: &mut Vec<ApiChange>, promoted: Vec<ApiChange>) {
    let default_changed = changes
        .iter()
        .any(|c| c.key == "default" && c.before.is_some());
    // A changed default export already reports as breaking.
    let promoted: Vec<ApiChange> = promoted
        .into_iter()
        .filter(|p| !(default_changed && p.key == "default"))
        .collect();
    // A promotion supersedes "added to an existing public type".
    let keys: HashSet<&str> = promoted.iter().map(|p| p.key.as_str()).collect();
    changes.retain(|c| c.before.is_some() || c.removed || !keys.contains(c.key.as_str()));
    changes.extend(promoted);
}
