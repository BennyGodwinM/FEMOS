//! Text stands in the middle of its field, by what the font really draws.

use super::tokens::{Appearance, Density, FontChoice};
use super::{apply, load_fonts, Palette, ThemeChoice, Wanted};
use eframe::egui::{self, pos2, vec2, Rect, Shape};

/// The ink of the first letter of every text shape: top and bottom in points.
fn ink(shape: &Shape, out: &mut Vec<(f32, f32)>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| ink(s, out)),
        Shape::Text(t) => {
            if let Some(row) = t.galley.rows.first() {
                if let Some(g) = row.glyphs.iter().find(|g| g.chr == 'H') {
                    let top = t.pos.y + row.pos.y + g.pos.y + g.uv_rect.offset.y;
                    out.push((top, top + g.uv_rect.size.y));
                }
            }
        }
        _ => {}
    }
}

/// How far below the middle of each kind of field a capital's middle lies,
/// in physical pixels.
fn offsets(density: Density, scale: f32, font_size: f32) -> Vec<(&'static str, f32)> {
    let ctx = egui::Context::default();
    load_fonts(&ctx, FontChoice::PublicSans);
    let look = Appearance {
        density,
        ..Appearance::default()
    };
    apply(
        &ctx,
        &Wanted {
            choice: ThemeChoice::Dark,
            palette: Palette::dark(),
            look,
            font_size,
            scale: 1.0,
            striped: false,
        },
    );
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0))),
        viewports: std::iter::once((
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(scale),
                ..Default::default()
            },
        ))
        .collect(),
        ..Default::default()
    };
    let mut found = Vec::new();
    for _ in 0..3 {
        let mut fields = Vec::new();
        let mut out = ctx.run_ui(input.clone(), |ui| {
            let mut text = String::from("H");
            fields.push(("text field", ui.text_edit_singleline(&mut text).rect));
            let mut n = 1.0_f64;
            let drag = egui::DragValue::new(&mut n).custom_formatter(|_, _| "H".into());
            fields.push(("number field", ui.add(drag).rect));
            fields.push(("button", ui.button("H").rect));
        });
        out.textures_delta.clear();
        let mut inks = Vec::new();
        out.shapes.iter().for_each(|s| ink(&s.shape, &mut inks));
        found = fields
            .iter()
            .zip(&inks)
            .map(|((name, r), (top, bottom))| {
                (*name, ((top + bottom) / 2.0 - r.center().y) * scale)
            })
            .collect();
    }
    found
}

#[test]
fn text_is_centred_in_fields_at_every_density_and_scale() {
    let mut wrong = Vec::new();
    for density in Density::ALL {
        for scale in [1.0, 1.5, 2.0] {
            for font_size in [11.0, 12.0, 13.0, 14.0, 16.0] {
                let got = offsets(density, scale, font_size);
                assert_eq!(got.len(), 3, "{got:?}");
                for (name, off) in got {
                    // Never high (that is what was seen). Rounding the row
                    // and the ink to the pixel grid can leave one pixel low.
                    if !(-0.75..=1.0).contains(&off) {
                        wrong.push(format!(
                            "{name}, {density:?}, {}%, {font_size} pt: {off:+.2} px",
                            scale * 100.0
                        ));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
