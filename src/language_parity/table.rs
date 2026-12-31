//! The per-language gap table (plan section 1.2), re-derived from the live registry:
//! `kibitzer check list` (`Checker::language()` and state), `config::default_checks()` and the
//! `LanguageCapabilities` table. Cell order is Go, TypeScript, JavaScript, Python, Java, Kotlin.

use super::{Cap, Column, FamilyRow, LangParity, Reach, UMBRELLA_ISSUE};

const fn reg(names: &'static [&'static str]) -> LangParity {
    LangParity::Supported {
        via: Reach::Registered(names),
        new_cell: false,
    }
}

/// A cell added by a project PR: `validate_fixtures` requires a `LANG_FIXTURES` entry for it.
const fn reg_new(names: &'static [&'static str]) -> LangParity {
    LangParity::Supported {
        via: Reach::Registered(names),
        new_cell: true,
    }
}

const fn model(names: &'static [&'static str], needs: &'static [Cap]) -> LangParity {
    LangParity::Supported {
        via: Reach::Model { names, needs },
        new_cell: false,
    }
}

/// A shared model check's cell added by a project PR: needs a `LANG_FIXTURES` entry.
const fn model_new(names: &'static [&'static str], needs: &'static [Cap]) -> LangParity {
    LangParity::Supported {
        via: Reach::Model { names, needs },
        new_cell: true,
    }
}

const fn same(key: &'static str) -> LangParity {
    LangParity::Supported {
        via: Reach::SameAs(key),
        new_cell: false,
    }
}

/// A cell served by another row's names that a project PR adds: needs a `LANG_FIXTURES` entry.
const fn same_new(key: &'static str) -> LangParity {
    LangParity::Supported {
        via: Reach::SameAs(key),
        new_cell: true,
    }
}

const G: LangParity = LangParity::Planned(UMBRELLA_ISSUE);

const fn gate(task: &'static str) -> LangParity {
    LangParity::EvidenceGate {
        gate: task,
        gate_done: false,
    }
}

const fn na(reason: &'static str) -> LangParity {
    LangParity::NotApplicable(reason)
}

const fn row(key: &'static str, cells: [LangParity; 6]) -> FamilyRow {
    FamilyRow { key, cells }
}

const NO_CATCH: &str =
    "Go returns an error value and has no catch block, so there is no sentinel return inside one.";
const NO_CAUSE_CHAIN: &str =
    "Go has no exception cause chain; wrapping an error is covered by `go-error-context`.";
const NO_INTERRUPT: &str =
    "This language has no checked thread-interrupt exception that a catch block can swallow.";
const NO_TYPES: &str =
    "JavaScript has no declared parameter or field types, so there is no primitive type to flag.";
const GO_IMPORTS: &str = "Blank imports are a Go construct; this language has no import-for-side-effect pitfall of this shape.";
const GO_BUILD: &str =
    "Measures Go package build cost, which has no equivalent in this language's module system.";
const NO_INTERFACES: &str =
    "JavaScript has no interface declarations, so there is no fat interface to split.";
const NO_FIELD_TYPES: &str = "JavaScript fields carry no declared type text, and pull-up-field only matches a name together with its type, so it can never fire.";
const NO_CTORS: &str =
    "Go has no constructors or inheritance, so there is no constructor body to pull up.";

const DUPLICATE_CODE: LangParity = reg(&["duplicate-code", "duplicate-code-cross-file"]);
const PULL_UP_METHOD: LangParity = model(&["pull-up-method"], HIERARCHY);

const GO_FIELDS: &[Cap] = &[Cap::StructFieldTypes, Cap::FieldAccesses];
const HIERARCHY: &[Cap] = &[Cap::TypeRelations];
const REMOVE_SUBCLASS: &[Cap] = &[Cap::TypeRelations, Cap::ConstantReturns];
const PUSH_DOWN: &[Cap] = &[Cap::TypeRelations, Cap::CallGraph, Cap::ExportedMethods];
/// TS/JS methods are pruned before it runs; Java and Kotlin are excluded by scope, not skipped.
const COLLAPSE: &[Cap] = &[Cap::TypeRelations, Cap::ExportedMethods];
const MIDDLE_MAN: &[Cap] = &[Cap::CallGraph];
/// Reads call edges directly, so Java and Kotlin (edges without a call-graph consumer) qualify.
const SETTER: &[Cap] = &[Cap::FieldAccesses, Cap::CallEdges];
const DELEGATION_LANG: &[Cap] = &[Cap::CallEdges];

