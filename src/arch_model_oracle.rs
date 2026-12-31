//! Test-only differential oracle for the architecture model (plan Story 2.1.1).
//!
//! Asserts `incremental == full build` after every step of a seeded mutation sequence, for
//! both `include_private` values. Until `apply_file_change` exists (Epic 3) the incremental
//! side is [`FullRebuildStub`], so the harness itself is proven before any patch logic.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::arch_model::{ArchModel, PruneConfig, build_model};
use crate::import_graph::{ImportGraph, build as build_import_graph};

// ------------------------------------------------------------------ CanonicalModel

/// One order-independent fact of a model, tagged with its category and owning file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Item {
    pub category: &'static str,
    pub file: String,
    pub key: String,
}

/// Order-independent comparison form of an `ArchModel` (glossary: `CanonicalModel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalModel {
    pub items: BTreeSet<Item>,
    /// Multiset members (`pruned_symbol_ids`) keep their multiplicity through a counter suffix.
    pub counters: BTreeMap<&'static str, usize>,
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

impl CanonicalModel {
    /// `graph` supplies `file_packages` (the model itself does not store it).
    pub fn new(model: &ArchModel, graph: Option<&ImportGraph>) -> Self {
        let root = model.repo_root.as_path();
        let mut items = BTreeSet::new();
        let mut add = |category: &'static str, file: &Path, key: String| {
            items.insert(Item {
                category,
                file: rel(root, file),
                key,
            });
        };
        for (pkg, node) in &model.packages {
            add("package", Path::new(""), pkg.clone());
            for f in &node.files {
                add("package_file", f, format!("{pkg} <- {}", rel(root, f)));
            }
            for s in &node.symbols {
                add("symbol", &s.file, format!("{pkg} {s:?}"));
            }
        }
        for e in &model.call_edges {
            add(
                "call_edge",
                &e.file,
                format!("{} -> {} {e:?}", e.from, e.to),
            );
        }
        for e in &model.field_accesses {
            add("field_access", Path::new(""), format!("{e:?}"));
        }
        for e in &model.promoted_field_accesses {
            add("promoted_field_access", Path::new(""), format!("{e:?}"));
        }
        for e in &model.type_edges {
            add("type_edge", &e.file, format!("{e:?}"));
        }
        for e in &model.import_edges {
            add("import_edge", &e.file, format!("{e:?}"));
        }
        for (file, aliases) in &model.file_import_aliases {
            let sorted: BTreeMap<_, _> = aliases.iter().collect();
            add("import_alias", file, format!("{sorted:?}"));
        }
        for (k, v) in &model.struct_field_names {
            add("struct_field_names", Path::new(""), format!("{k} {v:?}"));
        }
        for (k, v) in &model.struct_field_types {
            add("struct_field_types", Path::new(""), format!("{k} {v:?}"));
        }
        for f in &model.pruning.files_with_parse_errors {
            add("parse_error_file", f, rel(root, f));
        }
        let mut pruned: Vec<&String> = model.pruning.pruned_symbol_ids.iter().collect();
        pruned.sort();
        let mut seen: BTreeMap<&String, usize> = BTreeMap::new();
        for id in pruned {
            let n = seen.entry(id).or_default();
            *n += 1;
            add("pruned_symbol_id", Path::new(""), format!("{id}#{n}"));
        }
        if let Some(g) = graph {
            for (f, p) in &g.file_packages {
                add("file_package", f, p.clone());
            }
            for (f, p) in &g.excluded_files {
                add("excluded_file", f, p.clone());
            }
            for n in &g.nodes {
                add("graph_node", Path::new(""), n.clone());
            }
        }
        let p = &model.pruning;
        let counters = BTreeMap::from([
            ("generated_files_skipped", p.generated_files_skipped),
            ("private_symbols_skipped", p.private_symbols_skipped),
            ("unsupported_language_files", p.unsupported_language_files),
            ("total_files_scanned", p.total_files_scanned),
            ("include_private", usize::from(p.include_private)),
        ]);
        Self { items, counters }
    }

    /// Minimal diff: items only on one side (`-` expected/full, `+` actual/incremental).
    pub fn diff(&self, other: &Self) -> Vec<String> {
        let mut out = Vec::new();
        for i in self.items.difference(&other.items) {
            out.push(format!("- [{}] file={} {}", i.category, i.file, i.key));
        }
        for i in other.items.difference(&self.items) {
            out.push(format!("+ [{}] file={} {}", i.category, i.file, i.key));
        }
        for (k, v) in &self.counters {
            if other.counters.get(k) != Some(v) {
                out.push(format!("~ counter {k}: {v} vs {:?}", other.counters.get(k)));
            }
        }
        out
    }
}

// ------------------------------------------------------------------ workspace and ops

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Go,
    Ts,
    Rust,
    Python,
    Java,
}

