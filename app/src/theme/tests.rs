use super::tokens::{contrast, readable, srgb, Appearance, Neutral, Primary, BRAND, S400, S500};
use super::{Overrides, Palette};

#[test]
fn oklch_conversion_matches_tailwind() {
    // Tailwind's published sRGB equivalents of white-ish and black-ish steps.
    let slate = Neutral::Slate.scale();
    assert_eq!(srgb(slate[S500]), [98, 116, 142]);
    assert_eq!(srgb([1.0, 0.0, 0.0]), [255, 255, 255]);
}

#[test]
fn the_default_accent_is_the_owners_blue() {
    let scale = Primary::Stressfield.scale();
    let got = srgb(scale[S400]);
    for (a, b) in got.iter().zip(BRAND) {
        assert!(a.abs_diff(b) <= 1, "{got:?}");
    }
    assert_eq!(Palette::dark().accent, got);
}

/// WCAG AA: 4.5 for text, 3 for the outline that shows a control has focus or
/// is checked.
#[test]
fn every_choice_reads_at_aa() {
    let mut failures = Vec::new();
    let mut lowest = [f32::MAX; 2];
    for &primary in Primary::ALL {
        for &neutral in Neutral::ALL {
            for dark in [true, false] {
                let look = Appearance {
                    primary,
                    neutral,
                    ..Appearance::default()
                };
                let p = Palette::make(dark, &look);
                let grounds = [p.panel, p.elevated, p.bar, p.header];
                let mut pairs = Vec::new();
                for g in grounds {
                    for (name, c) in [
                        ("text", p.text),
                        ("highlighted", p.highlighted),
                        ("weak", p.weak),
                        ("accent", p.accent),
                        ("success", p.success),
                        ("info", p.info),
                        ("warning", p.warning),
                        ("error", p.error),
                    ] {
                        pairs.push((name, c, g));
                    }
                }
                pairs.extend([
                    ("on accent", p.on_accent, p.accent),
                    ("selected row", p.text, p.selection),
                    ("caption", p.caption_text, p.caption),
                    ("active caption", p.caption_active_text, p.caption_active),
                    ("hover", p.highlighted, p.hover),
                    ("category", p.text, p.category),
                    ("alternate row", p.weak, p.row_alt),
                ]);
                for (name, fg, bg) in pairs {
                    let ratio = contrast(fg, bg);
                    let at = usize::from(dark);
                    lowest[at] = lowest[at].min(ratio);
                    if ratio < 4.5 {
                        failures.push(format!(
                            "{primary:?} {neutral:?} dark={dark} {name}: {ratio:.2}"
                        ));
                    }
                }
                assert!(contrast(p.accent, p.panel) >= 3.0);
            }
        }
    }
    println!(
        "lowest contrast: light {:.2}, dark {:.2}",
        lowest[0], lowest[1]
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn readable_steps_towards_contrast() {
    let c = readable(&Primary::Green.scale(), S500, [255; 3]);
    assert!(contrast(c, [255; 3]) >= 4.5);
}

#[test]
fn changed_colours_lie_over_the_theme() {
    let mut changed = Overrides::new();
    changed.insert("accent".into(), [1, 2, 3]);
    changed.insert("nonsense".into(), [4, 5, 6]);
    let p = Palette::light().with(&changed);
    assert_eq!(p.accent, [1, 2, 3]);
    assert_eq!(p.panel, Palette::light().panel);
}

#[test]
fn a_settings_file_from_before_takes_the_new_look() {
    let s: crate::settings::Settings = serde_json::from_str(
        r#"{"dark":{"panel":[18,21,29]},"light_overrides":{"accent":[1,2,3]}}"#,
    )
    .unwrap_or_default();
    assert!(s.dark_overrides.is_empty());
    assert_eq!(s.light_overrides.get("accent"), Some(&[1, 2, 3]));
}
