//! Post-processing defaults, stored in `settings.post`. Colour map, band
//! count, data conversion, deflection size and the undeformed outline are part
//! of the graphics settings (`settings.graphics.view`).

use super::anim::Swing;
use super::criteria::{Condition, Limits};
use super::format::NumberFormat;
use super::vectorplot::{ShellFace, VectorKind};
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
    /// Which values of the criteria plot fail, and the limits.
    pub criteria_condition: Condition,
    pub criteria_lower: f64,
    pub criteria_upper: f64,
    pub criteria_failing_only: bool,
    pub criteria_labels: bool,
    /// Most value labels drawn.
    pub criteria_max_labels: usize,
    pub criteria_pass_color: [u8; 3],
    pub criteria_fail_color: [u8; 3],
    pub vector_quantity: VectorKind,
    pub vector_face: ShellFace,
    /// Length of the longest arrow as a fraction of the model size; freebody
    /// arrows use it too.
    pub vector_scale: f32,
    /// Line width of arrows in points.
    pub vector_width: f32,
    pub vector_labels: bool,
    /// Most arrows drawn; the largest are kept.
    pub vector_max_arrows: usize,
    pub tension_color: [u8; 3],
    pub compression_color: [u8; 3],
    pub freebody_force_color: [u8; 3],
    pub freebody_moment_color: [u8; 3],
    pub freebody_moments: bool,
    pub freebody_labels: bool,
    /// Take the moment about the middle of the summed grids, not `freebody_point`.
    pub freebody_auto_point: bool,
    pub freebody_point: [f64; 3],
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
            criteria_condition: Condition::Above,
            criteria_lower: 0.0,
            criteria_upper: 250.0,
            criteria_failing_only: false,
            criteria_labels: true,
            criteria_max_labels: 200,
            criteria_pass_color: data::PASS,
            criteria_fail_color: data::FAIL,
            vector_quantity: VectorKind::Displacement,
            vector_face: ShellFace::Top,
            vector_scale: 0.12,
            vector_width: 2.0,
            vector_labels: false,
            vector_max_arrows: 5000,
            tension_color: data::TENSION,
            compression_color: data::COMPRESSION,
            freebody_force_color: data::FREEBODY_FORCE,
            freebody_moment_color: data::FREEBODY_MOMENT,
            freebody_moments: true,
            freebody_labels: true,
            freebody_auto_point: true,
            freebody_point: [0.0; 3],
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
        let d = PostSettings::default();
        for (value, fallback) in [
            (&mut self.criteria_lower, d.criteria_lower),
            (&mut self.criteria_upper, d.criteria_upper),
        ] {
            if !value.is_finite() {
                *value = fallback;
            }
        }
        if self.freebody_point.iter().any(|v| !v.is_finite()) {
            self.freebody_point = d.freebody_point;
        }
        for (value, low, high, fallback) in [
            (&mut self.vector_scale, 0.001, 2.0, d.vector_scale),
            (&mut self.vector_width, 0.5, 12.0, d.vector_width),
        ] {
            *value = if value.is_finite() {
                value.clamp(low, high)
            } else {
                fallback
            };
        }
        self.criteria_max_labels = self.criteria_max_labels.min(20_000);
        self.vector_max_arrows = self.vector_max_arrows.clamp(1, 200_000);
    }

    pub fn limits(&self) -> Limits {
        Limits {
            condition: self.criteria_condition,
            lower: self.criteria_lower,
            upper: self.criteria_upper,
        }
    }

    pub fn marker(&self, extreme: &str, value: &str, entity: &str, id: u32) -> String {
        self.marker_label
            .replace("{extreme}", extreme)
            .replace("{value}", value)
            .replace("{entity}", entity)
            .replace("{id}", &id.to_string())
    }
}