/// A small type-bearing declaration whose names collide across files, so type, field and
/// promoted-field resolution all have something to get wrong.
fn typed_decl(d: Dialect, func: &str) -> String {
    let k = func.bytes().last().unwrap_or(0) % 3;
    let j = (k + 1) % 3;
    match d {
        Dialect::Go => format!(
            "\nfunc (t *T{j}) X{func}() int {{\n\treturn t.F{j}\n}}\n\ntype T{k} struct{{ F{k} int }}\n\nfunc (t *T{k}) M{func}() int {{\n\treturn t.F{k}\n}}\n\ntype U{func} struct{{ T{k} }}\n\nfunc (u U{func}) N() int {{\n\treturn u.F{k}\n}}\n"
        ),
        Dialect::Ts => format!(
            "\nexport class T{k} {{ f{k} = 1; m() {{ return this.f{k}; }} }}\nexport class U{func} extends T{k} {{ n() {{ return this.f{k}; }} }}\n"
        ),
        Dialect::Rust => format!(
            "\npub struct T{k}{func} {{ pub f{k}: u32 }}\nimpl T{k}{func} {{ pub fn g(&self) -> u32 {{ self.f{k} }} }}\n"
        ),
        Dialect::Python => format!(
            "\n\nclass T{k}:\n    def m{k}(self):\n        return 1\n\n\nclass U{func}(T{k}):\n    def n(self):\n        return self.m{k}()\n"
        ),
        Dialect::Java => format!("\nclass T{k} extends Base {{}}\n"),
    }
}

impl Dialect {
    fn ext(self) -> &'static str {
        match self {
            Dialect::Go => "go",
            Dialect::Ts => "ts",
            Dialect::Rust => "rs",
            Dialect::Python => "py",
            Dialect::Java => "java",
        }
    }
    fn fixture(self) -> &'static str {
        match self {
            Dialect::Go => "go",
            Dialect::Ts => "ts",
            Dialect::Rust => "rust",
            Dialect::Python => "python",
            Dialect::Java => "java",
        }
    }
    fn new_file(self, dir: &str, func: &str, callee: &str) -> String {
        match self {
            Dialect::Go => {
                let pkg = dir.rsplit('/').next().unwrap_or("p");
                format!("package {pkg}\n\nfunc {func}() {{\n\t{callee}()\n}}\n")
            }
            Dialect::Ts => format!("export function {func}() {{\n  {callee}();\n}}\n"),
            Dialect::Rust => format!("pub fn {func}() {{\n    {callee}();\n}}\n"),
            Dialect::Python => format!(
                "from pkg import helper, Thing\n\n\ndef {func}():\n    helper()\n    {callee}()\n\n\nclass C{func}(Thing):\n    def run(self):\n        return self.go()\n"
            ),
            Dialect::Java => {
                let pkg = dir.replace('/', ".");
                format!(
                    "package {pkg};\n\nimport com.acme.util.Strings;\n\npublic class C{func} extends Base {{\n    public void {func}() {{ {callee}(); Strings.trim(\"y\"); }}\n}}\n"
                )
            }
        }
    }
    fn extra_func(self, func: &str, callee: &str) -> String {
        let code = match self {
            Dialect::Go => format!("\nfunc {func}() {{\n\t{callee}()\n}}\n"),
            Dialect::Ts => format!("\nexport function {func}() {{\n  {callee}();\n}}\n"),
            Dialect::Rust => format!("\npub fn {func}() {{\n    {callee}();\n}}\n"),
            Dialect::Python => format!("\n\ndef {func}():\n    {callee}()\n"),
            Dialect::Java => {
                format!(
                    "\nclass C{func} extends Base {{\n    void {func}() {{ {callee}(); }}\n}}\n"
                )
            }
        };
        code + &typed_decl(self, func)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    AddFile,
    EditBody,
    DeleteFile,
    RenameFile,
    MoveSymbol,
    AddSameNamedSymbol,
    CfgTwinDifferentFieldTypes,
    CfgTwinTypeVsInterface,
    CfgTwinDifferentEmbeds,
    UntrackedToTracked,
    PackageFileSet01,
    RustCapCross,
    EditGoPackageClause,
    AddNestedGoMod,
    BreakSyntax,
    FlipGenerated,
    FlipExported,
    EditThenRevert,
    TouchFile,
    TwinSymbolInScipCoveredFile,
    OutOfBandWrite,
}

pub const ALL_OPS: [OpKind; 21] = [
    OpKind::AddFile,
    OpKind::EditBody,
    OpKind::DeleteFile,
    OpKind::RenameFile,
    OpKind::MoveSymbol,
    OpKind::AddSameNamedSymbol,
    OpKind::CfgTwinDifferentFieldTypes,
    OpKind::CfgTwinTypeVsInterface,
    OpKind::CfgTwinDifferentEmbeds,
    OpKind::UntrackedToTracked,
    OpKind::PackageFileSet01,
    OpKind::RustCapCross,
    OpKind::EditGoPackageClause,
    OpKind::AddNestedGoMod,
    OpKind::BreakSyntax,
    OpKind::FlipGenerated,
    OpKind::FlipExported,
    OpKind::EditThenRevert,
    OpKind::TouchFile,
    OpKind::TwinSymbolInScipCoveredFile,
    OpKind::OutOfBandWrite,
];

