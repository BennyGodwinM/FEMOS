//! Colours, fonts and widget styling. Every colour comes from a [`Palette`]
//! the user can edit in Preferences.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

/// Name of the icon font family when one was found on this PC (menu ticks).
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
            fn set(&mut self, name: &str, value: [u8; 3]) {
                match name {
                    $(stringify!($field) => self.$field = value,)*
                    _ => {}
                }
            }
        }
    };
}

palette! {
    bar: "Menu and status bars" = [30, 35, 46], [240, 241, 244];
    toolbar: "Toolbars" = [38, 44, 58], [229, 233, 240];
    toolbar_edge: "Toolbar outlines and grips" = [66, 76, 98], [182, 191, 206];
    splitter: "Splitters between panes" = [56, 65, 86], [188, 197, 213];
    panel: "Panes" = [18, 21, 29], [253, 253, 254];
    caption: "Pane caption bars" = [44, 52, 70], [203, 213, 231];
    caption_text: "Caption text" = [190, 200, 218], [32, 44, 68];
    caption_active: "Active caption bar" = [30, 84, 162], [30, 108, 206];
    caption_active_text: "Active caption text" = [255, 255, 255], [255, 255, 255];
    tab_strip: "Tab strips" = [27, 32, 43], [221, 226, 236];
    header: "Table headers and pane toolbars" = [34, 40, 54], [230, 234, 242];
    category: "Property category bands" = [40, 52, 78], [212, 222, 241];
    row_alt: "Alternate row tint" = [24, 29, 40], [243, 245, 250];
    gridline: "Grid lines and tree lines" = [48, 56, 74], [212, 217, 227];
    input: "Input fields and table ground" = [0, 0, 0], [255, 255, 255];
    border: "Borders" = [58, 67, 88], [178, 187, 204];
    button: "Buttons" = [42, 49, 65], [232, 235, 242];
    hover: "Hover highlight" = [56, 70, 100], [205, 220, 244];
    text: "Text" = [224, 229, 237], [22, 27, 36];
    weak: "Secondary text" = [146, 156, 176], [90, 99, 116];
    accent: "Accent (selection and focus)" = [76, 154, 255], [16, 98, 208];
    selection: "Selected row" = [28, 70, 132], [188, 214, 252];
    warning: "Warnings" = [236, 178, 70], [150, 92, 0];
    error: "Errors" = [255, 112, 112], [188, 30, 42];
    ic_ink: "Icon outlines" = [222, 230, 244], [42, 52, 74];
    ic_face: "Icon faces" = [120, 138, 172], [214, 225, 246];
    ic_x: "Icon red (X axis)" = [255, 88, 88], [212, 38, 38];
    ic_y: "Icon green (Y axis)" = [82, 214, 108], [22, 138, 56];
    ic_z: "Icon blue (Z axis)" = [82, 156, 255], [28, 96, 212];
    ic_node: "Node icon" = [255, 218, 66], [196, 138, 0];
    ic_element: "Element icon" = [52, 200, 196], [0, 134, 142];
    ic_material: "Material icon" = [232, 154, 82], [176, 98, 34];
    ic_property: "Property icon" = [186, 134, 250], [124, 60, 190];
    ic_load: "Load icon" = [255, 100, 80], [208, 40, 22];
    ic_constraint: "Constraint icon" = [76, 196, 255], [0, 112, 194];
    ic_group: "Group icon" = [255, 172, 56], [206, 116, 0];
    ic_analysis: "Analysis icon" = [128, 224, 98], [50, 140, 34];
    ic_output: "Results icon" = [255, 122, 200], [190, 34, 124];
    ic_geometry: "Geometry icon" = [132, 168, 255], [62, 90, 196];
    ic_connection: "Connection icon" = [230, 112, 230], [160, 36, 160];
    ic_folder: "Folder and file icons" = [242, 198, 94], [214, 158, 36];
}

/// Reads the light palette, so colours a settings file does not mention take
/// their light defaults rather than the dark ones.
pub fn light_palette<'de, D: Deserializer<'de>>(d: D) -> Result<Palette, D::Error> {
    let given = std::collections::BTreeMap::<String, [u8; 3]>::deserialize(d)?;
    let mut p = Palette::light();
    for (name, value) in given {
        p.set(&name, value);
    }
    Ok(p)
}

fn windows_font(names: &[&str]) -> Option<FontData> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    names
        .iter()
        .find_map(|n| std::fs::read(dir.join(n)).ok())
        .map(FontData::from_owned)
}

/// Loads Segoe UI for text and a Windows icon font for menu ticks, falling back
/// to egui's own fonts. Returns whether the icon font was found.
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
            (
                TextStyle::Monospace,
                FontId::new(font_size - 0.5, FontFamily::Monospace),
            ),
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
        v.faint_bg_color = rgb(p.row_alt);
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

#[cfg(test)]
mod tests {
    #[test]
    fn missing_light_colours_stay_light() {
        let s: crate::settings::Settings =
            serde_json::from_str(r#"{"light":{"accent":[1,2,3]},"dark":{}}"#).unwrap_or_default();
        assert_eq!(s.light.accent, [1, 2, 3]);
        assert_eq!(s.light.panel, super::Palette::light().panel);
        assert_eq!(s.dark, super::Palette::dark());
    }
}
