//! Persistent, incrementally updated index of a repo's non-merge commit history
//! (sha, time, subject, files touched). Built once with one `git log`, then extended with
//! `git log <last-indexed>..HEAD` instead of re-reading history on every call. Works with no
//! config and degrades to an in-memory build when the cache directory is unwritable or
//! `KIBITZER_HISTORY_INDEX=0`. Signals (hotspots today; co-change, churn, bug-fix density
//! later) read from [`HistoryIndex`] and never shell out to `git log` themselves.
//!
//! On-disk format (JSON lines, append-only, oldest commit first):
//! `{"v":1,"shallow":"<hash>"}` header, then `{"p":"<path>"}` lines that intern a path
//! (ids are assigned in order of appearance), `{"s":sha,"t":unix_ts,"m":subject,"f":[ids]}`
//! commit lines, and `{"h":sha}` lines recording the `HEAD` the index covers (last one wins).
//! New commits are `h..HEAD`: `git log` is date-ordered, so "newest indexed commit" is not a
//! topological frontier and `last..HEAD` would re-add side-branch commits after a merge. A torn final line is dropped on load; duplicate shas are skipped, so two
//! racing writers can at worst waste work.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Bump to invalidate every existing index file when the record shape changes.
const FORMAT_VERSION: u32 = 1;

use crate::change_coupling::MAX_FILES_PER_COMMIT;

/// Control-character delimiters: neither byte can appear in a path or a one-line subject.
const COMMIT_MARK: char = '\u{1}';

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedCommit {
    pub sha: String,
    /// Committer time, unix seconds.
    pub timestamp: i64,
    pub subject: String,
    /// Indices into [`HistoryIndex::path`].
    files: Vec<u32>,
}

#[derive(Debug, Default)]
pub struct HistoryIndex {
    /// In on-disk (insertion) order; path ids are first-use order over this sequence.
    commits: Vec<IndexedCommit>,
    /// Positions into `commits`, oldest first by (timestamp, sha): the logical history
    /// order, independent of whether the index was built cold or extended incrementally.
    order: Vec<u32>,
    paths: Vec<String>,
    /// `HEAD` the index is complete for: every non-merge commit reachable from it is present.
    head: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    Header {
        v: u32,
        shallow: String,
    },
    Path {
        p: String,
    },
    Head {
        h: String,
    },
    Commit {
        s: String,
        t: i64,
        m: String,
        f: Vec<u32>,
    },
}

impl HistoryIndex {
    /// Opens (building or extending as needed) the index for the repo containing `path`,
    /// persisted under the user cache dir. Under `cfg(test)` nothing is persisted so unit
    /// tests of callers never write to the real cache.
    pub fn open(path: &Path) -> Result<Self> {
        let toplevel = git_output(path, &["rev-parse", "--show-toplevel"])?;
        let toplevel = PathBuf::from(toplevel.trim());
        let persist = !cfg!(test) && std::env::var("KIBITZER_HISTORY_INDEX").as_deref() != Ok("0");
        let cache_file = persist.then(|| default_index_path(&toplevel));
        Self::open_at(&toplevel, cache_file.as_deref())
    }

    /// As [`open`](Self::open) with an explicit cache file (`None` = in-memory only).
    pub fn open_at(toplevel: &Path, cache_file: Option<&Path>) -> Result<Self> {
        let shallow = shallow_fingerprint(toplevel)?;
        let loaded = cache_file.and_then(|f| Self::load(f, &shallow));
        let appendable = loaded.as_ref().is_some_and(|l| l.clean);
        let mut index = loaded.map(|l| l.index).unwrap_or_default();
        let had = index.commits.len();
        let had_head = index.head.clone();
        let rebuilt = index.extend_from_git(toplevel)?;
        let Some(file) = cache_file else {
            return Ok(index);
        };
        let write = if !appendable || rebuilt {
            index.write_full(file, &shallow)
        } else if index.commits.len() != had || index.head != had_head {
            index.append_since(file, had)
        } else {
            Ok(())
        };
        if let Err(e) = write {
            // Only costs the next run a rebuild, but say so rather than fail silently.
            eprintln!(
                "[kibitzer] history index not saved to {}: {e}",
                file.display()
            );
        }
        Ok(index)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.commits.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.commits.is_empty()
    }

