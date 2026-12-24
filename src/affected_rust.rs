//! Rust half of `kibitzer architecture affected`: maps changed files to Cargo crates and walks
//! the crate dependency graph in reverse, so the output feeds `cargo test -p <crate>`.
//!
//! Crate granularity, not module: `use crate::` edges stay inside one crate, and the edges that
//! decide who must re-test (path/workspace dependencies between crates) live in `Cargo.toml`
//! manifests, which the import graph never reads. Manifest parsing is a line scan, not a TOML
//! parser, like `rust_crate_key`; see `docs/rust-parity.md` for the accepted gaps.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::affected::{BailOutReason, ChangeStatus, ChangedFile};

/// What one `Cargo.toml` declares.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub package: Option<String>,
    pub has_workspace: bool,
    /// Dependency names (the `package = "..."` rename wins over the table key).
    pub deps: BTreeSet<String>,
    /// `[workspace] members` / `exclude` entries (globs relative to the manifest dir).
    pub members: Vec<String>,
    pub exclude: Vec<String>,
    /// `path = "..."` dependency targets (relative to the manifest dir); Cargo makes
    /// path dependencies inside a workspace root automatic members.
    pub path_deps: Vec<String>,
    /// `[workspace.dependencies]` entries that rename a package (key -> real name).
    pub ws_renames: BTreeMap<String, String>,
    /// Dependency keys inherited with `workspace = true`; their real name comes from the
    /// workspace root's `ws_renames`.
    pub ws_inherited: BTreeSet<String>,
    /// A `[package]` section (or dotted/inline `package`) was seen, even if its name did not parse.
    pub package_declared: bool,
    /// `[patch.*]` / `[replace]` entries as (patched package name when known, `path` value).
    /// The path doubles as a claim (see `path_deps`); the name adds a reverse edge from every
    /// crate depending on that name to the crate at the path.
    pub patches: Vec<(Option<String>, String)>,
}

impl Manifest {
    /// A crate that cannot be named: no parsable `package.name`, and not a pure `[workspace]`
    /// root. Dropping it would silently under-report, so callers bail out instead.
    fn unnamed(&self) -> bool {
        self.package.is_none() && (!self.has_workspace || self.package_declared)
    }
}

