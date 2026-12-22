// SPDX-License-Identifier: GPL-3.0-or-later
//! veilvoice-host serves veilvoice.dev from this computer, or from a VPS.
//!
//! It only ever serves the latest signed release of the site. Before it opens
//! a port it pulls the repository with git, checks that the newest release tag
//! and the commit it serves are both signed by the VeilVoice signing key, and
//! checks that the tag's version matches its own. If any of that fails, it
//! does not start.
//!
//! Every network request it makes is asked about first, with the reason and
//! what you get from it. In local mode the only one is the git fetch.
//!
//! The modules, roughly in the order a start goes through them:
//!
//! - [`repo`] finds the clone to serve.
//! - [`ask`] is how the program asks you before doing anything outside itself.
//! - [`gate`] pulls and verifies the release, then copies it into a
//!   [`scratch`] folder to be served.
//! - [`programs`] finds git, GnuPG and the Windows tools by full path, and
//!   [`names`] says which file names are safe on every system.
//! - [`headers`] reads the security headers from the file nginx uses.
//! - [`firewall`] opens and closes a temporary Windows Firewall rule.
//! - [`server`] serves `site/` and stops when idle.
//! - [`tls`] adds HTTPS for VPS mode.
//! - [`settings`], [`palette`], [`art`], [`menu`] and [`gui`] are the parts
//!   you see.

#![forbid(unsafe_code)]

pub mod art;
pub mod ask;
pub mod cli;
pub mod firewall;
pub mod gate;
pub mod gui;
pub mod headers;
pub mod menu;
pub mod names;
pub mod palette;
pub mod programs;
pub mod repo;
pub mod run;
pub mod scratch;
pub mod server;
pub mod settings;
pub mod tls;
pub mod vps;

/// This build's version, which the release tag has to match.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The default port in local mode. The site previews have used it since the
/// move to this repository.
pub const LOCAL_PORT: u16 = 8720;

/// The default port in VPS mode, where Cloudflare connects over HTTPS.
pub const VPS_PORT: u16 = 443;

/// The default idle shut-off in local mode, in hours.
pub const IDLE_HOURS: u32 = 4;