/// One edit step; `pick` selects among candidates at apply time so a shrunk sequence stays valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutationOp {
    pub kind: OpKind,
    pub pick: usize,
}

/// Deterministic xorshift generator: the same seed yields the same sequence.
pub fn generate_ops(seed: u64, len: usize) -> Vec<MutationOp> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    (0..len)
        .map(|_| MutationOp {
            kind: ALL_OPS[(next() % ALL_OPS.len() as u64) as usize],
            pick: (next() % 1024) as usize,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Upserted,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedChange {
    pub rel: String,
    pub kind: ChangeKind,
}

/// In-memory file map mirrored to a temp directory.
pub struct Workspace {
    dir: crate::test_dir::TestDir,
    pub files: BTreeMap<String, String>,
    pub dialect: Dialect,
    counter: usize,
}

impl Workspace {
    pub fn from_fixture(dialect: Dialect) -> Self {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("testdata/arch-oracle")
            .join(dialect.fixture());
        let mut ws = Self {
            dir: crate::test_dir::TestDir::new("kibitzer-oracle-"),
            files: BTreeMap::new(),
            dialect,
            counter: 0,
        };
        let mut stack = vec![src.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let content = std::fs::read_to_string(&p).unwrap();
                    ws.write(&rel(&src, &p), content);
                }
            }
        }
        ws
    }

    pub fn root(&self) -> &Path {
        &self.dir
    }

    /// Source files in bytewise path order (the order both sides of the oracle use).
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.keys().map(|r| self.root().join(r)).collect()
    }

    fn write(&mut self, rel_path: &str, content: String) -> AppliedChange {
        let abs = self.root().join(rel_path);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(&abs, &content).unwrap();
        self.files.insert(rel_path.to_string(), content);
        AppliedChange {
            rel: rel_path.to_string(),
            kind: ChangeKind::Upserted,
        }
    }

    fn delete(&mut self, rel_path: &str) -> Option<AppliedChange> {
        self.files.remove(rel_path)?;
        std::fs::remove_file(self.root().join(rel_path)).unwrap();
        Some(AppliedChange {
            rel: rel_path.to_string(),
            kind: ChangeKind::Deleted,
        })
    }

    fn sources(&self) -> Vec<String> {
        let ext = format!(".{}", self.dialect.ext());
        self.files
            .keys()
            .filter(|k| k.ends_with(&ext))
            .cloned()
            .collect()
    }

    fn pick_source(&self, pick: usize) -> Option<String> {
        let s = self.sources();
        (!s.is_empty()).then(|| s[pick % s.len()].clone())
    }

    fn dir_of(rel_path: &str) -> String {
        rel_path
            .rsplit_once('/')
            .map_or(".", |(d, _)| d)
            .to_string()
    }

    fn join(dir: &str, name: &str) -> String {
        if dir == "." {
            name.to_string()
        } else {
            format!("{dir}/{name}")
        }
    }

    fn a_func_name(&self, pick: usize) -> String {
        let re =
            regex::Regex::new(r"(?:func|function|fn|def|void|String)\s+([A-Za-z_][A-Za-z0-9_]*)")
                .unwrap();
        let names: Vec<String> = self
            .files
            .values()
            .flat_map(|c| {
                re.captures_iter(c)
                    .map(|m| m[1].to_string())
                    .collect::<Vec<_>>()
            })
            .collect();
        if names.is_empty() {
            "Fallback".to_string()
        } else {
            names[pick % names.len()].clone()
        }
    }

    /// Applies `op`, returning the changes it announces (empty for `OutOfBandWrite`).
    pub fn apply(&mut self, op: MutationOp) -> Vec<AppliedChange> {
        self.counter += 1;
        let n = self.counter;
        let d = self.dialect;
        let ext = d.ext();
        let mut out = Vec::new();
        let callee = self.a_func_name(op.pick);
        let target = self.pick_source(op.pick);
        match op.kind {
            OpKind::AddFile | OpKind::UntrackedToTracked => {
                let dir = target.as_deref().map_or(".".into(), Self::dir_of);
                let name = Self::join(&dir, &format!("gen{n}.{ext}"));
                out.push(self.write(&name, d.new_file(&dir, &format!("Fn{n}"), &callee)));
            }
            OpKind::EditBody | OpKind::TouchFile => {
                if let Some(t) = target {
                    let mut c = self.files[&t].clone();
                    if op.kind == OpKind::EditBody {
                        c.push_str(&d.extra_func(&format!("Edit{n}"), &callee));
                    }
                    out.push(self.write(&t, c));
                }
            }
            OpKind::EditThenRevert => {
                if let Some(t) = target {
                    let before = self.files[&t].clone();
                    let mut c = before.clone();
                    c.push_str(&d.extra_func(&format!("Edit{n}"), &callee));
                    out.push(self.write(&t, c));
                    out.push(self.write(&t, before));
                }
            }
            OpKind::DeleteFile => {
                if self.sources().len() > 1 {
                    out.extend(target.and_then(|t| self.delete(&t)));
                }
            }
            OpKind::RenameFile => {
                if let Some(t) = target {
                    let c = self.files[&t].clone();
                    let new = Self::join(&Self::dir_of(&t), &format!("renamed{n}.{ext}"));
                    out.extend(self.delete(&t));
                    out.push(self.write(&new, c));
                }
            }
            OpKind::MoveSymbol => {
                if let Some(t) = target {
                    let c = self.files[&t].clone();
                    let dirs: BTreeSet<String> =
                        self.sources().iter().map(|s| Self::dir_of(s)).collect();
                    let dirs: Vec<_> = dirs.into_iter().collect();
                    let dir = dirs[op.pick % dirs.len()].clone();
                    let new = Self::join(&dir, &format!("moved{n}.{ext}"));
                    let c = if d == Dialect::Go {
                        let pkg = dir.rsplit('/').next().unwrap_or("p");
                        c.replacen(c.lines().next().unwrap_or(""), &format!("package {pkg}"), 1)
                    } else {
                        c
                    };
                    out.extend(self.delete(&t));
                    out.push(self.write(&new, c));
                }
            }
            OpKind::AddSameNamedSymbol | OpKind::TwinSymbolInScipCoveredFile => {
                let dir = target.as_deref().map_or(".".into(), Self::dir_of);
                let name = Self::join(&dir, &format!("twin{n}.{ext}"));
                out.push(self.write(&name, d.new_file(&dir, &callee, &callee)));
            }
            OpKind::CfgTwinDifferentFieldTypes if d == Dialect::Go => self.go_twin(
                "type Cfg struct{ F int }\n",
                "type Cfg struct{ F string }\n",
                &mut out,
            ),
            OpKind::CfgTwinTypeVsInterface if d == Dialect::Go => self.go_twin(
                "type Thing struct{}\n",
                "type Thing interface{ M() }\n",
                &mut out,
            ),
            OpKind::CfgTwinDifferentEmbeds if d == Dialect::Go => self.go_twin(
                "type Emb struct{ Base }\n",
                "type Emb struct{ Derived }\n",
                &mut out,
            ),
            OpKind::PackageFileSet01 => {
                let (path, body) = match d {
                    Dialect::Go => ("zz/zz.go", "package zz\n\nfunc Zz() {}\n"),
                    Dialect::Ts => ("zz/zz.ts", "export function zz() {}\n"),
                    Dialect::Rust => ("src/zz.rs", "pub fn zz() {}\n"),
                    Dialect::Python => ("zz/zz.py", "def zz():\n    pass\n"),
                    Dialect::Java => (
                        "com/acme/zz/Zz.java",
                        "package com.acme.zz;\n\npublic class Zz {}\n",
                    ),
                };
                if self.files.contains_key(path) {
                    out.extend(self.delete(path));
                } else {
                    out.push(self.write(path, body.to_string()));
                }
            }
            OpKind::RustCapCross if d == Dialect::Rust => {
                let big = "src/big.rs";
                let over = self.files.get(big).is_some_and(|c| c.len() > 1024);
                let body = if over {
                    "pub fn big() {}\n".to_string()
                } else {
                    format!(
                        "pub fn big() {{}}\n// {}\n",
                        "x".repeat(crate::rust_syntax::MAX_FILE_BYTES + 16)
                    )
                };
                out.push(self.write(big, body));
            }
            OpKind::EditGoPackageClause if d == Dialect::Go => {
                if let Some(t) = target {
                    let c = self.files[&t].clone();
                    let first = c.lines().next().unwrap_or("").to_string();
                    let new = if first.ends_with("_renamed") {
                        first.trim_end_matches("_renamed").to_string()
                    } else {
                        format!("{first}_renamed")
                    };
                    out.push(self.write(&t, c.replacen(&first, &new, 1)));
                }
            }
            OpKind::AddNestedGoMod if d == Dialect::Go => {
                if self.files.contains_key("nested/go.mod") {
                    out.extend(self.delete("nested/go.mod"));
                } else {
                    out.push(self.write("nested/go.mod", "module example.com/nested\n".into()));
                    out.push(self.write("nested/n.go", "package nested\n\nfunc N() {}\n".into()));
                }
            }
            OpKind::BreakSyntax => {
                if let Some(t) = target {
                    let c = self.files[&t].clone();
                    let c = c
                        .strip_suffix("\nfunc (\n")
                        .map_or_else(|| format!("{c}\nfunc (\n"), str::to_string);
                    out.push(self.write(&t, c));
                }
            }
            OpKind::FlipGenerated => {
                if let Some(t) = target {
                    let banner = if d == Dialect::Python {
                        "# Code generated by oracle. DO NOT EDIT.\n"
                    } else {
                        "// Code generated by oracle. DO NOT EDIT.\n"
                    };
                    let c = self.files[&t].clone();
                    let c = c
                        .strip_prefix(banner)
                        .map_or_else(|| format!("{banner}{c}"), str::to_string);
                    out.push(self.write(&t, c));
                }
            }
            OpKind::FlipExported => {
                if let Some(t) = target {
                    let c = self.files[&t].clone();
                    out.push(self.write(&t, flip_exported(d, &c)));
                }
            }
            OpKind::OutOfBandWrite => {
                if let Some(t) = target {
                    let mut c = self.files[&t].clone();
                    c.push_str(&d.extra_func(&format!("Oob{n}"), &callee));
                    self.write(&t, c);
                }
            }
            _ => {}
        }
        out
    }

    fn go_twin(&mut self, linux: &str, windows: &str, out: &mut Vec<AppliedChange>) {
        for (file, body) in [("twin_linux.go", linux), ("twin_windows.go", windows)] {
            out.push(self.write(&format!("b/{file}"), format!("package b\n\n{body}")));
        }
    }
}

