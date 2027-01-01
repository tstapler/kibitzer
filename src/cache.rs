use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::check::CheckResult;
use crate::config::Severity;

/// A cheap fingerprint of a file's on-disk state, used to invalidate cache entries
/// without hashing file contents. `pub(crate)` so `arch_model.rs`'s `ModelCache` can
/// reuse this fingerprinting instead of reimplementing mtime/len stamping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    mtime_secs: u64,
    mtime_nanos: u32,
    len: u64,
}

pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(Stamp {
        mtime_secs: dur.as_secs(),
        mtime_nanos: dur.subsec_nanos(),
        len: meta.len(),
    })
}

/// The file/config/registry fingerprints a result is stamped with, captured BEFORE the checks
/// run: stamping after would let a slow run on old content write its stale results under the
/// stamp of content a faster request had already seen change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamps {
    file_path: PathBuf,
    config_path: PathBuf,
    registry_path: PathBuf,
    file: Option<Stamp>,
    config: Option<Stamp>,
    registry: Option<Stamp>,
}

impl Stamps {
    pub fn capture(file_path: &Path, config_path: &Path, registry_path: &Path) -> Self {
        Stamps {
            file_path: file_path.to_path_buf(),
            config_path: config_path.to_path_buf(),
            registry_path: registry_path.to_path_buf(),
            file: stamp(file_path),
            config: stamp(config_path),
            registry: stamp(registry_path),
        }
    }

