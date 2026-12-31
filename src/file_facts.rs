//! `FileFacts`: everything the architecture build extracts from one file, from a single
//! parse (plan Story 2.2.1). `arch_assemble::assemble` turns a set of facts into an
//! `ArchModel`.
//!
//! Deviation from the plan's glossary: the facts carry the file's own `PackageKey` (a function
//! of the path, its package clause and `go.mod` on disk, not of other files), because symbol
//! and site ids embed it and a second parse is not allowed. A package-clause change therefore
//! needs a rebuild of that file's facts (`RebuildReason::PackageClauseChanged`).

#[cfg(test)]
use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::arch_model::{
    ArchBuildTimings, SymbolNode, fallback_package_key, language_for_path, looks_generated,
    package_key_for_file,
};
use crate::checker::{GrammarCache, Language};
use crate::import_graph::{
    GoImportSpec, ImportExtractCtx, ImportGraph, ImportPart, extract_go_file_imports,
    extract_import_part, has_import_graph, package_key_from_part,
};
use crate::rust_syntax::RustCap;
use crate::symbol_extract::{
    RawCallSite, RawFieldAccessSite, RawTypeRelationSite, extract_call_sites_and_jvm_facts,
    extract_field_access_sites_for_file, extract_struct_field_types_for_file,
    extract_symbols_for_file, extract_type_relation_sites_for_file, function_value_names,
};

/// Import-graph node key of a file's package (Go import path, JS/TS directory, Rust module path).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct PackageKey(pub String);

/// `"{PackageKey}::{parent.}name"`; never parsed back into name parts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct SymbolId(pub String);

/// Last path segment of a raw call site's callee text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct CalleeName(pub String);

impl CalleeName {
    pub(crate) fn of_callee_text(text: &str) -> Self {
        Self(text.rsplit('.').next().unwrap_or(text).to_string())
    }
}

/// Why the model part of a file's facts is empty, mirroring the build loop's skip points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelSkip {
    Unsupported,
    Generated,
    RustCap(RustCap),
    ParseError,
}

/// The model part: present only for a file the full build does not skip.
#[derive(Debug, Clone)]
pub(crate) struct ModelFacts {
    pub package: PackageKey,
    pub go_package_name: Option<String>,
    pub go_imports: Vec<GoImportSpec>,
    pub value_names: HashSet<String>,
    /// Every symbol, pruned ones included (`file` filled in).
    pub symbols: Vec<SymbolNode>,
    pub call_sites: Vec<RawCallSite>,
    pub jvm: Option<crate::jvm_calls::JvmFileFacts>,
    pub struct_field_types: Vec<(String, String, String)>,
    pub field_sites: Vec<RawFieldAccessSite>,
    pub type_sites: Vec<RawTypeRelationSite>,
}

#[derive(Debug, Clone)]
pub(crate) struct FileFacts {
    pub path: PathBuf,
    pub language: Option<Language>,
    /// Import-graph part: present for every readable file of a graph language, whether or not
    /// the model part was skipped. Always `None` when a prebuilt graph was supplied.
    pub import: Option<ImportPart>,
    pub model: Result<ModelFacts, ModelSkip>,
}

#[cfg(test)]
thread_local! {
    static PARSE_COUNT: Cell<usize> = const { Cell::new(0) };
}

/// Number of tree-sitter parses `extract_file_facts` ran on this thread since the last reset.
#[cfg(test)]
pub(crate) fn parse_count_take() -> usize {
    PARSE_COUNT.with(|c| c.replace(0))
}

/// How a file's package key is decided.
pub(crate) enum PackageSource<'g> {
    /// A prebuilt graph (the caller parsed for imports itself).
    Graph(&'g ImportGraph),
    /// The file's own `ImportPart` (single parse).
    FromImports,
}

/// Per-run state of `extract_file_facts`.
pub(crate) struct ExtractCtx<'g> {
    repo_root: PathBuf,
    packages: PackageSource<'g>,
    imports: ImportExtractCtx,
    pub parse: Duration,
    pub total: Duration,
}

impl<'g> ExtractCtx<'g> {
    pub(crate) fn new(repo_root: &Path, packages: PackageSource<'g>) -> Self {
        Self {
            repo_root: repo_root.to_path_buf(),
            packages,
            imports: ImportExtractCtx::default(),
            parse: Duration::ZERO,
            total: Duration::ZERO,
        }
    }

    pub(crate) fn add_to(&self, timings: &mut ArchBuildTimings) {
        timings.parse += self.parse;
        timings.extract += self.total.saturating_sub(self.parse);
    }
}

fn parse_once(
    ctx: &mut ExtractCtx<'_>,
    language: Language,
    source: &str,
    capped: bool,
) -> Result<tree_sitter::Tree> {
    #[cfg(test)]
    PARSE_COUNT.with(|c| c.set(c.get() + 1));
    let start = Instant::now();
    let tree = if capped {
        GrammarCache::new().parse(language, source)
    } else {
        parse_plain(language, source)
    };
    ctx.parse += start.elapsed();
    tree
}

fn parse_plain(language: Language, source: &str) -> Result<tree_sitter::Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&language.ts_language())
        .with_context(|| format!("loading tree-sitter grammar for {language:?}"))?;
    parser
        .parse(source, None)
        .with_context(|| format!("parsing source with {language:?} grammar"))
}

/// A parsed tree plus the Rust syntax cap it tripped, if any (the tree is then a plain parse).
struct ParsedFile {
    tree: Option<tree_sitter::Tree>,
    cap: Option<RustCap>,
}

