// SPDX-License-Identifier: GPL-3.0-or-later
//! One start of the site, shared by the command line, the menu and the window.
//!
//! The order is fixed: find the clone, clear any firewall rule a crash left
//! behind, pass the release gate, copy the checked release into a private
//! folder, read the headers from that copy, open the firewall if the site is
//! shared, then serve the copy. Anything that fails stops the start before a
//! port is opened.

use crate::ask::{Ask, Question};
use crate::gate::{Gate, System};
use crate::repo::Repo;
use crate::server::{Activity, Caching, Site, Stopped, bind_address, serve};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Where the site is served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// This computer, over plain HTTP.
    Local,
    /// A server behind Cloudflare, over HTTPS.
    Vps,
}

/// Everything one start needs.
#[derive(Clone, Debug)]
pub struct Options {
    pub repo: Option<PathBuf>,
    pub mode: Mode,
    pub port: u16,
    pub lan: bool,
    pub idle: Option<Duration>,
    pub open_browser: bool,
    pub cert: Option<PathBuf>,
    pub key: Option<PathBuf>,
}

impl Options {
    /// Local mode from the remembered settings.
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        Self {
            repo: None,
            mode: Mode::Local,
            port: settings.port,
            lan: settings.lan,
            idle: settings.idle_limit(),
            open_browser: settings.open_browser,
            cert: None,
            key: None,
        }
    }

    /// The address to open in a browser on this computer.
    pub fn url(&self) -> String {
        match self.mode {
            Mode::Local => format!("http://127.0.0.1:{}/", self.port),
            Mode::Vps => format!("https://127.0.0.1:{}/", self.port),
        }
    }
}

/// Start the site and block until it stops.
///
/// `progress` gets one line per step, `serving` gets the address once the
/// port is open, and the site stops when `stop` resolves or the idle limit
/// passes.
pub fn start(
    options: &Options,
    ask: &dyn Ask,
    progress: &mut dyn FnMut(&str),
    serving: &mut dyn FnMut(&str),
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<Stopped, String> {
    let repo = Repo::locate(options.repo.as_deref())?;
    progress(&format!("Serving from {}", repo.root.display()));

    if crate::firewall::exists() {
        let question = Question {
            action: "Remove a firewall rule left over from an earlier run".to_owned(),
            why: "The site stopped without removing it last time, probably because it crashed."
                .to_owned(),
            gives: "Your firewall back as it was. Windows will ask for administrator rights."
                .to_owned(),
        };
        if ask.ask(&question) {
            crate::firewall::remove()?;
        }
    }

    let gate = Gate::new(&repo.root, &System)?;
    let passed = gate.run(ask, progress)?;
    progress(&match passed.past_tag {
        0 => format!("Release {} checked at {}", passed.tag, passed.head),
        n => format!(
            "Release {} checked; serving {} with {n} signed commits after it",
            passed.tag, passed.head
        ),
    });

    // The copy lives until this function returns, after the server stops.
    let copy = gate.snapshot(&passed.commit, progress)?;
    drop(gate);
    let release = Repo::at(copy.path())?;

    let https = options.mode == Mode::Vps;
    let header_text = std::fs::read_to_string(release.headers_file())
        .map_err(|e| format!("cannot read the header file: {e}"))?;
    let headers = crate::headers::parse(&header_text, https)?;

    let tls = if https {
        let cert = options
            .cert
            .as_deref()
            .ok_or("VPS mode needs --cert, the origin certificate")?;
        let key = options
            .key
            .as_deref()
            .ok_or("VPS mode needs --key, the origin certificate's private key")?;
        Some(crate::tls::config(cert, key)?)
    } else {
        None
    };

    let shared = options.lan || https;
    let rule = if options.lan && !https {
        Some(crate::firewall::Rule::open(options.port, ask)?)
    } else {
        None
    };

    let caching = if https {
        Caching::Release
    } else {
        Caching::None
    };
    let site = Arc::new(Site::new(
        release.site(),
        headers,
        caching,
        Arc::new(Activity::new()),
    ));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start the async runtime: {e}"))?;

    let result = runtime.block_on(async {
        let address = bind_address(options.port, shared);
        let tcp = tokio::net::TcpListener::bind(address)
            .await
            .map_err(|e| format!("cannot listen on port {}: {e}", options.port))?;
        let url = options.url();
        serving(&url);
        if options.lan && !https {
            progress(&format!(
                "Other devices on your network can use this computer's address on port {}",
                options.port
            ));
        }
        if options.open_browser && options.mode == Mode::Local {
            open_in_browser(&url);
        }
        let stopped = match tls {
            Some(config) => {
                let listener =
                    crate::tls::TlsListener::new(tcp, config).map_err(|e| e.to_string())?;
                serve(listener, site, options.idle, stop).await
            }
            None => serve(tcp, site, options.idle, stop).await,
        };
        stopped.map_err(|e| format!("the server stopped with an error: {e}"))
    });

    if let Some(rule) = rule {
        progress("Removing the firewall rule");
        rule.close()?;
    }
    result
}

/// Resolves when you ask the program to stop: Ctrl+C anywhere, closing the
/// console window, logging off or shutting down on Windows, and the signal
/// systemd sends to stop a service on Linux. Each of these goes through the
/// same tidy stop, which removes the firewall rule.
pub async fn stop_signal() {
    #[cfg(windows)]
    {
        use tokio::signal::windows;
        let (Ok(mut close), Ok(mut logoff), Ok(mut shutdown)) = (
            windows::ctrl_close(),
            windows::ctrl_logoff(),
            windows::ctrl_shutdown(),
        ) else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = close.recv() => {}
            _ = logoff.recv() => {}
            _ = shutdown.recv() => {}
        }
    }
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let Ok(mut terminate) = signal(SignalKind::terminate()) else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Open the address in the default browser. Failure only means you open it
/// yourself, so it is not reported as an error.
pub fn open_in_browser(url: &str) {
    #[cfg(windows)]
    let program = crate::programs::windows_folder().join("explorer.exe");
    #[cfg(target_os = "macos")]
    let program = std::path::PathBuf::from("/usr/bin/open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let Some(program) = crate::programs::find("xdg-open") else {
        return;
    };
    let mut command = std::process::Command::new(program);
    command
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let _ = command.spawn();
}

/// What to say when the site stops.
pub fn stopped_message(stopped: Stopped, idle: Option<Duration>) -> String {
    match (stopped, idle) {
        (Stopped::Idle, Some(limit)) => format!(
            "Stopped after {} hours with no visits",
            limit.as_secs() / 3600
        ),
        _ => "Stopped".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses_use_plain_http_on_this_computer() {
        let options = Options::from_settings(&crate::settings::Settings::default());
        assert_eq!(options.url(), "http://127.0.0.1:8720/");
        assert_eq!(options.mode, Mode::Local);
    }

    #[test]
    fn the_idle_message_names_the_hours() {
        let four = Some(Duration::from_hours(4));
        assert_eq!(
            stopped_message(Stopped::Idle, four),
            "Stopped after 4 hours with no visits"
        );
        assert_eq!(stopped_message(Stopped::Asked, four), "Stopped");
    }
}
