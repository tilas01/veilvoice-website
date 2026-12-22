// SPDX-License-Identifier: GPL-3.0-or-later
//! The command-line arguments.
//!
//! With no arguments the program opens the interactive menu in a terminal,
//! or the window when there is no terminal. Everything the menu and the
//! window do can also be done with arguments, for scripts and services.

use crate::run::{Mode, Options};
use crate::settings::Settings;
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "veilvoice-host",
    version,
    about = "Serve veilvoice.dev from this computer or a VPS, only at the latest signed release",
    after_help = "With no command: the interactive menu in a terminal, or the window otherwise."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Pull and check the latest release, then serve it until Ctrl+C
    Start(StartArgs),
    /// Pull and check the latest release without serving it
    Check {
        /// The veilvoice-website clone (found automatically when left out)
        #[arg(long)]
        repo: Option<PathBuf>,
        /// Approve the git fetch in advance instead of asking
        #[arg(long)]
        allow_network: bool,
    },
    /// Open the window
    Window,
    /// Manage the temporary Windows Firewall rule
    Firewall {
        #[command(subcommand)]
        action: FirewallAction,
    },
    /// Print a locked-down systemd service for VPS mode
    VpsUnit {
        /// Where the program is installed on the VPS
        #[arg(long, default_value = "/usr/local/bin/veilvoice-host")]
        program: PathBuf,
        /// The veilvoice-website clone on the VPS
        #[arg(long, default_value = "/srv/veilvoice-website")]
        repo: PathBuf,
        /// The Cloudflare origin certificate
        #[arg(long, default_value = "/etc/ssl/cloudflare/origin.pem")]
        cert: PathBuf,
        /// The origin certificate's private key, readable by root only
        #[arg(long, default_value = "/etc/ssl/cloudflare/origin.key")]
        key: PathBuf,
    },
    /// List the colour schemes
    Palettes,
}

#[derive(Subcommand, Debug)]
pub enum FirewallAction {
    /// Remove the rule if one was left behind
    Close,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeArg {
    /// This computer, over plain HTTP
    Local,
    /// A server behind Cloudflare, over HTTPS
    Vps,
}

#[derive(Args, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate command-line switch"
)]
pub struct StartArgs {
    /// local (default) or vps
    #[arg(long, value_enum, default_value_t = ModeArg::Local)]
    pub mode: ModeArg,
    /// Port to listen on (default 8720 locally, 443 in VPS mode)
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    pub port: Option<u16>,
    /// Share the site with other devices on your network (adds a temporary firewall rule on Windows, after asking)
    #[arg(long)]
    pub lan: bool,
    /// Hours without a visit before the site turns itself off (default 4 locally)
    #[arg(long, conflicts_with = "no_idle_stop", value_parser = clap::value_parser!(u32).range(1..=168))]
    pub idle_hours: Option<u32>,
    /// Keep serving however long nobody visits (the default in VPS mode)
    #[arg(long)]
    pub no_idle_stop: bool,
    /// The veilvoice-website clone (found automatically when left out)
    #[arg(long)]
    pub repo: Option<PathBuf>,
    /// The origin certificate, in VPS mode
    #[arg(long, required_if_eq("mode", "vps"))]
    pub cert: Option<PathBuf>,
    /// The origin certificate's private key, in VPS mode
    #[arg(long, required_if_eq("mode", "vps"))]
    pub key: Option<PathBuf>,
    /// Approve the git fetch in advance instead of asking, for services
    #[arg(long)]
    pub allow_network: bool,
    /// Do not open the site in a browser
    #[arg(long)]
    pub no_browser: bool,
}

impl StartArgs {
    /// The start options, with the remembered settings filling the gaps in
    /// local mode. VPS mode ignores the local settings.
    pub fn options(&self, settings: &Settings) -> Options {
        let mode = match self.mode {
            ModeArg::Local => Mode::Local,
            ModeArg::Vps => Mode::Vps,
        };
        let (port, idle_hours) = match mode {
            Mode::Local => (
                self.port.unwrap_or(settings.port),
                self.idle_hours.unwrap_or(settings.idle_hours),
            ),
            Mode::Vps => (
                self.port.unwrap_or(crate::VPS_PORT),
                self.idle_hours.unwrap_or(0),
            ),
        };
        let idle_hours = if self.no_idle_stop { 0 } else { idle_hours };
        Options {
            repo: self.repo.clone(),
            mode,
            port,
            lan: self.lan,
            idle: (idle_hours > 0).then(|| std::time::Duration::from_hours(u64::from(idle_hours))),
            open_browser: mode == Mode::Local && !self.no_browser && settings.open_browser,
            cert: self.cert.clone(),
            key: self.key.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn start(args: &[&str]) -> Options {
        let cli =
            Cli::try_parse_from(std::iter::once("veilvoice-host").chain(args.iter().copied()))
                .unwrap();
        match cli.command {
            Some(Command::Start(start)) => start.options(&Settings::default()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_arguments_are_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn local_defaults_come_from_the_settings() {
        let options = start(&["start"]);
        assert_eq!(options.port, 8720);
        assert_eq!(options.idle, Some(std::time::Duration::from_hours(4)));
        assert!(options.open_browser);
    }

    #[test]
    fn vps_mode_defaults_to_443_with_no_idle_stop() {
        let options = start(&[
            "start", "--mode", "vps", "--cert", "c.pem", "--key", "k.pem",
        ]);
        assert_eq!(options.port, 443);
        assert_eq!(options.idle, None);
        assert!(!options.open_browser);
    }

    #[test]
    fn vps_mode_needs_the_certificate() {
        assert!(Cli::try_parse_from(["veilvoice-host", "start", "--mode", "vps"]).is_err());
    }

    #[test]
    fn idle_hours_and_no_idle_stop_cannot_both_be_given() {
        assert!(
            Cli::try_parse_from([
                "veilvoice-host",
                "start",
                "--idle-hours",
                "2",
                "--no-idle-stop"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["veilvoice-host", "start", "--port", "0"]).is_err());
    }

    #[test]
    fn idle_can_be_turned_off_locally() {
        assert_eq!(start(&["start", "--no-idle-stop"]).idle, None);
        assert_eq!(
            start(&["start", "--idle-hours", "1"]).idle,
            Some(std::time::Duration::from_hours(1))
        );
    }
}
