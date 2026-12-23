//! Joins a precomputed SCIP index onto the call graph by file and position
//! (`project_plans/scip-overlay/design.md`). Kibitzer never produces the index itself.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Context;

use crate::arch_model::{CallEdge, EdgeSource, SymbolKind, SymbolNode};
use crate::scip;
use crate::symbol_extract::RawCallSite;

/// The `architecture.scip` paths configured for `repo_root`, made absolute.
pub(crate) fn configured_artifacts(repo_root: &Path) -> Vec<PathBuf> {
    match crate::config::find_config(repo_root) {
        Ok(Some((config, config_root))) => config
            .architecture
            .scip
            .iter()
            .map(|p| config_root.join(p))
            .collect(),
        // An invalid config is reported by whoever loads it to run checks.
        _ => Vec::new(),
    }
}

/// A call-target occurrence, with its position converted to 1-based line and byte column.
struct Reference {
    symbol: String,
    end: usize,
}

struct Body {
    start: (usize, usize),
    end: (usize, usize),
    symbol: String,
}

#[derive(Default)]
struct FileIndex<'s> {
    source: &'s str,
    line_starts: Vec<usize>,
    /// Keyed by (line, byte column) so iteration order never depends on the artifact's.
    references: BTreeMap<(usize, usize), Reference>,
    bodies: Vec<Body>,
}

impl FileIndex<'_> {
    fn line(&self, line: usize) -> &str {
        let Some(&start) = self.line_starts.get(line.wrapping_sub(1)) else {
            return "";
        };
        let end = self.line_starts.get(line).map_or(self.source.len(), |&e| e);
        self.source.get(start..end).unwrap_or("")
    }

    /// 0-based SCIP position to (1-based line, byte column).
    fn position(&self, (line, column): (u32, u32), encoding: u64) -> (usize, usize) {
        let line = line as usize + 1;
        let column = column as usize;
        if encoding == scip::ENCODING_UTF8 {
            return (line, column);
        }
        let mut units = 0;
        let text = self.line(line);
        for (byte, c) in text.char_indices() {
            if units >= column {
                return (line, byte);
            }
            units += if encoding == scip::ENCODING_UTF32 {
                1
            } else {
                c.len_utf16()
            };
        }
        (line, text.len())
    }

    fn text(&self, (line, column): (usize, usize), end: usize) -> &str {
        self.line(line).get(column..end).unwrap_or("")
    }

    /// Whether an argument list follows the reference, optionally after a turbofish.
    fn is_call(&self, (line, _): (usize, usize), end: usize) -> bool {
        let Some(&start) = self.line_starts.get(line - 1) else {
            return false;
        };
        let mut rest = self.source.get(start + end..).unwrap_or("").trim_start();
        if let Some(generics) = rest.strip_prefix("::<") {
            let mut depth = 1;
            let close = generics.char_indices().find(|&(i, c)| {
                match c {
                    '<' => depth += 1,
                    // `->` in `fn() -> T` is not a closing bracket.
                    '>' if !generics[..i].ends_with('-') => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            rest = close.map_or("", |(i, _)| generics[i + 1..].trim_start());
        }
        rest.starts_with('(')
    }
}

struct Definition {
    file: PathBuf,
    line: usize,
    name: String,
}

/// What the overlay changed, for the run's one summary line.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Summary {
    pub files: usize,
    pub added: usize,
    pub corrected: usize,
    pub confirmed: usize,
    pub unresolved: usize,
}

enum Target {
    Node(String),
    /// Defined in an indexed file but not a modeled symbol (pruned, closure, trait signature).
    Unmapped,
    External,
}

pub(crate) struct Overlay<'s> {
    files: HashMap<PathBuf, FileIndex<'s>>,
    definitions: HashMap<String, Vec<Definition>>,
    pub(crate) warnings: Vec<String>,
}

