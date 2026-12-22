// SPDX-License-Identifier: GPL-3.0-or-later
//! The release gate: the site is served only at the latest signed release.
//!
//! Before anything is served, the gate:
//!
//! 1. checks the clone is on `main` with no uncommitted changes to tracked
//!    files, so the pull cannot overwrite your work;
//! 2. asks before fetching, then runs `git fetch` and a fast-forward-only
//!    merge, which is a `git pull` that refuses to create a merge;
//! 3. finds the newest `vX.Y.Z` tag on what it pulled;
//! 4. checks that tag, and the commit being served, are signed by the
//!    VeilVoice signing key, matched by its full fingerprint;
//! 5. checks the tag's version is this program's version.
//!
//! Then [`Gate::snapshot`] copies that exact commit's `site/` out of git into
//! a private folder, and only that copy is served. Untracked files, edits made
//! after the check and anything git was told to ignore never reach a visitor.
//!
//! The signatures are checked against a key built into this program, in a
//! throwaway GnuPG folder, so your own keyring is never read or changed and a
//! key swapped into the clone cannot pass. git runs with hooks, the file
//! monitor and replacement objects turned off and with a short list of
//! environment variables, so settings in the clone cannot run code or change
//! what is checked. GnuPG is never taken from git's settings.
//!
//! git and GnuPG are run as separate programs. Neither is reimplemented here,
//! and no library is added for them.

use crate::ask::{Ask, Question};
use crate::scratch::Scratch;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The VeilVoice signing key's full fingerprint.
///
/// A tag signed by any other key fails the gate, even one whose short ID
/// matches. A test checks this against `site/assets/fingerprint.txt`.
pub const FINGERPRINT: &str = "8101FB3BB28D02FB239E0CDF9CC1C7E7A9B5833A";

/// The public half of the signing key, built in at compile time.
const PUBLIC_KEY: &str = include_str!("../../../site/assets/veilvoice-signing-key.asc");

/// What is copied out of the release to be served.
const SERVED_PATHS: [&str; 2] = ["site", "hosting/nginx/veilvoice-headers.conf"];

/// The most a release copy may hold. The site is under 50 MB today.
const MAX_SNAPSHOT_BYTES: usize = 512 * 1024 * 1024;

/// What the gate found when it passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passed {
    /// The release tag, such as `v0.1.0`.
    pub tag: String,
    /// The commit being served, in full.
    pub commit: String,
    /// The commit being served, abbreviated.
    pub head: String,
    /// How many commits the served commit is past the tag.
    pub past_tag: u32,
}

/// A `major.minor.patch` version, compared numerically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// Read `1.2.3`. Anything else, including pre-release suffixes, is `None`:
    /// a release tag is three plain numbers and nothing more.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut next = || -> Option<u64> {
            let part = parts.next()?;
            if part.is_empty()
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
            {
                return None;
            }
            part.parse().ok()
        };
        let version = Self(next()?, next()?, next()?);
        parts.next().is_none().then_some(version)
    }

    /// Read a tag of the form `v1.2.3`.
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::parse(tag.strip_prefix('v')?)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The newest release tag in `git tag` output, one tag per line.
pub fn newest_release(tags: &str) -> Option<(Version, String)> {
    tags.lines()
        .map(str::trim)
        .filter_map(|tag| Version::from_tag(tag).map(|v| (v, tag.to_owned())))
        .max_by_key(|(version, _)| *version)
}

/// Check GnuPG's status lines from `git verify-tag --raw` or
/// `git verify-commit --raw`.
///
/// Passes only with a good signature whose primary key fingerprint is
/// [`FINGERPRINT`], and none of the lines GnuPG uses for a bad, revoked or
/// expired signature.
pub fn signature_ok(status: &str, fingerprint: &str) -> Result<(), String> {
    const REFUSED: [&str; 7] = [
        "BADSIG",
        "ERRSIG",
        "REVKEYSIG",
        "EXPSIG",
        "EXPKEYSIG",
        "NO_PUBKEY",
        "NODATA",
    ];
    let mut good = false;
    let mut signer = None;
    for line in status.lines() {
        let Some(rest) = line.trim().strip_prefix("[GNUPG:] ") else {
            continue;
        };
        let mut fields = rest.split_whitespace();
        let keyword = fields.next().unwrap_or_default();
        if REFUSED.contains(&keyword) {
            return Err(format!("GnuPG reported {keyword}"));
        }
        if keyword == "GOODSIG" {
            good = true;
        }
        if keyword == "VALIDSIG" {
            let fields: Vec<&str> = fields.collect();
            // The tenth field is the primary key's fingerprint. Older GnuPG
            // leaves it out when the primary key made the signature.
            signer = fields
                .get(9)
                .or_else(|| fields.first())
                .map(|f| f.to_ascii_uppercase());
        }
    }
    match (good, signer) {
        (true, Some(found)) if found == fingerprint => Ok(()),
        (true, Some(found)) => Err(format!(
            "signed by {found}, not the VeilVoice key {fingerprint}"
        )),
        _ => Err("no good signature".to_owned()),
    }
}