    pub fn path(&self, id: u32) -> &str {
        &self.paths[id as usize]
    }

    /// Newest-first commits, like `git log -n <limit>` over the non-merge history.
    pub fn recent(&self, limit: usize) -> impl Iterator<Item = &IndexedCommit> {
        self.order
            .iter()
            .rev()
            .take(limit)
            .map(|&i| &self.commits[i as usize])
    }

    /// Per-file commit counts over the last `limit` commits, skipping mass commits
    /// (> [`MAX_FILES_PER_COMMIT`] files) — the same rule as `change_coupling::file_revisions`.
    pub fn file_revisions(&self, limit: usize) -> BTreeMap<String, u32> {
        let mut out: BTreeMap<String, u32> = BTreeMap::new();
        for c in self.recent(limit) {
            if c.files.is_empty() || c.files.len() > MAX_FILES_PER_COMMIT {
                continue;
            }
            let mut ids = c.files.clone();
            ids.sort_unstable();
            ids.dedup();
            for id in ids {
                *out.entry(self.path(id).to_string()).or_default() += 1;
            }
        }
        out
    }

    fn load(file: &Path, shallow: &str) -> Option<Loaded> {
        let text = fs::read_to_string(file).ok()?;
        let mut lines = text.lines();
        match serde_json::from_str::<Line>(lines.next()?).ok()? {
            Line::Header { v, shallow: s } if v == FORMAT_VERSION && s == shallow => {}
            _ => return None,
        }
        let mut index = Self::default();
        let mut seen: HashSet<String> = HashSet::new();
        let mut clean = text.ends_with('\n');
        for line in lines {
            // Anything unparseable (a torn final write, hand edits) ends the load; the
            // surviving prefix is still a valid index and is extended from git.
            let Ok(parsed) = serde_json::from_str::<Line>(line) else {
                clean = false;
                break;
            };
            match parsed {
                Line::Path { p } => index.paths.push(p),
                Line::Head { h } => index.head = Some(h),
                Line::Commit { s, t, m, f } => {
                    if f.iter().any(|&i| i as usize >= index.paths.len()) {
                        return None;
                    }
                    if !seen.insert(s.clone()) {
                        clean = false;
                        continue;
                    }
                    index.commits.push(IndexedCommit {
                        sha: s,
                        timestamp: t,
                        subject: m,
                        files: f,
                    });
                }
                Line::Header { .. } => return None,
            }
        }
        index.head.as_ref()?;
        index.reorder();
        Some(Loaded { index, clean })
    }

    /// Reads new commits from git. Returns true when the existing contents were discarded
    /// (the last indexed commit is no longer reachable, e.g. after a rebase or force-push).
    fn extend_from_git(&mut self, toplevel: &Path) -> Result<bool> {
        let mut rebuilt = false;
        let range = match self.head.clone() {
            Some(old) if is_ancestor(toplevel, &old) => Some(format!("{old}..HEAD")),
            Some(_) => {
                *self = Self::default();
                rebuilt = true;
                None
            }
            None => None,
        };
        if !has_commits(toplevel) {
            return Ok(rebuilt);
        }
        self.head = Some(
            git_output(toplevel, &["rev-parse", "HEAD"])?
                .trim()
                .to_string(),
        );
        let mut args = vec![
            "log".to_string(),
            "--no-merges".into(),
            "--name-only".into(),
            format!("--pretty=format:{COMMIT_MARK}%H{COMMIT_MARK}%ct{COMMIT_MARK}%s"),
        ];
        args.extend(range);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let text = git_output(toplevel, &arg_refs)?;
        let mut fresh = parse_log(&text);
        fresh.reverse();
        let mut ids: HashMap<String, u32> = self
            .paths
            .iter()
            .enumerate()
            .map(|(i, p)| (p.clone(), i as u32))
            .collect();
        for raw in fresh {
            let files = raw
                .files
                .into_iter()
                .map(|p| {
                    *ids.entry(p.clone()).or_insert_with(|| {
                        self.paths.push(p);
                        (self.paths.len() - 1) as u32
                    })
                })
                .collect();
            self.commits.push(IndexedCommit {
                sha: raw.sha,
                timestamp: raw.timestamp,
                subject: raw.subject,
                files,
            });
        }
        self.reorder();
        Ok(rebuilt)
    }

