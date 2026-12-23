//! Settings of the geometry tools. How geometry looks is part of the view
//! configuration ([`Look`]); what the mesher does is in [`GeometrySettings`].

use super::import::ImportSettings;
use crate::theme::tokens::data;
use serde::{Deserialize, Serialize};
use sf_automesh::{Options, TetOptions};

/// Colours and sizes of geometry in the graphics windows.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub dark: Colors,
    pub light: Colors,
    pub point_size: f32,
    pub curve_width: f32,
    pub surface_opacity: f32,
    /// Largest distance of a drawn chord from its curve, as a fraction of the
    /// geometry's size.
    pub chord_tolerance: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub point: [u8; 3],
    pub curve: [u8; 3],
    pub surface: [u8; 3],
    pub solid: [u8; 3],
}

impl Default for Colors {
    fn default() -> Self {
        Colors {
            point: data::dark::POINT,
            curve: data::dark::CURVE,
            surface: data::dark::SURFACE,
            solid: data::dark::SOLID,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Look {
            dark: Colors::default(),
            light: Colors {
                point: data::light::POINT,
                curve: data::light::CURVE,
                surface: data::light::SURFACE,
                solid: data::light::SOLID,
            },
            point_size: 6.0,
            curve_width: 2.0,
            surface_opacity: 0.32,
            chord_tolerance: 0.0005,
        }
    }
}

impl Look {
    pub fn sanitise(&mut self) {
        let d = Look::default();
        let keep = |v: &mut f32, lo: f32, hi: f32, or: f32| {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { or };
        };
        keep(&mut self.point_size, 1.0, 40.0, d.point_size);
        keep(&mut self.curve_width, 0.5, 20.0, d.curve_width);
        keep(&mut self.surface_opacity, 0.0, 1.0, d.surface_opacity);
        keep(&mut self.chord_tolerance, 1e-6, 0.1, d.chord_tolerance);
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GeometrySettings {
    pub mesh: Options,
    /// Points closer than this are the same point when constructing.
    pub tolerance: f64,
    /// Meshing solids with tetrahedra.
    pub tet: TetOptions,
    pub import: ImportSettings,
}

impl Default for GeometrySettings {
    fn default() -> Self {
        GeometrySettings {
            mesh: Options::default(),
            tolerance: 1e-6,
            tet: TetOptions::default(),
            import: ImportSettings::default(),
        }
    }
}

impl GeometrySettings {
    pub fn sanitise(&mut self) {
        let d = GeometrySettings::default();
        let positive = |v: &mut f64, or: f64| {
            if !(v.is_finite() && *v > 0.0) {
                *v = or;
            }
        };
        positive(&mut self.tolerance, d.tolerance);
        self.tet.sanitise();
        self.import.sanitise();
        let m = &mut self.mesh;
        positive(&mut m.size, d.mesh.size);
        positive(&mut m.growth, d.mesh.growth);
        positive(&mut m.corner_angle, d.mesh.corner_angle);
        if !(0.0..=1.0).contains(&m.quad_quality) {
            m.quad_quality = d.mesh.quad_quality;
        }
        m.smoothing = m.smoothing.min(100);
        m.min_circle_divisions = m.min_circle_divisions.clamp(3, 3600);
        m.max_nodes = m.max_nodes.clamp(1000, 20_000_000);
    }
}
