//! Results as every solver reader delivers them: a list of result sets (one
//! per subcase, mode, buckling factor or time step), each a list of scalar
//! output vectors over nodes or elements.
//!
//! FROZEN CONTRACT, same rules as `types.rs`.

use crate::types::{Id, V3};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Results {
    pub sets: Vec<ResultSet>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ResultKind {
    Static,
    /// `index` starts at 1.
    Mode {
        index: u32,
        frequency_hz: f64,
        eigenvalue: f64,
    },
    Buckling {
        index: u32,
        factor: f64,
    },
    Step {
        time: f64,
    },
    /// Steady response at one frequency. Vectors with the plain name hold the
    /// real part, those with [`names::IMAGINARY`] appended the imaginary part:
    /// u(t) = Re((re + i im) exp(i 2 pi f t)).
    Frequency {
        frequency_hz: f64,
    },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ResultSet {
    pub title: String,
    /// Subcase (Nastran) or step (CalculiX) number as the solver reported it.
    pub subcase: Id,
    pub kind: ResultKind,
    pub vectors: Vec<OutputVector>,
    /// How the set was computed; `None` for imported or derived results.
    #[serde(default)]
    pub provenance: Option<Provenance>,
    /// Grid point force balance, when the solver printed it.
    #[serde(default)]
    pub grid_forces: Vec<GridForce>,
}

/// What puts a force on a grid point.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ForceSource {
    Element(Id),
    Applied,
    /// A single-point constraint.
    Constraint,
    /// Constraint equations and rigid elements.
    Multipoint,
    Other,
}

/// One row of a grid point force balance: the force and moment `source` puts
/// on `node`, in basic coordinates. The rows of a node sum to zero.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct GridForce {
    pub node: Id,
    pub source: ForceSource,
    pub force: V3,
    pub moment: V3,
}

/// Where an output set came from. Empty fields were not known.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Provenance {
    /// Solver name.
    pub solver: String,
    /// Why the solver is marked experimental; empty when it is not.
    pub experimental: String,
    /// As the solver printed it.
    pub version: String,
    /// The deck that was run.
    pub deck: String,
    pub job_folder: String,
    pub executable: String,
    pub executable_size: u64,
    /// Seconds since 1970 of the executable's last change.
    pub executable_modified: u64,
    /// Solution-method choices in words.
    pub options: String,
    /// Local date and time.
    pub started: String,
    pub ended: String,
    /// Linear shells were solved as quadratic ones.
    pub solved_as_quadratic: bool,
    /// "Applied load versus reactions" of a static set, or why it could not be
    /// checked; empty for other analyses.
    pub equilibrium: String,
}

impl Provenance {
    /// Label and value of everything known, for tables and reports.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let size = (self.executable_size > 0).then(|| {
            format!(
                "{} bytes, modified {} (seconds since 1970)",
                self.executable_size, self.executable_modified
            )
        });
        let mut out = vec![
            ("Solver", self.named()),
            ("Experimental", self.experimental.clone()),
            ("Started", self.started.clone()),
            ("Ended", self.ended.clone()),
            ("Options", self.options.clone()),
            (
                "Shells",
                if self.solved_as_quadratic {
                    "solved as quadratic".to_string()
                } else {
                    String::new()
                },
            ),
            ("Deck", self.deck.clone()),
            ("Job folder", self.job_folder.clone()),
            ("Executable", self.executable.clone()),
            ("Executable file", size.unwrap_or_default()),
            ("Equilibrium", self.equilibrium.clone()),
        ];
        out.retain(|(_, v)| !v.trim().is_empty());
        out
    }

    /// Solver and version, saying when the solver is experimental.
    fn named(&self) -> String {
        let name = format!("{} {}", self.solver, self.version);
        if self.experimental.is_empty() {
            name
        } else {
            format!("{} (experimental)", name.trim_end())
        }
    }

    /// One line: solver, version, start and whether shells were promoted.
    pub fn summary(&self) -> String {
        let mut parts = vec![self.named()];
        if !self.started.is_empty() {
            parts.push(self.started.clone());
        }
        if self.solved_as_quadratic {
            parts.push("solved as quadratic".into());
        }
        parts.join(", ")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Location {
    Node,
    /// One value per element (centroid, or the governing value).
    Element,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Quantity {
    Displacement,
    Rotation,
    ConstraintForce,
    ConstraintMoment,
    AppliedForce,
    AppliedMoment,
    Stress,
    Strain,
    Force,
    Moment,
    Temperature,
    Energy,
    Other,
}

/// One scalar per entity. `ids` is sorted ascending and `values[i]` belongs to `ids[i]`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OutputVector {
    /// One of the names in [`names`] where one applies, so the same quantity
    /// is called the same thing whichever solver produced it.
    pub name: String,
    pub quantity: Quantity,
    pub location: Location,
    pub ids: Vec<Id>,
    pub values: Vec<f64>,
}

impl OutputVector {
    pub fn get(&self, id: Id) -> Option<f64> {
        self.ids.binary_search(&id).ok().map(|i| self.values[i])
    }
    /// Smallest and largest finite value.
    pub fn range(&self) -> Option<(f64, f64)> {
        let mut it = self.values.iter().copied().filter(|v| v.is_finite());
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), v| (lo.min(v), hi.max(v))))
    }
}

