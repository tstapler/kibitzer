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
    /// Used only by the Rust spec; Go has no find/position call shape.
    pub find_methods: &'static [&'static str],
    /// Methods a fetched value passes through unchanged (`.unwrap()`, `.iter()`).
    /// Used only by the Rust spec (`SnakeSegments` and `non_fetch` are likewise Rust-only).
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

#[cfg(test)]
mod tests {
    use super::*;

    const CAMEL: BulkFetchSpec = BulkFetchSpec {
        prefixes: &["List"],
        name_style: NameStyle::CamelBoundary,
        loop_kinds: &["loop_a"],
        exit_kinds: &["exit_a"],
        find_methods: &[],
        passthrough_methods: &[],
    };

    const SNAKE: BulkFetchSpec = BulkFetchSpec {
        prefixes: &["list", "load_all"],
        name_style: NameStyle::SnakeSegments {
            non_fetch: &["to", "dir", "dirs"],
        },
        loop_kinds: &["loop_a"],
        exit_kinds: &["return_expression", "break_expression"],
        find_methods: &["find"],
        passthrough_methods: &["expect", "context"],
    };

    #[test]
    fn camel_boundary_matches_exact_prefix_and_uppercase_continuation() {
        assert!(CAMEL.is_bulk_name("List"));
        assert!(CAMEL.is_bulk_name("ListUsers"));
        assert!(!CAMEL.is_bulk_name("Listen"));
        assert!(!CAMEL.is_bulk_name("List_users"));
    }

    #[test]
    fn snake_segments_match_prefix_and_reject_non_fetch_segments() {
        assert!(SNAKE.is_bulk_name("list"));
        assert!(SNAKE.is_bulk_name("list_users"));
        assert!(SNAKE.is_bulk_name("load_all_users"));
        assert!(!SNAKE.is_bulk_name("listing"));
        assert!(!SNAKE.is_bulk_name("list_to_vec"));
        assert!(!SNAKE.is_bulk_name("list_dir"));
        assert!(!SNAKE.is_bulk_name("list_dirs"));
    }

    #[test]
    fn kind_and_method_lookups_use_the_spec_lists() {
        assert!(SNAKE.is_loop_kind("loop_a"));
        assert!(!SNAKE.is_loop_kind("other"));
        assert!(SNAKE.is_exit_kind("break_expression"));
        assert!(SNAKE.is_exit_kind("return_expression"));
        assert!(!SNAKE.is_exit_kind("continue_expression"));
        assert!(SNAKE.is_find_method("find"));
        assert!(!SNAKE.is_find_method("position"));
        assert!(SNAKE.is_passthrough_method("expect"));
        assert!(SNAKE.is_passthrough_method("context"));
        assert!(!SNAKE.is_passthrough_method("unwrap"));
    }
}
