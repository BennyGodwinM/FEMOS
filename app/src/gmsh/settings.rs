//! What the user chose about Gmsh (Preferences > Meshing), kept in the settings.

use serde::{Deserialize, Serialize};
use sf_gmsh::{HealOptions, Options};

/// Which mesher geometry is meshed with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Engine {
    /// Gmsh when it is installed, otherwise the built-in mesher.
    #[default]
    Gmsh,
    BuiltIn,
}

impl Engine {
    pub fn label(self) -> &'static str {
        match self {
            Engine::Gmsh => "Gmsh",
            Engine::BuiltIn => "Built-in",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GmshSettings {
    pub engine: Engine,
    /// Path of gmsh.exe; empty searches for it.
    pub executable: String,
    pub options: Options,
    /// Healing of imported CAD.
    pub heal: HealOptions,
    /// A run is stopped after this long; 0 waits for ever.
    pub time_limit_seconds: u32,
    /// Element size of imported CAD; 0 takes a twentieth of its diagonal.
    pub cad_size: f64,
    /// Fill CAD solids with tetrahedra rather than meshing their surfaces.
    pub cad_solid: bool,
    /// Quadrilaterals on CAD surfaces.
    pub cad_quads: bool,
    /// Parabolic elements on imported CAD (10-node tetrahedra).
    pub cad_parabolic: bool,
    /// Property of the elements made on CAD; 0 is none.
    pub cad_property: u32,
}

impl Default for GmshSettings {
    fn default() -> Self {
        GmshSettings {
            engine: Engine::Gmsh,
            executable: String::new(),
            options: Options::default(),
            heal: HealOptions::default(),
            time_limit_seconds: 0,
            cad_size: 0.0,
            cad_solid: true,
            cad_quads: false,
            cad_parabolic: true,
            cad_property: 0,
        }
    }
}

impl GmshSettings {
    pub fn sanitise(&mut self) {
        self.options.sanitise();
        if !(self.cad_size >= 0.0 && self.cad_size.is_finite()) {
            self.cad_size = 0.0;
        }
        let h = &mut self.heal;
        if !(h.scaling > 0.0 && h.scaling.is_finite()) {
            h.scaling = 1.0;
        }
        if h.tolerance.is_some_and(|t| !(t > 0.0 && t.is_finite())) {
            h.tolerance = None;
        }
    }
}