impl ResultSet {
    pub fn vector(&self, name: &str) -> Option<&OutputVector> {
        self.vectors.iter().find(|v| v.name == name)
    }
    /// Translation of a node in the basic system, from the T1/T2/T3 vectors.
    pub fn translation(&self, node: Id) -> Option<V3> {
        Some([
            self.vector(names::T1)?.get(node)?,
            self.vector(names::T2)?.get(node)?,
            self.vector(names::T3)?.get(node)?,
        ])
    }
}

impl ResultSet {
    /// The real vectors that have an imaginary partner, with that partner.
    pub fn complex_pairs(&self) -> Vec<(&OutputVector, &OutputVector)> {
        self.vectors
            .iter()
            .filter_map(|im| {
                let name = im.name.strip_suffix(names::IMAGINARY)?;
                Some((self.vector(name)?, im))
            })
            .collect()
    }

    /// Adds magnitude and phase (degrees, -180 to 180) beside every complex
    /// vector, replacing those there before.
    pub fn add_magnitude_phase(&mut self) {
        self.vectors
            .retain(|v| !v.name.ends_with(names::MAGNITUDE) && !v.name.ends_with(names::PHASE));
        let mut added = Vec::new();
        for (re, im) in self.complex_pairs() {
            let magnitude = format!("{}{}", re.name, names::MAGNITUDE);
            let both = || {
                re.ids
                    .iter()
                    .zip(&re.values)
                    .filter_map(|(&id, &a)| Some((id, a, im.get(id)?)))
            };
            added.push(OutputVector {
                name: magnitude,
                quantity: re.quantity,
                location: re.location,
                ids: both().map(|x| x.0).collect(),
                values: both().map(|x| x.1.hypot(x.2)).collect(),
            });
            added.push(OutputVector {
                name: format!("{}{}", re.name, names::PHASE),
                quantity: Quantity::Other,
                location: re.location,
                ids: both().map(|x| x.0).collect(),
                values: both().map(|x| x.2.atan2(x.1).to_degrees()).collect(),
            });
        }
        self.vectors.extend(added);
    }

    /// A complex set as it stands at a phase angle: `re cos - im sin`, with the
    /// total translation taken from the three components at that angle.
    pub fn at_phase(&self, degrees: f64) -> ResultSet {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut vectors: Vec<OutputVector> = self
            .complex_pairs()
            .into_iter()
            .map(|(re, im)| OutputVector {
                values: re
                    .ids
                    .iter()
                    .zip(&re.values)
                    .map(|(&id, &a)| a * cos - im.get(id).unwrap_or(0.0) * sin)
                    .collect(),
                ..re.clone()
            })
            .collect();
        let mut set = ResultSet {
            title: format!("{}, phase {degrees} deg", self.title),
            subcase: self.subcase,
            kind: self.kind.clone(),
            vectors: Vec::new(),
            provenance: self.provenance.clone(),
            grid_forces: Vec::new(),
        };
        let parts = [names::T1, names::T2, names::T3].map(|n| vectors.iter().find(|v| v.name == n));
        if let [Some(x), Some(y), Some(z)] = parts {
            let values = x
                .ids
                .iter()
                .zip(&x.values)
                .map(|(&id, &a)| {
                    let b = y.get(id).unwrap_or(0.0);
                    a.hypot(b).hypot(z.get(id).unwrap_or(0.0))
                })
                .collect();
            let total = OutputVector {
                name: names::T_TOTAL.to_string(),
                values,
                ..x.clone()
            };
            vectors.push(total);
        }
        set.vectors = vectors;
        set
    }
}

/// Standard output vector names. Readers must use these, and must deliver
/// nodal vectors in the basic coordinate system.
pub mod names {
    pub const T1: &str = "T1 Translation";
    pub const T2: &str = "T2 Translation";
    pub const T3: &str = "T3 Translation";
    pub const T_TOTAL: &str = "Total Translation";
    pub const R1: &str = "R1 Rotation";
    pub const R2: &str = "R2 Rotation";
    pub const R3: &str = "R3 Rotation";
    pub const R_TOTAL: &str = "Total Rotation";
    pub const CF1: &str = "T1 Constraint Force";
    pub const CF2: &str = "T2 Constraint Force";
    pub const CF3: &str = "T3 Constraint Force";
    pub const CF_TOTAL: &str = "Total Constraint Force";
    /// Velocity of a node in the basic system, and its magnitude.
    pub const VELOCITY: [&str; 4] = [
        "T1 Velocity",
        "T2 Velocity",
        "T3 Velocity",
        "Total Velocity",
    ];
    pub const CM1: &str = "R1 Constraint Moment";
    pub const CM2: &str = "R2 Constraint Moment";
    pub const CM3: &str = "R3 Constraint Moment";
    pub const CM_TOTAL: &str = "Total Constraint Moment";
    pub const TEMPERATURE: &str = "Temperature";
    /// Suffix of the imaginary part of a complex result.
    pub const IMAGINARY: &str = " (Imaginary)";
    /// Suffixes of what follows from the two parts of a complex result.
    pub const MAGNITUDE: &str = " (Magnitude)";
    pub const PHASE: &str = " (Phase)";
    pub const PLASTIC_STRAIN: &str = "Equivalent Plastic Strain";
    pub const HEAT_FLUX_X: &str = "X Heat Flux";
    pub const HEAT_FLUX_Y: &str = "Y Heat Flux";
    pub const HEAT_FLUX_Z: &str = "Z Heat Flux";
    pub const HEAT_FLUX_TOTAL: &str = "Total Heat Flux";
    pub const REACTION_HEAT: &str = "Reaction Heat Flux";

