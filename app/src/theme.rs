//! Colours, fonts and widget styling. Every visual token comes from
//! [`tokens`]; the colours in force are a [`Palette`] built from the chosen
//! neutral and primary scales, with any colour the user changed laid over it.
//! Shared widgets are in [`widgets`].

#[cfg(test)]
mod centre_tests;
pub mod gallery;
mod public_sans;
#[cfg(test)]
mod tests;
pub mod tokens;
pub mod widgets;

use eframe::egui::widget_style::{StyleArgs, TextEditStyle};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use egui::theme::{DefaultStyle, StyleProvider};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokens::*;
pub use tokens::{space, stroke, Appearance, Density, FontChoice, Neutral, Primary, Radii};
pub use widgets::*;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

/// Name of the icon font family when one was found on this PC (menu ticks).
pub const ICONS: &str = "icons";

/// Colours the user changed, by the name of the palette entry.
pub type Overrides = BTreeMap<String, [u8; 3]>;

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

macro_rules! palette {
    ($($field:ident : $label:literal;)*) => {
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub struct Palette {
            $(pub $field: [u8; 3],)*
        }

        impl Palette {
            const EMPTY: Palette = Palette { $($field: [0; 3],)* };

            /// Every colour with its settings key and its label.
            pub fn entries(&self) -> Vec<(&'static str, &'static str, [u8; 3])> {
                vec![$((stringify!($field), $label, self.$field),)*]
            }

            /// Changes the colour called `name`; unknown names are ignored.
            pub fn set(&mut self, name: &str, value: [u8; 3]) {
                match name {
                    $(stringify!($field) => self.$field = value,)*
                    _ => {}
                }
            }
        }
    };
}

palette! {
    bar: "Menu and status bars";
    toolbar: "Toolbars";
    toolbar_edge: "Toolbar outlines and grips";
    splitter: "Splitters between panes";
    panel: "Panes";
    caption: "Pane caption bars";
    caption_text: "Caption text";
    caption_active: "Active caption bar";
    caption_active_text: "Active caption text";
    tab_strip: "Tab strips";
    header: "Table headers and pane toolbars";
    category: "Property category bands";
    row_alt: "Alternate row tint";
    gridline: "Grid lines and tree lines";
    input: "Input fields and table ground";
    border: "Borders";
    border_accented: "Control borders";
    button: "Buttons";
    hover: "Hover highlight";
    elevated: "Popups, dialogs and cards";
    accented: "Slider rails and switches that are off";
    text: "Text";
    highlighted: "Headings";
    weak: "Secondary text";
    accent: "Accent (selection and focus)";
    on_accent: "Text on the accent";
    selection: "Selected row";
    success: "Success";
    info: "Information";
    warning: "Warnings";
    error: "Errors";
    ic_ink: "Icon outlines";
    ic_face: "Icon faces";
    ic_x: "Icon red (X axis)";
    ic_y: "Icon green (Y axis)";
    ic_z: "Icon blue (Z axis)";
    ic_node: "Node icon";
    ic_element: "Element icon";
    ic_material: "Material icon";
    ic_property: "Property icon";
    ic_load: "Load icon";
    ic_constraint: "Constraint icon";
    ic_group: "Group icon";
    ic_analysis: "Analysis icon";
    ic_output: "Results icon";
    ic_geometry: "Geometry icon";
    ic_connection: "Connection icon";
    ic_folder: "Folder and file icons";
}

/// The icon colours: FEMAP's coloured pictures, the same for every accent.
#[rustfmt::skip]
const ICON_COLOURS: [(&str, [u8; 3], [u8; 3]); 17] = [
    ("ic_ink", [222, 230, 244], [42, 52, 74]),
    ("ic_face", [120, 138, 172], [214, 225, 246]),
    ("ic_x", [255, 88, 88], [212, 38, 38]),
    ("ic_y", [82, 214, 108], [22, 138, 56]),
    ("ic_z", [82, 156, 255], [28, 96, 212]),
    ("ic_node", [255, 218, 66], [196, 138, 0]),
    ("ic_element", [52, 200, 196], [0, 134, 142]),
    ("ic_material", [232, 154, 82], [176, 98, 34]),
    ("ic_property", [186, 134, 250], [124, 60, 190]),
    ("ic_load", [255, 100, 80], [208, 40, 22]),
    ("ic_constraint", [76, 196, 255], [0, 112, 194]),
    ("ic_group", [255, 172, 56], [206, 116, 0]),
    ("ic_analysis", [128, 224, 98], [50, 140, 34]),
    ("ic_output", [255, 122, 200], [190, 34, 124]),
    ("ic_geometry", [132, 168, 255], [62, 90, 196]),
    ("ic_connection", [230, 112, 230], [160, 36, 160]),
    ("ic_folder", [242, 198, 94], [214, 158, 36]),
];