fn quoted_strings(text: &str) -> Vec<String> {
    text.split(['"', '\''])
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn is_dependency_table(table: &str) -> bool {
    !table.starts_with("workspace")
        && (table.ends_with("dependencies") || table.contains("dependencies."))
}

/// Whether `rest` (`= { workspace = true }`, or `= true` for a dotted/header key) inherits.
fn is_workspace_true(rest: &str, dotted_or_header: bool) -> bool {
    if dotted_or_header {
        return rest.trim_start().strip_prefix('=').map(str::trim) == Some("true");
    }
    rest.match_indices("workspace").any(|(idx, key)| {
        let before = rest[..idx].chars().next_back();
        before.is_none_or(|c| matches!(c, '{' | ',' | ' ' | '\t'))
            && rest[idx + key.len()..]
                .trim_start()
                .strip_prefix('=')
                .is_some_and(|v| v.trim_start().starts_with("true"))
    })
}

fn quoted_value(rest: &str) -> Option<String> {
    let value = rest.trim_start().strip_prefix('=')?.trim();
    let quote = value.chars().next().filter(|q| matches!(q, '"' | '\''))?;
    let value = &value[1..];
    Some(value[..value.find(quote)?].to_string())
}

/// Value of `key = "x"` inside an inline table such as `{ path = "..", package = "x" }`.
fn inline_key_value(rest: &str, key: &str) -> Option<String> {
    rest.match_indices(key).find_map(|(idx, _)| {
        // Whole key only: `../packages/core` or `subpackage = ..` must not match.
        let before = rest[..idx].chars().next_back();
        if before.is_some_and(|c| !matches!(c, '{' | ',' | ' ' | '\t')) {
            return None;
        }
        quoted_value(&rest[idx + key.len()..])
    })
}

fn is_patch_table(table: &str) -> bool {
    table == "patch"
        || table == "replace"
        || table.starts_with("patch.")
        || table.starts_with("replace.")
}

/// The patched package name shown by a `[patch.<registry>.<name>]` or `[replace."<name>:<ver>"]`
/// header: `Some(Some(name))`, `Some(None)` for a header-form table whose name is not
/// recoverable, `None` for anything else (including a registry table `[patch.crates-io]`).
fn patch_header_name(header: &str) -> Option<Option<String>> {
    if let Some(spec) = header.strip_prefix("replace.") {
        let spec = spec.trim_matches(['"', '\'']);
        return Some(Some(spec.split(':').next().unwrap_or(spec).to_string()));
    }
    let rest = header.strip_prefix("patch.")?;
    let (prefix, name) = rest.rsplit_once('.')?;
    // An odd quote count means the split landed inside a quoted registry URL.
    (prefix.matches(['"', '\'']).count() % 2 == 0)
        .then(|| Some(name.trim_matches(['"', '\'']).to_string()))
}

/// One line of a `[patch.*]` / `[replace]` table: claims its `path` and remembers the name.
fn record_patch_line(manifest: &mut Manifest, header: &Option<Option<String>>, line: &str) {
    let Some((key, rest)) = line.split_once('=') else {
        return;
    };
    let key = key.trim();
    let eq_rest = format!("={rest}");
    if let Some(name) = header {
        if key.trim_matches(['"', '\'']) == "path"
            && let Some(path) = quoted_value(&eq_rest)
        {
            manifest.path_deps.push(path.clone());
            manifest.patches.push((name.clone(), path));
        }
        return;
    }
    // A quoted key (`"a:0.1.0"`) may itself contain dots: split only after its closing quote.
    let (name, field) = match key.chars().next().filter(|q| matches!(q, '"' | '\'')) {
        Some(q) => key[1..].split_once(q).map_or((&key[1..], ""), |(n, tail)| {
            (n, tail.trim_start_matches('.'))
        }),
        None => key.split_once('.').unwrap_or((key, "")),
    };
    let path = if field == "path" {
        quoted_value(&eq_rest)
    } else if field.is_empty() {
        inline_key_value(rest, "path")
    } else {
        None
    };
    if let Some(path) = path {
        let name = inline_key_value(rest, "package")
            .unwrap_or_else(|| name.split(':').next().unwrap_or(name).to_string());
        manifest.path_deps.push(path.clone());
        manifest.patches.push((Some(name), path));
    }
}

pub(crate) fn parse_manifest(text: &str) -> Manifest {
    let mut manifest = Manifest::default();
    let mut table = String::new();
    // `[dependencies.foo]` form: the key comes from the header, a later `package =` renames it.
    let mut header_dep: Option<String> = None;
    // `[workspace.dependencies.foo]` form.
    let mut ws_header_dep: Option<String> = None;
    // `foo.package = "real"` dotted renames, applied once the whole table is read.
    let mut dotted_renames: Vec<(String, String)> = Vec::new();
    // `members = [` / `exclude = [` array still open across lines.
    let mut open_array: Option<bool> = None;
    // `[patch.<registry>.<name>]` / `[replace."<name>:<ver>"]` header form: the patched name
    // (when the header shows it); `path = "..."` lines inside are claims.
    let mut patch_header: Option<Option<String>> = None;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if let Some(is_members) = open_array {
            let target = if is_members {
                &mut manifest.members
            } else {
                &mut manifest.exclude
            };
            target.extend(quoted_strings(line));
            if line.contains(']') {
                open_array = None;
            }
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let header = header.trim_matches(['[', ']']).trim().to_string();
            header_dep = None;
            ws_header_dep = None;
            patch_header = patch_header_name(&header);
            if let Some(name) = header.strip_prefix("workspace.dependencies.") {
                ws_header_dep = Some(name.trim_matches(['"', '\'']).to_string());
            }
            if let Some((prefix, name)) = header.rsplit_once('.')
                && is_dependency_table(prefix)
                && !prefix.starts_with("workspace")
            {
                let name = name.trim_matches(['"', '\'']).to_string();
                manifest.deps.insert(name.clone());
                header_dep = Some(name);
            }
            let header = header.replace(['"', '\''], "");
            if header == "workspace" || header.starts_with("workspace.") {
                manifest.has_workspace = true;
            }
            if header == "package" {
                manifest.package_declared = true;
            }
            table = header;
            continue;
        }
        if let Some(dep) = &ws_header_dep {
            if let Some(rest) = line.strip_prefix("package")
                && let Some(real) = quoted_value(rest)
            {
                manifest.ws_renames.insert(dep.clone(), real);
            } else if let Some(rest) = line.strip_prefix("path")
                && let Some(path) = quoted_value(rest)
            {
                manifest.path_deps.push(path);
            }
            continue;
        }
        if let Some(dep) = &header_dep {
            if let Some(rest) = line.strip_prefix("workspace")
                && is_workspace_true(rest, true)
            {
                manifest.ws_inherited.insert(dep.clone());
            } else if let Some(rest) = line.strip_prefix("package")
                && let Some(real) = quoted_value(rest)
            {
                manifest.deps.remove(dep);
                manifest.deps.insert(real);
            } else if let Some(rest) = line.strip_prefix("path")
                && let Some(path) = quoted_value(rest)
            {
                manifest.path_deps.push(path);
            }
            continue;
        }
        if table == "workspace"
            && let Some((key, rest)) = line.split_once('=')
            && matches!(key.trim(), "members" | "exclude")
        {
            let is_members = key.trim() == "members";
            let target = if is_members {
                &mut manifest.members
            } else {
                &mut manifest.exclude
            };
            target.extend(quoted_strings(rest));
            if rest.contains('[') && !rest.contains(']') {
                open_array = Some(is_members);
            }
            continue;
        }
        if table == "workspace.dependencies"
            && let Some((key, rest)) = line.split_once('=')
        {
            let key = key.trim();
            let (name, field) = key.split_once('.').unwrap_or((key, ""));
            let name = name.trim().trim_matches(['"', '\'']);
            let real = if field == "package" {
                quoted_value(&format!("={rest}"))
            } else if field.is_empty() {
                inline_key_value(rest, "package")
            } else {
                None
            };
            if let Some(real) = real {
                manifest.ws_renames.insert(name.to_string(), real);
            }
            // A path dep declared only here still makes the target an automatic member.
            let path = if field == "path" {
                quoted_value(&format!("={rest}"))
            } else if field.is_empty() {
                inline_key_value(rest, "path")
            } else {
                None
            };
            if let Some(path) = path {
                manifest.path_deps.push(path);
            }
            continue;
        }
        if is_patch_table(&table) {
            record_patch_line(&mut manifest, &patch_header, line);
        } else if table == "package" {
            if let Some((key, rest)) = line.split_once('=')
                && key.trim().trim_matches(['"', '\'']) == "name"
                && let Some(name) = quoted_value(&format!("={rest}"))
            {
                manifest.package = Some(name);
            }
        } else if table.is_empty() {
            // `package.name = "x"` / `package = { name = "x" }` before any table header.
            if let Some((key, rest)) = line.split_once('=') {
                let key: String = key.replace(['"', '\''], "");
                let key = key.trim();
                if key == "package" || key.starts_with("package.") {
                    manifest.package_declared = true;
                }
                if key == "package.name"
                    && let Some(name) = quoted_value(&format!("={rest}"))
                {
                    manifest.package = Some(name);
                } else if key == "package"
                    && let Some(name) = inline_key_value(rest, "name")
                {
                    manifest.package = Some(name);
                }
            }
        } else if is_dependency_table(&table)
            && let Some((key, rest)) = line.split_once('=')
        {
            let dotted_path = key.trim().ends_with(".path");
            let dotted_package = key.trim().ends_with(".package");
            let dotted_workspace = key.trim().ends_with(".workspace");
            let key = key.trim().split('.').next().unwrap_or("").trim();
            let key = key.trim_matches(['"', '\'']);
            if key.is_empty() {
                continue;
            }
            if dotted_path && let Some(path) = quoted_value(&format!("={rest}")) {
                manifest.path_deps.push(path);
            } else if let Some(path) = inline_key_value(rest, "path") {
                manifest.path_deps.push(path);
            }
            if dotted_package && let Some(real) = quoted_value(&format!("={rest}")) {
                dotted_renames.push((key.to_string(), real));
            }
            let inherits = if dotted_workspace {
                is_workspace_true(&format!("={rest}"), true)
            } else {
                is_workspace_true(rest, false)
            };
            if inherits {
                manifest.ws_inherited.insert(key.to_string());
            }
            let name = inline_key_value(rest, "package").unwrap_or_else(|| key.to_string());
            manifest.deps.insert(name);
        }
    }
    for (key, real) in dotted_renames {
        if manifest.deps.remove(&key) {
            manifest.deps.insert(real);
        }
    }
    manifest
}