/// TypeScript cells whose registered names cover `.ts` but not `.tsx` (no `-tsx` name exists yet).
pub static TSX_GAPS: &[&str] = &[
    "sentinel-return",
    "test-no-assertion",
    "ignored-error",
    "error-context",
    "lost-exception-cause",
    "file-complexity",
    "primitive-obsession",
    "bulk-fetch-linear-scan",
    "split-loop",
];

/// One row per check family of the gap table, in plan order.
pub static LANGUAGE_PARITY: &[FamilyRow] = &[
    row(
        "syntax-rules",
        [
            reg(&["syntax-rules-go"]),
            reg(&["syntax-rules-typescript", "syntax-rules-tsx"]),
            reg(&["syntax-rules-javascript"]),
            reg(&["syntax-rules-python"]),
            reg(&["syntax-rules-java"]),
            reg(&["syntax-rules-kotlin"]),
        ],
    ),
    row(
        "syntax-rules-conditional",
        [
            same("syntax-rules"),
            same_new("syntax-rules"),
            same_new("syntax-rules"),
            same_new("syntax-rules"),
            same_new("syntax-rules"),
            same_new("syntax-rules"),
        ],
    ),
    row(
        "comment-quality",
        [
            reg(&["comment-quality-go"]),
            reg(&["comment-quality-typescript", "comment-quality-tsx"]),
            reg(&["comment-quality-javascript"]),
            reg(&["comment-quality-python"]),
            reg(&["comment-quality-java"]),
            reg(&["comment-quality-kotlin"]),
        ],
    ),
    row(
        "file-size",
        [
            reg(&["go-file-size"]),
            reg(&["typescript-file-size", "tsx-file-size"]),
            reg(&["javascript-file-size"]),
            reg(&["python-file-size"]),
            reg(&["java-file-size"]),
            reg(&["kotlin-file-size"]),
        ],
    ),
    row("duplicate-code", [DUPLICATE_CODE; 6]),
    row("duplicate-code-fuzzy", [reg(&["duplicate-code-fuzzy"]); 6]),
    row("inline-ignore", [reg(&["inline-ignore"]); 6]),
    row(
        "api-compat",
        [
            reg(&["api-compat-go"]),
            reg(&["api-compat-typescript", "api-compat-tsx"]),
            reg(&["api-compat-javascript"]),
            reg(&["api-compat-python"]),
            reg_new(&["api-compat-java"]),
            reg_new(&["api-compat-kotlin"]),
        ],
    ),
    row(
        "sentinel-return",
        [
            na(NO_CATCH),
            reg(&["sentinel-return-typescript"]),
            reg(&["sentinel-return-javascript"]),
            reg(&["sentinel-return-python"]),
            reg(&["sentinel-return-java"]),
            reg(&["sentinel-return-kotlin"]),
        ],
    ),
    row(
        "test-no-assertion",
        [
            reg(&["test-no-assertion-go"]),
            reg_new(&["test-no-assertion-typescript"]),
            reg_new(&["test-no-assertion-javascript"]),
            reg(&["test-no-assertion-python"]),
            reg_new(&["test-no-assertion-java"]),
            reg(&["test-no-assertion-kotlin"]),
        ],
    ),
    row(
        "ignored-error",
        [
            reg(&["go-ignored-error"]),
            reg_new(&["typescript-ignored-error"]),
            reg_new(&["javascript-ignored-error"]),
            reg_new(&["python-ignored-error"]),
            reg(&["java-ignored-error"]),
            reg_new(&["kotlin-ignored-error"]),
        ],
    ),
    row(
        "error-context",
        [
            reg(&["go-error-context"]),
            reg_new(&["typescript-error-context"]),
            reg_new(&["javascript-error-context"]),
            reg_new(&["python-error-context"]),
            reg(&["java-error-context"]),
            reg_new(&["kotlin-error-context"]),
        ],
    ),
    row(
        "lost-exception-cause",
        [
            na(NO_CAUSE_CHAIN),
            reg_new(&["typescript-lost-exception-cause"]),
            reg_new(&["javascript-lost-exception-cause"]),
            reg_new(&["python-lost-exception-cause"]),
            reg(&["java-lost-exception-cause"]),
            reg_new(&["kotlin-lost-exception-cause"]),
        ],
    ),
    row(
        "swallowed-interrupt",
        [
            na(NO_INTERRUPT),
            na(NO_INTERRUPT),
            na(NO_INTERRUPT),
            na(NO_INTERRUPT),
            reg(&["java-swallowed-interrupt"]),
            gate("T4.1a"),
        ],
    ),
    row(
        "file-complexity",
        [
            reg(&["file-complexity"]),
            reg_new(&["file-complexity-typescript"]),
            reg_new(&["file-complexity-javascript"]),
            reg_new(&["file-complexity-python"]),
            reg_new(&["file-complexity-java"]),
            reg_new(&["file-complexity-kotlin"]),
        ],
    ),
    row(
        "primitive-obsession",
        [
            reg(&["primitive-obsession"]),
            reg_new(&["primitive-obsession-typescript"]),
            na(NO_TYPES),
            gate("T4.1b"),
            reg_new(&["primitive-obsession-java"]),
            reg_new(&["primitive-obsession-kotlin"]),
        ],
    ),
    row(
        "bulk-fetch-linear-scan",
        [
            reg(&["go-bulk-fetch-linear-scan"]),
            reg_new(&["bulk-fetch-linear-scan-typescript"]),
            reg_new(&["bulk-fetch-linear-scan-javascript"]),
            reg_new(&["bulk-fetch-linear-scan-python"]),
            reg_new(&["bulk-fetch-linear-scan-java"]),
            reg_new(&["bulk-fetch-linear-scan-kotlin"]),
        ],
    ),
    row(
        "table-driven-test",
        [
            reg(&["go-table-driven-test-candidate"]),
            gate("T4.1c"),
            gate("T4.1c"),
            gate("T4.1c"),
            gate("T4.1c"),
            gate("T4.1c"),
        ],
    ),
    row(
        "split-loop",
        [
            reg(&["split-loop-go"]),
            reg_new(&["split-loop-typescript"]),
            reg_new(&["split-loop-javascript"]),
            reg_new(&["split-loop-python"]),
            reg_new(&["split-loop-java"]),
            reg_new(&["split-loop-kotlin"]),
        ],
    ),
    // `go-type-switch-density` is per-file, not a model check; `Reach` cannot mix kinds in one cell.
    row(
        "type-switch",
        [
            model(
                &["go-type-switch-density", "go-type-switch-clustering"],
                &[Cap::Symbols],
            ),
            gate("T4.1d"),
            gate("T4.1d"),
            gate("T4.1d"),
            gate("T4.1d"),
            gate("T4.1d"),
        ],
    ),
    row(
        "introduce-special-case",
        [
            reg(&["introduce-special-case"]),
            gate("T4.1e"),
            gate("T4.1e"),
            gate("T4.1e"),
            gate("T4.1e"),
            gate("T4.1e"),
        ],
    ),
    row(
        "encapsulate-collection",
        [
            reg(&["go-encapsulate-collection"]),
            gate("T4.1f"),
            gate("T4.1f"),
            gate("T4.1f"),
            gate("T4.1f"),
            gate("T4.1f"),
        ],
    ),
    row(
        "blank-imports",
        [
            reg(&["go-blank-imports"]),
            na(GO_IMPORTS),
            na(GO_IMPORTS),
            na(GO_IMPORTS),
            na(GO_IMPORTS),
            na(GO_IMPORTS),
        ],
    ),
    row(
        "package-size",
        [
            model(&["go-package-size"], &[Cap::ImportGraph]),
            model(&["package-size-typescript"], &[Cap::ImportGraph]),
            model(&["package-size-javascript"], &[Cap::ImportGraph]),
            model(&["package-size-python"], &[Cap::ImportGraph]),
            model(&["package-size-java"], &[Cap::ImportGraph]),
            model(&["package-size-kotlin"], &[Cap::ImportGraph]),
        ],
    ),
    row(
        "package-focus",
        [
            model(&["go-package-focus"], &[Cap::ImportGraph]),
            na(GO_BUILD),
            na(GO_BUILD),
            na(GO_BUILD),
            na(GO_BUILD),
            na(GO_BUILD),
        ],
    ),
    row(
        "parameter-object",
        [
            model(&["parameter-object"], &[Cap::Params]),
            model(&["parameter-object"], &[Cap::Params]),
            G,
            G,
            G,
            G,
        ],
    ),
    row(
        "feature-envy",
        [
            model(&["feature-envy"], GO_FIELDS),
            model_new(&["feature-envy"], GO_FIELDS),
            model_new(&["feature-envy"], GO_FIELDS),
            G,
            model_new(&["feature-envy"], GO_FIELDS),
            model_new(&["feature-envy"], GO_FIELDS),
        ],
    ),
    row(
        "god-class",
        [
            model(&["god-class"], GO_FIELDS),
            model_new(&["god-class"], GO_FIELDS),
            model_new(&["god-class"], GO_FIELDS),
            G,
            model_new(&["god-class"], GO_FIELDS),
            model_new(&["god-class"], GO_FIELDS),
        ],
    ),
    row(
        "lcom",
        [
            model(&["lcom"], GO_FIELDS),
            gate("T4.1g"),
            gate("T4.1g"),
            gate("T4.1g"),
            gate("T4.1g"),
            gate("T4.1g"),
        ],
    ),
    row(
        "isp-fat-interface",
        [
            model(&["isp-fat-interface"], &[Cap::Symbols]),
            model(&["isp-fat-interface-typescript"], &[Cap::Symbols]),
            na(NO_INTERFACES),
            gate("T4.1h"),
            model(&["isp-fat-interface-java"], &[Cap::Symbols]),
            model(&["isp-fat-interface-kotlin"], &[Cap::Symbols]),
        ],
    ),
    row(
        "remove-middle-man",
        [
            model(&["remove-middle-man"], MIDDLE_MAN),
            model(&["remove-middle-man"], MIDDLE_MAN),
            model(&["remove-middle-man"], MIDDLE_MAN),
            model(&["remove-middle-man-python"], DELEGATION_LANG),
            model(&["remove-middle-man-java"], DELEGATION_LANG),
            model(&["remove-middle-man-kotlin"], DELEGATION_LANG),
        ],
    ),
    row(
        "single-call-site-delegation",
        [
            model(&["single-call-site-delegation"], MIDDLE_MAN),
            model(&["single-call-site-delegation"], MIDDLE_MAN),
            model(&["single-call-site-delegation"], MIDDLE_MAN),
            model(&["single-call-site-delegation-python"], DELEGATION_LANG),
            model(&["single-call-site-delegation-java"], DELEGATION_LANG),
            model(&["single-call-site-delegation-kotlin"], DELEGATION_LANG),
        ],
    ),
    row(
        "remove-setting-method",
        [
            model(&["remove-setting-method"], &[Cap::FieldAccesses]),
            model(&["remove-setting-method"], SETTER),
            model(&["remove-setting-method"], SETTER),
            G,
            model(&["remove-setting-method"], SETTER),
            model(&["remove-setting-method"], SETTER),
        ],
    ),
    row(
        "encapsulate-variable",
        [
            model(&["go-encapsulate-variable"], &[Cap::FieldAccesses]),
            G,
            G,
            G,
            G,
            G,
        ],
    ),
    row(
        "extract-superclass",
        [model(&["extract-superclass"], HIERARCHY), G, G, G, G, G],
    ),
    row(
        "pull-up-method",
        [
            PULL_UP_METHOD,
            PULL_UP_METHOD,
            PULL_UP_METHOD,
            G,
            PULL_UP_METHOD,
            PULL_UP_METHOD,
        ],
    ),
    row(
        "pull-up-constructor-body",
        [
            na(NO_CTORS),
            model(&["pull-up-constructor-body"], HIERARCHY),
            model(&["pull-up-constructor-body"], HIERARCHY),
            G,
            model(&["pull-up-constructor-body"], HIERARCHY),
            model(&["pull-up-constructor-body"], HIERARCHY),
        ],
    ),
    row(
        "pull-up-field",
        [
            model(&["pull-up-field"], GO_FIELDS),
            G,
            na(NO_FIELD_TYPES),
            G,
            G,
            G,
        ],
    ),
    row(
        "push-down-method",
        [model(&["push-down-method"], PUSH_DOWN), G, G, G, G, G],
    ),
    row(
        "push-down-field",
        [model(&["push-down-field"], GO_FIELDS), G, G, G, G, G],
    ),
    row(
        "remove-subclass",
        [
            model(&["remove-subclass"], REMOVE_SUBCLASS),
            model(&["remove-subclass"], REMOVE_SUBCLASS),
            model(&["remove-subclass"], REMOVE_SUBCLASS),
            G,
            G,
            G,
        ],
    ),
    row(
        "collapse-hierarchy",
        [model(&["collapse-hierarchy"], COLLAPSE), G, G, G, G, G],
    ),
    row(
        "unreferenced-private-symbol",
        [
            model(&["unreferenced-private-symbol"], MIDDLE_MAN),
            model(&["unreferenced-private-symbol"], MIDDLE_MAN),
            model(&["unreferenced-private-symbol"], MIDDLE_MAN),
            model(&["unreferenced-private-symbol-python"], DELEGATION_LANG),
            model(&["unreferenced-private-symbol-java"], DELEGATION_LANG),
            model(&["unreferenced-private-symbol-kotlin"], DELEGATION_LANG),
        ],
    ),
    row("structural", [STRUCTURAL; 6]),
];

