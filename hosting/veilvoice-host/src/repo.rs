// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the clone of veilvoice-website to serve.
//!
//! The program is normally run from inside the clone, either as
//! `target/release/veilvoice-host` or from a copy next to it, so it looks
//! upwards from where the program is and then from the current folder. A
//! folder counts as the clone when it has the site and the header file that
//! both servers read.

use std::path::{Path, PathBuf};

/// The files that mark a folder as the website clone.
const MARKERS: [&str; 2] = ["site/index.html", "hosting/nginx/veilvoice-headers.conf"];

/// Paths inside the clone that the program reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    /// The top of the clone.
    pub root: PathBuf,
}

impl Repo {
    /// The folder that is served.
    pub fn site(&self) -> PathBuf {
        self.root.join("site")
    }

    /// The header file shared with nginx.
    pub fn headers_file(&self) -> PathBuf {
        self.root.join("hosting/nginx/veilvoice-headers.conf")
    }

    /// Whether `path` looks like the clone.
    pub fn is_clone(path: &Path) -> bool {
        MARKERS.iter().all(|marker| path.join(marker).is_file())
    }

    /// Use `path` as the clone, or say why it cannot be.
    pub fn at(path: &Path) -> Result<Self, String> {
        if Self::is_clone(path) {
            Ok(Self {
                root: path.to_path_buf(),
            })
        } else {
            Err(format!(
                "{} is not a clone of veilvoice-website (it needs {})",
                path.display(),
                MARKERS.join(" and ")
            ))
        }
    }

    /// Look for the clone above each starting point, nearest first.
    pub fn find(starts: &[PathBuf]) -> Option<Self> {
        starts
            .iter()
            .flat_map(|start| start.ancestors())
            .find(|candidate| Self::is_clone(candidate))
            .map(|root| Self {
                root: root.to_path_buf(),
            })
    }

    /// The clone above this program or the current folder.
    pub fn locate(explicit: Option<&Path>) -> Result<Self, String> {
        if let Some(path) = explicit {
            return Self::at(path);
        }
        let mut starts = Vec::new();
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
        {
            starts.push(dir);
        }
        if let Ok(dir) = std::env::current_dir() {
            starts.push(dir);
        }
        Self::find(&starts).ok_or_else(|| {
            "could not find the veilvoice-website clone above this program or the current folder; \
             run it from inside the clone or pass --repo"
                .to_owned()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_clone(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("veilvoice-host-repo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("site")).unwrap();
        std::fs::create_dir_all(root.join("hosting/nginx")).unwrap();
        std::fs::create_dir_all(root.join("target/release")).unwrap();
        std::fs::write(root.join("site/index.html"), "<!doctype html>").unwrap();
        std::fs::write(root.join("hosting/nginx/veilvoice-headers.conf"), "").unwrap();
        root
    }

    #[test]
    fn finds_the_clone_from_the_build_folder() {
        let root = fake_clone("build");
        let found = Repo::find(&[root.join("target/release")]).unwrap();
        assert_eq!(found.root, root);
        assert_eq!(found.site(), root.join("site"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_without_the_header_file_is_not_the_clone() {
        let root = fake_clone("partial");
        std::fs::remove_file(root.join("hosting/nginx/veilvoice-headers.conf")).unwrap();
        assert!(Repo::at(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
