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
            if header == "workspace" || header.starts_with("workspace.") {
                manifest.has_workspace = true;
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
        if table == "package" {
            if let Some(rest) = line.strip_prefix("name")
                && let Some(name) = quoted_value(rest)
            {
                manifest.package = Some(name);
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

/// Crates under `repo_root`, from every `Cargo.toml` among `files` (the shared walk, so
/// `.gitignore`, `SKIP_DIRS` and `testdata/` are honoured the same way as for Go).
pub(crate) fn load_crates(repo_root: &Path, files: &[PathBuf]) -> Vec<CrateDir> {
    let mut crates = Vec::new();
    for dir in crate::affected_lang::manifest_dirs(repo_root, files, &["Cargo.toml"]) {
        // A file listed by git but deleted in the working tree is not a crate any more.
        let Ok(text) = std::fs::read_to_string(repo_root.join(&dir).join("Cargo.toml")) else {
            continue;
        };
        crates.push(CrateDir {
            dir,
            manifest: parse_manifest(&text),
        });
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

/// Drops manifests nested inside another crate that no workspace claims (test fixtures such
/// as `core/tests/fx/Cargo.toml`): they are not buildable with `cargo test -p`, and their
/// files belong to the enclosing crate. A nested crate stays when an ancestor workspace lists
/// it in `members` (minus `exclude`) or a kept crate depends on it by `path`.
fn workspace_members(all: Vec<CrateDir>) -> Vec<CrateDir> {
    let mut kept = vec![false; all.len()];
    for (i, c) in all.iter().enumerate() {
        kept[i] = strict_ancestors(&all, &c.dir).next().is_none()
            || strict_ancestors(&all, &c.dir).any(|a| lists_member(a, &c.dir));
    }
    loop {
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
        let mut changed = false;
        for (i, c) in all.iter().enumerate() {
            if !kept[i] && path_dirs.contains(&c.dir) {
                kept[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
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

/// Whether a changed path can alter a crate's build or tests.
fn is_rust_relevant(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("rs")
        || path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml")
}

fn is_manifest(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml")
}

/// The crate a touched path seeds, or a bail-out when the touch cannot be narrowed.
fn seed_for(
    crates: &[CrateDir],
    path: &Path,
    removed: bool,
) -> std::result::Result<Option<String>, BailOutReason> {
    let owner = nearest_crate(crates, path);
    if !is_rust_relevant(path) {
        // Fixtures read via `include_str!`/tests (json, sql, proto) still belong to the crate.
        return Ok(owner.and_then(|c| c.manifest.package.clone()));
    }
    if is_manifest(path) && crate::affected_lang::in_ignored_dir(path) {
        return Ok(owner.and_then(|c| c.manifest.package.clone()));
    }
    let own_manifest =
        owner.filter(|c| is_manifest(path) && c.dir == path.parent().unwrap_or(Path::new("")));
    if own_manifest.is_some_and(|c| c.manifest.has_workspace) {
        return Err(BailOutReason::WorkspaceManifestChanged {
            path: path.to_path_buf(),
        });
    }
    // A removed manifest ends a package unless it sat inside another crate without being a
    // workspace member (a fixture). A removed `.rs` file never does: its manifest, if gone,
    // is in the diff itself.
    let gone = removed && is_manifest(path) && own_manifest.is_none() && {
        let dir = path.parent().unwrap_or(Path::new(""));
        strict_ancestors(crates, dir).next().is_none()
            || strict_ancestors(crates, dir).any(|a| lists_member(a, dir))
    };
    if gone {
        return Err(BailOutReason::PackageFullyRemoved {
            path: path.to_path_buf(),
        });
    }
    Ok(owner.and_then(|c| c.manifest.package.clone()))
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
            if let Some(real) = known.get(&norm(dep)) {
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

/// Whether the diff removes a real (non-fixture) `Cargo.toml`: a Rust project existed at `base`
/// even if no crate survives in the working tree.
pub(crate) fn removes_manifest(changed: &[ChangedFile]) -> bool {
    changed
        .iter()
        .flat_map(touched_paths)
        .any(|(p, removed)| removed && is_manifest(p) && !crate::affected_lang::in_ignored_dir(p))
}

/// Affected crate names among `crates`, or a bail-out when the diff cannot be narrowed.
pub(crate) fn affected_in(
    crates: &[CrateDir],
    changed: &[ChangedFile],
) -> std::result::Result<BTreeSet<String>, BailOutReason> {
    let mut seeds = BTreeSet::new();
    for (path, removed) in changed.iter().flat_map(touched_paths) {
        if let Some(name) = seed_for(crates, path, removed)? {
            seeds.insert(name);
        }
    }
    Ok(close_over_dependents(crates, seeds))
}

/// Affected crate names, or a bail-out when the diff cannot be narrowed.
#[cfg(test)]
pub(crate) fn affected_crates(
    repo_root: &Path,
    changed: &[ChangedFile],
) -> anyhow::Result<std::result::Result<BTreeSet<String>, BailOutReason>> {
    use anyhow::Context;
    if changed.is_empty() {
        return Ok(Ok(BTreeSet::new()));
    }
    let files = crate::check::walk_and_collect_files(repo_root)
        .with_context(|| format!("walking {}", repo_root.display()))?;
    Ok(affected_in(&load_crates(repo_root, &files), changed))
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
        let seed = seed_for(&crates, Path::new("core/tests/data/x.json"), false);
        assert_eq!(seed, Ok(Some("core".to_string())));
        assert_eq!(seed_for(&crates, Path::new("docs/x.md"), false), Ok(None));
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
    fn removed_rs_file_outside_any_crate_is_not_a_removed_package() {
        let removed = Path::new("docs/examples/x.rs");
        assert_eq!(seed_for(&[], removed, true), Ok(None));
        let crates = vec![CrateDir {
            dir: PathBuf::from("core"),
            manifest: parse_manifest("[package]\nname = \"core\"\n"),
        }];
        assert_eq!(seed_for(&crates, removed, true), Ok(None));
        let manifest = Path::new("app/Cargo.toml");
        assert!(seed_for(&crates, manifest, true).is_err());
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
        let seed = seed_for(&kept, Path::new("core/tests/fx/src/lib.rs"), false);
        assert_eq!(seed, Ok(Some("core".to_string())));
        // Deleting a fixture manifest is not a removed package.
        assert_eq!(
            seed_for(&kept, Path::new("core/tests/fx/Cargo.toml"), true),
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
        assert_eq!(names, ["a", "x"]);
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
        assert_eq!(names, ["root", "a", "extra"]);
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
                seed_for(&kept, Path::new("vendor/extra/src/lib.rs"), false),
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
}
