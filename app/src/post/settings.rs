//! Post-processing defaults, stored in `settings.post`. Colour map, band
//! count, data conversion, deflection size and the undeformed outline are part
//! of the graphics settings (`settings.graphics.view`).

use super::anim::Swing;
use super::format::NumberFormat;
use crate::theme::tokens::data;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Separator {
    #[default]
    Comma,
    Semicolon,
    Tab,
}

impl Separator {
    pub const ALL: [Separator; 3] = [Separator::Comma, Separator::Semicolon, Separator::Tab];
    pub fn label(self) -> &'static str {
        match self {
            Separator::Comma => "Comma",
            Separator::Semicolon => "Semicolon",
            Separator::Tab => "Tab",
        }
    }
    pub fn char(self) -> char {
        match self {
            Separator::Comma => ',',
            Separator::Semicolon => ';',
            Separator::Tab => '\t',
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PostSettings {
    /// Numbers beside the legend.
    pub legend_format: NumberFormat,
    /// Numbers in markers, queries, summaries and the results table.
    pub value_format: NumberFormat,
    pub show_markers: bool,
    /// `{extreme}`, `{value}`, `{entity}` and `{id}` are replaced.
    pub marker_label: String,
    /// Clicking with a contour shown reports the value.
    pub query_on_click: bool,
    /// After a solve, make the new output set active and show it deformed and
    /// contoured.
    pub show_results_after_analyze: bool,
    /// The vector contoured when none has been chosen.
    pub default_contour_vector: String,
    /// The displacement the model deforms by when none has been chosen.
    pub default_deform_vector: String,
    pub animation_frames: u32,
    pub animation_fps: f32,
    pub static_swing: Swing,
    pub mode_swing: Swing,
    /// Animating across output sets keeps one scale and one colour range.
    pub common_scale: bool,
    pub common_range: bool,
    /// Most output sets held ready for a multi-set animation.
    pub animation_sets: usize,
    pub csv_separator: Separator,
    pub max_color: [u8; 3],
    pub min_color: [u8; 3],
}

impl Default for PostSettings {
    fn default() -> Self {
        PostSettings {
            legend_format: NumberFormat::auto(3),
            value_format: NumberFormat::auto(5),
            show_markers: true,
            marker_label: "{extreme} {value}  ({entity} {id})".into(),
            query_on_click: true,
            show_results_after_analyze: true,
            default_contour_vector: sf_model::names::T_TOTAL.into(),
            default_deform_vector: sf_model::names::T_TOTAL.into(),
            animation_frames: 16,
            animation_fps: 12.0,
            static_swing: Swing::Half,
            mode_swing: Swing::Full,
            common_scale: true,
            common_range: true,
            animation_sets: 60,
            csv_separator: Separator::Comma,
            max_color: data::MAXIMUM,
            min_color: data::MINIMUM,
        }
    }
}

impl PostSettings {
    /// Keeps a hand-edited file usable.
    pub fn sanitise(&mut self) {
        self.animation_frames = self.animation_frames.clamp(2, 360);
        self.animation_fps = if self.animation_fps.is_finite() {
            self.animation_fps.clamp(0.5, 60.0)
        } else {
            12.0
        };
        self.animation_sets = self.animation_sets.clamp(2, 500);
    }

    pub fn marker(&self, extreme: &str, value: &str, entity: &str, id: u32) -> String {
        self.marker_label
            .replace("{extreme}", extreme)
            .replace("{value}", value)
            .replace("{entity}", entity)
            .replace("{id}", &id.to_string())
    }
}