fn flip_exported(d: Dialect, src: &str) -> String {
    match d {
        Dialect::Go => {
            let re = regex::Regex::new(r"func ([A-Za-z])(\w*)").unwrap();
            let Some(m) = re.captures(src) else {
                return src.to_string();
            };
            let first = m[1].chars().next().unwrap();
            let flipped = if first.is_uppercase() {
                first.to_lowercase().to_string()
            } else {
                first.to_uppercase().to_string()
            };
            src.replacen(&m[0], &format!("func {flipped}{}", &m[2]), 1)
        }
        Dialect::Ts => {
            if src.contains("export function") {
                src.replacen("export function", "function", 1)
            } else {
                src.replacen("function", "export function", 1)
            }
        }
        Dialect::Rust => {
            if src.contains("pub fn") {
                src.replacen("pub fn", "fn", 1)
            } else {
                src.replacen("fn ", "pub fn ", 1)
            }
        }
        Dialect::Python => {
            if src.contains("def _x_") {
                src.replacen("def _x_", "def ", 1)
            } else {
                src.replacen("def ", "def _x_", 1)
            }
        }
        Dialect::Java => {
            if src.contains("public class") {
                src.replacen("public class", "class", 1)
            } else {
                src.replacen("class ", "public class ", 1)
            }
        }
    }
}

