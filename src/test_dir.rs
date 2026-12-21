//! Self-deleting temp paths for tests. Unit tests reach this as `crate::test_dir`; integration
//! tests include it with `#[path = "../src/test_dir.rs"] mod test_dir;`.

use std::ffi::OsStr;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A path inside a fresh temp directory. The directory is removed on drop, including while a
/// failed assertion unwinds, so keep this value alive for as long as the path is in use.
#[derive(Debug)]
pub struct TestDir {
    path: PathBuf,
    guard: tempfile::TempDir,
}

impl TestDir {
    /// A new empty directory under the system temp dir, named `<prefix><random>`.
    #[allow(clippy::disallowed_methods)]
    pub fn new(prefix: &str) -> Self {
        Self::new_in(&std::env::temp_dir(), prefix)
    }

    /// Like [`TestDir::new`] under `base`, for paths that must stay short (unix sockets).
    pub fn new_in(base: &Path, prefix: &str) -> Self {
        let guard = tempfile::Builder::new()
            .prefix(prefix)
            .tempdir_in(base)
            .expect("create test temp dir");
        Self {
            path: guard.path().to_path_buf(),
            guard,
        }
    }

    /// Points at `name` inside this directory without creating it.
    #[allow(dead_code)]
    pub fn child(self, name: impl AsRef<Path>) -> Self {
        Self {
            path: self.path.join(name),
            guard: self.guard,
        }
    }

    /// Resolves symlinks in the path (macOS `/var` -> `/private/var`).
    #[allow(dead_code)]
    pub fn canonical(self) -> Self {
        Self {
            path: self.path.canonicalize().expect("canonicalize test dir"),
            guard: self.guard,
        }
    }
}

impl Deref for TestDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<OsStr> for TestDir {
    fn as_ref(&self) -> &OsStr {
        self.path.as_os_str()
    }
}