impl Default for Palette {
    fn default() -> Self {
        Palette::dark()
    }
}

impl Palette {
    pub fn dark() -> Palette {
        Palette::make(true, &Appearance::default())
    }

    #[cfg(test)]
    pub fn light() -> Palette {
        Palette::make(false, &Appearance::default())
    }

    /// Nuxt UI's text, background and border levels for one theme. In the dark
    /// theme every background sits one step lower than Nuxt's: the ground is
    /// true black (OLED), and Nuxt's ground (900) is the raised layer.
    pub fn make(dark: bool, look: &Appearance) -> Palette {
        let n = look.neutral.scale();
        let pr = look.primary.scale();
        let grey = |i: usize| srgb(n[i]);
        let white = [255; 3];
        let black = [0; 3];
        let mut p = Palette::EMPTY;
        let ground = if dark { black } else { white };
        let muted = if dark { grey(S900) } else { grey(S50) };
        let elevated = if dark { grey(S900) } else { white };
        let line = if dark { grey(S800) } else { grey(S200) };
        p.panel = ground;
        p.input = ground;
        p.button = ground;
        p.elevated = elevated;
        p.bar = muted;
        p.toolbar = muted;
        p.header = muted;
        p.caption = muted;
        p.tab_strip = if dark { grey(S950) } else { grey(S100) };
        p.splitter = if dark { grey(S900) } else { grey(S200) };
        p.category = if dark { grey(S800) } else { grey(S100) };
        p.row_alt = mix(ground, muted, 0.5);
        p.hover = if dark { grey(S800) } else { grey(S100) };
        p.accented = if dark { grey(S700) } else { grey(S200) };
        p.border = line;
        p.gridline = line;
        p.toolbar_edge = line;
        p.border_accented = if dark { grey(S700) } else { grey(S300) };
        p.text = if dark { grey(S200) } else { grey(S700) };
        p.highlighted = if dark { white } else { grey(S900) };
        p.caption_text = if dark { grey(S300) } else { grey(S600) };
        // Muted text has to read on the raised layers too.
        let worst = if dark { grey(S800) } else { grey(S100) };
        p.weak = readable(&n, if dark { S400 } else { S500 }, worst);
        // Nuxt UI: primary 400 on dark, 500 on light, stepped on to reach AA.
        p.accent = if dark {
            readable(&pr, S400, elevated)
        } else {
            readable(&pr, S500, grey(S100))
        };
        p.on_accent = if dark { grey(S900) } else { white };
        let tint = if dark { SELECTED_DARK } else { SELECTED_LIGHT };
        p.selection = mix(ground, p.accent, tint);
        p.caption_active = mix(muted, p.accent, tint);
        p.caption_active_text = if dark {
            srgb(pr[S200])
        } else {
            readable(&pr, S700, p.caption_active)
        };
        let status = |s: &Scale, from_dark: usize, from_light: usize| {
            if dark {
                readable(s, from_dark, elevated)
            } else {
                // Also read on its own soft tint, as in a badge or an alert.
                let soft = mix(white, srgb(s[S500]), SOFT);
                readable(s, from_light, soft)
            }
        };
        p.success = status(&SUCCESS, S400, S600);
        p.info = status(&INFO, S400, S600);
        p.warning = status(&WARNING, S400, S600);
        p.error = status(&ERROR, S400, S600);
        for (name, on_dark, on_light) in ICON_COLOURS {
            p.set(name, if dark { on_dark } else { on_light });
        }
        p
    }

    pub fn with(mut self, changed: &Overrides) -> Palette {
        for (name, value) in changed {
            self.set(name, *value);
        }
        self
    }
}

/// What the shared widgets draw with, kept in the egui context so a pane need
/// not be handed the settings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub p: Palette,
    pub dark: bool,
    pub r: Radii,
    pub font_size: f32,
}

fn theme_id() -> egui::Id {
    egui::Id::unique("style-tokens")
}

