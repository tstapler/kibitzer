//! What a crate's manifest and root attributes say about moving a body into a default method
//! (`pull-up-method-rust`, docs/pull-up-method-false-positives.md): its edition decides which
//! names the prelude provides, and a root `#![deny(warnings)]` turns the impl-module imports the
//! move leaves unused into errors. Plain text scans; no TOML parser, so unusual manifests read as
//! unknown (edition `0`), which callers treat as the oldest, most conservative edition.

use std::path::Path;

/// First edition whose prelude has `TryFrom`, `TryInto` and `FromIterator`.
pub(crate) const PRELUDE_EDITION: u32 = 2021;

fn section_header(line: &str) -> Option<&str> {
    let t = line.trim();
    t.strip_prefix('[')?.split(']').next().map(str::trim)
}

fn quoted_edition(value: &str) -> Option<u32> {
    let v = value.trim().trim_matches(|c| c == '"' || c == '\'');
    v.parse().ok().filter(|y| (2015..=2100).contains(y))
}

/// What a manifest says about `edition` in the section named `section`.
#[derive(Debug, PartialEq, Eq)]
enum Edition {
    Year(u32),
    Workspace,
    Absent,
}

fn edition_in(manifest: &str, section: &str) -> Edition {
    let mut inside = false;
    for line in manifest.lines() {
        if let Some(h) = section_header(line) {
            inside = h == section;
            continue;
        }
        if !inside {
            continue;
        }
        let t = line.trim();
        if t.starts_with("edition.workspace")
            || (t.starts_with("edition") && t.contains("workspace"))
        {
            return Edition::Workspace;
        }
        if let Some(rest) = t.strip_prefix("edition")
            && let Some(value) = rest.trim_start().strip_prefix('=')
            && let Some(y) = quoted_edition(value.split('#').next().unwrap_or(value))
        {
            return Edition::Year(y);
        }
    }
    Edition::Absent
}

/// The edition of the crate holding `file` (relative to `repo_root` or absolute): the nearest
/// manifest with a `[package]`, following `edition.workspace = true` to a `[workspace.package]`
/// at or below `repo_root`. `0` when there is no such manifest or the workspace is out of reach.
pub(crate) fn manifest_edition(repo_root: &Path, file: &Path) -> u32 {
    let abs = repo_root.join(file);
    let mut dir = abs.parent();
    while let Some(d) = dir {
        if let Ok(text) = std::fs::read_to_string(d.join("Cargo.toml"))
            && text.lines().any(|l| section_header(l) == Some("package"))
        {
            return match edition_in(&text, "package") {
                Edition::Year(y) => y,
                Edition::Absent => 2015,
                Edition::Workspace => workspace_edition(repo_root, d),
            };
        }
        if d == repo_root {
            break;
        }
        dir = d.parent();
    }
    0
}

fn workspace_edition(repo_root: &Path, member: &Path) -> u32 {
    let mut dir = Some(member);
    while let Some(d) = dir {
        if let Ok(text) = std::fs::read_to_string(d.join("Cargo.toml"))
            && let Edition::Year(y) = edition_in(&text, "workspace.package")
        {
            return y;
        }
        if d == repo_root {
            break;
        }
        dir = d.parent();
    }
    0
}

/// Whether the crate root's inner attributes deny (or forbid) `warnings`, `unused` or
/// `unused_imports`, so an import the move leaves unused fails the build.
/// Lints whose result depends on which names a module has in scope (or on its paths), so moving
/// a body into another module can turn a pass into an error.
fn name_dependent_lint(l: &str) -> bool {
    matches!(
        l,
        "warnings"
            | "unused"
            | "unused_imports"
            | "unused_qualifications"
            | "unreachable_pub"
            | "unused_results"
            | "single_use_lifetimes"
            | "elided_lifetimes_in_paths"
            | "explicit_outlives_requirements"
            | "rust_2018_idioms"
    )
}

pub(crate) fn denies_unused_imports(root_source: &str) -> bool {
    let attr = regex::Regex::new(r"#!\[[^\]]*?\b(?:deny|forbid)\(([^)]*)\)").expect("static regex");
    attr.captures_iter(root_source).any(|c| {
        c[1].split(',')
            .map(str::trim)
            .any(|l| name_dependent_lint(l))
    })
}