/// Cargo treats `-` and `_` in crate names as the same name.
fn norm(name: &str) -> String {
    name.replace('-', "_")
}

/// A crate directory (repo-relative) with its parsed manifest.
pub(crate) struct CrateDir {
    dir: PathBuf,
    manifest: Manifest,
}

/// Repo-relative dirs holding a `Cargo.toml`. Unlike the shared Go walk this does not drop
/// `SKIP_DIRS` (`build/`, `vendor/`, `out/` are real Cargo member or path-dependency names);
/// only `.git`, `target` and `node_modules` never hold a project. `.gitignore` is honoured.
fn cargo_manifest_dirs(repo_root: &Path) -> Vec<PathBuf> {
    let mut cmd = crate::git_cmd::git_command(repo_root);
    cmd.args([
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ])
    .args(["--", "Cargo.toml", ":(glob)**/Cargo.toml"]);
    let listed = crate::git_cmd::bounded_output(cmd, crate::git_cmd::ARCHIVE_TIMEOUT)
        .filter(|o| o.status.success());
    let mut rels: Vec<PathBuf> = match listed {
        Some(o) => String::from_utf8_lossy(&o.stdout)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect(),
        None => {
            let mut out = Vec::new();
            walk_manifests(repo_root, Path::new(""), &mut out);
            out
        }
    };
    rels.retain(|rel| {
        !rel.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|n| matches!(n, ".git" | "target" | "node_modules"))
        })
    });
    rels.sort();
    rels.dedup();
    rels.into_iter()
        .map(|rel| rel.parent().unwrap_or(Path::new("")).to_path_buf())
        .collect()
}

fn walk_manifests(root: &Path, rel: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root.join(rel)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let child = rel.join(&name);
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if !matches!(name.to_str(), Some(".git" | "target" | "node_modules")) {
                walk_manifests(root, &child, out);
            }
        } else if name == "Cargo.toml" {
            out.push(child);
        }
    }
}

/// Crates under `repo_root`, from every `Cargo.toml` outside `.git`/`target`/`node_modules`
/// and `.gitignore`d paths, minus unclaimed nested fixtures (see [`workspace_members`]).
pub(crate) fn load_crates(repo_root: &Path) -> Vec<CrateDir> {
    let mut crates = Vec::new();
    for dir in cargo_manifest_dirs(repo_root) {
        let manifest = match std::fs::read_to_string(repo_root.join(&dir).join("Cargo.toml")) {
            Ok(text) => parse_manifest(&text),
            // Listed by git but deleted in the working tree: not a crate any more.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            // Present but unreadable (non-UTF-8, permissions): keep it as an unnamed crate so
            // `affected_in` bails out instead of silently losing it.
            Err(_) => Manifest::default(),
        };
        crates.push(CrateDir { dir, manifest });
    }
    workspace_members(crates)
}

/// Lexically resolves `.`/`..` so a `path = "../core"` dependency compares with a crate dir.
fn join_normalized(base: &Path, rel: &str) -> PathBuf {
    let mut out: Vec<std::ffi::OsString> = base
        .components()
        .map(|c| c.as_os_str().to_owned())
        .collect();
    for part in Path::new(rel).components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::Normal(p) => out.push(p.to_owned()),
            _ => {}
        }
    }
    out.into_iter().collect()
}

/// Whether workspace root `root` lists `dir` (a descendant) in `members` and not in `exclude`.
fn lists_member(root: &CrateDir, dir: &Path) -> bool {
    if !root.manifest.has_workspace || root.manifest.members.is_empty() {
        return false;
    }
    let Ok(rel) = dir.strip_prefix(&root.dir) else {
        return false;
    };
    let rel = rel.to_string_lossy().replace('\\', "/");
    let rel = rel.as_str();
    let members: Vec<String> = root
        .manifest
        .members
        .iter()
        .map(|m| normalize_member_pattern(m))
        .collect();
    crate::glob::matches_scope(rel, &members)
        && !root
            .manifest
            .exclude
            .iter()
            .any(|e| crate::glob::matches_scope(rel, &[normalize_member_pattern(e)]))
}

/// Cargo accepts `./crates/*` and `tools/x/` in `members`/`exclude`; `rel` never has either.
fn normalize_member_pattern(pat: &str) -> String {
    let mut p = pat.replace('\\', "/");
    while let Some(rest) = p.strip_prefix("./") {
        p = rest.to_string();
    }
    p.trim_end_matches('/').to_string()
}

fn strict_ancestors<'a>(crates: &'a [CrateDir], dir: &Path) -> impl Iterator<Item = &'a CrateDir> {
    let dir = dir.to_path_buf();
    crates
        .iter()
        .filter(move |a| a.dir != dir && dir.starts_with(&a.dir))
}

/// Whether workspace root `root` names `dir` (a descendant) in `exclude`: a deliberately
/// standalone crate, not a fixture.
fn excludes_member(root: &CrateDir, dir: &Path) -> bool {
    let Ok(rel) = dir.strip_prefix(&root.dir) else {
        return false;
    };
    let rel = rel.to_string_lossy().replace('\\', "/");
    root.manifest.has_workspace
        && root
            .manifest
            .exclude
            .iter()
            .any(|e| crate::glob::matches_scope(&rel, &[normalize_member_pattern(e)]))
}

fn dir_is_ignored(dir: &Path) -> bool {
    crate::affected_lang::in_ignored_dir(&dir.join("Cargo.toml"))
}

/// Whether some kept crate depends on `dir` by `path`.
fn is_path_dependency(crates: &[CrateDir], dir: &Path) -> bool {
    crates.iter().any(|c| {
        c.manifest
            .path_deps
            .iter()
            .any(|p| join_normalized(&c.dir, p) == dir)
    })
}