/// Parses `source` once. A model-eligible file goes through the capped parser (Rust caps);
/// a file over a cap is recorded and, when the import graph still needs a tree, re-parsed plainly.
fn parse_for_facts(
    ctx: &mut ExtractCtx<'_>,
    path: &Path,
    language: Language,
    source: &str,
    model_eligible: bool,
    wants_import: bool,
) -> Result<ParsedFile> {
    if !model_eligible {
        let tree = parse_once(ctx, language, source, false)?;
        return Ok(ParsedFile {
            tree: Some(tree),
            cap: None,
        });
    }
    match parse_once(ctx, language, source, true) {
        Ok(tree) => Ok(ParsedFile {
            tree: Some(tree),
            cap: None,
        }),
        Err(err) => match crate::checker::rust_cap_of(&err) {
            Some(cap) => {
                crate::rust_syntax::record_skip(path, cap);
                let tree = if wants_import {
                    Some(parse_once(ctx, language, source, false)?)
                } else {
                    None
                };
                Ok(ParsedFile {
                    tree,
                    cap: Some(cap),
                })
            }
            None => Err(err),
        },
    }
}

fn skipped(path: &Path, language: Option<Language>, skip: ModelSkip) -> FileFacts {
    FileFacts {
        path: path.to_path_buf(),
        language,
        import: None,
        model: Err(skip),
    }
}

fn package_key_for(ctx: &ExtractCtx<'_>, path: &Path, import: Option<&ImportPart>) -> PackageKey {
    let key = match &ctx.packages {
        PackageSource::Graph(graph) => package_key_for_file(&ctx.repo_root, path, graph),
        PackageSource::FromImports => import
            .and_then(|part| package_key_from_part(path, part))
            .unwrap_or_else(|| fallback_package_key(&ctx.repo_root, path)),
    };
    PackageKey(key)
}

/// Extracts `path`'s facts from one parse. `Err` only for a non-cap parse failure, which
/// aborts the whole build exactly as the old per-file loop did.
pub(crate) fn extract_file_facts(
    ctx: &mut ExtractCtx<'_>,
    path: &Path,
    source: &str,
) -> Result<FileFacts> {
    let start = Instant::now();
    let facts = extract_inner(ctx, path, source);
    ctx.total += start.elapsed();
    facts
}

fn extract_inner(ctx: &mut ExtractCtx<'_>, path: &Path, source: &str) -> Result<FileFacts> {
    let graph_language = Language::for_path(path);
    let Some(model_language) = language_for_path(path) else {
        return Ok(skipped(path, graph_language, ModelSkip::Unsupported));
    };
    let generated = looks_generated(source);
    let wants_import =
        matches!(ctx.packages, PackageSource::FromImports) && has_import_graph(model_language);
    if generated && !wants_import {
        return Ok(skipped(path, graph_language, ModelSkip::Generated));
    }

    let parsed = parse_for_facts(ctx, path, model_language, source, !generated, wants_import)?;
    let import = match (&parsed.tree, wants_import) {
        (Some(tree), true) => extract_import_part(
            &mut ctx.imports,
            &ctx.repo_root,
            path,
            model_language,
            tree,
            source,
        ),
        _ => None,
    };
    let model = model_part(
        ctx,
        path,
        model_language,
        source,
        &parsed,
        generated,
        &import,
    );
    Ok(FileFacts {
        path: path.to_path_buf(),
        language: graph_language,
        import,
        model,
    })
}

fn model_part(
    ctx: &ExtractCtx<'_>,
    path: &Path,
    language: Language,
    source: &str,
    parsed: &ParsedFile,
    generated: bool,
    import: &Option<ImportPart>,
) -> Result<ModelFacts, ModelSkip> {
    if generated {
        return Err(ModelSkip::Generated);
    }
    if let Some(cap) = parsed.cap {
        return Err(ModelSkip::RustCap(cap));
    }
    let tree = parsed.tree.as_ref().ok_or(ModelSkip::ParseError)?;
    if tree.root_node().has_error() {
        return Err(ModelSkip::ParseError);
    }
    let package = package_key_for(ctx, path, import.as_ref());
    Ok(extract_model_facts(language, path, source, tree, package))
}

fn extract_model_facts(
    language: Language,
    path: &Path,
    source: &str,
    tree: &tree_sitter::Tree,
    package: PackageKey,
) -> ModelFacts {
    let package_path = package.0.as_str();
    let (go_package_name, go_imports) = if language == Language::Go {
        let go = extract_go_file_imports(tree, source);
        (go.package_name, go.imports)
    } else {
        (None, Vec::new())
    };
    let symbols = extract_symbols_for_file(language, source, tree, package_path)
        .into_iter()
        .map(|symbol| SymbolNode {
            file: path.to_path_buf(),
            ..symbol
        })
        .collect();
    let with_file = |file: &Path| file.to_path_buf();
    let (call_sites, jvm) = extract_call_sites_and_jvm_facts(language, source, tree, package_path);
    ModelFacts {
        go_package_name,
        go_imports,
        value_names: function_value_names(language, source, tree),
        symbols,
        call_sites: call_sites
            .into_iter()
            .map(|s| RawCallSite {
                file: with_file(path),
                ..s
            })
            .collect(),
        jvm,
        struct_field_types: extract_struct_field_types_for_file(language, source, tree),
        field_sites: extract_field_access_sites_for_file(language, source, tree, package_path)
            .into_iter()
            .map(|s| RawFieldAccessSite {
                file: with_file(path),
                ..s
            })
            .collect(),
        type_sites: extract_type_relation_sites_for_file(language, source, tree, package_path)
            .into_iter()
            .map(|s| RawTypeRelationSite {
                file: with_file(path),
                ..s
            })
            .collect(),
        package,
    }
}
