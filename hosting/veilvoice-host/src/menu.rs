// SPDX-License-Identifier: GPL-3.0-or-later
//! The interactive menu, shown when the program runs in a terminal with no
//! arguments.
//!
//! It draws the icon and banner, lists the settings with their current
//! values, and takes one number at a time. Changes are saved as they are
//! made. Starting the site runs the same steps as `veilvoice-host start`, and
//! Ctrl+C while it is serving brings you back here.

use crate::art;
use crate::ask::Terminal;
use crate::palette::{self, Palette};
use crate::run::{self, Options};
use crate::settings::{MAX_IDLE_HOURS, MIN_PORT, Settings};
use std::fmt::Write as _;
use std::io::{BufRead, Write};

/// One menu choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Start,
    Port,
    Share,
    Idle,
    Browser,
    Colours,
    Window,
    Quit,
}

/// Read a typed choice.
pub fn parse_choice(text: &str) -> Option<Choice> {
    Some(match text.trim().to_ascii_lowercase().as_str() {
        "1" | "s" | "start" => Choice::Start,
        "2" | "port" => Choice::Port,
        "3" | "share" => Choice::Share,
        "4" | "idle" => Choice::Idle,
        "5" | "browser" => Choice::Browser,
        "6" | "colours" | "colors" => Choice::Colours,
        "7" | "w" | "window" => Choice::Window,
        "q" | "quit" | "exit" => Choice::Quit,
        _ => return None,
    })
}

/// A typed port, if it is one the menu accepts.
pub fn parse_port(text: &str) -> Option<u16> {
    text.trim().parse().ok().filter(|p| *p >= MIN_PORT)
}

/// Typed idle hours: 0 for never, up to a week.
pub fn parse_idle(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|h| *h <= MAX_IDLE_HOURS)
}

/// The menu text for the current settings.
pub fn render(settings: &Settings, palette: &Palette) -> String {
    let on_off = |b: bool| if b { "on" } else { "off" };
    let idle = match settings.idle_hours {
        0 => "never".to_owned(),
        1 => "after 1 hour".to_owned(),
        n => format!("after {n} hours"),
    };
    let rows = [
        (
            "1",
            "Start the site",
            format!("http://127.0.0.1:{}/", settings.port),
        ),
        ("2", "Port", settings.port.to_string()),
        ("3", "Share on my network", on_off(settings.lan).to_owned()),
        ("4", "Turn off when idle", idle),
        (
            "5",
            "Open in my browser",
            on_off(settings.open_browser).to_owned(),
        ),
        ("6", "Colours", palette.name.clone()),
        ("7", "Open the window", String::new()),
        ("q", "Quit", String::new()),
    ];
    let mut out = String::new();
    for (key, label, value) in rows {
        let _ = writeln!(out, "  {key}  {label:<22} {value}");
    }
    out
}

/// Run the menu until you quit.
pub fn run() -> Result<(), String> {
    let mut settings = Settings::load();
    let (palettes, problems) = palette::all(crate::settings::palette_folder().as_deref());
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for problem in &problems {
        let _ = writeln!(out, "Skipped a palette file: {problem}");
    }
    loop {
        let current = palette::pick(&palettes, &settings.theme);
        let colour = art::use_colour().then_some(current);
        let _ = write!(
            out,
            "\n{}\n{}\nChoose: ",
            art::render(colour),
            render(&settings, current)
        );
        let _ = out.flush();
        let Some(line) = read_line(&stdin) else {
            return Ok(());
        };
        let Some(choice) = parse_choice(&line) else {
            let _ = writeln!(out, "Type a number from the list, or q to quit.");
            continue;
        };
        match choice {
            Choice::Quit => return Ok(()),
            Choice::Start => start(&settings),
            Choice::Port => {
                let _ = write!(out, "Port ({MIN_PORT} to 65535): ");
                let _ = out.flush();
                match read_line(&stdin).as_deref().and_then(parse_port) {
                    Some(port) => settings.port = port,
                    None => {
                        let _ = writeln!(out, "Kept {}.", settings.port);
                    }
                }
            }
            Choice::Share => settings.lan = !settings.lan,
            Choice::Idle => {
                let _ = write!(
                    out,
                    "Hours without a visit before it turns off (0 for never, up to {MAX_IDLE_HOURS}): "
                );
                let _ = out.flush();
                if let Some(hours) = read_line(&stdin).as_deref().and_then(parse_idle) {
                    settings.idle_hours = hours;
                }
            }
            Choice::Browser => settings.open_browser = !settings.open_browser,
            Choice::Colours => {
                for (number, p) in palettes.iter().enumerate() {
                    let _ = writeln!(out, "  {:>2}  {}", number + 1, p.name);
                }
                let _ = write!(out, "Colours: ");
                let _ = out.flush();
                let picked = read_line(&stdin)
                    .and_then(|l| l.trim().parse::<usize>().ok())
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| palettes.get(i));
                if let Some(p) = picked {
                    settings.theme.clone_from(&p.id);
                }
            }
            Choice::Window => {
                if let Err(e) = crate::gui::run() {
                    let _ = writeln!(out, "The window could not open: {e}");
                }
                settings = Settings::load();
            }
        }
        if let Err(e) = settings.save() {
            let _ = writeln!(out, "Could not save the settings: {e}");
        }
    }
}

fn read_line(stdin: &std::io::Stdin) -> Option<String> {
    let mut line = String::new();
    match stdin.lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line),
    }
}

/// Start the site from the menu and wait for Ctrl+C or the idle limit.
fn start(settings: &Settings) {
    let options = Options::from_settings(settings);
    let stop = run::stop_signal();
    let result = run::start(
        &options,
        &Terminal,
        &mut |line| println!("  {line}"),
        &mut |url| println!("\nServing at {url}  (Ctrl+C stops it)"),
        stop,
    );
    match result {
        Ok(stopped) => println!("{}", run::stopped_message(stopped, options.idle)),
        Err(e) => println!("Did not start: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_accept_numbers_and_words() {
        assert_eq!(parse_choice(" 1\n"), Some(Choice::Start));
        assert_eq!(parse_choice("Q"), Some(Choice::Quit));
        assert_eq!(parse_choice("colours"), Some(Choice::Colours));
        assert_eq!(parse_choice("9"), None);
    }

    #[test]
    fn ports_below_1024_and_nonsense_are_refused() {
        assert_eq!(parse_port("8080\n"), Some(8080));
        assert_eq!(parse_port("80"), None);
        assert_eq!(parse_port("70000"), None);
        assert_eq!(parse_port("http"), None);
    }

    #[test]
    fn idle_hours_allow_never_and_cap_at_a_week() {
        assert_eq!(parse_idle("0"), Some(0));
        assert_eq!(parse_idle("168"), Some(168));
        assert_eq!(parse_idle("169"), None);
    }

    #[test]
    fn the_menu_shows_the_current_values() {
        let palettes = palette::built_in();
        let text = render(&Settings::default(), &palettes[0]);
        assert!(text.contains("http://127.0.0.1:8720/"));
        assert!(text.contains("after 4 hours"));
        assert!(text.contains("Dusk"));
        assert!(text.is_ascii());
    }
}