// ------------------------------------------------------------------ appliers and driver

pub struct Built {
    pub model: ArchModel,
    pub graph: ImportGraph,
}

/// The incremental side of the oracle. Epic 3 supplies the real `apply_file_change` adapter.
pub trait Applier {
    /// Called once with the untouched fixture, so every op after it is an update.
    fn prime(&mut self, _ws: &Workspace) {}
    fn apply(&mut self, ws: &Workspace, changes: &[AppliedChange]);
    /// Forces a worktree sweep (out-of-band writes); the oracle calls it before comparing.
    fn sweep(&mut self, _ws: &Workspace) {}
    fn build(&mut self, ws: &Workspace, include_private: bool) -> Result<Built>;
}

fn read_all(ws: &Workspace) -> Vec<(PathBuf, String)> {
    ws.paths()
        .into_iter()
        .filter_map(|p| std::fs::read_to_string(&p).ok().map(|s| (p, s)))
        .collect()
}

/// The reference: a from-scratch build over the workspace, in bytewise path order.
pub fn full_build(ws: &Workspace, include_private: bool) -> Result<Built> {
    let _ = crate::rust_syntax::take_skip_notes();
    let _ = crate::rust_syntax::drain_skip_caps();
    let graph = build_import_graph(ws.root(), &ws.paths())?;
    let model = build_model(
        ws.root(),
        &read_all(ws),
        &graph,
        &PruneConfig { include_private },
    )?;
    Ok(Built { model, graph })
}

/// Incremental = full rebuild, until Epic 3 replaces it.
pub struct FullRebuildStub;

impl Applier for FullRebuildStub {
    fn apply(&mut self, _ws: &Workspace, _changes: &[AppliedChange]) {}
    fn build(&mut self, ws: &Workspace, include_private: bool) -> Result<Built> {
        full_build(ws, include_private)
    }
}

/// Deliberately wrong applier: remembers deleted files' contents forever.
#[derive(Default)]
pub struct IgnoreDeleteStub {
    contents: BTreeMap<PathBuf, String>,
}