/// The directory of the nearest `Cargo.toml` with a `[package]` above `file`.
pub(crate) fn package_dir(repo_root: &Path, file: &Path) -> Option<std::path::PathBuf> {
    let abs = repo_root.join(file);
    let mut dir = abs.parent();
    while let Some(d) = dir {
        if let Ok(text) = std::fs::read_to_string(d.join("Cargo.toml"))
            && text.lines().any(|l| section_header(l) == Some("package"))
        {
            return Some(d.to_path_buf());
        }
        if d == repo_root {
            break;
        }
        dir = d.parent();
    }
    None
}

/// Lint levels the manifests above `file` set (`[lints.rust]`, `[workspace.lints.rust]`, also
/// through `lints.workspace = true`): `(an unused-import lint is denied, some lint is denied)`.
/// `RUSTFLAGS` or CI `-D warnings` cannot be seen.
pub(crate) fn manifest_denies(repo_root: &Path, file: &Path) -> (bool, bool) {
    let abs = repo_root.join(file);
    let (mut unused, mut any) = (false, false);
    let mut dir = abs.parent();
    while let Some(d) = dir {
        if let Ok(text) = std::fs::read_to_string(d.join("Cargo.toml")) {
            let mut section = String::new();
            for line in text.lines() {
                if let Some(h) = section_header(line) {
                    section = h.to_string();
                    continue;
                }
                let in_lints =
                    section.starts_with("lints") || section.starts_with("workspace.lints");
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                if !in_lints || !(value.contains("deny") || value.contains("forbid")) {
                    continue;
                }
                let key = key.trim().trim_matches('"');
                let key = if key == "level" {
                    section.rsplit('.').next().unwrap_or(key)
                } else {
                    key
                };
                any = true;
                unused |= name_dependent_lint(key);
            }
        }
        if d == repo_root {
            break;
        }
        dir = d.parent();
    }
    (unused, any)
}

/// `(unused-import lint, any lint)` named by a `#[deny(..)]`/`#![forbid(..)]` attribute anywhere
/// in `source`: a module-level or item-level level can reach a different crate part than the
/// root's.
pub(crate) fn source_denies(source: &str) -> (bool, bool) {
    let attr =
        regex::Regex::new(r"#!?\[[^\]]*?\b(?:deny|forbid)\(([^)]*)\)").expect("static regex");
    let (mut unused, mut any) = (false, false);
    for c in attr.captures_iter(source) {
        any = true;
        unused |= c[1]
            .split(',')
            .map(str::trim)
            .any(|l| name_dependent_lint(l));
    }
    (unused, any)
}

