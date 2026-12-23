//! Colours, fonts and widget styling. Every colour comes from a [`Palette`]
//! the user can edit in Preferences.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

/// Name of the icon font family when one was found on this PC.
pub const ICONS: &str = "icons";

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

macro_rules! palette {
    ($($field:ident : $label:literal = $dark:expr, $light:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Palette {
            $(pub $field: [u8; 3],)*
        }

        impl Default for Palette {
            fn default() -> Self {
                Palette::dark()
            }
        }

        impl Palette {
            pub fn dark() -> Palette {
                Palette { $($field: $dark,)* }
            }
            pub fn light() -> Palette {
                Palette { $($field: $light,)* }
            }
            pub fn colors_mut(&mut self) -> Vec<(&'static str, &mut [u8; 3])> {
                vec![$(($label, &mut self.$field),)*]
            }
        }
    };
}

palette! {
    bar: "Menu, toolbar and status bars" = [0, 0, 0], [236, 238, 242];
    panel: "Panes" = [10, 10, 12], [250, 250, 252];
    header: "Pane headers" = [17, 17, 21], [229, 232, 238];
    input: "Input fields and table ground" = [0, 0, 0], [255, 255, 255];
    border: "Hairline borders" = [34, 35, 42], [200, 204, 213];
    button: "Buttons" = [24, 25, 30], [232, 234, 240];
    hover: "Hover highlight" = [34, 36, 45], [214, 221, 233];
    text: "Text" = [216, 220, 226], [24, 28, 36];
    weak: "Secondary text" = [128, 135, 147], [96, 104, 118];
    accent: "Accent (selection and focus)" = [76, 154, 255], [20, 104, 214];
    selection: "Selected row" = [18, 48, 88], [196, 220, 252];
    warning: "Warnings" = [229, 169, 61], [158, 99, 0];
    error: "Errors" = [255, 107, 107], [190, 32, 44];
}

fn windows_font(names: &[&str]) -> Option<FontData> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    names.iter().find_map(|n| std::fs::read(dir.join(n)).ok()).map(FontData::from_owned)
}

/// Loads Segoe UI for text and a Windows icon font, falling back to egui's own
/// fonts. Returns whether icons are available.
pub fn load_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, data: FontData, family: FontFamily, first: bool| {
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        let list = fonts.families.entry(family).or_default();
        list.insert(if first { 0 } else { list.len() }, name.to_string());
    };
    if let Some(data) = windows_font(&["segoeui.ttf"]) {
        add("segoe", data, FontFamily::Proportional, true);
    }
    if let Some(data) = windows_font(&["consola.ttf"]) {
        add("consolas", data, FontFamily::Monospace, true);
    }
    let icons = windows_font(&["SegoeIcons.ttf", "segmdl2.ttf"]);
    let found = icons.is_some();
    if let Some(data) = icons {
        add("icon-font", data, FontFamily::Name(ICONS.into()), true);
    }
    ctx.set_fonts(fonts);
    found
}

pub fn apply(ctx: &egui::Context, choice: ThemeChoice, p: &Palette, font_size: f32, scale: f32) {
    let theme = match choice {
        ThemeChoice::Dark => egui::Theme::Dark,
        ThemeChoice::Light => egui::Theme::Light,
    };
    ctx.set_theme(theme);
    ctx.set_zoom_factor(scale);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match choice {
        ThemeChoice::Dark => egui::SystemTheme::Dark,
        ThemeChoice::Light => egui::SystemTheme::Light,
    }));
    let p = *p;
    ctx.all_styles_mut(move |style| {
        let size = |s: f32| FontId::new(s, FontFamily::Proportional);
        style.text_styles = [
            (TextStyle::Small, size(font_size - 1.5)),
            (TextStyle::Body, size(font_size)),
            (TextStyle::Button, size(font_size)),
            (TextStyle::Heading, size(font_size + 4.0)),
            (TextStyle::Monospace, FontId::new(font_size - 0.5, FontFamily::Monospace)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(6.0, 3.0);
        s.button_padding = egui::vec2(7.0, 2.0);
        s.interact_size.y = font_size + 8.0;
        s.indent = 14.0;
        s.menu_margin = egui::Margin::same(4);
        s.scroll = egui::style::ScrollStyle::solid();
        s.scroll.bar_width = 8.0;
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.dark_mode = choice == ThemeChoice::Dark;
        v.override_text_color = None;
        v.weak_text_color = Some(rgb(p.weak));
        v.panel_fill = rgb(p.panel);
        v.window_fill = rgb(p.panel);
        v.window_stroke = Stroke::new(1.0, rgb(p.border));
        v.window_corner_radius = CornerRadius::same(4);
        v.menu_corner_radius = CornerRadius::same(3);
        v.extreme_bg_color = rgb(p.input);
        v.text_edit_bg_color = Some(rgb(p.input));
        v.faint_bg_color = rgb(p.header);
        v.code_bg_color_set(rgb(p.header));
        v.hyperlink_color = rgb(p.accent);
        v.warn_fg_color = rgb(p.warning);
        v.error_fg_color = rgb(p.error);
        v.selection.bg_fill = rgb(p.selection);
        v.selection.stroke = Stroke::new(1.0, rgb(p.accent));
        v.table.striped = true;
        v.grid.striped = true;

        let radius = CornerRadius::same(2);
        let text = Stroke::new(1.0, rgb(p.text));
        let w = &mut v.widgets;
        for (state, fill, border) in [
            (&mut w.noninteractive, p.panel, p.border),
            (&mut w.inactive, p.button, p.border),
            (&mut w.hovered, p.hover, p.accent),
            (&mut w.active, p.selection, p.accent),
            (&mut w.open, p.hover, p.border),
        ] {
            state.bg_fill = rgb(fill);
            state.weak_bg_fill = rgb(fill);
            state.bg_stroke = Stroke::new(1.0, rgb(border));
            state.fg_stroke = text;
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        // Checkbox outlines must stay visible against black.
        w.inactive.bg_stroke = Stroke::new(1.0, rgb(p.border).lerp_to_gamma(rgb(p.weak), 0.35));
    });
}

trait CodeBg {
    fn code_bg_color_set(&mut self, c: Color32);
}

impl CodeBg for egui::Visuals {
    fn code_bg_color_set(&mut self, c: Color32) {
        self.code.bg_color = c;
    }
}