/// Drops manifests Cargo would not treat as a package of this repo. A nested manifest inside
/// another crate that no workspace claims (a test fixture such as `core/tests/fx/Cargo.toml`)
/// is dropped: it is not buildable with `cargo test -p` and its files belong to the enclosing
/// crate. Kept: top-level manifests; nested ones an ancestor workspace lists in `members`
/// (minus `exclude`), a kept crate depends on by `path`, or that are standalone (own
/// `[workspace]`, or named in an ancestor's `exclude`), since an edit there must not read as
/// "nothing changed". A manifest under an ignored directory name (`vendor/`, `build/`,
/// `testdata/`, ...) is kept only when claimed by `members` or a `path` dependency.
fn workspace_members(all: Vec<CrateDir>) -> Vec<CrateDir> {
    let ignored: Vec<bool> = all.iter().map(|c| dir_is_ignored(&c.dir)).collect();
    let mut kept = vec![false; all.len()];
    for (i, c) in all.iter().enumerate() {
        kept[i] = !ignored[i]
            && (strict_ancestors(&all, &c.dir).next().is_none()
                || c.manifest.has_workspace
                || strict_ancestors(&all, &c.dir)
                    .any(|a| lists_member(a, &c.dir) || excludes_member(a, &c.dir)));
    }
    loop {
        let kept_dirs: BTreeSet<&Path> = all
            .iter()
            .zip(&kept)
            .filter(|(_, k)| **k)
            .map(|(c, _)| c.dir.as_path())
            .collect();
        let path_dirs: BTreeSet<PathBuf> = all
            .iter()
            .zip(&kept)
            .filter(|(_, k)| **k)
            .flat_map(|(c, _)| {
                c.manifest
                    .path_deps
                    .iter()
                    .map(|p| join_normalized(&c.dir, p))
            })
            .collect();
        let mut claimed = Vec::new();
        for (i, c) in all.iter().enumerate() {
            if kept[i] {
                continue;
            }
            let member_of_kept = strict_ancestors(&all, &c.dir)
                .any(|a| kept_dirs.contains(a.dir.as_path()) && lists_member(a, &c.dir));
            if path_dirs.contains(&c.dir) || member_of_kept {
                claimed.push(i);
            }
        }
        if claimed.is_empty() {
            break;
        }
        for i in claimed {
            kept[i] = true;
        }
    }
    all.into_iter()
        .zip(kept)
        .filter_map(|(c, k)| k.then_some(c))
        .collect()
}

fn nearest_crate<'a>(crates: &'a [CrateDir], path: &Path) -> Option<&'a CrateDir> {
    crates
        .iter()
        .filter(|c| path.starts_with(&c.dir))
        .max_by_key(|c| c.dir.components().count())
}

fn is_rust_source(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("rs")
}

fn is_rust_tool_config(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("clippy.toml" | ".clippy.toml" | "rustfmt.toml" | ".rustfmt.toml")
    )
}

fn is_manifest(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml")
}

/// Whether a deleted `Cargo.toml` at `dir` ended a package of this repo (as opposed to a
/// fixture or vendored copy). `base_text` is its content at the base ref, when known.
fn removed_manifest_was_a_package(
    crates: &[CrateDir],
    dir: &Path,
    base_text: Option<&str>,
) -> bool {
    let no_ancestor = strict_ancestors(crates, dir).next().is_none();
    (no_ancestor && !dir_is_ignored(dir))
        || strict_ancestors(crates, dir).any(|a| lists_member(a, dir) || excludes_member(a, dir))
        || base_text.is_some_and(|t| parse_manifest(t).has_workspace)
        || is_path_dependency(crates, dir)
}

/// The crate a touched path seeds, or a bail-out when the touch cannot be narrowed.
/// `base_manifests` holds the base-ref text of deleted manifests (to spot a standalone
/// `[workspace]` crate that is no longer on disk).
fn seed_for(
    crates: &[CrateDir],
    path: &Path,
    removed: bool,
    base_manifests: &BTreeMap<PathBuf, String>,
) -> std::result::Result<Option<String>, BailOutReason> {
    let owner = nearest_crate(crates, path);
    if let Some(c) = owner.filter(|c| c.manifest.unnamed()) {
        return Err(BailOutReason::UnparsableManifest {
            path: c.dir.join("Cargo.toml"),
        });
    }
    let owner_package = owner.and_then(|c| c.manifest.package.clone());
    if !is_manifest(path) {
        // A file no named crate owns cannot be traced to dependents when it is Rust source
        // (reached through `#[path]` / `[[bin]] path`) or a lint/format config that applies to
        // a whole workspace (or to crates below it). Fixture dirs never count.
        let unowned = owner.is_none_or(|c| c.manifest.package.is_none());
        let workspace_wide = owner.is_none_or(|c| c.manifest.has_workspace);
        if !crate::affected_lang::in_ignored_dir(path)
            && ((unowned && is_rust_source(path)) || (workspace_wide && is_rust_tool_config(path)))
        {
            return Err(BailOutReason::UnattributableRustPath {
                path: path.to_path_buf(),
            });
        }
        // Fixtures read via `include_str!`/tests (json, sql, proto) still belong to the crate.
        return Ok(owner_package);
    }
    let dir = path.parent().unwrap_or(Path::new(""));
    let own_manifest = owner.filter(|c| c.dir == dir);
    if own_manifest.is_some_and(|c| c.manifest.has_workspace) {
        return Err(BailOutReason::WorkspaceManifestChanged {
            path: path.to_path_buf(),
        });
    }
    // A removed manifest ends a package unless it was a fixture or vendored copy. A removed
    // `.rs` file never does: its manifest, if gone, is in the diff itself.
    if removed
        && own_manifest.is_none()
        && removed_manifest_was_a_package(crates, dir, base_manifests.get(path).map(String::as_str))
    {
        return Err(BailOutReason::PackageFullyRemoved {
            path: path.to_path_buf(),
        });
    }
    Ok(owner_package)
}

/// `(path, was_removed)` for every path an entry touches: both sides of a rename.
fn touched_paths(entry: &ChangedFile) -> Vec<(&Path, bool)> {
    match &entry.status {
        ChangeStatus::Deleted => vec![(&entry.path, true)],
        ChangeStatus::Renamed { old } => vec![(old, true), (&entry.path, false)],
        _ => vec![(&entry.path, false)],
    }
}