    fn reorder(&mut self) {
        let mut order: Vec<u32> = (0..self.commits.len() as u32).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (&self.commits[a as usize], &self.commits[b as usize]);
            (a.timestamp, &a.sha).cmp(&(b.timestamp, &b.sha))
        });
        self.order = order;
    }

    fn write_full(&self, file: &Path, shallow: &str) -> Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let header = Line::Header {
            v: FORMAT_VERSION,
            shallow: shallow.to_string(),
        };
        let mut buf = serde_json::to_string(&header)?;
        buf.push('\n');
        buf.push_str(&self.render(0)?);
        buf.push_str(&self.head_line()?);
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&tmp, buf)?;
        fs::rename(&tmp, file)?;
        Ok(())
    }

    /// Appends the lines for commits after the first `had`. The caller guarantees the file
    /// holds exactly those `had` commits and ends in a newline.
    fn append_since(&self, file: &Path, had: usize) -> Result<()> {
        let mut buf = self.render(had)?;
        buf.push_str(&self.head_line()?);
        fs::OpenOptions::new()
            .append(true)
            .open(file)?
            .write_all(buf.as_bytes())?;
        Ok(())
    }

    fn head_line(&self) -> Result<String> {
        let Some(h) = self.head.clone() else {
            return Ok(String::new());
        };
        Ok(serde_json::to_string(&Line::Head { h })? + "\n")
    }

    /// Lines for `commits[from..]`. Path ids appear in first-use order, so a path line is
    /// emitted exactly when a commit references an id the file doesn't define yet.
    fn render(&self, from: usize) -> Result<String> {
        let mut defined = self.commits[..from]
            .iter()
            .flat_map(|c| c.files.iter())
            .max()
            .map_or(0, |m| *m as usize + 1);
        let mut buf = String::new();
        for c in &self.commits[from..] {
            for &id in &c.files {
                while defined <= id as usize {
                    let line = Line::Path {
                        p: self.paths[defined].clone(),
                    };
                    buf.push_str(&serde_json::to_string(&line)?);
                    buf.push('\n');
                    defined += 1;
                }
            }
            let line = Line::Commit {
                s: c.sha.clone(),
                t: c.timestamp,
                m: c.subject.clone(),
                f: c.files.clone(),
            };
            buf.push_str(&serde_json::to_string(&line)?);
            buf.push('\n');
        }
        Ok(buf)
    }
}

struct Loaded {
    index: HistoryIndex,
    /// False when the file had a torn tail or duplicate commits, so it can't be appended to.
    clean: bool,
}

struct RawCommit {
    sha: String,
    timestamp: i64,
    subject: String,
    files: Vec<String>,
}

fn parse_log(text: &str) -> Vec<RawCommit> {
    let mut out: Vec<RawCommit> = Vec::new();
    for line in text.lines() {
        if let Some(header) = line.strip_prefix(COMMIT_MARK) {
            let mut parts = header.splitn(3, COMMIT_MARK);
            out.push(RawCommit {
                sha: parts.next().unwrap_or_default().to_string(),
                timestamp: parts.next().and_then(|t| t.parse().ok()).unwrap_or(0),
                subject: parts.next().unwrap_or_default().to_string(),
                files: Vec::new(),
            });
        } else if !line.is_empty()
            && let Some(c) = out.last_mut()
        {
            c.files.push(line.to_string());
        }
    }
    out
}

fn default_index_path(toplevel: &Path) -> PathBuf {
    let base = match std::env::var("XDG_CACHE_HOME") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".cache")
        }
    };
    let digest = Sha256::digest(toplevel.to_string_lossy().as_bytes());
    let name: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    base.join("kibitzer")
        .join("history")
        .join(format!("{name}.jsonl"))
}

