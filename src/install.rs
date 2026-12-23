use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::steering;

const MATCHER: &str = "Edit|Write";

/// Installs kibitzer's `PostToolUse` hook into a Claude Code `settings.json`,
/// merging with whatever is already there. `global` targets `~/.claude/settings.json`
/// (all projects); otherwise `<cwd>/.claude/settings.json` (this project only, matching
/// the convention documented in `docs/checking-invocations.md`). `dry_run` prints the
/// resulting file instead of writing it. Unless `no_steering`, also writes the
/// marker-fenced steering block into the agent instruction file (see `steering.rs`).
pub fn run_install(global: bool, dry_run: bool, no_steering: bool) -> Result<ExitCode> {
    let path = settings_path(global)?;
    let mut settings = read_settings(&path)?;
    let command = hook_command()?;
    if !no_steering && !dry_run {
        // Fail before any write so a bad instruction file cannot leave hooks half-installed.
        apply_steering(&instruction_dir(global)?, true, true)?;
    }

    let added_post_tool_use = merge_hook(&mut settings, &command)?;
    let added_stop = merge_stop_hook(&mut settings, &command)?;

    if !added_post_tool_use && !added_stop {
        println!(
            "[kibitzer] already installed: PostToolUse and Stop hooks already run `kibitzer hook` in {}",
            path.display()
        );
    } else {
        let rendered = serde_json::to_string_pretty(&settings)? + "\n";
        if dry_run {
            print!("[kibitzer] would write {}:\n{rendered}", path.display());
        } else {
            write_creating_parent(&path, &rendered)?;
            if added_post_tool_use {
                println!(
                    "[kibitzer] installed PostToolUse hook (matcher \"{MATCHER}\", command `{command}`) into {}",
                    path.display()
                );
            }
            if added_stop {
                println!(
                    "[kibitzer] installed Stop hook (command `{command}`) into {} — re-checks every \
                     file touched this task, unscoped",
                    path.display()
                );
            }
            println!(
                "[kibitzer] a Claude Code session already watching that settings file picks this up \
                 automatically; otherwise open /hooks once to reload, or restart."
            );
        }
    }

    if !no_steering {
        for change in apply_steering(&instruction_dir(global)?, true, dry_run)? {
            println!("[kibitzer] {change}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Removes what `run_install` added: the steering block from the instruction file(s) and
/// every `kibitzer hook` entry from `settings.json`, leaving all other content alone.
pub fn run_uninstall(global: bool, dry_run: bool) -> Result<ExitCode> {
    let path = settings_path(global)?;
    if !dry_run {
        apply_steering(&instruction_dir(global)?, false, true)?;
    }
    if path.exists() {
        let mut settings = read_settings(&path)?;
        if remove_hooks(&mut settings) {
            if dry_run {
                println!(
                    "[kibitzer] would remove kibitzer hooks from {}",
                    path.display()
                );
            } else {
                write_uninstalled_settings(&path, &settings)?;
                println!("[kibitzer] removed kibitzer hooks from {}", path.display());
            }
        } else {
            println!("[kibitzer] no kibitzer hooks in {}", path.display());
        }
    }
    for change in apply_steering(&instruction_dir(global)?, false, dry_run)? {
        println!("[kibitzer] {change}");
    }
    Ok(ExitCode::SUCCESS)
}

fn settings_path(global: bool) -> Result<PathBuf> {
    if global {
        home_settings_path()
    } else {
        Ok(std::env::current_dir()
            .context("resolving current directory")?
            .join(".claude")
            .join("settings.json"))
    }
}

/// Where the instruction file lives: `~/.claude` globally, else the current directory.
fn instruction_dir(global: bool) -> Result<PathBuf> {
    if global {
        let settings = home_settings_path()?;
        Ok(settings.parent().map(PathBuf::from).unwrap_or_default())
    } else {
        std::env::current_dir().context("resolving current directory")
    }
}

/// Writes `settings` back after uninstall. An empty object is what a fresh install on a
/// project without `.claude/` leaves behind, so delete the file and its directory (only if
/// the directory is then empty) instead of leaving `{}`.
fn write_uninstalled_settings(path: &std::path::Path, settings: &Value) -> Result<()> {
    if settings.as_object().is_some_and(|o| o.is_empty()) {
        std::fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir(parent); // fails harmlessly when not empty
        }
        return Ok(());
    }
    write_creating_parent(path, &(serde_json::to_string_pretty(settings)? + "\n"))
}

fn write_creating_parent(path: &std::path::Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}

/// Adds (`install`) or removes the steering block in `dir`'s instruction files and returns
/// one human-readable line per change. Install updates every existing file among
/// CLAUDE.md/AGENTS.md/GEMINI.md and creates CLAUDE.md when none exists; uninstall touches
/// only files that hold a block, and deletes only a file install itself created (marker + block, byte for byte) that is not a symlink or symlink target.
fn apply_steering(dir: &std::path::Path, install: bool, dry_run: bool) -> Result<Vec<String>> {
    let existing: Vec<PathBuf> = steering::INSTRUCTION_FILES
        .iter()
        .map(|name| dir.join(name))
        .filter(|p| p.exists())
        .collect();
    let targets = if install && existing.is_empty() {
        vec![dir.join(steering::INSTRUCTION_FILES[0])]
    } else {
        existing
    };

    let mut changes = Vec::new();
    for path in targets {
        let current = if path.exists() {
            std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?
        } else {
            String::new()
        };
        let shown = path.display();
        if install {
            let created = !path.exists();
            let updated = if created {
                steering::created_file_content()
            } else {
                steering::upsert(&current)?
            };
            if updated == current {
                changes.push(format!("steering block already current in {shown}"));
                continue;
            }
            if !dry_run {
                write_creating_parent(&path, &updated)?;
            }
            let verb = if dry_run { "would write" } else { "wrote" };
            changes.push(format!("{verb} steering block in {shown}"));
        } else if let Some(updated) = steering::remove(&current)? {
            if !dry_run {
                // Delete only a file whose whole content is what install created, and never
                // a symlink or a symlink target; anything else is rewritten in place.
                let delete = current == steering::created_file_content()
                    && !is_symlink_or_target(dir, &path)?;
                if delete {
                    std::fs::remove_file(&path)
                        .with_context(|| format!("removing {}", path.display()))?;
                } else {
                    write_creating_parent(&path, steering::strip_created_marker(&updated))?;
                }
            }
            let verb = if dry_run { "would remove" } else { "removed" };
            changes.push(format!("{verb} steering block from {shown}"));
        }
    }
    Ok(changes)
}

/// Whether `path` is a symlink, or another instruction file in `dir` symlinks to it.
fn is_symlink_or_target(dir: &std::path::Path, path: &std::path::Path) -> Result<bool> {
    let is_link = |p: &std::path::Path| {
        std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
    };
    if is_link(path) {
        return Ok(true);
    }
    let Ok(canonical) = path.canonicalize() else {
        return Ok(false);
    };
    Ok(steering::INSTRUCTION_FILES
        .iter()
        .map(|n| dir.join(n))
        .any(|other| {
            other != path
                && is_link(&other)
                && other.canonicalize().ok().as_ref() == Some(&canonical)
        }))
}

/// Whether `command` is exactly what install writes: `<path>/kibitzer hook`, with no
/// other arguments. Anything else (`echo kibitzer hook-audit`, `my-kibitzer hook`) is
/// another tool's hook and is left alone.
fn is_kibitzer_hook_command(command: &str) -> bool {
    let Some(binary) = command.trim().strip_suffix(" hook") else {
        return false;
    };
    let name = binary.rsplit(['/', '\\']).next().unwrap_or(binary);
    matches!(name, "kibitzer" | "kibitzer.exe")
}

/// Deletes every hook command install wrote, then prunes only the entries, event arrays
/// and `hooks` object this removal emptied. Returns whether anything was removed.
fn remove_hooks(settings: &mut Value) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };
    let mut removed = false;
    let mut emptied_events = Vec::new();
    for (event, entries) in hooks.iter_mut() {
        let Some(entries) = entries.as_array_mut() else {
            continue;
        };
        let mut touched = false;
        entries.retain_mut(|entry| {
            let Some(cmds) = entry.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let before = cmds.len();
            cmds.retain(|h| {
                !h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(is_kibitzer_hook_command)
            });
            let changed = cmds.len() != before;
            touched |= changed;
            !(changed && cmds.is_empty())
        });
        removed |= touched;
        if touched && entries.is_empty() {
            emptied_events.push(event.clone());
        }
    }
    for event in &emptied_events {
        hooks.remove(event);
    }
    if !emptied_events.is_empty() && hooks.is_empty() {
        settings.as_object_mut().map(|o| o.remove("hooks"));
    }
    removed
}

fn home_settings_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .context("resolving home directory (neither HOME nor USERPROFILE is set)")?;
    Ok(PathBuf::from(home).join(".claude").join("settings.json"))
}

