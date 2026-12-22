// SPDX-License-Identifier: GPL-3.0-or-later
//! Colour schemes, the same set and the same file format as VeilVoice.
//!
//! The twenty schemes in `palettes/` are built in, and Dusk is the default,
//! as it is everywhere else in the project. A `.palette` file is `key = value`
//! lines: an `id`, a `name`, whether it is `light`, and twelve colours. You
//! can add your own by dropping a file into the `palettes` folder beside the
//! settings file, exactly as in VeilVoice.
//!
//! A palette file is untrusted input. It is refused, with the reason, if a
//! colour is missing or malformed, or if its text would be hard to read: body
//! text needs a contrast of 4.5 to 1 against the background, as WCAG 2.1 AA
//! sets out. The tests check every built-in scheme passes and matches the
//! website's `drafts/redesign/palettes.json`.

use std::path::Path;

/// Every colour a palette has to define, in the order they are reported.
pub const REQUIRED: [&str; 12] = [
    "bg", "bg-soft", "bg-inset", "border", "fg", "muted", "accent", "accent-2", "cyan", "ok",
    "warn", "err",
];

/// The scheme used when none is chosen.
pub const DEFAULT: &str = "dusk";

/// The most palette files read from a folder, and the largest file read.
pub const MAX_PALETTES: usize = 40;
pub const MAX_BYTES: u64 = 16 * 1024;

/// One colour, as red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Read `#rrggbb`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Self(byte(0)?, byte(2)?, byte(4)?))
    }

    /// Relative luminance, as WCAG 2.1 defines it.
    fn luminance(self) -> f64 {
        fn channel(value: u8) -> f64 {
            let v = f64::from(value) / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// The colour for egui.
    pub fn colour(self) -> egui::Color32 {
        egui::Color32::from_rgb(self.0, self.1, self.2)
    }
}

/// The WCAG contrast ratio between two colours, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (a.luminance(), b.luminance());
    let (lighter, darker) = if x > y { (x, y) } else { (y, x) };
    (lighter + 0.05) / (darker + 0.05)
}

/// One colour scheme.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub id: String,
    pub name: String,
    pub light: bool,
    colours: [Rgb; 12],
}

impl Palette {
    /// A colour by its token, such as `accent`.
    pub fn get(&self, token: &str) -> Rgb {
        let index = REQUIRED.iter().position(|t| *t == token).unwrap_or(4);
        self.colours[index]
    }

    /// Read a palette file, refusing anything incomplete or unreadable.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut id = None;
        let mut name = None;
        let mut light = None;
        let mut colours: [Option<Rgb>; 12] = [None; 12];
        for (number, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .map(|(k, v)| (k.trim(), v.trim()))
                .ok_or_else(|| format!("line {}: expected key = value", number + 1))?;
            match key {
                "id" => id = Some(value.to_owned()),
                "name" => name = Some(value.to_owned()),
                "light" => {
                    light = Some(match value {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(format!(
                                "line {}: light must be true or false",
                                number + 1
                            ));
                        }
                    });
                }
                _ => {
                    let index = REQUIRED
                        .iter()
                        .position(|t| *t == key)
                        .ok_or_else(|| format!("line {}: unknown key {key:?}", number + 1))?;
                    colours[index] = Some(Rgb::parse(value).ok_or_else(|| {
                        format!("line {}: {key} is not a #rrggbb colour", number + 1)
                    })?);
                }
            }
        }
        let id = id
            .filter(|i| {
                !i.is_empty()
                    && i.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            .ok_or("the id is missing or not lower-case letters, digits and hyphens")?;
        let name = name
            .filter(|n| !n.is_empty())
            .ok_or("the name is missing")?;
        let light = light.ok_or("light is missing")?;
        let mut filled = [Rgb(0, 0, 0); 12];
        for (index, colour) in colours.iter().enumerate() {
            filled[index] =
                colour.ok_or_else(|| format!("the colour {} is missing", REQUIRED[index]))?;
        }
        let palette = Self {
            id,
            name,
            light,
            colours: filled,
        };
        let problems = palette.contrast_problems();
        if problems.is_empty() {
            Ok(palette)
        } else {
            Err(problems.join("; "))
        }
    }

    /// One message per colour pair too close to read.
    pub fn contrast_problems(&self) -> Vec<String> {
        const PAIRS: [(&str, &str, f64); 5] = [
            ("fg", "bg", 4.5),
            ("fg", "bg-soft", 4.5),
            ("muted", "bg", 3.0),
            ("accent", "bg", 3.0),
            ("err", "bg", 3.0),
        ];
        PAIRS
            .iter()
            .filter_map(|(a, b, needed)| {
                let ratio = contrast(self.get(a), self.get(b));
                (ratio < *needed)
                    .then(|| format!("{a} on {b} is {ratio:.1}:1 and needs {needed}:1"))
            })
            .collect()
    }

    /// The colour as a 24-bit terminal escape for text.
    pub fn ansi(&self, token: &str) -> String {
        let Rgb(r, g, b) = self.get(token);
        format!("\x1b[38;2;{r};{g};{b}m")
    }
}

