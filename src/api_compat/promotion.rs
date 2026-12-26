//! Private-to-public promotions: a declaration hidden at the merge base that is part of the
//! public API now. A name that did not exist at all is a new symbol and is not reported.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::{ApiChange, ChangeKind, PublicSymbol, python, text};
use crate::checker::Language;

const DEFAULT_EXPORT: &str = "default export";

/// False when part of the base API is invisible to the extractor (CommonJS, a runtime-built
/// `__all__`), so "was not public" cannot be trusted.
pub(super) fn base_is_reliable(lang: Language, root: Node, source: &str) -> bool {
    match lang {
        Language::JavaScript | Language::TypeScript | Language::Tsx => {
            let program = text(root, source);
            !["module.exports", "exports.", "export ="]
                .iter()
                .any(|m| program.contains(m))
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

struct Matcher<'a> {
    lang: Language,
    base_public: Vec<Named<'a>>,
    head_public: Vec<Named<'a>>,
    hidden: Vec<Named<'a>>,
    /// Every name still declared, so a kept private original is not read as renamed.
    declared_now: HashSet<String>,
}

impl<'a> Matcher<'a> {
    fn public_at_base(&self, head: &Named) -> bool {
        let ecmascript = matches!(
            self.lang,
            Language::JavaScript | Language::TypeScript | Language::Tsx
        );
        self.base_public.iter().any(|b| {
            if ecmascript {
                // Exported under any name or kind counts: `export default x` is `x` exported.
                b.id == head.id || b.symbol.key == head.id
            } else {
                b.id == head.id && b.symbol.kind == head.symbol.kind
            }
        })
    }

    /// The hidden base declaration `head` was promoted from.
    fn source_of(&self, head: &Named) -> Option<&Named<'a>> {
        let (owner, leaf) = split(&head.id);
        let kind = head.symbol.kind;
        let candidates: Vec<&Named> = self
            .hidden
            .iter()
            .filter(|h| {
                let (h_owner, h_leaf) = split(&h.id);
                h_owner == owner
                    && (h.symbol.kind == kind || kind == DEFAULT_EXPORT)
                    && (h_leaf == leaf
                        || (fold(self.lang, h_leaf) == fold(self.lang, leaf)
                            && !self.declared_now.contains(&h.id)))
            })
            .collect();
        let mut first_lower = leaf.to_string();
        if let Some(c) = first_lower.get_mut(0..1) {
            c.make_ascii_lowercase();
        }
        candidates
            .iter()
            .find(|h| split(&h.id).1 == first_lower)
            .or_else(|| candidates.first())
            .copied()
    }

    /// Whether an enclosing type or module is itself newly public, which already says it all.
    fn owner_newly_public(&self, id: &str) -> bool {
        let (mut owner, _) = split(id);
        while !owner.is_empty() {
            let name = owner.trim_end_matches([':', '.']);
            let is = |n: &Named| n.id == name;
            if self.head_public.iter().any(is) && !self.base_public.iter().any(is) {
                return true;
            }
            owner = split(name).0;
        }
        false
    }
}

fn change(from: &PublicSymbol, from_id: &str, to: &PublicSymbol, to_id: &str) -> ApiChange {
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
            "{} `{from_id}` was private and is now public{renamed}",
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
    let mut declared_now: HashSet<String> = named(head_all).into_iter().map(|n| n.id).collect();
    declared_now.extend(sibling_keys.iter().cloned());
    let mut matcher = Matcher {
        lang,
        base_public: named(base_public),
        head_public: named(head_public),
        hidden: Vec::new(),
        declared_now,
    };
    matcher.hidden = named(base_all)
        .into_iter()
        .filter(|n| !matcher.public_at_base(n))
        .collect();
    let mut seen = HashSet::new();
    matcher
        .head_public
        .iter()
        .filter(|h| !matcher.public_at_base(h) && !matcher.owner_newly_public(&h.id))
        .filter_map(|h| {
            let from = matcher.source_of(h)?;
            seen.insert(h.symbol.key.clone())
                .then(|| change(from.symbol, &from.id, h.symbol, &h.id))
        })
        .collect()
}

/// Adds `promoted` to `changes`, keeping one finding per symbol.
pub(super) fn merge(changes: &mut Vec<ApiChange>, promoted: Vec<ApiChange>) {
    for p in promoted {
        // A changed default export already reports as breaking.
        if p.key == "default" && changes.iter().any(|c| c.key == p.key && c.before.is_some()) {
            continue;
        }
        // Supersedes "added to an existing public type".
        changes.retain(|c| c.key != p.key || c.before.is_some() || c.removed);
        changes.push(p);
    }
}