/// Transitive closure of `seeds` over reverse dependency edges between workspace crates.
fn close_over_dependents(crates: &[CrateDir], seeds: BTreeSet<String>) -> BTreeSet<String> {
    let known: BTreeMap<String, String> = crates
        .iter()
        .filter_map(|c| c.manifest.package.as_ref())
        .map(|n| (norm(n), n.clone()))
        .collect();
    let ws_renames: BTreeMap<&String, &String> = crates
        .iter()
        .flat_map(|c| c.manifest.ws_renames.iter())
        .collect();
    // `[patch]`/`[replace]` substitute the crate at a path for a registry name: every crate
    // depending on that name therefore depends on the patching crate too.
    let mut patched_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for c in crates {
        for (name, path) in &c.manifest.patches {
            let dir = join_normalized(&c.dir, path);
            let target = crates.iter().find(|t| t.dir == dir);
            if let (Some(name), Some(real)) =
                (name, target.and_then(|t| t.manifest.package.as_ref()))
            {
                patched_by
                    .entry(norm(name))
                    .or_default()
                    .insert(real.clone());
            }
        }
    }
    let mut dependents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for c in crates {
        let Some(from) = &c.manifest.package else {
            continue;
        };
        for dep in &c.manifest.deps {
            let dep = if c.manifest.ws_inherited.contains(dep) {
                ws_renames.get(dep).map_or(dep, |r| *r)
            } else {
                dep
            };
            let patchers = patched_by.get(&norm(dep)).into_iter().flatten();
            for real in known.get(&norm(dep)).into_iter().chain(patchers) {
                dependents
                    .entry(real.clone())
                    .or_default()
                    .insert(from.clone());
            }
        }
    }
    let mut visited = seeds.clone();
    let mut queue: VecDeque<String> = seeds.into_iter().collect();
    while let Some(node) = queue.pop_front() {
        for importer in dependents.get(&node).into_iter().flatten() {
            if visited.insert(importer.clone()) {
                queue.push_back(importer.clone());
            }
        }
    }
    visited
}

/// Repo-relative paths of `Cargo.toml` files the diff deletes (or renames away).
pub(crate) fn removed_manifests(changed: &[ChangedFile]) -> Vec<PathBuf> {
    changed
        .iter()
        .flat_map(touched_paths)
        .filter(|(p, removed)| *removed && is_manifest(p))
        .map(|(p, _)| p.to_path_buf())
        .collect()
}

/// Whether the diff removes a `Cargo.toml` outside `target`/`node_modules`: a Rust project may
/// have existed at `base` even if no crate survives in the working tree.
pub(crate) fn removes_manifest(changed: &[ChangedFile]) -> bool {
    removed_manifests(changed).iter().any(|p| {
        !p.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|n| matches!(n, "target" | "node_modules"))
        })
    })
}

/// Affected crate names among `crates`, or a bail-out when the diff cannot be narrowed.
pub(crate) fn affected_in(
    crates: &[CrateDir],
    changed: &[ChangedFile],
    base_manifests: &BTreeMap<PathBuf, String>,
) -> std::result::Result<BTreeSet<String>, BailOutReason> {
    let mut seeds = BTreeSet::new();
    for (path, removed) in changed.iter().flat_map(touched_paths) {
        if let Some(name) = seed_for(crates, path, removed, base_manifests)? {
            seeds.insert(name);
        }
    }
    // An unnamed crate cannot appear in the output, yet may depend on any seed.
    if !seeds.is_empty()
        && let Some(c) = crates.iter().find(|c| c.manifest.unnamed())
    {
        return Err(BailOutReason::UnparsableManifest {
            path: c.dir.join("Cargo.toml"),
        });
    }
    Ok(close_over_dependents(crates, seeds))
}