/// Whether a tag object names itself `tag`, so a signed tag cannot be put
/// back under a newer tag name.
pub fn tag_names_itself(object: &str, tag: &str) -> bool {
    object
        .lines()
        .take_while(|line| !line.is_empty())
        .any(|line| line.strip_prefix("tag ") == Some(tag))
}

/// One file in a `git ls-tree -r -z` listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeFile {
    pub id: String,
    pub path: String,
}

/// Read `git ls-tree -r -z` output. Ordinary files are kept. Symbolic links
/// and submodules are left out, so nothing in the copy can point outside it.
/// A path that is not portable fails the whole listing.
pub fn parse_tree(listing: &str) -> Result<Vec<TreeFile>, String> {
    let mut files = Vec::new();
    for entry in listing.split('\0').filter(|e| !e.is_empty()) {
        let (meta, path) = entry
            .split_once('\t')
            .ok_or_else(|| format!("unexpected ls-tree entry {entry:?}"))?;
        let mut meta = meta.split(' ');
        let (Some(mode), Some(kind), Some(id), None) =
            (meta.next(), meta.next(), meta.next(), meta.next())
        else {
            return Err(format!("unexpected ls-tree entry {entry:?}"));
        };
        if kind != "blob" || !matches!(mode, "100644" | "100755") {
            continue;
        }
        if !id.bytes().all(|b| b.is_ascii_hexdigit()) || id.len() < 40 {
            return Err(format!("unexpected object id {id:?}"));
        }
        if !path.split('/').all(crate::names::portable) {
            return Err(format!(
                "the release holds a file name that is not safe: {path:?}"
            ));
        }
        files.push(TreeFile {
            id: id.to_owned(),
            path: path.to_owned(),
        });
    }
    Ok(files)
}

/// Split `git cat-file --batch` output into the contents of each object, in
/// order, checking each is the object asked for.
pub fn parse_batch(mut output: &[u8], ids: &[&str]) -> Result<Vec<Vec<u8>>, String> {
    let mut contents = Vec::with_capacity(ids.len());
    for id in ids {
        let end = output
            .iter()
            .position(|&b| b == b'\n')
            .ok_or("git cat-file stopped early")?;
        let header =
            std::str::from_utf8(&output[..end]).map_err(|_| "unreadable cat-file header")?;
        let mut fields = header.split(' ');
        let (Some(found), Some("blob"), Some(size), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(format!("git cat-file could not read {id}: {header}"));
        };
        if found != *id {
            return Err(format!("git cat-file returned {found} for {id}"));
        }
        let size: usize = size
            .parse()
            .map_err(|_| format!("unexpected size in {header:?}"))?;
        let body = output
            .get(end + 1..end + 1 + size)
            .ok_or("git cat-file stopped early")?;
        if output.get(end + 1 + size) != Some(&b'\n') {
            return Err("git cat-file output is out of step".to_owned());
        }
        contents.push(body.to_vec());
        output = &output[end + 2 + size..];
    }
    Ok(contents)
}

/// Runs a program and returns what it printed. A trait so tests can replay
/// git and GnuPG without running them.
pub trait Runner {
    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        env: &[(OsString, OsString)],
        stdin: Option<&[u8]>,
    ) -> std::io::Result<Output>;
}

/// The environment variables passed on to git and GnuPG: where to find
/// programs, your home and temporary folders, and proxy settings. Anything
/// else, such as `GIT_DIR` or `GIT_CONFIG_PARAMETERS`, could point git at a
/// different repository or change its settings, so it is left out.
const KEPT_ENV: [&str; 24] = [
    "PATH",
    "PATHEXT",
    "HOME",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "SystemRoot",
    "windir",
    "TEMP",
    "TMP",
    "TMPDIR",
    "XDG_CONFIG_HOME",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "NO_PROXY",
    "no_proxy",
];

/// Runs real programs, hidden on Windows so no console window flashes.
pub struct System;

