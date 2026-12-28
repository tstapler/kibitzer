//! Shared driver for error-handling idiom checks (`ignored-error`, and later `error-context`):
//! each language supplies an [`ErrorIdiom`] recognizer that returns [`Site`]s, and [`scan`]
//! owns the parsed-tree requirement and the `Finding` construction.
//!
//! Exemption lists and test/generated-file skipping are not shared yet: T2.0a moved only the
//! driver and finding builder. Each language still carries its own until a later task lifts them.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Finding};

/// One place an idiom matched: the 1-based line to report and the message to show.
pub struct Site {
    line: usize,
    message: String,
}

impl Site {
    /// A site reported at the first line of `node`.
    pub fn at(node: Node, message: impl Into<String>) -> Self {
        Site {
            line: node.start_position().row + 1,
            message: message.into(),
        }
    }
}

/// A per-language recognizer: what counts as an error value, a discard, or a wrap.
pub trait ErrorIdiom {
    /// The check name, used in the missing-tree error.
    fn name(&self) -> &'static str;

    /// Every site in `tree`, in the order the findings should be reported.
    fn recognize(&self, file: &Path, tree: &Tree, source: &str) -> Vec<Site>;
}

/// Runs `idiom` over the file's parsed tree and builds one `Finding` per site.
pub fn scan<I: ErrorIdiom>(idiom: &I, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
    let tree = ctx
        .tree
        .with_context(|| format!("{} checker requires a parsed tree", idiom.name()))?;
    Ok(idiom
        .recognize(file, tree, ctx.source)
        .into_iter()
        .map(|site| Finding {
            line: site.line,
            message: site.message,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::parse_go;

    struct Fake;

    impl ErrorIdiom for Fake {
        fn name(&self) -> &'static str {
            "fake-idiom"
        }

        fn recognize(&self, _file: &Path, tree: &Tree, _source: &str) -> Vec<Site> {
            let root = tree.root_node();
            let mut cursor = root.walk();
            let mut children: Vec<Node> = root.children(&mut cursor).collect();
            children.reverse();
            children
                .into_iter()
                .enumerate()
                .map(|(i, n)| Site::at(n, format!("site {i}")))
                .collect()
        }
    }

    #[test]
    fn scan_reports_one_based_lines_in_recognizer_order() {
        let src = "package main\n\nfunc f() {}\n";
        let tree = parse_go(src).unwrap();
        let ctx = CheckContext {
            source: src,
            tree: Some(&tree),
        };
        let findings = scan(&Fake, Path::new("x.go"), &ctx).unwrap();
        assert_eq!(
            findings,
            vec![
                Finding {
                    line: 3,
                    message: "site 0".into()
                },
                Finding {
                    line: 1,
                    message: "site 1".into()
                },
            ]
        );
    }

    #[test]
    fn scan_without_tree_names_the_check() {
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = scan(&Fake, Path::new("x.go"), &ctx).unwrap_err();
        assert_eq!(err.to_string(), "fake-idiom checker requires a parsed tree");
    }
}
