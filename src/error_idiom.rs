//! Shared driver for error-handling idiom checks (`ignored-error`, and later `error-context`):
//! each language supplies an [`ErrorIdiom`] recognizer that returns [`Site`]s, and [`scan`]
//! owns the parsed-tree requirement and the `Finding` construction.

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
