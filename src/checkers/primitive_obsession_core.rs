//! Shared machinery for the `primitive-obsession` family: the primitive type names
//! (`PrimitiveSpec`) and the parameter-pile walker (`ParamPileSpec`) that TypeScript, Java and
//! Kotlin drive with their own node kinds. Go's and Rust's algorithms differ and stay in their
//! own files.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Finding};
use crate::test_code::TestCodeProfile;
use crate::tree_walk::walk_preorder;

pub(super) struct PrimitiveSpec {
    pub primitive_types: &'static [&'static str],
}

/// Parameter-pile detection for the typed languages that declare one type per parameter
/// (TypeScript, Java, Kotlin); Go's shape (`a, b string`) and Rust's struct check keep their
/// own files. The per-language file supplies node kinds and how to read a parameter's type.
pub(super) struct ParamPileSpec {
    pub spec: PrimitiveSpec,
    pub list_kinds: &'static [&'static str],
    pub param_kinds: &'static [&'static str],
    /// The declared type text of one parameter node, if it has one. Returning `None` also
    /// breaks a run, which is how per-parameter exclusions (varargs, `this`) are expressed.
    pub param_type: for<'a> fn(Node<'a>, &'a str) -> Option<&'a str>,
    /// A list whose signature the author cannot change (override, callback, overload).
    pub fixed_signature: fn(Node, &str) -> bool,
}

/// Same threshold as Go's run case; a corpus task tunes it per language.
const MIN_RUN: usize = 2;

impl ParamPileSpec {
    pub fn check(&self, file: &Path, ctx: &CheckContext, check_name: &str) -> Result<Vec<Finding>> {
        if TestCodeProfile::for_path(file).is_some_and(|p| p.is_test_file(file)) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .with_context(|| format!("{check_name} requires a parsed tree"))?;
        let mut findings = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if self.list_kinds.contains(&node.kind()) && !(self.fixed_signature)(node, ctx.source) {
                self.flag_runs(node, ctx.source, &mut findings);
            }
            true
        });
        Ok(findings)
    }

    fn flag_runs(&self, list: Node, source: &str, findings: &mut Vec<Finding>) {
        let mut cursor = list.walk();
        let params: Vec<(usize, Option<&'static str>)> = list
            .named_children(&mut cursor)
            .filter(|c| self.param_kinds.contains(&c.kind()))
            .map(|p| {
                let ty = (self.param_type)(p, source).and_then(|t| self.spec.primitive(t));
                (p.start_position().row + 1, ty)
            })
            .collect();
        let mut start = 0;
        while start < params.len() {
            let Some(ty) = params[start].1 else {
                start += 1;
                continue;
            };
            let end = params[start..]
                .iter()
                .position(|p| p.1 != Some(ty))
                .map_or(params.len(), |n| start + n);
            if end - start >= MIN_RUN {
                findings.push(Finding {
                    line: params[start].0,
                    message: format!(
                        "{} consecutive parameters share primitive type `{ty}` — consider a newtype/value object instead",
                        end - start
                    ),
                });
            }
            start = end;
        }
    }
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