    // Shells: `{face}` is "Top" (z2, +normal side) or "Bot" (z1).
    // Stress components are in the element coordinate system.
    pub fn plate(face: &str, what: &str) -> String {
        format!("Plate {face} {what}")
    }
    pub const X_NORMAL_STRESS: &str = "X Normal Stress";
    pub const Y_NORMAL_STRESS: &str = "Y Normal Stress";
    pub const Z_NORMAL_STRESS: &str = "Z Normal Stress";
    pub const XY_SHEAR_STRESS: &str = "XY Shear Stress";
    pub const YZ_SHEAR_STRESS: &str = "YZ Shear Stress";
    pub const ZX_SHEAR_STRESS: &str = "ZX Shear Stress";
    pub const MAJOR_PRINCIPAL_STRESS: &str = "MajorPrn Stress";
    pub const MINOR_PRINCIPAL_STRESS: &str = "MinorPrn Stress";
    pub const VON_MISES_STRESS: &str = "VonMises Stress";

    // Solids: components in the basic system unless the solver says otherwise.
    pub fn solid(what: &str) -> String {
        format!("Solid {what}")
    }

    // Layered (composite) shells: one vector per ply, in the ply's material axes
    // (1 along the fibre). Ply 1 is the bottom (-z) ply; values are those the
    // solver reports for the ply (MYSTRAN: one station, at mid-thickness).
    pub const PLY_STRESSES: [&str; 6] = [
        "Fibre Stress",
        "Matrix Stress",
        "12 Shear Stress",
        "13 Shear Stress",
        "23 Shear Stress",
        "VonMises Stress",
    ];
    pub const PLY_STRAINS: [&str; 6] = [
        "Fibre Strain",
        "Matrix Strain",
        "12 Shear Strain",
        "13 Shear Strain",
        "23 Shear Strain",
        "VonMises Strain",
    ];
    /// `what` is one of [`PLY_STRESSES`] or [`PLY_STRAINS`]; `ply` starts at 1.
    pub fn ply(ply: u32, what: &str) -> String {
        format!("Ply {ply} {what}")
    }
    /// The same quantity at a corner of an element, where the solver reports
    /// corners apart from the centre; `corner` starts at 1 and counts in the
    /// element's node order.
    pub fn corner(name: &str, corner: usize) -> String {
        format!("{name} Corner {corner}")
    }

    // Line elements.
    pub const ROD_AXIAL_STRESS: &str = "Rod Axial Stress";
    pub const ROD_AXIAL_FORCE: &str = "Rod Axial Force";
    pub const ROD_TORQUE: &str = "Rod Torque";
    pub const BAR_A_MAX_STRESS: &str = "Bar EndA Max Comb Stress";
    pub const BAR_A_MIN_STRESS: &str = "Bar EndA Min Comb Stress";
    pub const BAR_B_MAX_STRESS: &str = "Bar EndB Max Comb Stress";
    pub const BAR_B_MIN_STRESS: &str = "Bar EndB Min Comb Stress";
    pub const BAR_AXIAL_STRESS: &str = "Bar Axial Stress";
    pub const BAR_AXIAL_FORCE: &str = "Bar Axial Force";
    pub const BAR_A_MOMENT_1: &str = "Bar EndA Plane1 Moment";
    pub const BAR_A_MOMENT_2: &str = "Bar EndA Plane2 Moment";
    pub const BAR_B_MOMENT_1: &str = "Bar EndB Plane1 Moment";
    pub const BAR_B_MOMENT_2: &str = "Bar EndB Plane2 Moment";
    pub const BAR_SHEAR_1: &str = "Bar Plane1 Shear Force";
    pub const BAR_SHEAR_2: &str = "Bar Plane2 Shear Force";
    pub const BAR_TORQUE: &str = "Bar Torque";
    pub const SPRING_FORCE: &str = "Spring Force";
}

/// What a solver run reported, as its result reader understood the solver's
/// own log text. `ok` is the solver's verdict, not the exit code.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct JobStatus {
    pub ok: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}
