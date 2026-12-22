// SPDX-License-Identifier: GPL-3.0-or-later
//! Private temporary folders, removed when they are dropped.
//!
//! The release gate keeps its throwaway GnuPG home and an empty hooks folder
//! in one, and the site is served from another, which holds a copy of the
//! verified release. On Unix each is readable by you alone. On Windows it sits
//! in your own temporary folder, which other users cannot read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A folder that exists only as long as this value.
#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    /// Make a new, empty folder in the system's temporary folder. `purpose`
    /// goes in its name, so a folder left by a crash says what it was.
    pub fn create(purpose: &str) -> std::io::Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "veilvoice-host-{purpose}-{}-{stamp}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        private_folder(&path)?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Make one folder, readable by you alone on Unix. Fails if it already
/// exists, so a folder someone else made first is never used.
pub fn private_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new().create(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_new_private_and_removed_on_drop() {
        let scratch = Scratch::create("test").unwrap();
        let path = scratch.path().to_path_buf();
        assert!(path.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        std::fs::write(path.join("file"), "x").unwrap();
        drop(scratch);
        assert!(!path.exists());
    }

    #[test]
    fn two_folders_never_share_a_name() {
        let a = Scratch::create("test").unwrap();
        let b = Scratch::create("test").unwrap();
        assert_ne!(a.path(), b.path());
    }

    #[test]
    fn an_existing_folder_is_refused() {
        let scratch = Scratch::create("test").unwrap();
        assert!(private_folder(scratch.path()).is_err());
    }
}