impl Runner for System {
    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        env: &[(OsString, OsString)],
        stdin: Option<&[u8]>,
    ) -> std::io::Result<Output> {
        use std::io::Write;
        let mut command = Command::new(program);
        command.env_clear();
        for name in KEPT_ENV {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
            .args(args)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            // A fetch that slows to under 1 KB/s for 30 seconds gives up
            // rather than holding the start, and the window's close, forever.
            .env("GIT_HTTP_LOW_SPEED_LIMIT", "1000")
            .env("GIT_HTTP_LOW_SPEED_TIME", "30")
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_window(&mut command);
        let mut child = command.spawn()?;
        // Written from its own thread, so a child that fills its output pipe
        // before reading all its input cannot deadlock with us.
        let writer = match (stdin, child.stdin.take()) {
            (Some(bytes), Some(mut pipe)) => {
                let bytes = bytes.to_vec();
                Some(std::thread::spawn(move || pipe.write_all(&bytes)))
            }
            _ => None,
        };
        let output = child.wait_with_output()?;
        if let Some(writer) = writer {
            // A child that exits without reading everything is reported by
            // its own exit status, so a broken pipe here is not an error.
            let _ = writer.join();
        }
        Ok(output)
    }
}

/// Stop Windows opening a console window for a child program.
#[cfg(windows)]
pub fn hide_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Nothing to hide outside Windows.
#[cfg(not(windows))]
pub fn hide_window(_command: &mut Command) {}

/// Places GnuPG is installed when it is not on PATH: Gpg4win, then the copy
/// that ships with Git for Windows.
const GPG_FALLBACKS: [&str; 3] = [
    r"C:\Program Files (x86)\GnuPG\bin\gpg.exe",
    r"C:\Program Files\GnuPG\bin\gpg.exe",
    r"C:\Program Files\Git\usr\bin\gpg.exe",
];

/// GnuPG from PATH, or from where Windows installers put it. Never from
/// git's settings, which the clone can change.
pub fn find_gpg() -> PathBuf {
    crate::programs::find("gpg")
        .or_else(|| {
            cfg!(windows)
                .then(|| {
                    GPG_FALLBACKS
                        .iter()
                        .map(PathBuf::from)
                        .find(|p| p.is_file())
                })
                .flatten()
        })
        .unwrap_or_else(|| PathBuf::from("gpg"))
}

/// The gate for one clone.
pub struct Gate<'a, R: Runner> {
    pub repo: &'a Path,
    pub runner: &'a R,
    pub git: PathBuf,
    pub gpg: PathBuf,
    pub version: Version,
    /// Holds the empty hooks folder and the throwaway GnuPG home.
    scratch: Scratch,
}

impl<'a, R: Runner> Gate<'a, R> {
    /// A gate that runs git and GnuPG found on PATH and expects this build's
    /// version.
    pub fn new(repo: &'a Path, runner: &'a R) -> Result<Self, String> {
        let git = crate::programs::find("git").ok_or(
            "git is not installed, or not on PATH; the release cannot be checked without it",
        )?;
        Self::with(
            repo,
            runner,
            git,
            find_gpg(),
            Version::parse(crate::VERSION).unwrap_or(Version(0, 0, 0)),
        )
    }

    /// A gate with the programs and version given.
    pub fn with(
        repo: &'a Path,
        runner: &'a R,
        git: PathBuf,
        gpg: PathBuf,
        version: Version,
    ) -> Result<Self, String> {
        let scratch = Scratch::create("gate")
            .map_err(|e| format!("could not make a temporary folder: {e}"))?;
        std::fs::create_dir(scratch.path().join("hooks"))
            .map_err(|e| format!("could not make a temporary folder: {e}"))?;
        Ok(Self {
            repo,
            runner,
            git,
            gpg,
            version,
            scratch,
        })
    }

    /// The settings every git call starts with, ahead of the command.
    fn guarded(&self) -> Vec<OsString> {
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(self.scratch.path().join("hooks"));
        let mut gpg = OsString::from("gpg.program=");
        gpg.push(&self.gpg);
        let mut args: Vec<OsString> = vec!["--no-replace-objects".into()];
        for setting in [
            hooks,
            "core.fsmonitor=false".into(),
            "protocol.ext.allow=never".into(),
            "credential.helper=".into(),
            gpg,
        ] {
            args.push("-c".into());
            args.push(setting);
        }
        args.push("-C".into());
        args.push(self.repo.into());
        args
    }

