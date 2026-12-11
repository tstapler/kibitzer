//! Temp directories for the shipped binary. Each is removed on drop (every return path and
//! panics), and by [`exit`] where `process::exit` would skip destructors.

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
        // A `TMPDIR` that doesn't exist yet is created rather than failing the check.
        std::fs::create_dir_all(base)?;
        // Locked across creation so `exit` can't sweep between the mkdir and the registration.
        let mut registry = live();
        let dir = builder.tempdir_in(base)?;
        registry.push(dir.path().to_path_buf());
        Ok(Self(dir))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        // Delete while still registered, so an `exit` mid-delete finishes the job.
        let _ = std::fs::remove_dir_all(self.0.path());
        live().retain(|p| p != self.0.path());
    }
}

/// `std::process::exit` after removing every live scratch directory. The registry stays locked,
/// so other threads can't create a new one, or act on one that vanished, before the process ends.
pub(crate) fn exit(code: i32) -> ! {
    let mut registry = live();
    remove_under(&mut registry, Path::new("/"));
    std::process::exit(code);
}

fn remove_under(registry: &mut Vec<PathBuf>, base: &Path) {
    registry.retain(|p| {
        let doomed = p.starts_with(base);
        if doomed {
            // Retried because a child process may still be writing into the directory.
            for _ in 0..3 {
                if std::fs::remove_dir_all(p).is_ok() || !p.exists() {
                    break;
                }
            }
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
        remove_under(&mut live(), &base);
        assert!(!held.path().exists());
    }

    #[test]
    fn scratch_dir_should_BeCreated_When_BaseDoesNotExistYet() {
        let parent = TestDir::new("kibitzer-scratch-base-");
        let dir = ScratchDir::new_in(&parent.join("missing"), "s-").unwrap();
        assert!(dir.path().is_dir());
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
