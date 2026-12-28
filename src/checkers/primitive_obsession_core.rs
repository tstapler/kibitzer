//! Shared vocabulary for the `primitive-obsession` family: the primitive type names.
//! Node-kind comparisons stay in the per-language files: CI's node-kind completeness gate
//! rejects spec-supplied kind strings in the Go file, so the spec is deliberately thin.
//! The detection algorithms differ per language and stay in their own files.

pub(super) struct PrimitiveSpec {
    pub primitive_types: &'static [&'static str],
}

impl PrimitiveSpec {
    pub fn primitive(&self, type_text: &str) -> Option<&'static str> {
        self.primitive_types
            .iter()
            .find(|&&p| p == type_text)
            .copied()
    }
}

/// Defines one language's checker struct and registers it; the per-language file supplies
/// the spec and the `check` body.
macro_rules! primitive_checker {
    ($checker:ident, $name:literal, $lang:expr, $globs:expr, $desc:literal, $check:path) => {
        pub struct $checker;

        impl $crate::checker::Checker for $checker {
            fn name(&self) -> &str {
                $name
            }
            fn description(&self) -> &str {
                $desc
            }
            fn language(&self) -> Option<$crate::checker::Language> {
                Some($lang)
            }
            fn file_globs(&self) -> &[&str] {
                $globs
            }
            fn check(
                &self,
                file: &std::path::Path,
                ctx: &$crate::checker::CheckContext,
            ) -> anyhow::Result<Vec<$crate::checker::Finding>> {
                $check(file, ctx)
            }
        }

        inventory::submit! {
            $crate::checker::CheckerFactory(|| vec![Box::new($checker)])
        }
    };
}
pub(super) use primitive_checker;
