//! Shared vocabulary for the `*bulk-fetch-linear-scan*` checks: which call names count as a
//! bulk fetch, and which node kinds and method names make up the linear-scan shape. Each
//! language supplies one `const BulkFetchSpec`; the AST walks stay per-language.

/// How a language spells the boundary between a fetch prefix and the rest of the name.
pub(super) enum NameStyle {
    /// `ListUsers`: the prefix is followed by an uppercase letter (or ends the name).
    CamelBoundary,
    /// `list_users`: the prefix ends the name or is followed by `_`, and no later `_` segment
    /// is in `non_fetch` (`list_to_vec`, `list_dir` convert or enumerate, not fetch).
    SnakeSegments { non_fetch: &'static [&'static str] },
}

pub(super) struct BulkFetchSpec {
    pub prefixes: &'static [&'static str],
    pub name_style: NameStyle,
    /// Node kinds of a `for`/`range` loop over a fetched collection.
    pub loop_kinds: &'static [&'static str],
    /// Node kinds that end the scan on a match inside the loop.
    pub exit_kinds: &'static [&'static str],
    /// Method names of a search call over the collection (`xs.iter().find(..)`).
    pub find_methods: &'static [&'static str],
    /// Methods a fetched value passes through unchanged (`.unwrap()`, `.iter()`).
    pub passthrough_methods: &'static [&'static str],
}

impl BulkFetchSpec {
    pub(super) fn is_bulk_name(&self, name: &str) -> bool {
        self.prefixes.iter().any(|&prefix| match &self.name_style {
            NameStyle::CamelBoundary => {
                name == prefix
                    || (name.len() > prefix.len()
                        && name.starts_with(prefix)
                        && name.as_bytes()[prefix.len()].is_ascii_uppercase())
            }
            NameStyle::SnakeSegments { non_fetch } => {
                name.strip_prefix(prefix).is_some_and(|rest| {
                    rest.is_empty()
                        || rest
                            .strip_prefix('_')
                            .is_some_and(|r| !r.split('_').any(|seg| non_fetch.contains(&seg)))
                })
            }
        })
    }

    pub(super) fn is_loop_kind(&self, kind: &str) -> bool {
        self.loop_kinds.contains(&kind)
    }

    pub(super) fn is_exit_kind(&self, kind: &str) -> bool {
        self.exit_kinds.contains(&kind)
    }

    pub(super) fn is_find_method(&self, name: &str) -> bool {
        self.find_methods.contains(&name)
    }

    pub(super) fn is_passthrough_method(&self, name: &str) -> bool {
        self.passthrough_methods.contains(&name)
    }
}