    fn git(&self, args: &[&str], env: &[(OsString, OsString)]) -> Result<Output, String> {
        let mut full = self.guarded();
        full.extend(args.iter().map(OsString::from));
        self.runner
            .run(&self.git, &full, env, None)
            .map_err(|e| format!("could not run git: {e}"))
    }

    fn git_ok(&self, args: &[&str]) -> Result<String, String> {
        let out = self.git(args, &[])?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
        } else {
            Err(format!(
                "git {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    /// Run the whole gate. `progress` gets one line per step.
    pub fn run(&self, ask: &dyn Ask, progress: &mut dyn FnMut(&str)) -> Result<Passed, String> {
        progress("Checking the clone is on main with nothing uncommitted");
        let branch = self.git_ok(&["symbolic-ref", "--short", "HEAD"])?;
        if branch != "main" {
            return Err(format!("the clone is on {branch:?}; switch to main first"));
        }
        let changed = self.git_ok(&["status", "--porcelain", "--untracked-files=no"])?;
        if !changed.is_empty() {
            return Err("the clone has uncommitted changes to tracked files; commit or stash them so the pull cannot overwrite them".to_owned());
        }

        let remote = self.git_ok(&["remote", "get-url", "origin"])?;
        let question = Question {
            action: format!("Run git fetch from {remote}"),
            why: "To find the newest signed release of the website before serving it.".to_owned(),
            gives: "You serve the current release, not an old copy. GitHub sees your IP address, as with any git fetch.".to_owned(),
        };
        if !ask.ask(&question) {
            return Err(
                "the fetch was not allowed, and the site is only served at the latest release"
                    .to_owned(),
            );
        }
        progress("Fetching from origin");
        self.git_ok(&[
            "fetch",
            "--quiet",
            "--tags",
            "--no-recurse-submodules",
            "origin",
            "main",
        ])?;
        progress("Fast-forwarding main");
        self.git_ok(&["merge", "--ff-only", "--quiet", "origin/main"])?;

        // Everything from here uses this one commit, so a HEAD that moves
        // while the gate runs cannot swap what is checked for what is served.
        let commit = self.git_ok(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
        if commit.len() < 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("unexpected commit id {commit:?}"));
        }

        let tags = self.git_ok(&["tag", "--list", "v*", "--merged", &commit])?;
        let (tag_version, tag) = newest_release(&tags)
            .ok_or("no release tag (vX.Y.Z) is on main yet, so there is no release to serve")?;
        progress(&format!("Newest release is {tag}"));

        self.verify(&tag, &commit, progress)?;

        if tag_version != self.version {
            return Err(if tag_version > self.version {
                format!(
                    "the newest release is {tag}, but this is veilvoice-host {}. Rebuild it from the clone to serve {tag}.",
                    self.version
                )
            } else {
                format!(
                    "this is veilvoice-host {}, newer than the newest release {tag}. Use the build from {tag}.",
                    self.version
                )
            });
        }

        let past = self.git_ok(&["rev-list", "--count", &format!("refs/tags/{tag}..{commit}")])?;
        let past_tag = past
            .parse()
            .map_err(|_| format!("unexpected rev-list output {past:?}"))?;
        Ok(Passed {
            tag,
            head: commit[..12].to_owned(),
            commit,
            past_tag,
        })
    }

    /// Check the tag and the commit being served against the built-in key.
    fn verify(
        &self,
        tag: &str,
        commit: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        let tag_ref = format!("refs/tags/{tag}");
        let object = self.git_ok(&["cat-file", "tag", &tag_ref])?;
        if !tag_names_itself(&object, tag) {
            return Err(format!(
                "the tag {tag} is a copy of another tag, not a release signed as {tag}"
            ));
        }

        let home = self.scratch.path().join("gnupg");
        crate::scratch::private_folder(&home)
            .map_err(|e| format!("could not make a temporary GnuPG folder: {e}"))?;
        let args: Vec<OsString> = ["--batch", "--no-tty", "--no-autostart", "--homedir"]
            .iter()
            .map(OsString::from)
            .chain([home.clone().into_os_string(), "--import".into()])
            .collect();
        let imported = self
            .runner
            .run(&self.gpg, &args, &[], Some(PUBLIC_KEY.as_bytes()))
            .map_err(|e| {
                format!(
                    "could not run GnuPG ({}): {e}. Install Gpg4win or put gpg on PATH.",
                    self.gpg.display()
                )
            })?;
        if !imported.status.success() {
            return Err(format!(
                "GnuPG could not import the signing key: {}",
                String::from_utf8_lossy(&imported.stderr).trim()
            ));
        }

        let env = [(OsString::from("GNUPGHOME"), home.into_os_string())];
        let short = &commit[..12];
        for (what, kind, target, shown) in [
            ("tag", "verify-tag", tag_ref.as_str(), tag),
            ("commit", "verify-commit", commit, short),
        ] {
            progress(&format!("Checking the {what} signature"));
            let out = self.git(&[kind, "--raw", target], &env)?;
            let mut status = String::from_utf8_lossy(&out.stderr).into_owned();
            let _ = write!(status, "\n{}", String::from_utf8_lossy(&out.stdout));
            signature_ok(&status, FINGERPRINT)
                .and_then(|()| {
                    if out.status.success() {
                        Ok(())
                    } else {
                        Err(format!("git {kind} failed"))
                    }
                })
                .map_err(|e| format!("the {what} {shown} failed the signature check: {e}"))?;
        }
        Ok(())
    }

    /// Copy the served files of `commit` out of git into a new private
    /// folder laid out like the clone, with `site/` and the header file.
    /// Nothing outside the commit, and nothing changed after it, is copied.
    pub fn snapshot(
        &self,
        commit: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Scratch, String> {
        progress("Copying the checked release to serve it");
        let mut args = vec!["ls-tree", "-r", "-z", "--full-tree", commit, "--"];
        args.extend(SERVED_PATHS);
        let listing = self.git(&args, &[])?;
        if !listing.status.success() {
            return Err(format!(
                "git ls-tree failed: {}",
                String::from_utf8_lossy(&listing.stderr).trim()
            ));
        }
        let files = parse_tree(&String::from_utf8_lossy(&listing.stdout))?;
        let ids: Vec<&str> = files.iter().map(|f| f.id.as_str()).collect();
        let mut wanted = ids.join("\n");
        wanted.push('\n');
        let mut full = self.guarded();
        full.extend(["cat-file", "--batch"].map(OsString::from));
        let batch = self
            .runner
            .run(&self.git, &full, &[], Some(wanted.as_bytes()))
            .map_err(|e| format!("could not run git: {e}"))?;
        if !batch.status.success() {
            return Err(format!(
                "git cat-file failed: {}",
                String::from_utf8_lossy(&batch.stderr).trim()
            ));
        }
        if batch.stdout.len() > MAX_SNAPSHOT_BYTES {
            return Err("the release is too large to serve".to_owned());
        }
        let contents = parse_batch(&batch.stdout, &ids)?;

        let copy = Scratch::create("site")
            .map_err(|e| format!("could not make a folder to serve from: {e}"))?;
        for (file, bytes) in files.iter().zip(contents) {
            let path = copy.path().join(&file.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("could not copy {}: {e}", file.path))?;
            }
            std::fs::write(&path, bytes)
                .map_err(|e| format!("could not copy {}: {e}", file.path))?;
        }
        crate::repo::Repo::at(copy.path())
            .map_err(|_| "the release has no site/index.html or header file to serve".to_owned())?;
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::process::ExitStatus;

    #[cfg(unix)]
    fn status(code: i32) -> ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(code << 8)
    }

    #[cfg(windows)]
    fn status(code: i32) -> ExitStatus {
        use std::os::windows::process::ExitStatusExt;
        ExitStatus::from_raw(code.cast_unsigned())
    }

    fn good_status(fingerprint: &str) -> String {
        format!(
            "[GNUPG:] NEWSIG\n[GNUPG:] GOODSIG 9CC1C7E7A9B5833A VeilVoice\n\
             [GNUPG:] VALIDSIG {fingerprint} 2026-12-01 1764547200 0 4 0 22 10 00 {fingerprint}\n"
        )
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(Version::parse("0.10.0") > Version::parse("0.9.9"));
        assert_eq!(Version::from_tag("v1.2.3"), Some(Version(1, 2, 3)));
        for bad in [
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.3-rc1",
            "v1.2.3",
            "",
            "1..3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_newest_release_ignores_other_tags() {
        let tags = "v0.9.0\nv0.10.0\nv0.10.0-rc1\nsite-v9.0.0\nv0.2.0\n";
        assert_eq!(
            newest_release(tags),
            Some((Version(0, 10, 0), "v0.10.0".into()))
        );
        assert_eq!(newest_release("nothing\n"), None);
    }

    #[test]
    fn a_good_signature_from_the_key_passes() {
        assert!(signature_ok(&good_status(FINGERPRINT), FINGERPRINT).is_ok());
    }

    /// Real output from `git verify-tag --raw` on a VeilVoice release, where
    /// a signing subkey made the signature and the tenth field names the
    /// primary key.
    #[test]
    fn a_real_subkey_signature_passes() {
        let status = "[GNUPG:] NEWSIG\n\
            [GNUPG:] GOODSIG BD752A144704C231 tilas01 <maintainer@veilvoice.dev>\n\
            [GNUPG:] VALIDSIG 83ABD67A93772B3FA15D2642BD752A144704C231 2026-11-16 \
            1794872020 0 4 0 1 10 00 8101FB3BB28D02FB239E0CDF9CC1C7E7A9B5833A\n";
        assert!(signature_ok(status, FINGERPRINT).is_ok());
    }

    #[test]
    fn a_good_signature_from_another_key_fails() {
        let other = "0000000000000000000000009CC1C7E7A9B5833A";
        let err = signature_ok(&good_status(other), FINGERPRINT).unwrap_err();
        assert!(err.contains("not the VeilVoice key"), "{err}");
    }

    #[test]
    fn revoked_expired_and_bad_signatures_fail() {
        for keyword in [
            "BADSIG",
            "ERRSIG",
            "REVKEYSIG",
            "EXPKEYSIG",
            "EXPSIG",
            "NO_PUBKEY",
        ] {
            let status = format!(
                "{}[GNUPG:] {keyword} 9CC1C7E7A9B5833A\n",
                good_status(FINGERPRINT)
            );
            assert!(signature_ok(&status, FINGERPRINT).is_err(), "{keyword}");
        }
    }

    #[test]
    fn no_signature_fails() {
        assert!(signature_ok("error: no signature found\n", FINGERPRINT).is_err());
    }

    #[test]
    fn the_pinned_fingerprint_matches_the_published_one() {
        let published = include_str!("../../../site/assets/fingerprint.txt");
        assert_eq!(published.trim(), FINGERPRINT);
        assert!(PUBLIC_KEY.contains("BEGIN PGP PUBLIC KEY BLOCK"));
    }

    /// Replays git and GnuPG from a script of (argument fragment, output).
    struct Script {
        replies: Vec<(&'static str, i32, String, String)>,
        calls: RefCell<Vec<String>>,
    }

    impl Runner for Script {
        fn run(
            &self,
            program: &Path,
            args: &[OsString],
            _env: &[(OsString, OsString)],
            _stdin: Option<&[u8]>,
        ) -> std::io::Result<Output> {
            let line = format!(
                "{} {}",
                program.display(),
                args.iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            self.calls.borrow_mut().push(line.clone());
            let (_, code, stdout, stderr) = self
                .replies
                .iter()
                .find(|(key, ..)| line.contains(key))
                .cloned()
                .unwrap_or(("", 0, String::new(), String::new()));
            Ok(Output {
                status: status(code),
                stdout: stdout.into_bytes(),
                stderr: stderr.into_bytes(),
            })
        }
    }

    fn healthy() -> Vec<(&'static str, i32, String, String)> {
        vec![
            ("symbolic-ref", 0, "main\n".into(), String::new()),
            ("status --porcelain", 0, String::new(), String::new()),
            (
                "remote get-url",
                0,
                "https://github.com/tilas01/veilvoice-website.git\n".into(),
                String::new(),
            ),
            (
                "rev-parse --verify",
                0,
                format!("{COMMIT}\n"),
                String::new(),
            ),
            ("tag --list", 0, "v0.1.0\nv0.0.9\n".into(), String::new()),
            ("cat-file tag", 0, tag_object("v0.1.0"), String::new()),
            ("verify-tag", 0, String::new(), good_status(FINGERPRINT)),
            ("verify-commit", 0, String::new(), good_status(FINGERPRINT)),
            ("rev-list --count", 0, "0\n".into(), String::new()),
        ]
    }

    struct Answer(bool);
    impl Ask for Answer {
        fn ask(&self, _q: &Question) -> bool {
            self.0
        }
    }

    const COMMIT: &str = "63e0187a1b2c3d4e5f60718293a4b5c6d7e8f901";

    fn tag_object(name: &str) -> String {
        format!(
            "object {COMMIT}\ntype commit\ntag {name}\ntagger tilas01 <maintainer@veilvoice.dev> 1764547200 +0000\n\nRelease\n"
        )
    }

    fn gate(script: &Script) -> Gate<'_, Script> {
        Gate::with(
            Path::new("/srv/site"),
            script,
            PathBuf::from("git"),
            PathBuf::from("gpg"),
            Version(0, 1, 0),
        )
        .unwrap()
    }

    fn run(
        replies: Vec<(&'static str, i32, String, String)>,
        allow: bool,
    ) -> (Result<Passed, String>, Vec<String>) {
        let script = Script {
            replies,
            calls: RefCell::new(Vec::new()),
        };
        let result = gate(&script).run(&Answer(allow), &mut |_| {});
        (result, script.calls.into_inner())
    }

    #[test]
    fn a_healthy_clone_passes() {
        let (result, calls) = run(healthy(), true);
        let passed = result.unwrap();
        assert_eq!(passed.tag, "v0.1.0");
        assert_eq!(passed.past_tag, 0);
        assert_eq!(passed.commit, COMMIT);
        assert_eq!(passed.head, &COMMIT[..12]);
        assert!(calls.iter().any(|c| c.contains("merge --ff-only")));
        assert!(calls.iter().any(|c| c.contains("--import")));
    }

    #[test]
    fn every_git_call_runs_without_hooks_or_replacements() {
        let (_, calls) = run(healthy(), true);
        let git_calls: Vec<_> = calls.iter().filter(|c| c.starts_with("git ")).collect();
        assert!(!git_calls.is_empty());
        for call in git_calls {
            for guard in [
                "--no-replace-objects",
                "core.hooksPath=",
                "core.fsmonitor=false",
                "protocol.ext.allow=never",
                "gpg.program=gpg",
            ] {
                assert!(call.contains(guard), "{guard} missing from {call}");
            }
        }
    }

    #[test]
    fn gnupg_is_never_taken_from_git_settings() {
        let (_, calls) = run(healthy(), true);
        assert!(!calls.iter().any(|c| c.contains(" config ")), "{calls:?}");
    }

    #[test]
    fn the_checked_commit_is_the_one_counted() {
        let (_, calls) = run(healthy(), true);
        assert!(
            calls
                .iter()
                .any(|c| c.ends_with(&format!("verify-commit --raw {COMMIT}")))
        );
        assert!(
            calls
                .iter()
                .any(|c| c.ends_with("verify-tag --raw refs/tags/v0.1.0"))
        );
        assert!(
            calls
                .iter()
                .any(|c| c.ends_with(&format!("refs/tags/v0.1.0..{COMMIT}")))
        );
    }

    #[test]
    fn a_tag_moved_to_a_new_name_is_refused() {
        let mut replies = healthy();
        replies.insert(0, ("cat-file tag", 0, tag_object("v0.0.9"), String::new()));
        assert!(
            run(replies, true)
                .0
                .unwrap_err()
                .contains("copy of another tag")
        );
    }

    #[test]
    fn a_failed_verify_is_refused_even_with_good_status_lines() {
        let mut replies = healthy();
        replies.insert(
            0,
            ("verify-tag", 1, String::new(), good_status(FINGERPRINT)),
        );
        assert!(
            run(replies, true)
                .0
                .unwrap_err()
                .contains("verify-tag failed")
        );
    }

    #[test]
    fn nothing_is_fetched_without_a_yes() {
        let (result, calls) = run(healthy(), false);
        assert!(result.unwrap_err().contains("not allowed"));
        assert!(!calls.iter().any(|c| c.contains(" fetch ")), "{calls:?}");
    }

    #[test]
    fn uncommitted_changes_stop_the_pull() {
        let mut replies = healthy();
        replies.insert(
            0,
            (
                "status --porcelain",
                0,
                " M site/index.html\n".into(),
                String::new(),
            ),
        );
        let (result, calls) = run(replies, true);
        assert!(result.unwrap_err().contains("uncommitted"));
        assert!(!calls.iter().any(|c| c.contains("merge")));
    }

    #[test]
    fn another_branch_is_refused() {
        let mut replies = healthy();
        replies.insert(0, ("symbolic-ref", 0, "dev\n".into(), String::new()));
        assert!(run(replies, true).0.unwrap_err().contains("switch to main"));
    }

    #[test]
    fn no_release_tag_is_refused() {
        let mut replies = healthy();
        replies.insert(0, ("tag --list", 0, String::new(), String::new()));
        assert!(run(replies, true).0.unwrap_err().contains("no release tag"));
    }

    #[test]
    fn a_tag_signed_by_another_key_is_refused() {
        let mut replies = healthy();
        replies.insert(
            0,
            (
                "verify-tag",
                1,
                String::new(),
                good_status("1111111111111111111111111111111111111111"),
            ),
        );
        assert!(
            run(replies, true)
                .0
                .unwrap_err()
                .contains("signature check")
        );
    }

    #[test]
    fn an_unsigned_commit_on_top_of_the_tag_is_refused() {
        let mut replies = healthy();
        replies.insert(
            0,
            (
                "verify-commit",
                1,
                String::new(),
                "error: no signature found\n".into(),
            ),
        );
        assert!(
            run(replies, true)
                .0
                .unwrap_err()
                .contains(&format!("commit {} failed", &COMMIT[..12]))
        );
    }

    #[test]
    fn a_newer_release_than_this_build_asks_for_a_rebuild() {
        let mut replies = healthy();
        replies.insert(0, ("tag --list", 0, "v0.2.0\n".into(), String::new()));
        replies.insert(0, ("cat-file tag", 0, tag_object("v0.2.0"), String::new()));
        assert!(run(replies, true).0.unwrap_err().contains("Rebuild"));
    }

    #[test]
    fn a_failed_fast_forward_stops_the_gate() {
        let mut replies = healthy();
        replies.insert(
            0,
            (
                "merge --ff-only",
                128,
                String::new(),
                "fatal: Not possible to fast-forward".into(),
            ),
        );
        assert!(run(replies, true).0.unwrap_err().contains("fast-forward"));
    }

    #[test]
    fn a_tag_object_must_name_itself() {
        assert!(tag_names_itself(&tag_object("v0.1.0"), "v0.1.0"));
        assert!(!tag_names_itself(&tag_object("v0.1.0"), "v0.2.0"));
        // A line in the message does not count, only the header.
        let forged = format!("{}tag v0.2.0\n", tag_object("v0.1.0"));
        assert!(!tag_names_itself(&forged, "v0.2.0"));
    }

    const BLOB_A: &str = "1111111111111111111111111111111111111111";
    const BLOB_B: &str = "2222222222222222222222222222222222222222";

    #[test]
    fn only_ordinary_files_are_listed() {
        let listing = format!(
            "100644 blob {BLOB_A}\tsite/index.html\0\
             100755 blob {BLOB_B}\tsite/run.sh\0\
             120000 blob {BLOB_A}\tsite/link\0\
             160000 commit {BLOB_A}\tsite/module\0"
        );
        let files = parse_tree(&listing).unwrap();
        let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["site/index.html", "site/run.sh"]);
    }

    #[test]
    fn unsafe_names_in_the_release_are_refused() {
        for path in ["site/../x", "site/a:b", "site/CON", "site/x.html."] {
            let listing = format!("100644 blob {BLOB_A}\t{path}\0");
            assert!(parse_tree(&listing).is_err(), "{path}");
        }
    }

    #[test]
    fn batch_output_is_split_and_checked() {
        let output = format!("{BLOB_A} blob 5\nhello\n{BLOB_B} blob 0\n\n");
        let contents = parse_batch(output.as_bytes(), &[BLOB_A, BLOB_B]).unwrap();
        assert_eq!(contents, [b"hello".to_vec(), Vec::new()]);
        assert!(parse_batch(output.as_bytes(), &[BLOB_B, BLOB_A]).is_err());
        let missing = format!("{BLOB_A} missing\n");
        assert!(parse_batch(missing.as_bytes(), &[BLOB_A]).is_err());
        let short = format!("{BLOB_A} blob 9\nhello\n");
        assert!(parse_batch(short.as_bytes(), &[BLOB_A]).is_err());
    }

    #[test]
    fn the_snapshot_holds_exactly_the_released_files() {
        let mut replies = healthy();
        replies.push((
            "ls-tree",
            0,
            format!(
                "100644 blob {BLOB_A}\tsite/index.html\0\
                 100644 blob {BLOB_B}\thosting/nginx/veilvoice-headers.conf\0"
            ),
            String::new(),
        ));
        replies.push((
            "cat-file --batch",
            0,
            format!("{BLOB_A} blob 5\nhello\n{BLOB_B} blob 3\nh=1\n"),
            String::new(),
        ));
        let script = Script {
            replies,
            calls: RefCell::new(Vec::new()),
        };
        let copy = gate(&script).snapshot(COMMIT, &mut |_| {}).unwrap();
        let root = copy.path();
        assert_eq!(
            std::fs::read_to_string(root.join("site/index.html")).unwrap(),
            "hello"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("hosting/nginx/veilvoice-headers.conf")).unwrap(),
            "h=1"
        );
        let calls = script.calls.into_inner();
        assert!(
            calls
                .iter()
                .any(|c| c.contains(&format!("ls-tree -r -z --full-tree {COMMIT} -- site")))
        );
    }
}