impl Applier for IgnoreDeleteStub {
    fn apply(&mut self, ws: &Workspace, changes: &[AppliedChange]) {
        for c in changes.iter().filter(|c| c.kind == ChangeKind::Upserted) {
            let abs = ws.root().join(&c.rel);
            if let Ok(s) = std::fs::read_to_string(&abs) {
                self.contents.insert(abs, s);
            }
        }
    }
    fn sweep(&mut self, ws: &Workspace) {
        for (p, s) in read_all(ws) {
            self.contents.entry(p).or_insert(s);
        }
    }
    fn build(&mut self, ws: &Workspace, include_private: bool) -> Result<Built> {
        self.sweep(ws);
        let graph = build_import_graph(ws.root(), &ws.paths())?;
        let files: Vec<_> = self
            .contents
            .iter()
            .map(|(p, s)| (p.clone(), s.clone()))
            .collect();
        let model = build_model(ws.root(), &files, &graph, &PruneConfig { include_private })?;
        Ok(Built { model, graph })
    }
}

#[derive(Debug)]
pub struct OracleFailure {
    pub seed: u64,
    pub include_private: bool,
    pub ops: Vec<MutationOp>,
    pub diff: Vec<String>,
}

impl std::fmt::Display for OracleFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = format!(
            "oracle divergence seed={} include_private={} ops={:?}\n",
            self.seed, self.include_private, self.ops
        );
        for d in self.diff.iter().take(20) {
            let _ = writeln!(s, "{d}");
        }
        f.write_str(&s)
    }
}

/// Replays `ops`; `Some(diff)` at the first step where `applier` differs from the full build.
fn first_divergence(
    dialect: Dialect,
    ops: &[MutationOp],
    include_private: bool,
    applier: &mut dyn Applier,
) -> Option<Vec<String>> {
    let mut ws = Workspace::from_fixture(dialect);
    applier.prime(&ws);
    for op in ops {
        let changes = ws.apply(*op);
        applier.apply(&ws, &changes);
        applier.sweep(&ws);
        let want = full_build(&ws, include_private);
        let got = applier.build(&ws, include_private);
        let diff = match (want, got) {
            (Ok(w), Ok(g)) => CanonicalModel::new(&w.model, Some(&w.graph))
                .diff(&CanonicalModel::new(&g.model, Some(&g.graph))),
            (Err(_), Err(_)) => Vec::new(),
            (w, g) => vec![format!(
                "error mismatch: full ok={} incremental ok={}",
                w.is_ok(),
                g.is_ok()
            )],
        };
        if !diff.is_empty() {
            return Some(diff);
        }
    }
    None
}

