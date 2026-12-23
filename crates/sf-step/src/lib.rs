//! CAD import. [`import_step`] reads a STEP file (AP203, AP214, AP242
//! boundary representations) into `sf-geom` geometry. What is supported is
//! listed in `docs/GEOMETRY.md`; every entity type not used is counted in the
//! report. IGES is not supported (see [`iges`]).

pub mod iges;
pub mod parse;
mod translate;

pub use parse::{Limits, StepError};

use sf_geom::{Geometry, Id};
use std::collections::BTreeMap;

/// The length unit the model is wanted in.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum UnitChoice {
    /// The numbers of the file, unchanged.
    #[default]
    AsInFile,
    Millimetre,
    Metre,
    Inch,
    /// The file's numbers times this.
    Factor(f64),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Options {
    pub unit: UnitChoice,
    /// Vertices and edges this close (model units) are made one; 0 takes the
    /// file's stated accuracy.
    pub heal_tolerance: f64,
    /// Import solids.
    pub solids: bool,
    /// Import surface bodies (shells that are not solids).
    pub surfaces: bool,
    /// Most placements of parts in an assembly.
    pub max_instances: usize,
    pub limits: Limits,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            unit: UnitChoice::AsInFile,
            heal_tolerance: 0.0,
            solids: true,
            surfaces: true,
            max_instances: 1000,
            limits: Limits::default(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct ImportReport {
    pub schema: String,
    /// The file's length unit as named there.
    pub length_unit: String,
    /// Millimetres per file unit, when known.
    pub unit_millimetres: Option<f64>,
    /// What the file's numbers were multiplied by.
    pub scale: f64,
    pub heal_tolerance: f64,
    pub entities: usize,
    pub points: usize,
    pub curves: usize,
    pub surfaces: usize,
    pub solids: usize,
    pub merged_edges: usize,
    pub faces_failed: usize,
    /// Entity types not translated, with how many of each.
    pub not_translated: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        let unit = if self.length_unit.is_empty() {
            "not stated"
        } else {
            &self.length_unit
        };
        format!(
            "{} solid(s), {} surface(s), {} curve(s), {} point(s) from {} entities; file length unit {unit}, numbers multiplied by {}",
            self.solids, self.surfaces, self.curves, self.points, self.entities, self.scale
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct Import {
    pub geometry: Geometry,
    pub solids: Vec<Id>,
    /// The name of each solid.
    pub titles: Vec<String>,
    pub report: ImportReport,
}

/// Reads a STEP file. `progress` gets the fraction done and what is being
/// done, and may cancel by returning `false`.
pub fn import_step(
    bytes: &[u8],
    options: &Options,
    progress: &dyn Fn(f32, &str) -> bool,
) -> Result<Import, StepError> {
    let exchange = parse::parse(bytes, options.limits, &|f| {
        progress(f * 0.3, "reading the file")
    })?;
    translate::translate(&exchange, options, progress)
}
