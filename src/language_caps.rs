//! Per-language extractor capability table: the one place that says which datum each
//! extractor emits for a language. Exhaustive `match`, so a new `Language` variant fails to
//! compile until its row is decided. Plain `bool` fields keep the table data-like, so it can
//! later be serialised or described by a rule language.

use crate::checker::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LanguageCapabilities {
    /// Architecture-model symbols (Bash has empty kinds).
    pub symbols: bool,
    /// `extract_params` yields parameters.
    pub params: bool,
    /// Struct field types (`extract_struct_field_types_for_file`).
    pub struct_field_types: bool,
    /// Field-access sites (`field_access_supports`).
    pub field_accesses: bool,
    /// Call sites feeding `call_graph_supports` consumers; Rust is excluded on purpose.
    pub call_graph: bool,
    /// Call edges kept in the model: `call_graph` plus Rust, Python, Java and Kotlin, whose
    /// edges no default consumer reads yet.
    pub call_edges: bool,
    /// Type relations (`type_relation_supports`).
    pub type_relations: bool,
    /// Import graph (`has_import_graph`).
    pub import_graph: bool,
    /// `api_compat::supports` is `Ok`.
    pub api_compat: bool,
    /// `test-no-assertion` is registered for the language.
    pub test_no_assertion: bool,
    /// `SymbolNode::is_constant_return` is computed (`remove-subclass` input).
    pub constant_returns: bool,
}

const NONE: LanguageCapabilities = LanguageCapabilities {
    symbols: false,
    params: false,
    struct_field_types: false,
    field_accesses: false,
    call_graph: false,
    call_edges: false,
    type_relations: false,
    import_graph: false,
    api_compat: false,
    test_no_assertion: false,
    constant_returns: false,
};

/// True when `file`'s extension maps to a language whose field accesses are recorded.
pub(crate) fn path_has_field_accesses(file: &std::path::Path) -> bool {
    file.extension()
        .and_then(|e| e.to_str())
        .and_then(Language::from_extension)
        .is_some_and(|l| LanguageCapabilities::for_language(l).field_accesses)
}

impl LanguageCapabilities {
    pub(crate) fn for_language(language: Language) -> Self {
        match language {
            Language::Go => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                call_graph: true,
                call_edges: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                constant_returns: true,
            },
            Language::TypeScript => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                call_graph: true,
                call_edges: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                constant_returns: true,
            },
            Language::Tsx => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                call_graph: true,
                call_edges: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                constant_returns: true,
                ..NONE
            },
            Language::JavaScript => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                call_graph: true,
                call_edges: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                constant_returns: true,
            },
            Language::Python => Self {
                symbols: true,
                type_relations: true,
                params: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                call_edges: true,
                constant_returns: true,
                ..NONE
            },
            Language::Java => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                call_edges: true,
                constant_returns: true,
                ..NONE
            },
            Language::Kotlin => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                call_edges: true,
                constant_returns: true,
                ..NONE
            },
            Language::Rust => Self {
                symbols: true,
                params: true,
                struct_field_types: true,
                field_accesses: true,
                call_edges: true,
                type_relations: true,
                import_graph: true,
                api_compat: true,
                test_no_assertion: true,
                ..NONE
            },
            Language::Bash => NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(non_snake_case)]
    fn constant_returns_should_FollowCallGraphPlusPythonJavaKotlin_When_TableRead() {
        for &lang in Language::ALL {
            let c = LanguageCapabilities::for_language(lang);
            let expected = c.call_graph
                || matches!(lang, Language::Python | Language::Java | Language::Kotlin);
            assert_eq!(c.constant_returns, expected, "{lang:?}");
        }
    }

    /// Frozen results of the pre-table predicates (`a7c8705`..`fcc1d13`), one row per
    /// `Language::ALL` entry, in this field order. `params` has since been raised for
    /// JavaScript, Python, Java and Kotlin (T3.1), and the two field flags for TypeScript, TSX
    /// and JavaScript (T3.2b), Java and Kotlin (T3.2d).
    #[rustfmt::skip]
    fn frozen(lang: Language) -> [bool; 10] {
        // symbols, params, struct_field_types, field_accesses, call_graph, call_edges,
        // type_relations, import_graph, api_compat, test_no_assertion
        match lang {
            Language::Go => [true, true, true, true, true, true, true, true, true, true],
            Language::TypeScript => [true, true, true, true, true, true, true, true, true, true],
            Language::Tsx => [true, true, true, true, true, true, true, true, true, false],
            Language::JavaScript => [true, true, true, true, true, true, true, true, true, true],
            Language::Python => [true, true, false, false, false, true, true, true, true, true],
            Language::Java => [true, true, true, true, false, true, true, true, true, true],
            Language::Kotlin => [true, true, true, true, false, true, true, true, true, true],
            Language::Rust => [true, true, true, true, false, true, true, true, true, true],
            Language::Bash => [false; 10],
        }
    }

    #[test]
    fn table_matches_frozen_predicate_results_for_every_language() {
        assert_eq!(Language::ALL.len(), 9);
        for &lang in Language::ALL {
            let c = LanguageCapabilities::for_language(lang);
            let got = [
                c.symbols,
                c.params,
                c.struct_field_types,
                c.field_accesses,
                c.call_graph,
                c.call_edges,
                c.type_relations,
                c.import_graph,
                c.api_compat,
                c.test_no_assertion,
            ];
            assert_eq!(got, frozen(lang), "{lang:?}");
        }
    }
}
