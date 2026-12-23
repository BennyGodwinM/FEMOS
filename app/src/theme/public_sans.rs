//! Public Sans 2.001 (SIL Open Font License 1.1), built into the program.
//! The file, its licence and its origin: `assets/fonts/public-sans/` and
//! `docs/DESIGN.md`.

use super::Cuts;
use eframe::egui::{epaint::text::VariationCoords, FontData, FontTweak};

/// One variable font for every weight. Its default instance is 100 (Thin), so
/// each cut sets the `wght` axis.
static UPRIGHT: &[u8] = include_bytes!("../../../assets/fonts/public-sans/PublicSans[wght].ttf");

fn weight(wght: f32) -> Option<FontData> {
    let axis = u32::from_be_bytes(*b"wght");
    Some(FontData::from_static(UPRIGHT).tweak(FontTweak {
        coords: VariationCoords::new([(axis, wght)]),
        ..FontTweak::default()
    }))
}

pub(super) fn cuts() -> Cuts {
    Cuts {
        regular: weight(400.0),
        medium: weight(500.0),
        semibold: weight(600.0),
        bold: weight(700.0),
    }
}

#[cfg(test)]
mod tests {
    use crate::theme::{load_fonts, FontChoice, BOLD, ICONS, MEDIUM, SEMIBOLD};
    use eframe::egui::{self, FontFamily, FontId};
    use std::collections::BTreeMap;
    use std::path::Path;

    /// Non-ASCII characters in the string and character literals of a source
    /// file, `\u{..}` escapes included, comments left out.
    fn literal_chars(src: &str, mut found: impl FnMut(char)) {
        let s: Vec<char> = src.chars().collect();
        let at = |i: usize| s.get(i).copied().unwrap_or('\0');
        let mut i = 0;
        while i < s.len() {
            if at(i) == '/' && at(i + 1) == '/' {
                while i < s.len() && at(i) != '\n' {
                    i += 1;
                }
            } else if at(i) == 'r' && (at(i + 1) == '"' || at(i + 1) == '#') {
                let mut j = i + 1;
                while at(j) == '#' {
                    j += 1;
                }
                let hashes = j - i - 1;
                if at(j) == '"' {
                    j += 1;
                    while j < s.len() && !(at(j) == '"' && (1..=hashes).all(|k| at(j + k) == '#')) {
                        if !at(j).is_ascii() {
                            found(at(j));
                        }
                        j += 1;
                    }
                    j += hashes;
                }
                i = j + 1;
            } else if at(i) == '"' || (at(i) == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'')) {
                let quote = at(i);
                i += 1;
                while i < s.len() && at(i) != quote {
                    if at(i) == '\\' {
                        if at(i + 1) == 'u' && at(i + 2) == '{' {
                            let hex: String =
                                s[i + 3..].iter().take_while(|c| **c != '}').collect();
                            let c = u32::from_str_radix(&hex.replace('_', ""), 16)
                                .ok()
                                .and_then(char::from_u32);
                            if let Some(c) = c.filter(|c| !c.is_ascii()) {
                                found(c);
                            }
                        }
                        i += 2;
                    } else {
                        if !at(i).is_ascii() {
                            found(at(i));
                        }
                        i += 1;
                    }
                }
                i += 1;
            } else {
                i += 1;
            }
        }
    }

    fn walk(dir: &Path, out: &mut BTreeMap<char, String>) {
        for entry in std::fs::read_dir(dir).expect("source folder") {
            let path = entry.expect("source entry").path();
            if path.is_dir() {
                walk(&path, out);
                continue;
            }
            // Test sources hold odd characters on purpose and are never drawn.
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !name.ends_with(".rs") || name.ends_with("tests.rs") || name == "public_sans.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&path).expect("source file");
            let src = src.split("#[cfg(test)]\nmod tests {").next().unwrap_or("");
            literal_chars(src, |c| {
                out.entry(c).or_insert_with(|| name.to_string());
            });
        }
    }

    #[test]
    fn literals_are_read_and_comments_are_not() {
        let mut found = String::new();
        literal_chars(
            "// é \"é\"\nlet a = \"σ \\u{3c4}\"; let b = '°'; let c = r#\"± \"x\"\"#; fn f<'a>() {}",
            |c| found.push(c),
        );
        assert_eq!(found, "στ°±");
    }

    /// A context with the default fonts in force.
    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        load_fonts(&ctx, FontChoice::PublicSans);
        // Fonts take effect at the start of a pass. Nothing is uploaded here,
        // so the font texture is discarded on purpose.
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        ctx
    }

    /// A weight that did not take would leave every family at Thin: heavier
    /// cuts of Public Sans are wider.
    #[test]
    fn each_family_has_its_own_weight() {
        let ctx = context();
        let widths: Vec<f32> = [
            FontFamily::Proportional,
            FontFamily::Name(MEDIUM.into()),
            FontFamily::Name(SEMIBOLD.into()),
            FontFamily::Name(BOLD.into()),
        ]
        .into_iter()
        .map(|family| {
            let font = FontId::new(100.0, family);
            ctx.fonts_mut(|f| f.glyph_width(&font, 'n'))
        })
        .collect();
        assert!(widths.windows(2).all(|w| w[0] < w[1]), "{widths:?}");
    }

    #[test]
    fn every_character_of_the_ui_has_a_glyph() {
        let mut chars = BTreeMap::new();
        walk(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut chars,
        );
        for c in "στε°±×≤µ²".chars() {
            chars.entry(c).or_insert_with(|| "required".into());
        }
        let ctx = context();
        let text = FontId::new(12.0, FontFamily::Proportional);
        let medium = FontId::new(12.0, FontFamily::Name(MEDIUM.into()));
        let icons = FontId::new(12.0, FontFamily::Name(ICONS.into()));
        let missing: Vec<String> = ctx.fonts_mut(|f| {
            chars
                .iter()
                .filter(|(&c, _)| {
                    if ('\u{e000}'..='\u{f8ff}').contains(&c) {
                        !f.has_glyph(&icons, c)
                    } else {
                        !(f.has_glyph(&text, c) && f.has_glyph(&medium, c))
                    }
                })
                .map(|(c, file)| format!("U+{:04X} {c} ({file})", u32::from(*c)))
                .collect()
        });
        assert!(missing.is_empty(), "no glyph for: {missing:?}");
    }
}