/// The tokens in force.
pub fn current(ctx: &egui::Context) -> Theme {
    ctx.data(|d| d.get_temp(theme_id())).unwrap_or(Theme {
        p: Palette::dark(),
        dark: true,
        r: Radii::of(Appearance::default().radius),
        font_size: 12.5,
    })
}

/// The radius steps in force.
pub fn radii(ctx: &egui::Context) -> Radii {
    current(ctx).r
}

fn windows_font(names: &[&str]) -> Option<FontData> {
    let windir = std::env::var_os("WINDIR").map(|d| std::path::PathBuf::from(d).join("Fonts"));
    let user = std::env::var_os("LOCALAPPDATA")
        .map(|d| std::path::PathBuf::from(d).join(r"Microsoft\Windows\Fonts"));
    names.iter().find_map(|n| {
        [&windir, &user]
            .into_iter()
            .flatten()
            .find_map(|dir| std::fs::read(dir.join(n)).ok())
            .map(FontData::from_owned)
    })
}

/// The text font in its regular weight and the three heavier cuts, each
/// absent when this PC (or egui's own fonts) has none.
#[derive(Default)]
struct Cuts {
    regular: Option<FontData>,
    medium: Option<FontData>,
    semibold: Option<FontData>,
    bold: Option<FontData>,
}

/// Loads the chosen text font (the bundled Public Sans unless changed) with its
/// heavier cuts, Consolas and a Windows icon font for menu ticks. Behind Public
/// Sans come Segoe UI and Segoe UI Symbol for the glyphs it lacks, then egui's
/// own fonts. Returns whether the icon font was found.
pub fn load_fonts(ctx: &egui::Context, choice: FontChoice) -> bool {
    let mut fonts = FontDefinitions::default();
    let segoe = || Cuts {
        regular: windows_font(&["segoeui.ttf"]),
        medium: None,
        semibold: windows_font(&["seguisb.ttf"]),
        bold: windows_font(&["segoeuib.ttf"]),
    };
    // What is looked up before egui's own fonts, in this order.
    let (text, fallbacks) = match choice {
        FontChoice::PublicSans => (
            public_sans::cuts(),
            vec![
                ("segoe", windows_font(&["segoeui.ttf"])),
                ("segoe-symbol", windows_font(&["seguisym.ttf"])),
            ],
        ),
        FontChoice::Segoe => (segoe(), Vec::new()),
        FontChoice::BuiltIn => (Cuts::default(), Vec::new()),
    };
    let mut register = |name: &str, data: FontData| {
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        name.to_string()
    };
    let mut front = Vec::new();
    if let Some(data) = text.regular {
        front.push(register("text", data));
    }
    for (name, data) in fallbacks {
        if let Some(data) = data {
            front.push(register(name, data));
        }
    }
    let heavier = [
        (MEDIUM, text.medium.map(|d| register("text-medium", d))),
        (
            SEMIBOLD,
            text.semibold.map(|d| register("text-semibold", d)),
        ),
        (BOLD, text.bold.map(|d| register("text-bold", d))),
    ];
    let consolas = windows_font(&["consola.ttf"]).map(|d| register("consolas", d));
    let icons = windows_font(&["SegoeIcons.ttf", "segmdl2.ttf"]).map(|d| register("icon-font", d));

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.splice(0..0, front);
    let proportional = proportional.clone();
    // The weight families must exist whatever was found.
    for (family, name) in heavier {
        let mut list = proportional.clone();
        if let Some(name) = name {
            list.insert(0, name);
        }
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    if let Some(name) = consolas {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }
    let found = icons.is_some();
    if let Some(name) = icons {
        fonts
            .families
            .entry(FontFamily::Name(ICONS.into()))
            .or_default()
            .push(name);
    }
    ctx.set_fonts(fonts);
    found
}

/// The medium family at `size`.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

/// The semibold family at `size`.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// The bold family at `size`.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Everything [`apply`] needs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wanted {
    pub choice: ThemeChoice,
    pub palette: Palette,
    pub look: Appearance,
    pub font_size: f32,
    pub scale: f32,
    pub striped: bool,
}

/// egui's look for text fields, without its top alignment: a single line
/// stands in the middle of its field however high the density makes it, and a
/// box of several lines still begins at the top.
struct CentredFields;

impl StyleProvider<TextEditStyle> for CentredFields {
    fn style(&mut self, args: &StyleArgs<'_>) -> TextEditStyle {
        let mut style: TextEditStyle = DefaultStyle.style(args);
        style.atom_layout.align2 = None;
        style
    }
}