impl<'s> Overlay<'s> {
    /// `None` when no artifact contributes a document, so the caller changes nothing.
    pub(crate) fn load(
        repo_root: &Path,
        artifacts: &[PathBuf],
        sources: &'s [(PathBuf, String)],
    ) -> (Option<Self>, Vec<String>) {
        let mut overlay = Self {
            files: HashMap::new(),
            definitions: HashMap::new(),
            warnings: Vec::new(),
        };
        let by_path: HashMap<PathBuf, (&PathBuf, &'s str)> = sources
            .iter()
            .map(|(path, source)| {
                let relative = path.strip_prefix(repo_root).unwrap_or(path);
                (relative.to_path_buf(), (path, source.as_str()))
            })
            .collect();
        for artifact in artifacts {
            overlay.add(repo_root, artifact, &by_path);
        }
        let warnings = std::mem::take(&mut overlay.warnings);
        ((!overlay.files.is_empty()).then_some(overlay), warnings)
    }

    fn add(
        &mut self,
        repo_root: &Path,
        artifact: &Path,
        sources: &HashMap<PathBuf, (&PathBuf, &'s str)>,
    ) {
        let name = artifact.display();
        let read = std::fs::read(artifact)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| Ok((scip::decode(&bytes)?, modified(artifact)?)));
        let (index, built_at) = match read {
            Ok(read) => read,
            Err(e) => {
                self.warnings.push(format!("scip: skipping {name}: {e:#}"));
                return;
            }
        };
        if index.documents.is_empty() {
            return;
        }
        let Some(prefix) = root_prefix(repo_root, &index.project_root) else {
            self.warnings.push(format!(
                "scip: skipping {name}: its project_root {:?} is not inside {}",
                index.project_root,
                repo_root.display()
            ));
            return;
        };
        let mut stale = 0usize;
        for document in index.documents {
            let relative = prefix.join(&document.relative_path);
            let Some(&(path, source)) = sources.get(&relative) else {
                continue;
            };
            if modified(path).is_ok_and(|t| t > built_at) {
                stale += 1;
                continue;
            }
            self.add_document(path, source, document);
        }
        if stale > 0 {
            self.warnings.push(format!(
                "scip: {stale} file(s) are newer than {name} and keep heuristic edges"
            ));
        }
    }

    fn add_document(&mut self, path: &Path, source: &'s str, document: scip::Document) {
        // Indexers that leave the encoding unset: scip-go counts bytes, scip-typescript UTF-16.
        let encoding = match document.encoding {
            0 if path.extension().is_some_and(|e| e == "go" || e == "rs") => scip::ENCODING_UTF8,
            0 => scip::ENCODING_UTF16,
            other => other,
        };
        let file = self.files.entry(path.to_path_buf()).or_insert_with(|| {
            let line_starts = std::iter::once(0)
                .chain(source.match_indices('\n').map(|(i, _)| i + 1))
                .collect();
            FileIndex {
                source,
                line_starts,
                ..FileIndex::default()
            }
        });
        for occurrence in document.occurrences {
            let start = file.position(occurrence.range.start, encoding);
            let end = file.position(occurrence.range.end, encoding);
            // `local N` symbols are only unique within their document.
            let symbol = if occurrence.symbol.starts_with("local ") {
                format!("{} {}", occurrence.symbol, path.display())
            } else {
                occurrence.symbol
            };
            if occurrence.roles & scip::ROLE_DEFINITION == 0 {
                if start.0 == end.0 {
                    file.references
                        .entry(start)
                        .or_insert(Reference { symbol, end: end.1 });
                }
                continue;
            }
            if let Some(body) = occurrence.enclosing
                && symbol.ends_with(").")
            {
                file.bodies.push(Body {
                    start: file.position(body.start, encoding),
                    end: file.position(body.end, encoding),
                    symbol: symbol.clone(),
                });
            }
            let name = file.text(start, end.1).to_string();
            self.definitions
                .entry(symbol)
                .or_default()
                .push(Definition {
                    file: path.to_path_buf(),
                    line: start.0,
                    name,
                });
        }
    }

    /// Upgrades `edges` (parallel to `sites`) and appends edges for Rust, replacing the
    /// heuristic ones in files the index covers. `symbols` includes pruned ones, which may call but not be called.
    pub(crate) fn apply(
        &self,
        symbols: &[SymbolNode],
        pruned: &HashSet<String>,
        sites: &[RawCallSite],
        edges: &mut Vec<CallEdge>,
    ) -> Summary {
        let nodes = Nodes::new(self, symbols, pruned);
        let mut summary = Summary {
            files: self.files.len(),
            ..Summary::default()
        };
        let is_rust = |path: &Path| path.extension().is_some_and(|e| e == "rs");
        for (site, edge) in sites.iter().zip(edges.iter_mut()) {
            if !is_rust(&site.file) {
                self.resolve_site(&nodes, site, edge, &mut summary);
            }
        }
        // Rust has native heuristic edges too; a covered file's come from the index instead.
        edges.retain(|e| !(is_rust(&e.file) && self.files.contains_key(&e.file)));
        let added = self.rust_edges(&nodes);
        summary.added = added.len();
        summary.unresolved += added.iter().filter(|e| !e.resolved).count();
        edges.extend(added);
        summary
    }

    fn resolve_site(
        &self,
        nodes: &Nodes,
        site: &RawCallSite,
        edge: &mut CallEdge,
        summary: &mut Summary,
    ) {
        let Some(file) = self.files.get(&site.file) else {
            return;
        };
        let Some(reference) = file.references.get(&site.name_at) else {
            return;
        };
        let name = site
            .callee_text
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .trim();
        if file.text(site.name_at, reference.end) != name {
            return;
        }
        let target = nodes.target(&reference.symbol, &site.file);
        // A variable, field or destructured import names no function, so it contradicts nothing.
        if matches!(target, Target::Unmapped) && !reference.symbol.ends_with(").") {
            return;
        }
        let new = target.into_edge(
            edge.from.clone(),
            &site.callee_text,
            site.file.clone(),
            edge.line,
        );
        if new.to == edge.to && new.resolved == edge.resolved {
            summary.confirmed += 1;
        } else {
            summary.corrected += 1;
        }
        summary.unresolved += usize::from(!new.resolved);
        *edge = new;
    }

    fn rust_edges(&self, nodes: &Nodes) -> Vec<CallEdge> {
        let mut files: Vec<(&PathBuf, &FileIndex)> = self
            .files
            .iter()
            .filter(|(path, _)| path.extension().is_some_and(|e| e == "rs"))
            .collect();
        files.sort_by_key(|(path, _)| *path);
        let mut edges = Vec::new();
        for (path, file) in files {
            for (&at, reference) in &file.references {
                // Operator overloads are recorded as method references on punctuation.
                let text = file.text(at, reference.end);
                if !reference.symbol.ends_with(").")
                    || !text.starts_with(|c: char| c.is_alphabetic() || c == '_')
                    || !file.is_call(at, reference.end)
                {
                    continue;
                }
                let Some(caller) = self.caller_at(nodes, path, file, at) else {
                    continue;
                };
                edges.push(nodes.target(&reference.symbol, path).into_edge(
                    caller,
                    text,
                    path.clone(),
                    at.0,
                ));
            }
        }
        edges
    }

    /// The id of the innermost function whose definition encloses `at`.
    fn caller_at(
        &self,
        nodes: &Nodes,
        path: &Path,
        file: &FileIndex,
        at: (usize, usize),
    ) -> Option<String> {
        let body = file
            .bodies
            .iter()
            .filter(|b| b.start <= at && at < b.end)
            .max_by_key(|b| b.start)?;
        self.definitions[&body.symbol]
            .iter()
            .filter(|d| d.file == path)
            .find_map(|d| nodes.id_for(d))
            .map(str::to_string)
    }
}

/// Maps SCIP definitions onto the model's function and method symbols.
struct Nodes<'a> {
    definitions: &'a HashMap<String, Vec<Definition>>,
    callables: HashMap<(&'a Path, &'a str), Vec<&'a SymbolNode>>,
    pruned: &'a HashSet<String>,
}