/// Affected crate names, or a bail-out when the diff cannot be narrowed.
#[cfg(test)]
pub(crate) fn affected_crates(
    repo_root: &Path,
    changed: &[ChangedFile],
) -> anyhow::Result<std::result::Result<BTreeSet<String>, BailOutReason>> {
    if changed.is_empty() {
        return Ok(Ok(BTreeSet::new()));
    }
    Ok(affected_in(
        &load_crates(repo_root),
        changed,
        &BTreeMap::new(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_name_deps_renames_and_workspace() {
        let m = parse_manifest(
            "[package]\nname = \"app\"\n\n[dependencies]\ncore = { path = \"../core\" }\nfoo = { package = \"real-foo\", version = \"1\" }\nserde = \"1\" # c\n\n[dev-dependencies.util]\npath = \"../util\"\n\n[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n\n[workspace.dependencies]\nignored = \"1\"\n",
        );
        assert_eq!(m.package.as_deref(), Some("app"));
        assert!(m.has_workspace);
        let deps: Vec<&str> = m.deps.iter().map(String::as_str).collect();
        assert_eq!(deps, ["core", "libc", "real-foo", "serde", "util"]);
    }

    #[test]
    fn dotted_package_rename_in_a_dependencies_table() {
        let m = parse_manifest(
            "[package]\nname = \"app\"\n[dependencies]\ncorelib.package = \"core\"\ncorelib.path = \"../core\"\n",
        );
        assert_eq!(m.deps, BTreeSet::from(["core".to_string()]));
        assert_eq!(m.path_deps, vec!["../core".to_string()]);
    }

    #[test]
    fn workspace_dependency_rename_is_resolved_for_inheriting_members() {
        let root = parse_manifest(
            "[workspace]\nmembers = [\"core\", \"app\"]\n[workspace.dependencies]\ncorelib = { path = \"core\", package = \"core\" }\nother.package = \"util\"\n[workspace.dependencies.third]\npackage = \"tp\"\n",
        );
        assert_eq!(
            root.ws_renames.get("corelib").map(String::as_str),
            Some("core")
        );
        assert_eq!(
            root.ws_renames.get("other").map(String::as_str),
            Some("util")
        );
        assert_eq!(root.ws_renames.get("third").map(String::as_str), Some("tp"));
        let app = parse_manifest(
            "[package]\nname = \"app\"\n[dependencies]\ncorelib.workspace = true\nother = { workspace = true }\n[dependencies.third]\nworkspace = true\n",
        );
        assert_eq!(
            app.ws_inherited,
            BTreeSet::from(["corelib".into(), "other".into(), "third".into()])
        );
        let crates = vec![
            CrateDir {
                dir: "".into(),
                manifest: root,
            },
            krate("core", "[package]\nname = \"core\"\n"),
            CrateDir {
                dir: "app".into(),
                manifest: app,
            },
        ];
        let out = close_over_dependents(&crates, BTreeSet::from(["core".to_string()]));
        assert!(out.contains("app"), "{out:?}");
    }

    #[test]
    fn rename_ignores_package_substring_in_earlier_value() {
        let m = parse_manifest(
            "[package]\nname = \"app\"\n[dependencies]\nc = { path = \"../packages/core\", package = \"core-lib\" }\n",
        );
        assert!(m.deps.contains("core-lib") && !m.deps.contains("c"));
    }

    #[test]
    fn accepts_single_quoted_literal_strings() {
        let m = parse_manifest(
            "[package]\nname = 'core-lib'\n[dependencies]\na = { path = '../a', package = 'real-a' }\n[dependencies.b]\npackage = 'real-b'\n",
        );
        assert_eq!(m.package.as_deref(), Some("core-lib"));
        assert!(m.deps.contains("real-a") && m.deps.contains("real-b"));
    }

    #[test]
    fn non_rust_file_in_crate_seeds_the_crate() {
        let crates = vec![CrateDir {
            dir: PathBuf::from("core"),
            manifest: parse_manifest("[package]\nname = \"core\"\n"),
        }];
        let seed = seed_for(
            &crates,
            Path::new("core/tests/data/x.json"),
            false,
            &BTreeMap::new(),
        );
        assert_eq!(seed, Ok(Some("core".to_string())));
        assert_eq!(
            seed_for(&crates, Path::new("docs/x.md"), false, &BTreeMap::new()),
            Ok(None)
        );
    }

    #[test]
    fn quoted_dependency_keys_lose_their_quotes() {
        let m = parse_manifest(
            "[package]\nname = \"app\"\n[dependencies]\n\"core\" = { path = \"../core\" }\n'util' = \"1\"\n\"a.b\".path = \"x\"\n",
        );
        assert!(m.deps.contains("core") && m.deps.contains("util"));
        assert!(m.deps.iter().all(|d| !d.contains(['"', '\''])));
    }

    #[test]
    fn removed_rs_file_outside_any_crate_is_unattributable_not_a_removed_package() {
        let removed = Path::new("docs/examples/x.rs");
        let unattributable = Err(BailOutReason::UnattributableRustPath {
            path: removed.to_path_buf(),
        });
        assert_eq!(
            seed_for(&[], removed, true, &BTreeMap::new()),
            unattributable
        );
        let crates = vec![CrateDir {
            dir: PathBuf::from("core"),
            manifest: parse_manifest("[package]\nname = \"core\"\n"),
        }];
        assert_eq!(
            seed_for(&crates, removed, true, &BTreeMap::new()),
            unattributable
        );
        let manifest = Path::new("app/Cargo.toml");
        assert!(seed_for(&crates, manifest, true, &BTreeMap::new()).is_err());
    }

    fn krate(dir: &str, manifest: &str) -> CrateDir {
        CrateDir {
            dir: PathBuf::from(dir),
            manifest: parse_manifest(manifest),
        }
    }

    #[test]
    fn nested_fixture_crate_is_not_a_workspace_member() {
        let all = vec![
            krate("core", "[package]\nname = \"core\"\n"),
            krate("core/tests/fx", "[package]\nname = \"fx\"\n"),
        ];
        let kept = workspace_members(all);
        assert_eq!(kept.len(), 1);
        let seed = seed_for(
            &kept,
            Path::new("core/tests/fx/src/lib.rs"),
            false,
            &BTreeMap::new(),
        );
        assert_eq!(seed, Ok(Some("core".to_string())));
        // Deleting a fixture manifest is not a removed package.
        assert_eq!(
            seed_for(
                &kept,
                Path::new("core/tests/fx/Cargo.toml"),
                true,
                &BTreeMap::new()
            ),
            Ok(Some("core".to_string()))
        );
    }

    #[test]
    fn members_with_dot_slash_or_trailing_slash_are_listed() {
        let all = vec![
            krate(
                "",
                "[workspace]\nmembers = [\"./crates/*\", \"tools/x/\"]\nexclude = [\"./crates/skip/\"]\n",
            ),
            krate("crates/a", "[package]\nname = \"a\"\n"),
            krate("crates/skip", "[package]\nname = \"skip\"\n"),
            krate("tools/x", "[package]\nname = \"x\"\n"),
        ];
        let names: Vec<String> = workspace_members(all)
            .into_iter()
            .filter_map(|c| c.manifest.package)
            .collect();
        // `skip` is excluded from the workspace: a standalone crate, not a fixture.
        assert_eq!(names, ["a", "skip", "x"]);
    }

    #[test]
    fn nested_crate_listed_or_path_depended_on_stays() {
        let all = vec![
            krate(
                "",
                "[workspace]\nmembers = [\n  \"crates/*\", # c\n]\nexclude = [\"crates/skip\"]\n[package]\nname = \"root\"\n[dependencies]\nextra = { path = \"vendor/extra\" }\n",
            ),
            krate("crates/a", "[package]\nname = \"a\"\n"),
            krate("crates/skip", "[package]\nname = \"skip\"\n"),
            krate("vendor/extra", "[package]\nname = \"extra\"\n"),
        ];
        let names: Vec<String> = workspace_members(all)
            .into_iter()
            .filter_map(|c| c.manifest.package)
            .collect();
        assert_eq!(names, ["root", "a", "skip", "extra"]);
    }

    #[test]
    fn path_dep_declared_only_in_workspace_dependencies_keeps_nested_crate() {
        for decl in [
            "extra = { path = \"vendor/extra\" }",
            "extra.path = \"vendor/extra\"",
            "[workspace.dependencies.extra]\npath = \"vendor/extra\"",
        ] {
            let ws = if decl.starts_with('[') {
                format!("[workspace]\nmembers = [\"core\"]\n{decl}\n")
            } else {
                format!("[workspace]\nmembers = [\"core\"]\n[workspace.dependencies]\n{decl}\n")
            };
            let all = vec![
                krate("", &ws),
                krate("core", "[package]\nname = \"core\"\n"),
                krate("vendor/extra", "[package]\nname = \"extra\"\n"),
            ];
            let kept = workspace_members(all);
            assert_eq!(
                seed_for(
                    &kept,
                    Path::new("vendor/extra/src/lib.rs"),
                    false,
                    &BTreeMap::new()
                ),
                Ok(Some("extra".to_string())),
                "{decl}"
            );
        }
    }

    #[test]
    fn plain_package_manifest_is_not_a_workspace() {
        let m = parse_manifest("[package]\nname = \"x\"\n");
        assert!(!m.has_workspace);
        assert!(m.deps.is_empty());
    }

    // --- round-2 review fixes -----------------------------------------------------------

    fn names(crates: Vec<CrateDir>) -> Vec<String> {
        crates
            .into_iter()
            .filter_map(|c| c.manifest.package)
            .collect()
    }

    fn change(path: &str, status: ChangeStatus) -> ChangedFile {
        ChangedFile {
            path: PathBuf::from(path),
            status,
        }
    }

    #[test]
    fn patch_and_replace_paths_are_claims_and_reverse_edges() {
        for (label, root) in [
            (
                "inline",
                "[workspace]\nmembers = [\"b\"]\n[patch.crates-io]\na = { path = \"a\" }\n",
            ),
            (
                "dotted",
                "[workspace]\nmembers = [\"b\"]\n[patch.crates-io]\na.path = \"a\"\n",
            ),
            (
                "header",
                "[workspace]\nmembers = [\"b\"]\n[patch.crates-io.a]\npath = \"a\"\n",
            ),
            (
                "quoted-registry",
                "[workspace]\nmembers = [\"b\"]\n[patch.\"https://example.com/x.git\"]\na = { path = \"a\" }\n",
            ),
            (
                "replace",
                "[workspace]\nmembers = [\"b\"]\n[replace]\n\"a:0.1.0\" = { path = \"a\" }\n",
            ),
        ] {
            let all = vec![
                krate("", root),
                krate("a", "[package]\nname = \"a\"\n"),
                krate(
                    "b",
                    "[package]\nname = \"b\"\n[dependencies]\na = \"0.1\"\n",
                ),
            ];
            let kept = workspace_members(all);
            assert_eq!(
                names(kept.iter().map(clone_crate).collect()),
                ["a", "b"],
                "{label}"
            );
            let out = close_over_dependents(&kept, BTreeSet::from(["a".to_string()]));
            assert_eq!(
                out,
                BTreeSet::from(["a".to_string(), "b".to_string()]),
                "{label}"
            );
        }
    }

    fn clone_crate(c: &CrateDir) -> CrateDir {
        CrateDir {
            dir: c.dir.clone(),
            manifest: Manifest {
                package: c.manifest.package.clone(),
                ..Manifest::default()
            },
        }
    }

    #[test]
    fn a_patch_in_a_members_own_manifest_claims_its_path_too() {
        let all = vec![
            krate("", "[workspace]\nmembers = [\"b\"]\n"),
            krate(
                "b",
                "[package]\nname = \"b\"\n[dependencies]\nfoo = \"1\"\n[patch.crates-io]\nfoo = { path = \"../vendored-foo\" }\n",
            ),
            krate("vendored-foo", "[package]\nname = \"foo-fork\"\n"),
        ];
        let kept = workspace_members(all);
        assert!(kept.iter().any(|c| c.dir == Path::new("vendored-foo")));
        // The patched crate's package name differs from the key: b still depends on it.
        let out = close_over_dependents(&kept, BTreeSet::from(["foo-fork".to_string()]));
        assert!(out.contains("b"), "{out:?}");
    }

    #[test]
    fn dotted_inline_and_quoted_package_names_parse() {
        for text in [
            "package.name = \"x\"\npackage.version = \"0.1.0\"\n",
            "package = { name = \"x\", version = \"0.1.0\" }\n",
            "[package]\n\"name\" = \"x\"\n",
            "[package]\nname = \"x\" # c\n",
            "[\"package\"]\nname = \"x\"\n",
            "[ package ]\nname=\"x\"\n",
        ] {
            let m = parse_manifest(text);
            assert_eq!(m.package.as_deref(), Some("x"), "{text:?}");
            assert!(!m.unnamed(), "{text:?}");
        }
        // `namespace` is not `name`.
        assert_eq!(
            parse_manifest("[package]\nnamespace = \"x\"\n").package,
            None
        );
    }

    #[test]
    fn a_crate_without_a_parsable_name_bails_instead_of_vanishing() {
        let crates = vec![
            krate("", "[workspace]\nmembers = [\"a\", \"b\"]\n"),
            krate("a", "[package]\nname.workspace = true\n"),
            krate(
                "b",
                "[package]\nname = \"b\"\n[dependencies]\na = { path = \"../a\" }\n",
            ),
        ];
        // Editing the unnamed crate itself.
        let touched = [change("a/src/lib.rs", ChangeStatus::Modified)];
        assert!(matches!(
            affected_in(&crates, &touched, &BTreeMap::new()),
            Err(BailOutReason::UnparsableManifest { .. })
        ));
        // Editing another crate while an unnamed one may depend on it.
        let other = [change("b/src/lib.rs", ChangeStatus::Modified)];
        assert!(matches!(
            affected_in(&crates, &other, &BTreeMap::new()),
            Err(BailOutReason::UnparsableManifest { .. })
        ));
        // A pure virtual workspace root is not "unnamed", and an untouched tree seeds nothing.
        let virt = vec![krate("", "[workspace]\nmembers = [\"b\"]\n")];
        assert!(!virt[0].manifest.unnamed());
        assert_eq!(
            affected_in(
                &virt,
                &[change("README.md", ChangeStatus::Modified)],
                &BTreeMap::new()
            ),
            Ok(BTreeSet::new())
        );
        let docs = [change("docs/x.md", ChangeStatus::Modified)];
        assert_eq!(
            affected_in(&crates, &docs, &BTreeMap::new()),
            Ok(BTreeSet::new())
        );
    }

    #[test]
    fn an_unreadable_manifest_is_kept_as_an_unnamed_crate() {
        let dir = crate::test_dir::TestDir::new("kibitzer-affected-rust-unreadable-");
        std::fs::create_dir_all(dir.join("a/src")).unwrap();
        std::fs::write(dir.join("a/Cargo.toml"), b"[package]\nname = \"\xff\"\n").unwrap();
        let crates = load_crates(&dir);
        assert_eq!(crates.len(), 1);
        assert!(crates[0].manifest.unnamed());
        assert!(matches!(
            affected_in(
                &crates,
                &[change("a/src/lib.rs", ChangeStatus::Modified)],
                &BTreeMap::new()
            ),
            Err(BailOutReason::UnparsableManifest { .. })
        ));
    }

    #[test]
    fn workspace_wide_tool_configs_and_unowned_rust_sources_bail_out() {
        let virt = vec![
            krate("", "[workspace]\nmembers = [\"core\"]\n"),
            krate("core", "[package]\nname = \"core\"\n"),
        ];
        let bail = |p: &str| {
            matches!(
                seed_for(&virt, Path::new(p), false, &BTreeMap::new()),
                Err(BailOutReason::UnattributableRustPath { .. })
            )
        };
        assert!(bail("clippy.toml"));
        assert!(bail("rustfmt.toml"));
        assert!(bail(".rustfmt.toml"));
        assert!(bail("shared/x.rs"));
        // A crate-local config or source belongs to its crate; fixtures never count.
        assert_eq!(
            seed_for(
                &virt,
                Path::new("core/clippy.toml"),
                false,
                &BTreeMap::new()
            ),
            Ok(Some("core".to_string()))
        );
        assert!(!bail("core/src/lib.rs"));
        assert!(!bail("testdata/x.rs"));
        assert!(!bail("docs/notes.md"));
        // With no crate at all (a Go repo with a crate elsewhere) a root config still bails.
        let nested = vec![krate("tools/cli", "[package]\nname = \"cli\"\n")];
        assert!(matches!(
            seed_for(&nested, Path::new("rustfmt.toml"), false, &BTreeMap::new()),
            Err(BailOutReason::UnattributableRustPath { .. })
        ));
    }

    #[test]
    fn crate_name_dashes_and_underscores_are_the_same_name() {
        let crates = vec![
            krate("a", "[package]\nname = \"my-lib\"\n"),
            krate(
                "b",
                "[package]\nname = \"app\"\n[dependencies]\nmy_lib = \"1\"\n",
            ),
        ];
        let out = close_over_dependents(&crates, BTreeSet::from(["my-lib".to_string()]));
        assert!(out.contains("app"), "{out:?}");
        let crates = vec![
            krate("a", "[package]\nname = \"my_lib\"\n"),
            krate(
                "b",
                "[package]\nname = \"app\"\n[dependencies]\nmy-lib = \"1\"\n",
            ),
        ];
        let out = close_over_dependents(&crates, BTreeSet::from(["my_lib".to_string()]));
        assert!(out.contains("app"), "{out:?}");
    }

    #[test]
    fn a_removed_path_dependency_manifest_ends_a_package_even_under_an_ignored_dir() {
        let crates = vec![krate(
            "app",
            "[package]\nname = \"app\"\n[dependencies]\nextra = { path = \"../vendor/extra\" }\n",
        )];
        let gone = Path::new("vendor/extra/Cargo.toml");
        assert!(is_path_dependency(&crates, Path::new("vendor/extra")));
        assert!(matches!(
            seed_for(&crates, gone, true, &BTreeMap::new()),
            Err(BailOutReason::PackageFullyRemoved { .. })
        ));
        // Not depended on and under an ignored dir: a vendored copy, not a package.
        let plain = vec![krate("app", "[package]\nname = \"app\"\n")];
        assert_eq!(seed_for(&plain, gone, true, &BTreeMap::new()), Ok(None));
    }

    #[test]
    fn removing_a_manifest_that_is_still_loaded_is_not_a_removed_package() {
        // E.g. deleted in one diff and recreated in the working tree: the crate survives.
        let crates = vec![krate("x", "[package]\nname = \"x\"\n")];
        assert_eq!(
            seed_for(&crates, Path::new("x/Cargo.toml"), true, &BTreeMap::new()),
            Ok(Some("x".to_string()))
        );
    }

    #[test]
    fn a_renamed_manifest_touches_both_its_old_and_new_side() {
        let crates = vec![
            krate("core", "[package]\nname = \"core\"\n"),
            krate("app", "[package]\nname = \"app\"\n"),
        ];
        // Old side: a fixture manifest inside `core` (seeds `core`); new side: `app`.
        let fixture_to_app = [change(
            "app/Cargo.toml",
            ChangeStatus::Renamed {
                old: PathBuf::from("core/tests/fx/Cargo.toml"),
            },
        )];
        assert_eq!(
            affected_in(&crates, &fixture_to_app, &BTreeMap::new()),
            Ok(BTreeSet::from(["app".to_string(), "core".to_string()]))
        );
        // A top-level manifest renamed away to a path with no crate there is a removed package.
        let moved = [change(
            "elsewhere/Cargo.toml",
            ChangeStatus::Renamed {
                old: PathBuf::from("gone/Cargo.toml"),
            },
        )];
        assert!(matches!(
            affected_in(&crates, &moved, &BTreeMap::new()),
            Err(BailOutReason::PackageFullyRemoved { .. })
        ));
        assert_eq!(
            removed_manifests(&moved),
            vec![PathBuf::from("gone/Cargo.toml")]
        );
        assert!(removes_manifest(&moved));
        assert!(!removes_manifest(&[change(
            "target/x/Cargo.toml",
            ChangeStatus::Deleted
        )]));
    }

    #[test]
    fn manifests_under_target_and_node_modules_are_never_crates() {
        let write_tree = |root: &Path| {
            for dir in ["a", "target/debug/b", "node_modules/c", "a/node_modules/d"] {
                std::fs::create_dir_all(root.join(dir)).unwrap();
                std::fs::write(
                    root.join(dir).join("Cargo.toml"),
                    format!("[package]\nname = \"{}\"\n", dir.replace('/', "-")),
                )
                .unwrap();
            }
        };
        // Via git (tracked files are listed even if a global ignore hides `target/`) and via the
        // no-git directory walk.
        for git in [true, false] {
            let dir = crate::test_dir::TestDir::new("kibitzer-affected-rust-skipdirs-");
            write_tree(&dir);
            if git {
                for args in [vec!["init", "-q"], vec!["add", "-f", "."]] {
                    let ok = std::process::Command::new("git")
                        .args(&args)
                        .current_dir(&dir)
                        .status()
                        .unwrap()
                        .success();
                    assert!(ok);
                }
            }
            assert_eq!(
                cargo_manifest_dirs(&dir),
                vec![PathBuf::from("a")],
                "git={git}"
            );
        }
    }

    #[test]
    fn the_directory_walk_does_not_descend_into_target_or_node_modules() {
        let dir = crate::test_dir::TestDir::new("kibitzer-affected-rust-walk-");
        for d in ["a", "target/x", "node_modules/y"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            std::fs::write(dir.join(d).join("Cargo.toml"), "").unwrap();
        }
        let mut found = Vec::new();
        walk_manifests(&dir, Path::new(""), &mut found);
        assert_eq!(found, vec![PathBuf::from("a/Cargo.toml")]);
    }
}
