//! Registered names the gap table does not cover, each with a reason.

use super::Exemption;

const RUST_ONLY: &str = "Rust-only name; Rust has its own guard in `rust_parity.rs`.";
const AGNOSTIC: &str =
    "Language-agnostic; it checks documents or configuration, not one language's source.";
const BASH_SCOPE: &str = "Bash is outside the gap table (open question Q3): it has no types or error idiom, so only these names apply.";

pub static EXEMPT: &[Exemption] = &[
    Exemption {
        name: "api-compat-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "bulk-fetch-linear-scan-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "comment-quality-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "extract-superclass-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "feature-envy-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "file-complexity-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "isp-fat-interface-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "lost-error-cause-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "package-size-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "parameter-object-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "primitive-obsession-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "pull-up-method-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "remove-middle-man-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "remove-setting-method-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "rust-error-context",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "rust-file-size",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "rust-ignored-error",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "sentinel-return-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "single-call-site-delegation-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "split-loop-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "syntax-rules-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "table-driven-test-candidate-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "test-no-assertion-rust",
        reason: RUST_ONLY,
    },
    Exemption {
        name: "bash-file-size",
        reason: BASH_SCOPE,
    },
    Exemption {
        name: "comment-quality-bash",
        reason: BASH_SCOPE,
    },
    Exemption {
        name: "syntax-rules-bash",
        reason: BASH_SCOPE,
    },
    Exemption {
        name: "ai-vocabulary-density",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "claude-skill-dangling-symlink",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "claude-skill-frontmatter",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "claude-skill-xref",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "content-rules",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "em-dash-overuse",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "filler-phrase-density",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "formulaic-ai-openers",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "go-package-size-hook",
        reason: "Hook-only twin of `go-package-size`, which carries the Go cell of the package-size row.",
    },
    Exemption {
        name: "hollow-qualifier-phrasing",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "markdown-link-integrity",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "missing-paragraph-break",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "naming-rules",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "repetitive-sentence-structure",
        reason: AGNOSTIC,
    },
    Exemption {
        name: "sentence-length-uniformity",
        reason: AGNOSTIC,
    },
];