/// The full command line Claude Code should invoke — this binary's own resolved path
/// plus `hook`, so the install survives whether kibitzer was reached via `cargo install`,
/// Homebrew, or a plain `PATH` entry.
fn hook_command() -> Result<String> {
    let exe = std::env::current_exe().context("resolving kibitzer's own executable path")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    Ok(format!("{} hook", exe.display()))
}

fn read_settings(path: &std::path::Path) -> Result<Value> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let raw =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(json!({}));
    }
    let settings: Value = serde_json::from_str(&raw)
        .with_context(|| format!("parsing {} as JSON", path.display()))?;
    if !settings.is_object() {
        bail!(
            "{} does not contain a JSON object at its root",
            path.display()
        );
    }
    Ok(settings)
}

/// Merges a `PostToolUse` hook running `command` under matcher `"Edit|Write"` into
/// `settings`, preserving everything else already there (key order included, since
/// `serde_json`'s `preserve_order` feature is enabled). Returns `Ok(false)` — no change
/// made — if a `PostToolUse` hook already invokes `kibitzer hook`, so running install
/// twice doesn't run the hook twice per edit.
fn merge_hook(settings: &mut Value, command: &str) -> Result<bool> {
    let root = settings
        .as_object_mut()
        .context("settings.json root must be a JSON object")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("`hooks` must be a JSON object")?;
    let post_tool_use = hooks
        .entry("PostToolUse")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .context("`hooks.PostToolUse` must be a JSON array")?;

    let already_installed = post_tool_use.iter().any(|entry| {
        entry
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hooks| {
                hooks.iter().any(|h| {
                    h.get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|c| c.contains("kibitzer hook"))
                })
            })
    });
    if already_installed {
        return Ok(false);
    }

    let matching_entry = post_tool_use
        .iter_mut()
        .find(|e| e.get("matcher").and_then(Value::as_str) == Some(MATCHER));
    match matching_entry {
        Some(entry) => {
            let hooks_array = entry
                .as_object_mut()
                .context("a `hooks.PostToolUse` entry must be a JSON object")?
                .entry("hooks")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .context("a `hooks.PostToolUse` entry's `hooks` must be a JSON array")?;
            hooks_array.push(json!({"type": "command", "command": command}));
        }
        None => {
            post_tool_use.push(json!({
                "matcher": MATCHER,
                "hooks": [{"type": "command", "command": command}]
            }));
        }
    }
    Ok(true)
}