    /// Whether the files still look as they did at capture time.
    fn is_current(&self) -> bool {
        *self == Stamps::capture(&self.file_path, &self.config_path, &self.registry_path)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    file_stamp: Stamp,
    /// Fingerprint of the config file whose checks produced `results` — a check
    /// definition edit (command/scope/severity) must invalidate cached results even
    /// if the target file itself didn't change.
    /// `None` for a repo with no `inspect.json` (defaults only): "absent" is its own state, so
    /// creating a config later still invalidates the entry.
    #[serde(default)]
    config_stamp: Option<Stamp>,
    /// Fingerprint of `plugin::default_registry_path()` at the time `results` was
    /// produced — a `plugin install`/`remove` rewrites `registry.json`, and without this
    /// a long-running daemon would keep serving pre-install cached results for a file
    /// forever (pre-mortem.md Failure #2). `None` both when no plugins are installed and
    /// when the registry file doesn't exist for any other reason — `stamp()` is already
    /// `None`-safe for a missing file, so two entries both taken with no `registry.json`
    /// present compare equal (a hit), matching pre-plugin-system cache behavior exactly.
    /// `#[serde(default)]` so a `cache.json` written before this field existed still
    /// deserializes instead of `Cache::load` discarding the whole cache on first run
    /// after upgrade.
    #[serde(default)]
    registry_stamp: Option<Stamp>,
    trigger: String,
    results: Vec<CheckResult>,
}

/// Persistent, file-fingerprint-keyed cache of check results, shared across daemon
/// connections (and, via load/save, across daemon restarts) so unchanged files under
/// repeated `run`/`hook` invocations skip re-executing check commands entirely.
#[derive(Debug, Serialize, Deserialize)]
pub struct Cache {
    entries: HashMap<String, CacheEntry>,
    /// (file_path, check_name) pairs that have failed a blocking check at least once
    /// under a live per-edit trigger without yet passing again — see `apply_grace`.
    #[serde(default)]
    grace_pending: HashMap<String, bool>,
    /// Binary version that wrote this cache. Entries are keyed on file/config/registry
    /// stamps only, so a pre-upgrade result would otherwise keep serving findings that
    /// ignore handling should now hide. Dev builds of one `Cargo.toml` version still share a
    /// cache and a daemon (no build id is embedded); `daemon stop` after rebuilding.
    #[serde(default)]
    kibitzer_version: String,
    /// Bumped when extraction output changes without a crate version bump (dev builds share
    /// a version), so a cache written before the change is discarded, not served stale.
    /// Absent in older files, which read as 0 and never match.
    #[serde(default)]
    schema: u32,
}

/// 1: Rust `SymbolNode` params and provenance fields (Story 1.2).
/// 2: Rust field accesses in the model (Story 7.3).
/// 3: TypeScript, TSX and JavaScript field data in the model (T3.2b).
/// 4: Python call edges in the model (T3.3c).
/// 5: Java and Kotlin field data in the model (T3.2d).
/// 6: Java and Kotlin call edges in the model (T3.3d, T3.3e).
/// 7: Python, Java and Kotlin pure-delegation flags and fields (T3.6f).
/// 8: `is_constant_return` for Python, Java and Kotlin (T3.6g, T3.6h).
const CACHE_SCHEMA: u32 = 8;

/// Hand-written so a fresh cache is stamped with the running version, while a deserialized
/// one without the key (an older binary's file) reads as stamped with nothing.
impl Default for Cache {
    fn default() -> Self {
        Cache {
            entries: HashMap::new(),
            grace_pending: HashMap::new(),
            kibitzer_version: env!("CARGO_PKG_VERSION").to_string(),
            schema: CACHE_SCHEMA,
        }
    }
}

impl Cache {
    /// A version mismatch discards everything, `grace_pending` included, so a first-time
    /// blocking failure gets its one edit of grace again after an upgrade.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Cache>(&raw).ok())
            .filter(|cache| {
                cache.kibitzer_version == env!("CARGO_PKG_VERSION") && cache.schema == CACHE_SCHEMA
            })
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        sweep_stale_temp_files(path);
        // Write-then-rename so a concurrent reader (or a crash mid-write) never sees a torn file.
        // The counter keeps two threads of one daemon from sharing a temp file.
        static SAVE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = path.with_extension(format!(
            "json.tmp-{}-{}",
            std::process::id(),
            SAVE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let write_then_rename =
            fs::write(&tmp, serde_json::to_string(self)?).and_then(|()| fs::rename(&tmp, path));
        write_then_rename.inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    pub fn get(
        &self,
        file_path: &Path,
        config_path: &Path,
        registry_path: &Path,
        trigger: &str,
    ) -> Option<Vec<CheckResult>> {
        let file_stamp = stamp(file_path)?;
        let config_stamp = stamp(config_path);
        let registry_stamp = stamp(registry_path);
        let entry = self.entries.get(&key(file_path))?;
        if entry.trigger == trigger
            && entry.file_stamp == file_stamp
            && entry.config_stamp == config_stamp
            && entry.registry_stamp == registry_stamp
        {
            Some(entry.results.clone())
        } else {
            None
        }
    }

    /// Stores `results` under the `before` stamps taken ahead of the run. Dropped when a stamp
    /// changed while the checks ran: the results describe content that is already gone.
    pub fn put(&mut self, before: Stamps, trigger: &str, results: Vec<CheckResult>) {
        let Some(file_stamp) = before.file else {
            return;
        };
        let config_stamp = before.config;
        if !before.is_current() {
            return;
        }
        self.entries.insert(
            key(&before.file_path),
            CacheEntry {
                file_stamp,
                config_stamp,
                registry_stamp: before.registry,
                trigger: trigger.to_string(),
                results,
            },
        );
    }

    /// Give a first-time blocking failure one edit's grace before it actually blocks:
    /// the first time a given (file, check) pair fails under a live per-edit trigger
    /// (anything other than "batch"), downgrade it to advisory instead of blocking.
    /// Only escalate back to blocking if it's *still* failing the next time this file
    /// is checked — i.e. a multi-step edit (add a reference-style link use, then its
    /// definition in a later edit) gets one edit's worth of slack to self-correct, but
    /// a violation that never gets fixed still blocks on the very next touch. Batch
    /// mode (pre-commit-style, not a live hook) always enforces immediately.
    pub fn apply_grace(&mut self, results: &mut [CheckResult], file_path: &Path, trigger: &str) {
        if trigger == "batch" {
            return;
        }
        for result in results.iter_mut() {
            if result.severity != Severity::Blocking {
                continue;
            }
            let grace_key = format!("{}::{}", key(file_path), result.check_name);
            if result.passed {
                self.grace_pending.remove(&grace_key);
                continue;
            }
            if self.grace_pending.insert(grace_key, true) != Some(true) {
                result.severity = Severity::Advisory;
                result.output.push_str(
                    "\n[kibitzer] first occurrence this edit sequence — will block if still \
                     failing on the next edit to this file",
                );
            }
        }
    }
}

/// A temp file this old belongs to a writer that died between write and rename.
pub(crate) const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(300);

fn sweep_stale_temp_files(cache_path: &Path) {
    let (Some(dir), Some(name)) = (cache_path.parent(), cache_path.file_stem()) else {
        return;
    };
    let prefix = format!("{}.json.tmp-", name.to_string_lossy());
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let is_temp = entry.file_name().to_string_lossy().starts_with(&prefix);
        let age = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| SystemTime::now().duration_since(m).ok());
        if is_temp && age.is_some_and(|age| age > STALE_TEMP_AGE) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn key(file_path: &Path) -> String {
    file_path.to_string_lossy().into_owned()
}

pub fn default_cache_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_CACHE_HOME") {
        return PathBuf::from(dir).join("kibitzer").join("cache.json");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".cache")
        .join("kibitzer")
        .join("cache.json")
}

/// Task 4.1.2c: proves `registry_stamp` (Story 4.1.2) invalidates on a `plugin install`/
/// `remove` (a `registry.json` write) without disturbing the pre-existing
/// `config_stamp`-only hit/miss behavior for repos with no plugins installed.
#[cfg(test)]
mod registry_invalidation_tests {
    use super::*;
    use crate::check::CheckResult;

