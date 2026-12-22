// SPDX-License-Identifier: GPL-3.0-or-later
//! The website's icon and banner, drawn in plain ASCII for the terminal.
//!
//! The icon is the VeilVoice eye with its blue iris, and the banner spells
//! veilvoice.dev in a small block font. Both are plain ASCII so they show the
//! same in any terminal and font. Colour is added only when the output is a
//! terminal and `NO_COLOR` is not set, using the chosen palette: the outline
//! in the text colour, the iris and lettering in the accent.

use crate::palette::Palette;
use std::fmt::Write as _;

/// The eye. `@` marks the iris, which is drawn in the accent colour.
pub const ICON: [&str; 9] = [
    "         .-~~~~~~~~~-.         ",
    "      .-'     ___     '-.      ",
    "    .'     .-'   '-.     '.    ",
    "   /      /  .-@-.  \\      \\   ",
    "  |      |  ( @@@ )  |      |  ",
    "   \\      \\  '-@-'  /      /   ",
    "    '.     '-.___.-'     .'    ",
    "      '-.             .-'      ",
    "         '-~~~~~~~~~-'         ",
];

/// Five rows per letter, the same width within each letter.
fn glyph(letter: char) -> [&'static str; 5] {
    match letter {
        'v' => ["      ", "#   # ", "#   # ", " # #  ", "  #   "],
        'e' => ["      ", " ###  ", "##### ", "#     ", " #### "],
        'i' => ["# ", "  ", "# ", "# ", "# "],
        'l' => ["# ", "# ", "# ", "# ", "# "],
        'o' => ["      ", " ###  ", "#   # ", "#   # ", " ###  "],
        'c' => ["     ", " ### ", "#    ", "#    ", " ### "],
        'd' => ["    # ", "    # ", " #### ", "#   # ", " #### "],
        '.' => ["  ", "  ", "  ", "  ", "# "],
        _ => ["  "; 5],
    }
}

/// `text` in the block font, as five lines.
pub fn banner(text: &str) -> [String; 5] {
    let mut rows: [String; 5] = Default::default();
    for letter in text.chars() {
        for (row, part) in rows.iter_mut().zip(glyph(letter)) {
            row.push_str(part);
        }
    }
    rows.map(|r| r.trim_end().to_owned())
}

/// The icon and banner together, with colour when `palette` is given.
pub fn render(palette: Option<&Palette>) -> String {
    let (text, accent, muted, reset) = match palette {
        Some(p) => (
            p.ansi("fg"),
            p.ansi("accent"),
            p.ansi("muted"),
            "\x1b[0m".to_owned(),
        ),
        None => Default::default(),
    };
    let mut out = String::new();
    for line in ICON {
        out.push_str(&text);
        for ch in line.chars() {
            if ch == '@' {
                out.push_str(&accent);
                out.push('@');
                out.push_str(&text);
            } else {
                out.push(ch);
            }
        }
        out.push_str(&reset);
        out.push('\n');
    }
    out.push('\n');
    for row in banner("veilvoice.dev") {
        let _ = writeln!(out, "  {accent}{row}{reset}");
    }
    let _ = writeln!(
        out,
        "\n  {muted}veilvoice-host {} serves the website from this computer{reset}",
        crate::VERSION
    );
    out
}

/// Whether to colour the output: a terminal, and `NO_COLOR` unset.
pub fn use_colour() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_plain_ascii_and_square_edged() {
        let width = ICON[0].len();
        for line in ICON {
            assert!(line.is_ascii(), "{line:?}");
            assert_eq!(line.len(), width, "{line:?}");
        }
    }

    #[test]
    fn every_letter_of_the_banner_has_even_rows() {
        for letter in "veilvoice.dev".chars() {
            let rows = glyph(letter);
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{letter}");
        }
    }

    #[test]
    fn the_banner_fits_an_eighty_column_terminal() {
        for row in banner("veilvoice.dev") {
            assert!(row.len() <= 78, "{} columns", row.len());
            assert!(row.is_ascii());
        }
    }

    #[test]
    fn without_a_palette_there_are_no_escape_codes() {
        assert!(!render(None).contains('\x1b'));
        let palettes = crate::palette::built_in();
        assert!(render(Some(&palettes[0])).contains("\x1b[38;2;"));
    }
}
