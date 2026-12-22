// SPDX-License-Identifier: GPL-3.0-or-later
//! Which file and folder names are safe on every system.
//!
//! Windows reads some names in ways that differ from what they look like:
//! `CON` and `COM1` are devices, `a.html:hidden` is a second stream inside
//! `a.html`, and a trailing dot or space is dropped, so `x.html.` opens
//! `x.html`. A name that could mean something else on any system is refused,
//! both when the release is copied out of git and when a visitor asks for a
//! path.

/// Names Windows keeps for devices, with or without an extension.
const DEVICES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Whether one path segment means the same file on every system.
pub fn portable(segment: &str) -> bool {
    if segment.is_empty() || segment == "." || segment == ".." {
        return false;
    }
    if segment.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return false;
    }
    if segment.ends_with('.') || segment.ends_with(' ') {
        return false;
    }
    let stem = segment.split('.').next().unwrap_or(segment);
    !DEVICES
        .iter()
        .any(|d| d.eq_ignore_ascii_case(stem.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_are_portable() {
        for name in [
            "index.html",
            ".well-known",
            "veilvoice-signing-key.asc",
            "a b.png",
            "console.html",
        ] {
            assert!(portable(name), "{name}");
        }
    }

    #[test]
    fn names_windows_reads_differently_are_refused() {
        for name in [
            "",
            ".",
            "..",
            "CON",
            "con.html",
            "Com1",
            "lpt9.txt",
            "aux .txt",
            "a.html:x",
            "a.html::$DATA",
            "x.html.",
            "x.html ",
            "a\\b",
            "a/b",
            "a*b",
            "a?b",
            "a\u{0}b",
        ] {
            assert!(!portable(name), "{name:?}");
        }
    }
}