impl<'a> Nodes<'a> {
    fn new(overlay: &'a Overlay, symbols: &'a [SymbolNode], pruned: &'a HashSet<String>) -> Self {
        let mut callables: HashMap<(&Path, &str), Vec<&SymbolNode>> = HashMap::new();
        for symbol in symbols {
            if matches!(symbol.kind, SymbolKind::Function | SymbolKind::Method) {
                callables
                    .entry((symbol.file.as_path(), symbol.name.as_str()))
                    .or_default()
                    .push(symbol);
            }
        }
        Self {
            definitions: &overlay.definitions,
            callables,
            pruned,
        }
    }

    /// A node starts on its `fn` line or a few above the name (split signatures).
    fn id_for(&self, d: &Definition) -> Option<&'a str> {
        self.callables
            .get(&(d.file.as_path(), d.name.as_str()))?
            .iter()
            .filter(|s| s.line <= d.line && d.line - s.line <= 3)
            .max_by_key(|s| s.line)
            .map(|s| s.id.as_str())
    }

    fn target(&self, symbol: &str, from: &Path) -> Target {
        let Some(definitions) = self.definitions.get(symbol) else {
            return Target::External;
        };
        let local: Vec<&Definition> = definitions.iter().filter(|d| d.file == from).collect();
        let candidates = if local.is_empty() {
            definitions.iter().collect()
        } else {
            local
        };
        let mut ids: Vec<&str> = candidates
            .into_iter()
            .filter_map(|d| self.id_for(d))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        match ids[..] {
            [id] if !self.pruned.contains(id) => Target::Node(id.to_string()),
            _ => Target::Unmapped,
        }
    }
}

impl Target {
    fn into_edge(self, from: String, callee_text: &str, file: PathBuf, line: usize) -> CallEdge {
        let external = matches!(self, Target::External);
        let (to, resolved) = match self {
            Target::Node(id) => (id, true),
            Target::Unmapped | Target::External => (callee_text.to_string(), false),
        };
        CallEdge {
            from,
            to,
            resolved,
            file,
            line,
            source: EdgeSource::Scip,
            external,
        }
    }
}

fn modified(path: &Path) -> anyhow::Result<SystemTime> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .with_context(|| format!("reading the mtime of {}", path.display()))
}

/// Where the index's `project_root` sits inside `repo_root`; `None` when it is elsewhere.
fn root_prefix(repo_root: &Path, project_root: &str) -> Option<PathBuf> {
    if project_root.is_empty() {
        return Some(PathBuf::new());
    }
    let path = project_root
        .strip_prefix("file://")
        .unwrap_or(project_root)
        .replace("%20", " ");
    let repo = repo_root.canonicalize().ok()?;
    let project = Path::new(&path).canonicalize().ok()?;
    project.strip_prefix(&repo).ok().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests;
