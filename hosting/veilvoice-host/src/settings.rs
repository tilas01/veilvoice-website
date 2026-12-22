// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices the menu and the window remember between runs.
//!
//! Stored as `key = value` lines, like the palette files, in a `settings`
//! file in the program's own folder: `%APPDATA%\veilvoice-host` on Windows,
//! `$XDG_CONFIG_HOME/veilvoice-host` or `~/.config/veilvoice-host` elsewhere.
//! It holds only a port, a few switches and a theme name, nothing secret.
//! Unknown or broken lines are ignored and the default is used, so an old or
//! hand-edited file never stops the program starting.

use std::path::PathBuf;

/// The program's own settings folder, if one can be worked out.
pub fn folder() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("veilvoice-host"))
}

/// Where user palettes go.
pub fn palette_folder() -> Option<PathBuf> {
    folder().map(|f| f.join("palettes"))
}

/// What is remembered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub port: u16,
    /// Share the site with other devices on your network.
    pub lan: bool,
    /// Hours without a visit before the site turns itself off. 0 is never.
    pub idle_hours: u32,
    /// Open the site in your browser when it starts.
    pub open_browser: bool,
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: crate::LOCAL_PORT,
            lan: false,
            idle_hours: crate::IDLE_HOURS,
            open_browser: true,
            theme: crate::palette::DEFAULT.to_owned(),
        }
    }
}

/// The lowest port offered. Ports below 1024 need administrator rights.
pub const MIN_PORT: u16 = 1024;

/// The longest idle limit, about a week.
pub const MAX_IDLE_HOURS: u32 = 168;

impl Settings {
    /// Read settings text, keeping the default for anything missing or wrong.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "port" => {
                    if let Some(port) = value.parse().ok().filter(|p| *p >= MIN_PORT) {
                        settings.port = port;
                    }
                }
                "lan" => settings.lan = value == "true",
                "idle-hours" => {
                    if let Some(hours) = value.parse().ok().filter(|h| *h <= MAX_IDLE_HOURS) {
                        settings.idle_hours = hours;
                    }
                }
                "open-browser" => settings.open_browser = value != "false",
                "theme"
                    if !value.is_empty()
                        && value.len() <= 64
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') =>
                {
                    value.clone_into(&mut settings.theme);
                }
                _ => {}
            }
        }
        settings
    }

    /// The settings as file text.
    pub fn render(&self) -> String {
        format!(
            "port = {}\nlan = {}\nidle-hours = {}\nopen-browser = {}\ntheme = {}\n",
            self.port, self.lan, self.idle_hours, self.open_browser, self.theme
        )
    }

    /// Load from the settings folder, or the defaults.
    pub fn load() -> Self {
        folder()
            .map(|f| f.join("settings"))
            .and_then(|path| {
                let size = std::fs::metadata(&path).ok()?.len();
                (size <= 16 * 1024)
                    .then(|| std::fs::read_to_string(path).ok())
                    .flatten()
            })
            .map_or_else(Self::default, |text| Self::parse(&text))
    }

    /// Save to the settings folder.
    pub fn save(&self) -> Result<(), String> {
        let folder = folder().ok_or("no settings folder on this system")?;
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
        let path = folder.join("settings");
        std::fs::write(&path, self.render())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// The idle limit, if there is one.
    pub fn idle_limit(&self) -> Option<std::time::Duration> {
        (self.idle_hours > 0).then(|| std::time::Duration::from_hours(u64::from(self.idle_hours)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_local_with_a_four_hour_idle_limit() {
        let settings = Settings::default();
        assert_eq!(settings.port, 8720);
        assert!(!settings.lan);
        assert_eq!(
            settings.idle_limit(),
            Some(std::time::Duration::from_hours(4))
        );
        assert_eq!(settings.theme, "dusk");
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings {
            port: 9000,
            lan: true,
            idle_hours: 0,
            open_browser: false,
            theme: "gruvbox".into(),
        };
        assert_eq!(Settings::parse(&settings.render()), settings);
        assert_eq!(settings.idle_limit(), None);
    }

    #[test]
    fn bad_values_fall_back_to_the_defaults() {
        let parsed = Settings::parse(
            "port = 80\nidle-hours = 9999\ntheme = ../../evil\nnonsense\nlan = maybe\n",
        );
        assert_eq!(parsed, Settings::default());
    }
}
