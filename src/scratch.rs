//! Temp directories for the shipped binary. Each is removed on drop (every return path and
//! panics), and by [`remove_all_before_exit`] where `process::exit` would skip destructors.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static LIVE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn live() -> MutexGuard<'static, Vec<PathBuf>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Base for [`ScratchDir`] and for the few persistent fallback paths that outlive a process.
#[allow(clippy::disallowed_methods)]
pub(crate) fn system_temp_dir() -> PathBuf {
    std::env::temp_dir()
}

/// A private (0700 on Unix), freshly created directory.
pub(crate) struct ScratchDir(tempfile::TempDir);

impl ScratchDir {
    /// Creates `<system temp dir>/<prefix><random>`.
    pub(crate) fn new(prefix: &str) -> std::io::Result<Self> {
        Self::new_in(&system_temp_dir(), prefix)
    }

    pub(crate) fn new_in(base: &Path, prefix: &str) -> std::io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(base)?;
        live().push(dir.path().to_path_buf());
        Ok(Self(dir))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        live().retain(|p| p != self.0.path());
    }
}

/// Removes every live scratch directory. Call right before `std::process::exit` in a process
/// whose other threads may still hold one.
pub(crate) fn remove_all_before_exit() {
    remove_live_under(Path::new("/"));
}

fn remove_live_under(base: &Path) {
    live().retain(|p| {
        let doomed = p.starts_with(base);
        if doomed {
            let _ = std::fs::remove_dir_all(p);
        }
        !doomed
    });
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn scratch_dir_should_BeRemoved_When_HolderPanics() {
        let base = TestDir::new("kibitzer-scratch-panic-");
        let unwound = std::panic::catch_unwind(|| {
            let dir = ScratchDir::new_in(&base, "s-").unwrap();
            std::fs::write(dir.path().join("f"), "x").unwrap();
            panic!("boom");
        });
        assert!(unwound.is_err());
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    }

    #[test]
    fn scratch_dir_should_BeRemoved_When_ProcessIsAboutToExit() {
        let base = TestDir::new("kibitzer-scratch-exit-");
        let held = ScratchDir::new_in(&base, "s-").unwrap();
        // Scoped to `base` so scratch dirs held by concurrently running tests survive.
        remove_live_under(&base);
        assert!(!held.path().exists());
    }

    #[cfg(unix)]
    #[test]
    fn scratch_dir_should_BePrivate() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = ScratchDir::new("kibitzer-scratch-mode-").unwrap();
        let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}
