// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding the programs this one runs, by full path.
//!
//! On Windows, starting a program by its bare name looks in this program's
//! own folder first, so a `gpg.exe` or `powershell.exe` dropped beside it
//! would run instead of the real one. So every program is found here first:
//! Windows' own tools from the Windows folder, and git and GnuPG from PATH,
//! skipping this program's folder, the current folder and any relative
//! entry.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Find `name` in the folders listed in `path_var`, skipping relative
/// entries and `skip`. On Windows `name.exe` is looked for.
pub fn find_in(name: &str, path_var: &OsStr, skip: &[PathBuf]) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::split_paths(path_var)
        .filter(|dir| dir.is_absolute())
        .filter(|dir| !skip.iter().any(|s| same_folder(s, dir)))
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Find `name` on this process's PATH, never in this program's own folder or
/// the current folder.
pub fn find(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let mut skip = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        skip.push(dir);
    }
    if let Ok(dir) = std::env::current_dir() {
        skip.push(dir);
    }
    find_in(name, &path_var, &skip)
}

/// The Windows folder, from `SystemRoot`, or the usual place when that is
/// missing or not an absolute path.
#[cfg(windows)]
pub fn windows_folder() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

/// A tool in `System32`, such as `netsh.exe`.
#[cfg(windows)]
pub fn system32(file: &str) -> PathBuf {
    windows_folder().join("System32").join(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder_with(name: &str, tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "veilvoice-host-programs-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        std::fs::write(dir.join(file), "").unwrap();
        dir
    }

    #[test]
    fn a_program_is_found_by_full_path() {
        let dir = folder_with("tool", "found");
        let path_var = std::env::join_paths([&dir]).unwrap();
        let found = find_in("tool", &path_var, &[]).unwrap();
        assert!(found.is_absolute());
        assert!(found.starts_with(&dir));
    }

    #[test]
    fn skipped_and_relative_folders_are_never_searched() {
        let planted = folder_with("tool", "planted");
        let real = folder_with("tool", "real");
        let path_var =
            std::env::join_paths([PathBuf::from("relative"), planted.clone(), real.clone()])
                .unwrap();
        let found = find_in("tool", &path_var, std::slice::from_ref(&planted)).unwrap();
        assert!(found.starts_with(&real), "{}", found.display());
    }

    #[test]
    fn a_missing_program_is_none() {
        let dir = folder_with("other", "missing");
        let path_var = std::env::join_paths([&dir]).unwrap();
        assert_eq!(find_in("tool", &path_var, &[]), None);
    }
}