    fn tmp_path(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new("kibitzer-cache-registry-test-").child(name)
    }

    fn sample_result() -> CheckResult {
        CheckResult::new(
            "sample-check".to_string(),
            Severity::Advisory,
            true,
            String::new(),
        )
        .with_inline(crate::inline_ignores::InlineOutcome::default())
    }

    #[test]
    fn installing_a_plugin_after_put_invalidates_the_cached_entry() {
        let file_path = tmp_path("file.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("inspect.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("registry.json"); // does not exist yet

        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![sample_result()],
        );
        assert!(
            cache
                .get(&file_path, &config_path, &registry_path, "batch")
                .is_some(),
            "sanity: should hit before registry.json exists"
        );

        // Simulates `kibitzer plugin install` rewriting registry.json.
        fs::write(&registry_path, r#"{"plugins":[]}"#).unwrap();

        let result = cache.get(&file_path, &config_path, &registry_path, "batch");

        let _ = fs::remove_file(&file_path);
        let _ = fs::remove_file(&config_path);
        let _ = fs::remove_file(&registry_path);
        assert!(
            result.is_none(),
            "a newly-created registry.json must invalidate the cached entry"
        );
    }

    #[test]
    fn unchanged_registry_still_hits_no_regression_for_no_plugin_repos() {
        let file_path = tmp_path("file2.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("inspect2.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("registry2.json"); // never written — matches
        // "no plugins installed" for the whole test.

        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![sample_result()],
        );

        let result = cache.get(&file_path, &config_path, &registry_path, "batch");

        let _ = fs::remove_file(&file_path);
        let _ = fs::remove_file(&config_path);
        assert!(
            result.is_some(),
            "registry_stamp being None on both sides must never itself cause a miss"
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn cache_roundtrip_should_PreserveInlineOutcome_When_ResultHasFirstAnchorAndDropped() {
        use crate::inline_ignores::{Anchor, DroppedFinding, InlineOutcome, Line, Reason, RuleId};
        let file_path = tmp_path("rt-file.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("rt-inspect.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("rt-registry.json");
        let cache_path = tmp_path("rt-cache.json");

        let rule = RuleId::new("flag-argument").unwrap();
        let mut result = sample_result();
        result.inline = InlineOutcome {
            shown: vec![Anchor {
                rule: rule.clone(),
                line: Line::new(7),
            }],
            kept: vec![Anchor {
                rule: rule.clone(),
                line: Line::new(7),
            }],
            dropped: vec![DroppedFinding {
                directive_start: Line::new(3),
                directive_end: Line::new(3),
                rule,
                reason: Reason::new("legacy api pinned", &[]).unwrap(),
                finding_line: Line::new(4),
                severity: Severity::Blocking,
            }],
        };
        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![result.clone()],
        );
        cache.save(&cache_path).unwrap();
        let loaded = Cache::load(&cache_path);
        let hit = loaded
            .get(&file_path, &config_path, &registry_path, "batch")
            .expect("round trip must keep the entry");

        let _ = fs::remove_file(&file_path);
        let _ = fs::remove_file(&config_path);
        let _ = fs::remove_file(&cache_path);
        assert_eq!(hit[0].inline, result.inline);
        assert_eq!(hit[0].inline.first_anchor().map(|(_, l)| l.get()), Some(7));
    }

    #[test]
    #[allow(non_snake_case)]
    fn cache_load_should_ReadAnchors_When_WrittenAsTheOldTupleShape() {
        use crate::inline_ignores::{Anchor, InlineOutcome, Line, RuleId};
        let file_path = tmp_path("tuple-file.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("tuple-inspect.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("tuple-registry.json");
        let cache_path = tmp_path("tuple-cache.json");
        let mut result = sample_result();
        result.inline = InlineOutcome {
            shown: vec![Anchor {
                rule: RuleId::new("flag-argument").unwrap(),
                line: Line::new(7),
            }],
            ..Default::default()
        };
        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![result],
        );
        cache.save(&cache_path).unwrap();
        let current = fs::read_to_string(&cache_path).unwrap();
        let object_form = r#"{"rule":"flag-argument","line":7}"#;
        assert!(current.contains(object_form), "{current}");
        assert_eq!(Cache::load(&cache_path).entries.len(), 1);

        fs::write(
            &cache_path,
            current.replace(object_form, r#"["flag-argument",7]"#),
        )
        .unwrap();
        let loaded = Cache::load(&cache_path);
        let hit = loaded
            .get(&file_path, &config_path, &registry_path, "batch")
            .expect("a cache written before the Anchor struct still loads");
        assert_eq!(hit[0].inline.first_anchor().map(|(_, l)| l.get()), Some(7));
    }
    #[test]
    #[allow(non_snake_case)]
    fn cache_load_should_DiscardEntries_When_StoredRuleIdIsCorrupt() {
        use crate::inline_ignores::{Anchor, InlineOutcome, Line, RuleId};
        let file_path = tmp_path("corrupt-file.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("corrupt-inspect.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("corrupt-registry.json");
        let cache_path = tmp_path("corrupt-cache.json");
        let mut result = sample_result();
        result.inline = InlineOutcome {
            shown: vec![Anchor {
                rule: RuleId::new("flag-argument").unwrap(),
                line: Line::new(7),
            }],
            ..Default::default()
        };
        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![result],
        );
        cache.save(&cache_path).unwrap();
        let current = fs::read_to_string(&cache_path).unwrap();
        assert_eq!(Cache::load(&cache_path).entries.len(), 1);

        fs::write(
            &cache_path,
            current.replace("\"flag-argument\"", "\"Not A Rule\""),
        )
        .unwrap();
        assert!(
            Cache::load(&cache_path).entries.is_empty(),
            "a rule id that fails RuleId::new must not load from cache.json"
        );
    }
    #[test]
    #[allow(non_snake_case)]
    fn cache_load_should_DiscardEntries_When_StoredKibitzerVersionDiffers() {
        let file_path = tmp_path("ver-file.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("ver-inspect.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("ver-registry.json");
        let cache_path = tmp_path("ver-cache.json");

        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![sample_result()],
        );
        cache.save(&cache_path).unwrap();
        let current = fs::read_to_string(&cache_path).unwrap();
        let stamp = format!(r#""kibitzer_version":"{}""#, env!("CARGO_PKG_VERSION"));
        assert!(
            current.contains(&stamp),
            "save must stamp the running version"
        );
        assert_eq!(
            Cache::load(&cache_path).entries.len(),
            1,
            "current version loads intact"
        );

        fs::write(
            &cache_path,
            current.replace(&stamp, r#""kibitzer_version":"0.0.0""#),
        )
        .unwrap();
        assert!(Cache::load(&cache_path).entries.is_empty(), "stale version");

        fs::write(&cache_path, current.replace(&format!(",{stamp}"), "")).unwrap();
        assert!(
            !fs::read_to_string(&cache_path)
                .unwrap()
                .contains("kibitzer_version")
        );
        assert!(
            Cache::load(&cache_path).entries.is_empty(),
            "no version key"
        );

        let _ = fs::remove_file(&file_path);
        let _ = fs::remove_file(&config_path);
        let _ = fs::remove_file(&cache_path);
    }

    #[test]
    #[allow(non_snake_case)]
    fn cache_load_should_DiscardEntries_When_SchemaStampMissingOrDiffers() {
        let file_path = tmp_path("schema-file.rs");
        fs::write(&file_path, "fn main() {}").unwrap();
        let config_path = tmp_path("schema-inspect.json");
        fs::write(&config_path, "{}").unwrap();
        let registry_path = tmp_path("schema-registry.json");
        let cache_path = tmp_path("schema-cache.json");

        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file_path, &config_path, &registry_path),
            "batch",
            vec![sample_result()],
        );
        cache.save(&cache_path).unwrap();
        let current = fs::read_to_string(&cache_path).unwrap();
        let stamp = format!(r#","schema":{CACHE_SCHEMA}"#);
        assert!(current.contains(&stamp), "save must stamp the schema");
        assert_eq!(Cache::load(&cache_path).entries.len(), 1, "current loads");

        // A file written by a binary that predates the stamp: same version, no key.
        fs::write(&cache_path, current.replace(&stamp, "")).unwrap();
        assert!(Cache::load(&cache_path).entries.is_empty(), "no schema key");

        fs::write(
            &cache_path,
            current.replace(&stamp, &format!(r#","schema":{}"#, CACHE_SCHEMA + 1)),
        )
        .unwrap();
        assert!(Cache::load(&cache_path).entries.is_empty(), "other schema");

        // 2 predates TS/JS field data (T3.2b); 3 Python call edges (T3.3c); 4 Java/Kotlin field
        // data (T3.2d); 5 Java/Kotlin call edges (T3.3d-e); 6 delegation flags (T3.6f); 7 constant
        // returns (T3.6g-h).
        for old in [2, 3, 4, 5, 6, 7] {
            let stale = current.replace(&stamp, &format!(r#","schema":{old}"#));
            fs::write(&cache_path, stale).unwrap();
            assert!(Cache::load(&cache_path).entries.is_empty(), "schema {old}");
        }

        let _ = fs::remove_file(&file_path);
        let _ = fs::remove_file(&config_path);
        let _ = fs::remove_file(&cache_path);
    }
}

#[cfg(test)]
mod grace_tests {
    use super::*;
    use crate::check::CheckResult;
    use std::path::PathBuf;

    fn file() -> PathBuf {
        PathBuf::from("src/foo.rs")
    }

    fn result(severity: Severity, passed: bool) -> CheckResult {
        CheckResult::new("no-bad-marker".to_string(), severity, passed, String::new())
            .with_inline(crate::inline_ignores::InlineOutcome::default())
    }

    #[test]
    fn first_blocking_failure_is_downgraded_to_advisory_with_a_note() {
        let mut cache = Cache::default();
        let mut results = vec![result(Severity::Blocking, false)];

        cache.apply_grace(&mut results, &file(), "Edit");

        assert_eq!(results[0].severity, Severity::Advisory);
        assert!(results[0].output.contains("will block if still failing"));
    }

    #[test]
    fn second_consecutive_failure_escalates_back_to_blocking() {
        let mut cache = Cache::default();

        let mut first = vec![result(Severity::Blocking, false)];
        cache.apply_grace(&mut first, &file(), "Edit");
        assert_eq!(first[0].severity, Severity::Advisory);

        let mut second = vec![result(Severity::Blocking, false)];
        cache.apply_grace(&mut second, &file(), "Edit");
        assert_eq!(second[0].severity, Severity::Blocking);
    }

    #[test]
    fn a_pass_clears_grace_so_a_later_failure_gets_a_fresh_grace_period() {
        let mut cache = Cache::default();

        let mut failing = vec![result(Severity::Blocking, false)];
        cache.apply_grace(&mut failing, &file(), "Edit");
        assert_eq!(failing[0].severity, Severity::Advisory);

        let mut passing = vec![result(Severity::Blocking, true)];
        cache.apply_grace(&mut passing, &file(), "Edit");

        let mut failing_again = vec![result(Severity::Blocking, false)];
        cache.apply_grace(&mut failing_again, &file(), "Edit");
        assert_eq!(failing_again[0].severity, Severity::Advisory);
    }

    #[test]
    fn batch_trigger_always_enforces_immediately_no_grace() {
        let mut cache = Cache::default();
        let mut results = vec![result(Severity::Blocking, false)];

        cache.apply_grace(&mut results, &file(), "batch");

        assert_eq!(results[0].severity, Severity::Blocking);
    }

    #[test]
    fn advisory_results_pass_through_untouched() {
        let mut cache = Cache::default();
        let mut results = vec![result(Severity::Advisory, false)];

        cache.apply_grace(&mut results, &file(), "Edit");

        assert_eq!(results[0].severity, Severity::Advisory);
        assert!(results[0].output.is_empty());
    }

    #[test]
    fn grace_state_is_scoped_per_check_name_not_just_per_file() {
        let mut cache = Cache::default();
        let mut first_check = vec![CheckResult {
            check_name: "check-a".to_string(),
            ..result(Severity::Blocking, false)
        }];
        cache.apply_grace(&mut first_check, &file(), "Edit");
        assert_eq!(first_check[0].severity, Severity::Advisory);

        // A different check failing on the same file gets its own fresh grace period.
        let mut second_check = vec![CheckResult {
            check_name: "check-b".to_string(),
            ..result(Severity::Blocking, false)
        }];
        cache.apply_grace(&mut second_check, &file(), "Edit");
        assert_eq!(second_check[0].severity, Severity::Advisory);
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod stamp_ordering_tests {
    use super::*;

    fn tmp(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new("kibitzer-cache-stamps-").child(name)
    }

    fn result(output: &str) -> CheckResult {
        CheckResult::new(
            "c".to_string(),
            Severity::Advisory,
            output.is_empty(),
            output.to_string(),
        )
    }

    #[test]
    fn put_should_DropResults_When_FileChangedSinceStampsWereCaptured() {
        let (file, config, registry) = (tmp("f.txt"), tmp("cfg.json"), tmp("reg.json"));
        fs::write(&file, "old").unwrap();
        fs::write(&config, "{}").unwrap();
        let slow_before = Stamps::capture(&file, &config, &registry);
        fs::write(&file, "new content, different length").unwrap();
        let fast_before = Stamps::capture(&file, &config, &registry);

        let mut cache = Cache::default();
        cache.put(fast_before, "batch", vec![result("")]);
        cache.put(slow_before, "batch", vec![result("stale finding")]);

        let got = cache.get(&file, &config, &registry, "batch").unwrap();
        assert!(
            got[0].passed,
            "the late stale put must not overwrite: {got:?}"
        );
    }

    #[test]
    fn save_should_LeaveNoTempFileAndRoundTrip_When_WritingAtomically() {
        let path = tmp("atomic").child("cache.json");
        let mut cache = Cache::default();
        cache.grace_pending.insert("k::c".to_string(), true);
        cache.save(&path).unwrap();
        cache.save(&path).unwrap();
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        assert_eq!(Cache::load(&path).grace_pending.len(), 1);
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod durability_tests {
    use super::*;
    use std::io::Read;

    fn scratch(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new(&format!("kibitzer-cache-dur-{name}-"))
    }

    fn sample() -> CheckResult {
        CheckResult::new("c".to_string(), Severity::Advisory, true, String::new())
    }

    #[test]
    fn cache_should_HitWithoutConfigFile_When_RepoHasNoInspectJson() {
        let dir = scratch("absent-config");
        let file = dir.join("f.go");
        fs::write(&file, "package main\n").unwrap();
        let config = dir.join(".kibitzer").join("inspect.json");
        let registry = dir.join("registry.json");
        let mut cache = Cache::default();
        cache.put(
            Stamps::capture(&file, &config, &registry),
            "batch",
            vec![sample()],
        );
        assert!(cache.get(&file, &config, &registry, "batch").is_some());

        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(&config, "{}").unwrap();
        assert!(
            cache.get(&file, &config, &registry, "batch").is_none(),
            "creating a config must invalidate the defaults-only entry"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_should_ReplaceFileAtomically_When_ReaderHoldsOldHandle() {
        let dir = scratch("atomic");
        let path = dir.join("cache.json");
        fs::write(&path, "OLD-CONTENT").unwrap();
        let mut held = fs::File::open(&path).unwrap();
        Cache::default().save(&path).unwrap();
        let mut seen = String::new();
        held.read_to_string(&mut seen).unwrap();
        assert_eq!(
            seen, "OLD-CONTENT",
            "save must write a temp file and rename it"
        );
        assert!(fs::read_to_string(&path).unwrap().contains("entries"));
        let leftovers = fs::read_dir(&dir).unwrap().count();
        assert_eq!(leftovers, 1, "temp file must not outlive the save");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_should_RemoveStaleTempFiles_When_OlderThanGracePeriod() {
        let dir = scratch("sweep");
        let path = dir.join("cache.json");
        let stale = dir.join("cache.json.tmp-99999990");
        let fresh = dir.join("cache.json.tmp-99999991");
        fs::write(&stale, "x").unwrap();
        fs::write(&fresh, "x").unwrap();
        fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(SystemTime::now() - std::time::Duration::from_secs(3600))
            .unwrap();
        Cache::default().save(&path).unwrap();
        assert!(!stale.exists(), "stale temp file must be swept");
        assert!(fresh.exists(), "a concurrent writer's fresh temp must stay");
        let _ = fs::remove_dir_all(&dir);
    }
}