/// Whether the crate root's inner attributes deny or forbid any lint: an `#[allow(..)]` on an
/// impl or module then cannot be assumed harmless to lose.
pub(crate) fn denies_any_lint(root_source: &str) -> bool {
    regex::Regex::new(r"#!\[[^\]]*?\b(?:deny|forbid)\(")
        .expect("static regex")
        .is_match(root_source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn edition_of(files: &[(&str, &str)], file: &str) -> u32 {
        let dir = TestDir::new("pull-up-crate");
        for (p, t) in files {
            let path = dir.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, t).unwrap();
        }
        manifest_edition(&dir, Path::new(file))
    }

    #[test]
    fn reads_the_package_edition() {
        let pkg = |ed: &str| format!("[package]\nname = \"a\"\n{ed}\n");
        let of = |ed: &str| edition_of(&[("Cargo.toml", &pkg(ed))], "src/lib.rs");
        assert_eq!(of("edition = \"2018\""), 2018);
        assert_eq!(of("edition=\"2021\" # trailing"), 2021);
        assert_eq!(of("edition = '2024'"), 2024);
        assert_eq!(of(""), 2015, "no key is edition 2015");
    }

    #[test]
    fn follows_a_workspace_inherited_edition() {
        let ws = "[workspace]\nmembers = [\"m\"]\n[workspace.package]\nedition = \"2018\"\n";
        let member = "[package]\nname = \"m\"\nedition.workspace = true\n";
        let files = [("Cargo.toml", ws), ("m/Cargo.toml", member)];
        assert_eq!(edition_of(&files, "m/src/lib.rs"), 2018);
        let table = "[package]\nname = \"m\"\nedition = { workspace = true }\n";
        let files = [("Cargo.toml", ws), ("m/Cargo.toml", table)];
        assert_eq!(edition_of(&files, "m/src/lib.rs"), 2018);
        let lone = [("m/Cargo.toml", member)];
        assert_eq!(
            edition_of(&lone, "m/src/lib.rs"),
            0,
            "workspace out of reach"
        );
    }

    #[test]
    fn a_workspace_edition_does_not_leak_into_a_package_with_its_own() {
        let ws = "[workspace]\n[workspace.package]\nedition = \"2018\"\n[package]\nname = \"r\"\nedition = \"2021\"\n";
        assert_eq!(edition_of(&[("Cargo.toml", ws)], "src/lib.rs"), 2021);
    }

    #[test]
    fn no_manifest_is_unknown() {
        assert_eq!(edition_of(&[("src/lib.rs", "")], "src/lib.rs"), 0);
    }

    #[test]
    fn detects_denied_unused_imports() {
        assert!(denies_unused_imports("#![deny(warnings)]\n"));
        assert!(denies_unused_imports("#![deny(unused_imports)]\n"));
        assert!(denies_unused_imports("#![forbid(missing_docs, unused)]\n"));
        assert!(denies_unused_imports(
            "#![cfg_attr(test, deny(warnings))]\n"
        ));
        assert!(!denies_unused_imports("#![warn(unused_imports)]\n"));
        assert!(!denies_unused_imports("#![deny(missing_docs)]\n"));
    }

    #[test]
    fn denies_any_lint_sees_deny_and_forbid_inner_attributes_only() {
        assert!(denies_any_lint("#![deny(missing_docs)]\nfn f() {}"));
        assert!(denies_any_lint("#![forbid(unsafe_code)]"));
        assert!(
            denies_any_lint("#![cfg_attr(test, deny(warnings))]"),
            "conservative"
        );
        assert!(!denies_any_lint(
            "#![warn(missing_docs)]\n#[deny(x)] fn f() {}"
        ));
        assert!(!denies_any_lint("fn f() {}"));
    }

    #[test]
    fn manifest_and_source_lint_levels_are_read() {
        let dir = crate::test_dir::TestDir::new("pull-up-lints");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let write = |body: &str| std::fs::write(dir.join("Cargo.toml"), body).unwrap();
        write("[package]\nname = \"a\"\n[lints.rust]\nunused_variables = \"deny\"\n");
        assert_eq!(
            manifest_denies(&dir, Path::new("src/lib.rs")),
            (false, true)
        );
        write("[package]\nname = \"a\"\n[lints.rust]\nunused = \"forbid\"\n");
        assert_eq!(manifest_denies(&dir, Path::new("src/lib.rs")), (true, true));
        write("[package]\nname = \"a\"\n[lints.rust.unused_imports]\nlevel = \"deny\"\n");
        assert_eq!(manifest_denies(&dir, Path::new("src/lib.rs")), (true, true));
        write(
            "[package]\nname = \"a\"\n[lints.rust]\nunused = \"warn\"\n[dependencies]\ndeny = \"1\"\n",
        );
        assert_eq!(
            manifest_denies(&dir, Path::new("src/lib.rs")),
            (false, false)
        );
        assert_eq!(
            source_denies("#[deny(unused_imports)] mod b;"),
            (true, true)
        );
        assert_eq!(
            source_denies("#![deny(missing_docs, warnings)]"),
            (true, true)
        );
        assert_eq!(source_denies("#![deny(missing_docs)]"), (false, true));
        assert_eq!(source_denies("#![warn(unused)]"), (false, false));
        assert_eq!(
            package_dir(&dir, Path::new("src/lib.rs")),
            Some(dir.to_path_buf())
        );
    }
}