/// Hash of `.git/shallow` (empty string for a full clone): deepening a shallow clone adds
/// old commits the index would otherwise never see.
fn shallow_fingerprint(toplevel: &Path) -> Result<String> {
    let rel = git_output(toplevel, &["rev-parse", "--git-path", "shallow"])?;
    let p = Path::new(rel.trim());
    let p = if p.is_absolute() {
        p.to_path_buf()
    } else {
        toplevel.join(p)
    };
    Ok(match fs::read(&p) {
        Ok(bytes) => Sha256::digest(&bytes)
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect(),
        Err(_) => String::new(),
    })
}

fn has_commits(toplevel: &Path) -> bool {
    crate::git_cmd::git_command(toplevel)
        .args(["rev-parse", "--verify", "-q", "HEAD"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn is_ancestor(toplevel: &Path, sha: &str) -> bool {
    crate::git_cmd::git_command(toplevel)
        .args(["merge-base", "--is-ancestor", sha, "HEAD"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn git_output(dir: &Path, args: &[&str]) -> Result<String> {
    let output = crate::git_cmd::git_command(dir)
        .args(args)
        .output()
        .with_context(|| format!("failed to run git {}", args.first().unwrap_or(&"")))?;
    if !output.status.success() {
        bail!(
            "git {} exited with {}: {}",
            args.first().unwrap_or(&""),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    struct Repo {
        dir: crate::test_dir::TestDir,
        /// Distinct committer times: ties are ordered by sha, so same-second commits would
        /// make `recent` order arbitrary.
        tick: std::cell::Cell<u32>,
    }

    impl Repo {
        fn new(name: &str) -> Self {
            let dir = crate::test_dir::TestDir::new(&format!("kibitzer-history-index-{name}-"));
            let r = Self {
                dir,
                tick: std::cell::Cell::new(0),
            };
            r.git(&["init", "-q"]);
            r.git(&["config", "user.email", "t@example.com"]);
            r.git(&["config", "user.name", "t"]);
            r
        }

        fn git(&self, args: &[&str]) {
            let status = Command::new("git")
                .args(args)
                .current_dir(&self.dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        }

        fn commit_at(&self, files: &[&str], msg: &str, date: &str) {
            for f in files {
                fs::write(self.dir.join(f), msg).unwrap();
            }
            self.git(&[&["add"], files].concat());
            let status = Command::new("git")
                .args(["commit", "-q", "-m", msg])
                .env("GIT_COMMITTER_DATE", date)
                .env("GIT_AUTHOR_DATE", date)
                .current_dir(&self.dir)
                .status()
                .unwrap();
            assert!(status.success());
        }

        fn commit(&self, files: &[&str], msg: &str) {
            let n = self.tick.get() + 1;
            self.tick.set(n);
            self.commit_at(files, msg, &format!("2024-01-{n:02}T00:00:00Z"));
        }
    }

    fn cache(repo: &Repo) -> PathBuf {
        repo.dir.join(".git").join("kibitzer-test-index.jsonl")
    }

    fn subjects(i: &HistoryIndex) -> Vec<String> {
        i.recent(usize::MAX).map(|c| c.subject.clone()).collect()
    }

    #[test]
    fn open_should_be_newest_first_when_reading_recent() {
        let repo = Repo::new("order");
        repo.commit(&["a.txt"], "one");
        repo.commit(&["b.txt", "a.txt"], "two");
        let idx = HistoryIndex::open_at(&repo.dir, None).unwrap();
        assert_eq!(subjects(&idx), ["two", "one"]);
        assert_eq!(idx.file_revisions(10)["a.txt"], 2);
        assert_eq!(idx.file_revisions(1)["a.txt"], 1);
    }

    #[test]
    fn open_should_append_only_new_commits_when_head_advances() {
        let repo = Repo::new("append");
        repo.commit(&["a.txt"], "one");
        let file = cache(&repo);
        HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        let before = fs::read_to_string(&file).unwrap();
        repo.commit(&["b.txt"], "two");
        let idx = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        let after = fs::read_to_string(&file).unwrap();
        assert!(
            after.starts_with(&before),
            "existing bytes must be untouched"
        );
        assert_eq!(subjects(&idx), ["two", "one"]);
        let reloaded = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        assert_eq!(subjects(&reloaded), ["two", "one"]);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            after,
            "no-op open must not write"
        );
    }

    #[test]
    fn open_should_rebuild_when_last_indexed_commit_is_rewritten() {
        let repo = Repo::new("rewrite");
        repo.commit(&["a.txt"], "one");
        repo.commit(&["b.txt"], "two");
        let file = cache(&repo);
        HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        repo.git(&["commit", "-q", "--amend", "-m", "two-amended"]);
        let idx = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        assert_eq!(subjects(&idx), ["two-amended", "one"]);
        let reloaded = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        assert_eq!(subjects(&reloaded), ["two-amended", "one"]);
    }

    #[test]
    fn open_should_recover_prefix_when_final_line_is_torn() {
        let repo = Repo::new("torn");
        repo.commit(&["a.txt"], "one");
        repo.commit(&["b.txt"], "two");
        let file = cache(&repo);
        HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, &text[..text.len() - 20]).unwrap();
        let idx = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        assert_eq!(subjects(&idx), ["two", "one"]);
    }

    #[test]
    fn open_should_ignore_when_file_is_garbage_or_wrong_version() {
        let repo = Repo::new("garbage");
        repo.commit(&["a.txt"], "one");
        let file = cache(&repo);
        fs::write(&file, "not json\n").unwrap();
        assert_eq!(
            HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap().len(),
            1
        );
        fs::write(&file, "{\"v\":999,\"shallow\":\"\"}\n").unwrap();
        assert_eq!(
            HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap().len(),
            1
        );
    }

    #[test]
    fn open_should_be_empty_when_repo_has_no_commits() {
        let repo = Repo::new("empty");
        assert!(HistoryIndex::open_at(&repo.dir, None).unwrap().is_empty());
    }

    #[test]
    fn file_revisions_should_skip_mass_commits() {
        let repo = Repo::new("mass");
        repo.commit(&["a.txt"], "small");
        let many: Vec<String> = (0..=MAX_FILES_PER_COMMIT)
            .map(|i| format!("f{i}.txt"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        repo.commit(&refs, "mass");
        let idx = HistoryIndex::open_at(&repo.dir, None).unwrap();
        assert_eq!(idx.file_revisions(10).len(), 1);
    }

    /// Regression: after a merge, the newest-by-date indexed commit (a side-branch tip) is
    /// not an ancestor frontier, so `<newest>..HEAD` re-returned already-indexed commits.
    #[test]
    fn open_should_not_duplicate_commits_when_history_has_a_merge() {
        let repo = Repo::new("merge");
        repo.commit_at(&["a.txt"], "base", "2024-01-01T00:00:00Z");
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.commit_at(&["s.txt"], "side", "2024-01-20T00:00:00Z");
        repo.git(&["checkout", "-q", "-"]);
        repo.commit_at(&["m.txt"], "main", "2024-01-10T00:00:00Z");
        repo.git(&["merge", "-q", "--no-ff", "-m", "merge", "side"]);
        let file = cache(&repo);
        HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        let first = fs::read_to_string(&file).unwrap();
        let again = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        assert_eq!(again.len(), 3);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            first,
            "no-op open must not write"
        );
    }

    #[test]
    fn open_should_match_a_cold_build_when_extended_incrementally() {
        let repo = Repo::new("equiv");
        repo.commit_at(&["a.txt"], "one", "2024-01-01T00:00:00Z");
        let file = cache(&repo);
        HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.commit_at(&["s.txt"], "side", "2024-01-05T00:00:00Z");
        repo.git(&["checkout", "-q", "-"]);
        repo.commit_at(&["m.txt"], "main", "2024-01-03T00:00:00Z");
        repo.git(&["merge", "-q", "--no-ff", "-m", "merge", "side"]);
        let incremental = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        let cold = HistoryIndex::open_at(&repo.dir, None).unwrap();
        assert_eq!(subjects(&incremental), subjects(&cold));
        assert_eq!(incremental.file_revisions(10), cold.file_revisions(10));
        let reloaded = HistoryIndex::open_at(&repo.dir, Some(&file)).unwrap();
        assert_eq!(subjects(&reloaded), subjects(&cold));
    }
}