/// Merges a `Stop` hook running `command` into `settings`. Unlike `PostToolUse`,
/// `Stop` has no tool name to match on, so entries here omit `matcher` — but each
/// array item is still a `{"hooks": [...]}` wrapper object, *not* a bare command
/// object; a doc fetch initially suggested the latter, but real, independently
/// working config on this machine (this same global settings.json's own
/// `UserPromptSubmit` entry, and the `ponytail` plugin's `hooks.json`) confirms the
/// wrapper shape is what Claude Code actually expects for a no-matcher event.
/// Returns `Ok(false)` if a `Stop` hook already invokes `kibitzer hook`, matching
/// `merge_hook`'s idempotency contract.
fn merge_stop_hook(settings: &mut Value, command: &str) -> Result<bool> {
    let root = settings
        .as_object_mut()
        .context("settings.json root must be a JSON object")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("`hooks` must be a JSON object")?;
    let stop = hooks
        .entry("Stop")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .context("`hooks.Stop` must be a JSON array")?;

    let already_installed = stop.iter().any(|entry| {
        entry
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hooks| {
                hooks.iter().any(|h| {
                    h.get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|c| c.contains("kibitzer hook"))
                })
            })
    });
    if already_installed {
        return Ok(false);
    }

    stop.push(json!({"hooks": [{"type": "command", "command": command}]}));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_into_empty_settings() {
        let mut settings = json!({});
        assert!(merge_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        assert_eq!(
            settings,
            json!({
                "hooks": {
                    "PostToolUse": [
                        {"matcher": "Edit|Write", "hooks": [{"type": "command", "command": "/bin/kibitzer hook"}]}
                    ]
                }
            })
        );
    }

    #[test]
    fn preserves_unrelated_existing_settings() {
        let mut settings = json!({
            "model": "sonnet",
            "hooks": {
                "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "some-other-hook"}]}]
            }
        });
        assert!(merge_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        assert_eq!(settings["model"], "sonnet");
        assert_eq!(
            settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
            "some-other-hook"
        );
        assert_eq!(
            settings["hooks"]["PostToolUse"][0]["hooks"][0]["command"],
            "/bin/kibitzer hook"
        );
    }

    #[test]
    fn appends_to_an_existing_edit_write_matcher_instead_of_duplicating_it() {
        let mut settings = json!({
            "hooks": {
                "PostToolUse": [
                    {"matcher": "Edit|Write", "hooks": [{"type": "command", "command": "prettier --write"}]}
                ]
            }
        });
        assert!(merge_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        let entries = settings["hooks"]["PostToolUse"].as_array().unwrap();
        assert_eq!(entries.len(), 1, "should not add a second matcher entry");
        let hooks = entries[0]["hooks"].as_array().unwrap();
        assert_eq!(hooks.len(), 2);
        assert_eq!(hooks[0]["command"], "prettier --write");
        assert_eq!(hooks[1]["command"], "/bin/kibitzer hook");
    }

    #[test]
    fn is_idempotent() {
        let mut settings = json!({});
        assert!(merge_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        assert!(
            !merge_hook(&mut settings, "/bin/kibitzer hook").unwrap(),
            "second install should be a no-op"
        );
        assert_eq!(
            settings["hooks"]["PostToolUse"].as_array().unwrap().len(),
            1
        );
    }

    #[test]
    fn detects_an_already_installed_hook_under_a_different_matcher() {
        // e.g. hand-installed under a broader matcher than "Edit|Write" — still
        // recognized so install doesn't add a redundant second invocation.
        let mut settings = json!({
            "hooks": {
                "PostToolUse": [
                    {"matcher": ".*", "hooks": [{"type": "command", "command": "/usr/local/bin/kibitzer hook"}]}
                ]
            }
        });
        assert!(!merge_hook(&mut settings, "/bin/kibitzer hook").unwrap());
    }

    #[test]
    fn rejects_a_non_object_root() {
        let mut settings = json!([1, 2, 3]);
        assert!(merge_hook(&mut settings, "/bin/kibitzer hook").is_err());
    }

    #[test]
    fn merge_stop_hook_merges_into_empty_settings_with_no_matcher() {
        let mut settings = json!({});
        assert!(merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        assert_eq!(
            settings,
            json!({
                "hooks": {
                    "Stop": [{"hooks": [{"type": "command", "command": "/bin/kibitzer hook"}]}]
                }
            })
        );
    }

    #[test]
    fn merge_stop_hook_preserves_unrelated_existing_settings() {
        let mut settings = json!({
            "model": "sonnet",
            "hooks": {
                "PostToolUse": [{"matcher": "Edit|Write", "hooks": [{"type": "command", "command": "/bin/kibitzer hook"}]}]
            }
        });
        assert!(merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        assert_eq!(settings["model"], "sonnet");
        assert_eq!(
            settings["hooks"]["PostToolUse"][0]["hooks"][0]["command"],
            "/bin/kibitzer hook"
        );
        assert_eq!(
            settings["hooks"]["Stop"][0]["hooks"][0]["command"],
            "/bin/kibitzer hook"
        );
    }

    #[test]
    fn merge_stop_hook_is_idempotent() {
        let mut settings = json!({});
        assert!(merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        assert!(
            !merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap(),
            "second install should be a no-op"
        );
        assert_eq!(settings["hooks"]["Stop"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn merge_stop_hook_appends_alongside_an_existing_unrelated_stop_hook() {
        let mut settings = json!({
            "hooks": {
                "Stop": [{"hooks": [{"type": "command", "command": "some-other-stop-hook"}]}]
            }
        });
        assert!(merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap());
        let entries = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["hooks"][0]["command"], "some-other-stop-hook");
        assert_eq!(entries[1]["hooks"][0]["command"], "/bin/kibitzer hook");
    }

    #[test]
    fn merge_stop_hook_rejects_a_non_object_root() {
        let mut settings = json!([1, 2, 3]);
        assert!(merge_stop_hook(&mut settings, "/bin/kibitzer hook").is_err());
    }

    use crate::test_dir::TestDir;

    #[test]
    fn uninstall_deletes_an_empty_settings_file_and_its_empty_dir() {
        let dir = TestDir::new("kibitzer-settings-");
        let claude = dir.join(".claude");
        let path = claude.join("settings.json");
        let mut settings = json!({});
        merge_hook(&mut settings, "/bin/kibitzer hook").unwrap();
        merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap();
        write_creating_parent(&path, &serde_json::to_string_pretty(&settings).unwrap()).unwrap();
        assert!(remove_hooks(&mut settings));
        write_uninstalled_settings(&path, &settings).unwrap();
        assert!(!path.exists());
        assert!(!claude.exists());
    }

    #[test]
    fn uninstall_keeps_the_dir_when_it_holds_other_files() {
        let dir = TestDir::new("kibitzer-settings-");
        let claude = dir.join(".claude");
        let path = claude.join("settings.json");
        write_creating_parent(&path, "{}").unwrap();
        std::fs::write(claude.join("other.json"), "x").unwrap();
        write_uninstalled_settings(&path, &json!({})).unwrap();
        assert!(!path.exists());
        assert!(claude.join("other.json").exists());
    }

    #[test]
    fn uninstall_keeps_a_non_empty_settings_file() {
        let dir = TestDir::new("kibitzer-settings-");
        let path = dir.join(".claude").join("settings.json");
        write_uninstalled_settings(&path, &json!({"model": "sonnet"})).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn steering_install_creates_claude_md_when_no_instruction_file_exists() {
        let dir = TestDir::new("kibitzer-steer-");
        let changes = apply_steering(&dir, true, false).unwrap();
        assert_eq!(changes.len(), 1);
        let written = std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap();
        assert_eq!(written, steering::created_file_content());
    }

    #[test]
    fn steering_install_updates_every_existing_instruction_file_only() {
        let dir = TestDir::new("kibitzer-steer-");
        std::fs::write(dir.join("AGENTS.md"), "# agents\n").unwrap();
        std::fs::write(dir.join("GEMINI.md"), "# gemini\n").unwrap();
        apply_steering(&dir, true, false).unwrap();
        assert!(!dir.join("CLAUDE.md").exists());
        for name in ["AGENTS.md", "GEMINI.md"] {
            let text = std::fs::read_to_string(dir.join(name)).unwrap();
            assert!(text.contains(&steering::render_block()), "{name}");
        }
    }

    #[test]
    fn steering_install_twice_changes_nothing_the_second_time() {
        let dir = TestDir::new("kibitzer-steer-");
        std::fs::write(dir.join("CLAUDE.md"), "# rules\n").unwrap();
        apply_steering(&dir, true, false).unwrap();
        let first = std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap();
        let changes = apply_steering(&dir, true, false).unwrap();
        assert!(changes[0].contains("already current"));
        assert_eq!(
            std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
            first
        );
    }

    #[test]
    fn steering_install_replaces_a_stale_block_and_preserves_other_text() {
        let dir = TestDir::new("kibitzer-steer-");
        std::fs::write(
            dir.join("CLAUDE.md"),
            "top\n\n<!-- kibitzer-steering-start -->\nold\n<!-- kibitzer-steering-end -->\n\nbottom\n",
        )
        .unwrap();
        apply_steering(&dir, true, false).unwrap();
        let text = std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap();
        assert!(text.starts_with("top\n\n") && text.ends_with("\n\nbottom\n"));
        assert!(!text.contains("old"));
    }

    #[test]
    fn steering_dry_run_writes_nothing() {
        let dir = TestDir::new("kibitzer-steer-");
        let changes = apply_steering(&dir, true, true).unwrap();
        assert!(changes[0].contains("would write"));
        assert!(!dir.join("CLAUDE.md").exists());
    }

    #[test]
    fn steering_uninstall_restores_the_original_file() {
        let dir = TestDir::new("kibitzer-steer-");
        std::fs::write(dir.join("CLAUDE.md"), "# rules\n").unwrap();
        apply_steering(&dir, true, false).unwrap();
        apply_steering(&dir, false, false).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
            "# rules\n"
        );
    }

    #[test]
    fn steering_uninstall_deletes_a_file_it_leaves_empty() {
        let dir = TestDir::new("kibitzer-steer-");
        apply_steering(&dir, true, false).unwrap();
        apply_steering(&dir, false, false).unwrap();
        assert!(!dir.join("CLAUDE.md").exists());
    }

    #[test]
    fn steering_uninstall_keeps_a_pre_existing_empty_or_blank_file() {
        for original in ["", "  \n\n"] {
            let dir = TestDir::new("kibitzer-steer-");
            std::fs::write(dir.join("CLAUDE.md"), original).unwrap();
            apply_steering(&dir, true, false).unwrap();
            apply_steering(&dir, false, false).unwrap();
            assert_eq!(
                std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
                original
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn steering_uninstall_never_leaves_a_dangling_symlink() {
        let dir = TestDir::new("kibitzer-steer-");
        std::fs::write(dir.join("CLAUDE.md"), "").unwrap();
        std::os::unix::fs::symlink("CLAUDE.md", dir.join("AGENTS.md")).unwrap();
        apply_steering(&dir, true, false).unwrap();
        apply_steering(&dir, false, false).unwrap();
        assert!(dir.join("CLAUDE.md").exists());
        assert!(dir.join("AGENTS.md").exists());
    }

    #[cfg(unix)]
    #[test]
    fn steering_uninstall_keeps_an_install_created_file_that_is_a_symlink_target() {
        let dir = TestDir::new("kibitzer-steer-");
        apply_steering(&dir, true, false).unwrap();
        std::os::unix::fs::symlink("CLAUDE.md", dir.join("AGENTS.md")).unwrap();
        apply_steering(&dir, false, false).unwrap();
        assert!(dir.join("AGENTS.md").exists());
    }

    #[test]
    fn steering_uninstall_without_a_block_touches_nothing() {
        let dir = TestDir::new("kibitzer-steer-");
        std::fs::write(dir.join("CLAUDE.md"), "# rules\n").unwrap();
        assert!(apply_steering(&dir, false, false).unwrap().is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
            "# rules\n"
        );
    }

    #[test]
    fn remove_hooks_undoes_both_merges_and_prunes_empty_containers() {
        let mut settings = json!({"model": "sonnet"});
        merge_hook(&mut settings, "/bin/kibitzer hook").unwrap();
        merge_stop_hook(&mut settings, "/bin/kibitzer hook").unwrap();
        assert!(remove_hooks(&mut settings));
        assert_eq!(settings, json!({"model": "sonnet"}));
        assert!(!remove_hooks(&mut settings));
    }

    #[test]
    fn remove_hooks_keeps_unrelated_hooks_in_a_shared_matcher() {
        let mut settings = json!({"hooks": {"PostToolUse": [
            {"matcher": "Edit|Write", "hooks": [
                {"type": "command", "command": "prettier --write"},
                {"type": "command", "command": "/bin/kibitzer hook"}]}]}});
        assert!(remove_hooks(&mut settings));
        let cmds = settings["hooks"]["PostToolUse"][0]["hooks"]
            .as_array()
            .unwrap();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0]["command"], "prettier --write");
    }

    #[test]
    fn remove_hooks_leaves_other_tools_whose_command_mentions_kibitzer_hook() {
        let mut settings = json!({"hooks": {"PostToolUse": [{"hooks": [
            {"type": "command", "command": "echo kibitzer hook-audit"},
            {"type": "command", "command": "my-kibitzer hook-wrapper"},
            {"type": "command", "command": "/opt/my-kibitzer hook"},
            {"type": "command", "command": "/bin/kibitzer hook --extra"},
            {"type": "command", "command": "/my dir/kibitzer hook"}]}]}});
        assert!(remove_hooks(&mut settings));
        let cmds = settings["hooks"]["PostToolUse"][0]["hooks"]
            .as_array()
            .unwrap();
        let left: Vec<_> = cmds
            .iter()
            .map(|c| c["command"].as_str().unwrap())
            .collect();
        assert_eq!(
            left,
            [
                "echo kibitzer hook-audit",
                "my-kibitzer hook-wrapper",
                "/opt/my-kibitzer hook",
                "/bin/kibitzer hook --extra"
            ]
        );
    }

    #[test]
    fn remove_hooks_keeps_pre_existing_empty_containers_it_did_not_empty() {
        let mut settings = json!({"hooks": {
            "Notification": [],
            "PreToolUse": [{"matcher": "Bash", "hooks": []}],
            "Stop": [{"hooks": [{"type": "command", "command": "/bin/kibitzer hook"}]}]}});
        assert!(remove_hooks(&mut settings));
        assert_eq!(
            settings,
            json!({"hooks": {
                "Notification": [],
                "PreToolUse": [{"matcher": "Bash", "hooks": []}]}})
        );
    }
}