/// Runs the seeded sequence for both `include_private` values; on failure shrinks to the
/// shortest failing op list (greedy removal) and reports the seed.
pub fn run_oracle(
    dialect: Dialect,
    seed: u64,
    steps: usize,
    make_applier: &dyn Fn() -> Box<dyn Applier>,
) -> Result<(), OracleFailure> {
    let ops = generate_ops(seed, steps);
    for include_private in [true, false] {
        let fails = |seq: &[MutationOp]| {
            first_divergence(dialect, seq, include_private, make_applier().as_mut())
        };
        let Some(mut diff) = fails(&ops) else {
            continue;
        };
        let mut shrunk = ops.clone();
        let mut i = 0;
        while i < shrunk.len() {
            let mut candidate = shrunk.clone();
            candidate.remove(i);
            match fails(&candidate) {
                Some(d) => {
                    shrunk = candidate;
                    diff = d;
                }
                None => i += 1,
            }
        }
        // Drop everything after the failing step.
        while shrunk.len() > 1 {
            let candidate = &shrunk[..shrunk.len() - 1];
            match fails(candidate) {
                Some(d) => {
                    diff = d;
                    shrunk.pop();
                }
                None => break,
            }
        }
        return Err(OracleFailure {
            seed,
            include_private,
            ops: shrunk,
            diff,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub() -> Box<dyn Applier> {
        Box::new(FullRebuildStub)
    }

    #[test]
    fn canonical_model_diff_should_name_the_single_differing_edge_and_file_when_one_call_edge_differs()
     {
        let ws = Workspace::from_fixture(Dialect::Go);
        let built = full_build(&ws, true).unwrap();
        let mut other = built.model.clone();
        other.call_edges.push(crate::arch_model::CallEdge {
            from: "x::A".into(),
            to: "b::Run".into(),
            resolved: true,
            file: ws.root().join("a.go"),
            line: 12,
            source: crate::arch_model::EdgeSource::Heuristic,
            external: false,
        });
        let diff = CanonicalModel::new(&built.model, None).diff(&CanonicalModel::new(&other, None));
        assert_eq!(diff.len(), 1, "{diff:?}");
        assert!(diff[0].contains("[call_edge] file=a.go"), "{diff:?}");
        assert!(diff[0].contains("b::Run"), "{diff:?}");
    }

    #[test]
    fn oracle_should_pass_with_full_rebuild_stub_before_any_incremental_code_exists() {
        for dialect in [Dialect::Go, Dialect::Ts, Dialect::Rust] {
            for seed in 1..=3 {
                run_oracle(dialect, seed, 12, &stub).unwrap_or_else(|f| panic!("{dialect:?}: {f}"));
            }
        }
    }

    #[test]
    fn oracle_should_fail_and_print_seed_7_with_at_most_3_ops_when_apply_ignores_delete_file() {
        let make = || -> Box<dyn Applier> { Box::<IgnoreDeleteStub>::default() };
        let failure = run_oracle(Dialect::Go, 7, 30, &make).expect_err("must diverge");
        let text = failure.to_string();
        assert!(text.contains("seed=7"), "{text}");
        assert!(failure.ops.len() <= 3, "{text}");
        assert_eq!(
            failure.ops.last().unwrap().kind,
            OpKind::DeleteFile,
            "{text}"
        );
    }

    #[test]
    fn oracle_should_compare_broken_file_field_by_field_when_break_syntax_op_applied() {
        let mut ws = Workspace::from_fixture(Dialect::Go);
        let before = full_build(&ws, true).unwrap();
        // d/solo.go imports b and is the only file of package d.
        let mut c = ws.files["d/solo.go"].clone();
        c.push_str("\nfunc (\n");
        ws.write("d/solo.go", c);
        let after = full_build(&ws, true).unwrap();
        let broken = ws.root().join("d/solo.go");
        assert!(
            after
                .model
                .pruning
                .files_with_parse_errors
                .contains(&broken)
        );
        assert!(after.graph.file_packages.contains_key(&broken));
        assert!(after.model.import_edges.iter().any(|e| e.file == broken));
        assert!(after.graph.nodes.iter().any(|n| n.ends_with("/d")));
        assert!(!after.model.packages.keys().any(|k| k.ends_with("/d")));
        assert!(before.model.packages.keys().any(|k| k.ends_with("/d")));
    }

    #[test]
    fn oracle_should_reset_rust_skip_state_between_builds_when_two_builds_run_in_one_process() {
        let mut ws = Workspace::from_fixture(Dialect::Rust);
        ws.apply(MutationOp {
            kind: OpKind::RustCapCross,
            pick: 0,
        });
        let _ = full_build(&ws, true).unwrap();
        ws.apply(MutationOp {
            kind: OpKind::RustCapCross,
            pick: 0,
        });
        let _ = full_build(&ws, true).unwrap();
        assert!(crate::rust_syntax::take_skip_notes().is_empty());
    }

    /// Builds `ws` from `paths` in the given order through the production full-build entry,
    /// on the one-parse path (`legacy` false) or the two-parse path.
    fn build_in_order(ws: &Workspace, paths: &[PathBuf], legacy: bool) -> ArchModel {
        crate::arch_model::build_model_from_files_mode(
            ws.root(),
            paths,
            &PruneConfig {
                include_private: true,
            },
            legacy,
        )
        .unwrap()
    }

    /// Every input order a caller can produce: sorted, reversed, rotated, and git's
    /// "tracked first, untracked trailing" shape with every third file untracked.
    fn input_orders(ws: &Workspace) -> Vec<Vec<PathBuf>> {
        let sorted = ws.paths();
        let mut reversed = sorted.clone();
        reversed.reverse();
        let mut rotated = sorted.clone();
        rotated.rotate_left(sorted.len() / 2);
        let (mut tracked, untracked): (Vec<_>, Vec<_>) = sorted
            .iter()
            .cloned()
            .enumerate()
            .partition(|(i, _)| i % 3 != 0);
        tracked.extend(untracked);
        let git_like = tracked.into_iter().map(|(_, p)| p).collect();
        vec![sorted, reversed, rotated, git_like]
    }

    /// Asserts every input order yields the same canonical model and the same export bytes.
    fn assert_order_independent(ws: &Workspace) -> ArchModel {
        let orders = input_orders(ws);
        let reference = build_in_order(ws, &orders[0], false);
        let reference_json = serde_json::to_string(&reference).unwrap();
        let canon = CanonicalModel::new(&reference, None);
        for legacy in [false, true] {
            for order in &orders {
                let model = build_in_order(ws, order, legacy);
                let diff = canon.diff(&CanonicalModel::new(&model, None));
                assert!(diff.is_empty(), "legacy={legacy} {order:?}: {diff:?}");
                assert_eq!(
                    reference_json,
                    serde_json::to_string(&model).unwrap(),
                    "legacy={legacy} export bytes differ for {order:?}"
                );
            }
        }
        reference
    }

    #[test]
    fn oracle_should_agree_on_path_order_when_inputs_permuted_or_untracked_file_added() {
        for kind in [
            OpKind::CfgTwinDifferentFieldTypes,
            OpKind::CfgTwinTypeVsInterface,
            OpKind::CfgTwinDifferentEmbeds,
            OpKind::UntrackedToTracked,
        ] {
            let mut ws = Workspace::from_fixture(Dialect::Go);
            ws.apply(MutationOp { kind, pick: 0 });
            assert_order_independent(&ws);
        }
        for dialect in [Dialect::Ts, Dialect::Rust] {
            assert_order_independent(&Workspace::from_fixture(dialect));
        }
    }

    #[test]
    fn path_order_should_record_the_windows_field_type_when_cfg_twin_assembled_in_either_order() {
        let mut ws = Workspace::from_fixture(Dialect::Go);
        ws.apply(MutationOp {
            kind: OpKind::CfgTwinDifferentFieldTypes,
            pick: 0,
        });
        let model = assert_order_independent(&ws);
        let (_, fields) = model
            .struct_field_types
            .iter()
            .find(|(k, _)| k.ends_with("/b::Cfg"))
            .expect("Cfg recorded");
        assert_eq!(fields["F"], "string", "b_windows.go is the last writer");
    }

    #[test]
    fn path_order_should_take_the_first_short_name_by_sorted_path_when_package_names_differ() {
        let mut ws = Workspace::from_fixture(Dialect::Go);
        ws.write("x/a.go", "package alpha\n\nfunc A() {}\n".into());
        ws.write("x/b.go", "package beta\n\nfunc B() {}\n".into());
        ws.write(
            "c/c.go",
            "package c\n\nimport \"example.com/oracle/x\"\n\nfunc C() { x.A() }\n".into(),
        );
        let model = assert_order_independent(&ws);
        let aliases = &model.file_import_aliases[&ws.root().join("c/c.go")];
        assert_eq!(
            aliases.get("alpha").map(String::as_str),
            Some("example.com/oracle/x")
        );
        assert!(!aliases.contains_key("beta"), "{aliases:?}");
    }

    #[test]
    fn path_order_should_use_the_last_file_kind_for_by_package_when_twin_is_type_and_interface() {
        let mut ws = Workspace::from_fixture(Dialect::Go);
        ws.apply(MutationOp {
            kind: OpKind::CfgTwinTypeVsInterface,
            pick: 0,
        });
        ws.write(
            "c/c.go",
            "package c\n\nimport \"example.com/oracle/b\"\n\ntype User struct{ b.Thing }\n".into(),
        );
        let model = assert_order_independent(&ws);
        let edge = model
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("/c::User") && e.resolved)
            .expect("qualified embed resolved through by_package");
        assert_eq!(
            edge.kind,
            Some(crate::arch_model::TypeRelationKind::Implements)
        );
    }

    #[test]
    fn path_order_should_pick_the_first_parent_by_sorted_path_when_twins_embed_different_types() {
        let mut ws = Workspace::from_fixture(Dialect::Go);
        ws.write(
            "p/base.go",
            "package p\n\ntype Base struct{ N int }\ntype Derived struct{ N int }\n".into(),
        );
        ws.write(
            "p/a_emb.go",
            "package p\n\ntype Emb struct{ Base }\n".into(),
        );
        ws.write(
            "p/b_emb.go",
            "package p\n\ntype Emb struct{ Derived }\n".into(),
        );
        ws.write(
            "p/get.go",
            "package p\n\nfunc (e *Emb) Get() int { return e.N }\n".into(),
        );
        let model = assert_order_independent(&ws);
        let promoted: Vec<_> = model
            .promoted_field_accesses
            .iter()
            .filter(|e| e.file.ends_with("p/get.go"))
            .map(|e| e.to.clone())
            .collect();
        assert_eq!(promoted.len(), 1, "{promoted:?}");
        assert!(promoted[0].ends_with("::Base.N"), "{promoted:?}");
    }

    #[test]
    fn path_order_should_sort_foo_go_before_foo_slash_x_go_when_compared_bytewise() {
        let root = Path::new("/r");
        let mut paths = vec![
            root.join("foo/x.go"),
            root.join("foo.go"),
            root.join("foo-bar.go"),
        ];
        assert!(
            Path::new("foo/x.go") < Path::new("foo.go"),
            "PathBuf::cmp is component-wise"
        );
        paths = crate::arch_assemble::path_ordered(root, &paths);
        let names: Vec<_> = paths.iter().map(|p| rel(root, p)).collect();
        assert_eq!(names, ["foo-bar.go", "foo.go", "foo/x.go"]);
    }

    #[test]
    fn path_order_should_keep_export_bytes_when_an_untracked_file_becomes_tracked() {
        let ws = Workspace::from_fixture(Dialect::Go);
        let sorted = ws.paths();
        let moved = sorted[1].clone();
        let mut untracked_last: Vec<_> = sorted.iter().filter(|p| **p != moved).cloned().collect();
        untracked_last.push(moved);
        let a = serde_json::to_string(&build_in_order(&ws, &untracked_last, false)).unwrap();
        let b = serde_json::to_string(&build_in_order(&ws, &sorted, false)).unwrap();
        assert_eq!(a, b);
    }
}
