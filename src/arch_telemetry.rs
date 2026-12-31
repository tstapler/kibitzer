//! What `kibitzer status` reports about the resident model: the persisted per-repo disable
//! markers and the log of MCP queries served by the resident model versus the batch path.

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

fn state_dir() -> PathBuf {
    crate::cache::default_cache_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(crate::scratch::system_temp_dir)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DisableCause {
    Divergence,
    CircuitOpen,
}

impl DisableCause {
    pub(crate) fn describe(self) -> &'static str {
        match self {
            Self::Divergence => "oracle divergence",
            Self::CircuitOpen => "circuit open",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Marker {
    pub cause: DisableCause,
    pub detail: String,
    pub timestamp_unix: u64,
    /// A marker from another kibitzer version is ignored, so an upgrade re-arms the model.
    pub version: String,
}

/// The persisted "incremental disabled for this repo" file.
#[derive(Debug, Clone)]
pub(crate) struct Markers {
    path: PathBuf,
}

impl Default for Markers {
    fn default() -> Self {
        Self {
            path: state_dir().join("arch-disabled.json"),
        }
    }
}

impl Markers {
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub(crate) fn all(&self) -> BTreeMap<PathBuf, Marker> {
        if is_symlink(&self.path) {
            eprintln!(
                "[kibitzer] ignoring symlinked marker file {}",
                self.path.display()
            );
            return BTreeMap::new();
        }
        let mut markers: BTreeMap<PathBuf, Marker> = std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        markers.retain(|_, m| m.version == env!("CARGO_PKG_VERSION"));
        markers
    }

    pub(crate) fn get(&self, repo_root: &Path) -> Option<Marker> {
        self.all().remove(repo_root)
    }

    pub(crate) fn set(&self, repo_root: &Path, cause: DisableCause, detail: &str) {
        if is_symlink(&self.path) {
            return;
        }
        // Serialized and renamed into place, so no reader sees a truncated file.
        static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _writing = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        let mut markers = self.all();
        markers.insert(
            repo_root.to_path_buf(),
            Marker {
                cause,
                detail: detail.to_string(),
                timestamp_unix: unix_now(),
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
        );
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self
            .path
            .with_extension(format!("tmp{}", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp);
        if let (Ok(mut file), Ok(json)) = (file, serde_json::to_string(&markers))
            && file.write_all(json.as_bytes()).is_ok()
        {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    /// `kibitzer status --reset`: re-arms every disabled repo.
    pub(crate) fn clear(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// One MCP architecture query from a repo that has the resident model enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct QueryRecord {
    pub timestamp_unix: u64,
    pub repo: PathBuf,
    pub tool: String,
    /// `None`: the resident model answered. Otherwise why the batch path did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    pub ms: u64,
}

impl QueryRecord {
    pub(crate) fn new(repo: &Path, tool: &str, fallback: Option<&str>, ms: u64) -> Self {
        Self {
            timestamp_unix: unix_now(),
            repo: repo.to_path_buf(),
            tool: tool.to_string(),
            fallback: fallback.map(str::to_string),
            ms,
        }
    }
}

pub(crate) fn query_log_path() -> PathBuf {
    state_dir().join("arch-mcp-queries.jsonl")
}

/// Best-effort append, like the hook log.
pub(crate) fn append_query(path: &Path, record: &QueryRecord) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path);
    if let (Ok(mut file), Ok(line)) = (file, serde_json::to_string(record)) {
        let _ = writeln!(file, "{line}");
    }
}

pub(crate) fn read_queries(path: &Path) -> Vec<QueryRecord> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Nearest-rank percentile; `None` below `min_samples`.
fn percentile(sorted: &[u64], pct: usize, min_samples: usize) -> Option<u64> {
    if sorted.len() < min_samples || sorted.is_empty() {
        return None;
    }
    let rank = (sorted.len() * pct).div_ceil(100).max(1);
    sorted.get(rank - 1).copied()
}

fn latency(mut ms: Vec<u64>) -> String {
    ms.sort_unstable();
    let show = |p, min| percentile(&ms, p, min).map_or("n/a".to_string(), |v| format!("{v} ms"));
    let p99 = percentile(&ms, 99, 100).map_or("n/a (n<100)".to_string(), |v| format!("{v} ms"));
    format!(
        "p50 {} p95 {} p99 {p99} (n={})",
        show(50, 1),
        show(95, 1),
        ms.len()
    )
}

/// The counter block of `kibitzer status`.
pub(crate) fn render_queries(records: &[QueryRecord]) -> String {
    if records.is_empty() {
        return "architecture model: no MCP queries recorded (off by default; set \
                architecture.incremental=true to opt in)"
            .to_string();
    }
    let resident: Vec<u64> = records
        .iter()
        .filter(|r| r.fallback.is_none())
        .map(|r| r.ms)
        .collect();
    let fallback: Vec<u64> = records
        .iter()
        .filter(|r| r.fallback.is_some())
        .map(|r| r.ms)
        .collect();
    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    for r in records.iter().filter_map(|r| r.fallback.as_deref()) {
        *reasons.entry(r).or_default() += 1;
    }
    let share = resident.len() * 100 / records.len();
    let mut out = format!(
        "architecture model, MCP queries in opted-in repos: {} total, {} resident ({share}%), {} \
         fallback",
        records.len(),
        resident.len(),
        fallback.len()
    );
    if !reasons.is_empty() {
        let list: Vec<String> = reasons.iter().map(|(k, v)| format!("{k} {v}")).collect();
        out.push_str(&format!("\n  fallback reasons: {}", list.join(", ")));
    }
    out.push_str(&format!("\n  resident latency: {}", latency(resident)));
    out.push_str(&format!("\n  fallback latency: {}", latency(fallback)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_queries_should_count_resident_and_fallback_by_reason() {
        let repo = Path::new("/r");
        let records = vec![
            QueryRecord::new(repo, "get_impact", None, 10),
            QueryRecord::new(repo, "list_callers", None, 20),
            QueryRecord::new(repo, "list_callers", Some("no_answer_yet"), 900),
        ];
        let out = render_queries(&records);
        assert!(
            out.contains("3 total, 2 resident (66%), 1 fallback"),
            "{out}"
        );
        assert!(out.contains("no_answer_yet 1"), "{out}");
        assert!(out.contains("p99 n/a (n<100)"), "{out}");
    }

    #[test]
    fn query_log_should_round_trip_and_skip_malformed_lines() {
        let dir = crate::test_dir::TestDir::new("kibitzer-arch-log-");
        let path = dir.join("q.jsonl");
        let record = QueryRecord::new(Path::new("/r"), "get_impact", None, 1);
        append_query(&path, &record);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"garbage\n")
            .unwrap();
        assert_eq!(read_queries(&path), vec![record]);
    }

    #[test]
    fn markers_should_persist_and_ignore_a_symlinked_file() {
        let dir = crate::test_dir::TestDir::new("kibitzer-arch-markers-");
        let markers = Markers::at(dir.join("m.json"));
        markers.set(Path::new("/r"), DisableCause::Divergence, "x");
        assert_eq!(
            markers.get(Path::new("/r")).map(|m| m.cause),
            Some(DisableCause::Divergence)
        );
        let link = dir.join("link.json");
        std::os::unix::fs::symlink(dir.join("m.json"), &link).unwrap();
        assert!(Markers::at(link).all().is_empty());
        markers.clear().unwrap();
        assert!(markers.all().is_empty());
    }
}