pub fn apply(ctx: &egui::Context, wanted: &Wanted) {
    ctx.replace_widget_theme::<TextEditStyle>(CentredFields);
    let Wanted {
        choice,
        palette: p,
        look,
        font_size,
        scale,
        striped,
    } = *wanted;
    let dark = choice == ThemeChoice::Dark;
    let r = Radii::of(look.radius);
    ctx.data_mut(|d| {
        d.insert_temp(
            theme_id(),
            Theme {
                p,
                dark,
                r,
                font_size,
            },
        )
    });
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.set_zoom_factor(scale);
    // Following Windows, the title bar is left to it, so that a change still
    // reaches the program.
    let title_bar = match (look.follow_system, dark) {
        (true, _) => egui::SystemTheme::SystemDefault,
        (false, true) => egui::SystemTheme::Dark,
        (false, false) => egui::SystemTheme::Light,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(title_bar));
    ctx.all_styles_mut(move |style| {
        let size = |s: f32| FontId::new(s, FontFamily::Proportional);
        style.text_styles = [
            (TextStyle::Small, size(font_size + type_scale::XS)),
            (TextStyle::Body, size(font_size)),
            (TextStyle::Button, medium(font_size)),
            (TextStyle::Heading, semibold(font_size + type_scale::TITLE)),
            (
                TextStyle::Monospace,
                FontId::new(font_size + type_scale::MONO, FontFamily::Monospace),
            ),
        ]
        .into();
        let roomy = look.density == Density::Comfortable;
        let pick = |compact: f32, comfortable: f32| if roomy { comfortable } else { compact };
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(pick(space::S, space::M), pick(space::XS, space::S));
        s.button_padding = egui::vec2(pick(space::M, 10.0), pick(space::XXS, space::XS));
        s.interact_size.y = font_size + pick(10.0, 17.0);
        s.indent = space::XL;
        s.menu_margin = egui::Margin::same(space::XS as i8);
        s.window_margin = egui::Margin::same(space::L as i8);
        s.icon_width = font_size + pick(2.5, 4.0);
        s.icon_width_inner = font_size - 3.0;
        s.icon_spacing = space::S;
        s.slider_rail_height = space::S;
        s.scroll = egui::style::ScrollStyle::solid();
        s.scroll.bar_width = space::M;
        s.scroll.bar_inner_margin = space::XXS;
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.dark_mode = dark;
        v.override_text_color = None;
        v.weak_text_color = Some(rgb(p.weak));
        v.panel_fill = rgb(p.panel);
        v.window_fill = rgb(p.elevated);
        v.window_stroke = Stroke::new(stroke::THIN, rgb(p.border));
        v.window_corner_radius = CornerRadius::from(r.lg);
        v.menu_corner_radius = CornerRadius::from(r.md);
        v.window_shadow = shadow(dark);
        v.popup_shadow = shadow(dark);
        v.extreme_bg_color = rgb(p.input);
        v.text_edit_bg_color = Some(rgb(p.input));
        v.faint_bg_color = rgb(p.row_alt);
        v.code_bg_color_set(rgb(p.header));
        v.hyperlink_color = rgb(p.accent);
        v.warn_fg_color = rgb(p.warning);
        v.error_fg_color = rgb(p.error);
        v.selection.bg_fill = rgb(p.selection);
        v.selection.stroke = Stroke::new(stroke::MEDIUM, rgb(p.accent));
        v.table.striped = striped;
        // Forms are not banded, as in Nuxt UI; tables follow the setting.
        v.grid.striped = false;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;

        let radius = CornerRadius::from(r.md);
        let w = &mut v.widgets;
        let states = [
            // (state, small fill, button fill, border, text)
            (&mut w.noninteractive, p.panel, p.panel, p.border, p.text),
            (
                &mut w.inactive,
                p.accented,
                p.button,
                p.border_accented,
                p.text,
            ),
            (
                &mut w.hovered,
                p.accented,
                p.hover,
                p.border_accented,
                p.highlighted,
            ),
            (&mut w.active, p.accented, p.hover, p.accent, p.highlighted),
            (&mut w.open, p.accented, p.hover, p.border_accented, p.text),
        ];
        for (state, fill, weak, border, text) in states {
            state.bg_fill = rgb(fill);
            state.weak_bg_fill = rgb(weak);
            state.bg_stroke = Stroke::new(stroke::THIN, rgb(border));
            state.fg_stroke = Stroke::new(stroke::THIN, rgb(text));
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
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