/// The built-in schemes, in the order the picker shows them.
pub const BUILT_IN: [&str; 20] = [
    include_str!("../palettes/dusk.palette"),
    include_str!("../palettes/dusk-amber.palette"),
    include_str!("../palettes/dusk-violet.palette"),
    include_str!("../palettes/dusk-teal.palette"),
    include_str!("../palettes/tokyo-night.palette"),
    include_str!("../palettes/tokyo-night-storm.palette"),
    include_str!("../palettes/tokyo-night-light.palette"),
    include_str!("../palettes/veil.palette"),
    include_str!("../palettes/ink.palette"),
    include_str!("../palettes/ink-amber.palette"),
    include_str!("../palettes/mist.palette"),
    include_str!("../palettes/ember.palette"),
    include_str!("../palettes/catppuccin.palette"),
    include_str!("../palettes/dracula.palette"),
    include_str!("../palettes/everforest.palette"),
    include_str!("../palettes/gruvbox.palette"),
    include_str!("../palettes/nord.palette"),
    include_str!("../palettes/rose-pine.palette"),
    include_str!("../palettes/solarized.palette"),
    include_str!("../palettes/paper.palette"),
];

/// Every built-in scheme. A broken built-in is a bug the tests catch, so it
/// is skipped here rather than stopping the program.
pub fn built_in() -> Vec<Palette> {
    BUILT_IN
        .iter()
        .filter_map(|text| Palette::parse(text).ok())
        .collect()
}

/// The built-ins followed by any valid files from `folder`. Files that fail
/// are returned as messages, so the picker can say why one is missing.
pub fn all(folder: Option<&Path>) -> (Vec<Palette>, Vec<String>) {
    let mut palettes = built_in();
    let mut problems = Vec::new();
    let Some(entries) = folder.and_then(|f| std::fs::read_dir(f).ok()) else {
        return (palettes, problems);
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "palette"))
        .collect();
    paths.sort();
    for path in paths.into_iter().take(MAX_PALETTES) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let read = std::fs::metadata(&path)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > MAX_BYTES {
                    Err("larger than 16 KiB".into())
                } else {
                    Ok(())
                }
            })
            .and_then(|()| std::fs::read_to_string(&path).map_err(|e| e.to_string()))
            .and_then(|text| Palette::parse(&text));
        match read {
            Ok(palette) if palettes.iter().any(|p| p.id == palette.id) => {
                problems.push(format!("{name}: the id {} is already taken", palette.id));
            }
            Ok(palette) => palettes.push(palette),
            Err(why) => problems.push(format!("{name}: {why}")),
        }
    }
    (palettes, problems)
}

/// The scheme with this id, or Dusk.
pub fn pick<'a>(palettes: &'a [Palette], id: &str) -> &'a Palette {
    palettes
        .iter()
        .find(|p| p.id == id)
        .or_else(|| palettes.iter().find(|p| p.id == DEFAULT))
        .unwrap_or(&palettes[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_scheme_parses_and_is_readable() {
        for text in BUILT_IN {
            let first = text.lines().next().unwrap_or_default();
            Palette::parse(text).unwrap_or_else(|e| panic!("{first}: {e}"));
        }
        assert_eq!(built_in().len(), BUILT_IN.len());
    }

    #[test]
    fn dusk_is_the_default_and_comes_first() {
        let palettes = built_in();
        assert_eq!(palettes[0].id, DEFAULT);
        assert_eq!(pick(&palettes, "no-such-theme").id, DEFAULT);
        assert_eq!(palettes[0].get("accent"), Rgb(0x7a, 0xa2, 0xf7));
    }

    #[test]
    fn ids_are_unique() {
        let palettes = built_in();
        for (i, p) in palettes.iter().enumerate() {
            assert!(
                !palettes[..i].iter().any(|q| q.id == p.id),
                "{} twice",
                p.id
            );
        }
    }

    #[test]
    fn the_built_ins_match_the_website_palettes() {
        let json = include_str!("../../../drafts/redesign/palettes.json");
        for palette in built_in() {
            let start = json
                .find(&format!("\"{}\": {{", palette.id))
                .unwrap_or_else(|| panic!("{} missing from palettes.json", palette.id));
            let block = &json[start..];
            let block = &block[..block.find('}').unwrap()];
            for token in REQUIRED {
                let Rgb(r, g, b) = palette.get(token);
                let expected = format!("\"{token}\": \"#{r:02x}{g:02x}{b:02x}\"");
                assert!(
                    block.contains(&expected),
                    "{}: {token} differs from palettes.json",
                    palette.id
                );
            }
            assert!(
                block.contains(&format!("\"light\": {}", palette.light)),
                "{}: light differs",
                palette.id
            );
        }
    }

    #[test]
    fn a_missing_colour_is_named() {
        let text = BUILT_IN[0].replace("err = #f7768e", "");
        assert!(
            Palette::parse(&text)
                .unwrap_err()
                .contains("err is missing")
        );
    }

    #[test]
    fn unreadable_text_is_refused_with_the_ratio() {
        let text = BUILT_IN[0].replace("fg = #d8dcf0", "fg = #202024");
        let err = Palette::parse(&text).unwrap_err();
        assert!(err.contains("fg on bg is"), "{err}");
    }

    #[test]
    fn bad_colours_and_unknown_keys_are_refused() {
        assert!(Palette::parse(&BUILT_IN[0].replace("#7aa2f7", "blue")).is_err());
        assert!(Palette::parse(&format!("{}\nsparkle = #ffffff\n", BUILT_IN[0])).is_err());
    }
}
