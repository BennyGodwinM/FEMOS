//! Glyphs from the Windows icon fonts, with a short text used when neither
//! Segoe Fluent Icons nor Segoe MDL2 Assets is installed.

use crate::theme::ICONS;
use eframe::egui::{self, FontFamily, FontId, RichText};

#[derive(Clone, Copy)]
pub struct Icon {
    pub glyph: char,
    pub text: &'static str,
}

macro_rules! icons {
    ($($name:ident = $glyph:literal, $text:literal;)*) => {
        $(pub const $name: Icon = Icon { glyph: $glyph, text: $text };)*
    };
}

icons! {
    NEW = '\u{E7C3}', "New";
    OPEN = '\u{E838}', "Open";
    SAVE = '\u{E74E}', "Save";
    IMPORT = '\u{E8B5}', "Imp";
    UNDO = '\u{E7A7}', "Undo";
    REDO = '\u{E7A6}', "Redo";
    COPY = '\u{E8C8}', "Copy";
    DELETE = '\u{E74D}', "Del";
    SETTINGS = '\u{E713}', "Pref";
    HELP = '\u{E897}', "?";
    CLOSE = '\u{E711}', "x";
    CHEVRON_RIGHT = '\u{E76C}', ">";
    CHEVRON_DOWN = '\u{E70D}', "v";
    NODE = '\u{E915}', "N";
    MATERIAL = '\u{E81E}', "Mat";
    PROPERTY = '\u{E8EC}', "Prop";
    COORD = '\u{E7C2}', "CS";
    LOAD = '\u{E74B}', "Load";
    CONSTRAINT = '\u{E72E}', "Con";
    GROUP = '\u{E902}', "Grp";
    AUTOSCALE = '\u{E9A6}', "Fit";
    ROTATE = '\u{E7AD}', "Rot";
    VIEW = '\u{E890}', "View";
    OPTIONS = '\u{E9E9}', "Opt";
    TREE = '\u{E8FD}', "Info";
    EDITOR = '\u{E70F}', "Edit";
    MESSAGES = '\u{E8BD}', "Msg";
    TABLE = '\u{E80A}', "Tab";
}

impl Icon {
    /// The icon as text, sized to the body font times `scale`.
    pub fn rich(self, ui: &egui::Ui, available: bool, scale: f32) -> RichText {
        let size = egui::TextStyle::Body.resolve(ui.style()).size * scale;
        if available {
            RichText::new(self.glyph).font(FontId::new(size, FontFamily::Name(ICONS.into())))
        } else {
            RichText::new(self.text).size(size * 0.85)
        }
    }
}

/// A small frameless button showing an icon, named `label` for hover help and UI automation.
pub fn button(ui: &mut egui::Ui, icon: Icon, available: bool, label: &str, enabled: bool) -> egui::Response {
    let text = icon.rich(ui, available, 1.1);
    let side = ui.spacing().interact_size.y + 2.0;
    let b = egui::Button::new(text).frame_when_inactive(false).min_size(egui::vec2(side, side));
    let r = ui.add_enabled(enabled, b);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    r
}