const STRUCTURAL: LangParity = model(
    &[
        "import-cycles",
        "instability",
        "layering",
        "coupling",
        "component-deps",
        "dip-concrete-coupling",
    ],
    &[Cap::ImportGraph],
);

const TS_JS_METHODS: &str =
    "TS/JS class methods are never exported, so the model prunes them and the check never fires";

const NO_PY_FIELDS: &str =
    "Python field data missed the recall bar (T3.2a), so ATFD and TCC have nothing to read.";
const PORTED_EXCLUDED: &str =
    "Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it";
const FIELDS_PORTED_EXCLUDED: &str = "Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it";
const PUBLIC_ONLY: &str = "Ported in T3.6g/T3.6h; excluded by default scope. Only public methods survive the model's exported-only prune (Java `public`, Python no leading underscore), so most methods are never seen";
const PY_FIELDS: &str = "Python attribute access is not extracted (`field_accesses` is off for Python in language_caps), so the field-data checks cannot see it";

/// Why a `Planned` cell is a gap although the plan table had it as built.
pub static GAP_NOTES: &[(&str, Column, &str)] = &[
    ("push-down-method", Column::TypeScript, TS_JS_METHODS),
    ("push-down-method", Column::JavaScript, TS_JS_METHODS),
    ("collapse-hierarchy", Column::TypeScript, TS_JS_METHODS),
    ("collapse-hierarchy", Column::JavaScript, TS_JS_METHODS),
    ("feature-envy", Column::Python, NO_PY_FIELDS),
    ("god-class", Column::Python, NO_PY_FIELDS),
    ("pull-up-method", Column::Python, PORTED_EXCLUDED),
    ("pull-up-constructor-body", Column::Python, PORTED_EXCLUDED),
    ("remove-subclass", Column::Python, PORTED_EXCLUDED),
    ("remove-subclass", Column::Java, PORTED_EXCLUDED),
    ("remove-subclass", Column::Kotlin, PORTED_EXCLUDED),
    ("push-down-method", Column::Python, PUBLIC_ONLY),
    ("push-down-method", Column::Java, PUBLIC_ONLY),
    ("push-down-method", Column::Kotlin, PORTED_EXCLUDED),
    ("collapse-hierarchy", Column::Python, PUBLIC_ONLY),
    ("collapse-hierarchy", Column::Java, PUBLIC_ONLY),
    ("collapse-hierarchy", Column::Kotlin, PORTED_EXCLUDED),
    ("extract-superclass", Column::TypeScript, TS_JS_METHODS),
    ("extract-superclass", Column::JavaScript, TS_JS_METHODS),
    ("extract-superclass", Column::Java, FIELDS_PORTED_EXCLUDED),
    ("extract-superclass", Column::Kotlin, FIELDS_PORTED_EXCLUDED),
    ("pull-up-field", Column::TypeScript, FIELDS_PORTED_EXCLUDED),
    ("pull-up-field", Column::Java, FIELDS_PORTED_EXCLUDED),
    ("pull-up-field", Column::Kotlin, FIELDS_PORTED_EXCLUDED),
    (
        "push-down-field",
        Column::TypeScript,
        FIELDS_PORTED_EXCLUDED,
    ),
    (
        "push-down-field",
        Column::JavaScript,
        FIELDS_PORTED_EXCLUDED,
    ),
    ("push-down-field", Column::Java, FIELDS_PORTED_EXCLUDED),
    ("push-down-field", Column::Kotlin, FIELDS_PORTED_EXCLUDED),
    ("pull-up-field", Column::Python, PY_FIELDS),
    ("push-down-field", Column::Python, PY_FIELDS),
    ("extract-superclass", Column::Python, PY_FIELDS),
];
