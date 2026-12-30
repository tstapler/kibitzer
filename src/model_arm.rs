//! Which arm of a Rust/non-Rust check pair a file belongs to, read from the capability table
//! instead of a `.rs` extension test, so a later language joins an arm by its row.

use std::path::Path;

use crate::checker::Language;
use crate::language_caps::LanguageCapabilities;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelArm {
    /// Rust only: its edges feed the `-rust` siblings. Python also keeps edges without
    /// call-graph consumers, but takes the non-Rust arm so those checks stay silent for it.
    Rust,
    /// Everything else, including files with no recognised language.
    NonRust,
}

impl ModelArm {
    pub(crate) fn for_language(language: Language) -> Self {
        let caps = LanguageCapabilities::for_language(language);
        if language == Language::Rust && caps.call_edges && !caps.call_graph {
            Self::Rust
        } else {
            Self::NonRust
        }
    }

    pub(crate) fn of_path(path: &Path) -> Self {
        path.extension()
            .and_then(|e| e.to_str())
            .and_then(Language::from_extension)
            .map_or(Self::NonRust, Self::for_language)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rust_selects_the_rust_arm() {
        for lang in Language::ALL {
            let expected = if *lang == Language::Rust {
                ModelArm::Rust
            } else {
                ModelArm::NonRust
            };
            assert_eq!(ModelArm::for_language(*lang), expected, "{lang:?}");
        }
    }

    #[test]
    fn path_selection_matches_the_old_rs_extension_test() {
        for p in [
            "a.rs", "a.go", "a.py", "a.ts", "a.java", "a.kt", "Makefile", "a.RS", "dir.rs/x",
            "a.rs.bak", "",
        ] {
            let path = Path::new(p);
            let old = path.extension().is_some_and(|e| e == "rs");
            assert_eq!(ModelArm::of_path(path) == ModelArm::Rust, old, "{p}");
        }
    }
}
