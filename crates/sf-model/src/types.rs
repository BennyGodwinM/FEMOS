//! The neutral model: every solver translator reads and writes these types.
//!
//! FROZEN CONTRACT. Other crates compile against this file. Additions (new
//! fields with `#[serde(default)]`, new enum variants, new methods) are fine;
//! renames and removals are not. See docs/ARCHITECTURE.md.
//!
//! Conventions
//! - Entity ids are the user-visible ids (`Id`), kept in `BTreeMap`s so listing
//!   order is id order. Id 0 means "none" / "basic coordinate system".
//! - Numbers carry no units. `Model::units` is a label only.
//! - Element node order follows Nastran (CQUAD4 G1..G4, CTETRA G1..G10, ...).
//! - Angles are in degrees.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Id = u32;
pub type V3 = [f64; 3];

/// A set of the six nodal degrees of freedom. Bit 0 is T1 ... bit 5 is R3.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug, Serialize, Deserialize)]
pub struct Dofs(pub u8);

impl Dofs {
    pub const NONE: Dofs = Dofs(0);
    pub const ALL: Dofs = Dofs(0b11_1111);
    pub const TRANSLATIONS: Dofs = Dofs(0b00_0111);
    pub const ROTATIONS: Dofs = Dofs(0b11_1000);

    /// `dof` is 1..=6.
    pub fn has(self, dof: u8) -> bool {
        (1..=6).contains(&dof) && self.0 & (1 << (dof - 1)) != 0
    }
    pub fn with(self, dof: u8) -> Dofs {
        if (1..=6).contains(&dof) {
            Dofs(self.0 | 1 << (dof - 1))
        } else {
            self
        }
    }
    pub fn is_empty(self) -> bool {
        self.0 & 0b11_1111 == 0
    }
    /// Nastran digit string: "123456", "13", "" ...
    pub fn digits(self) -> String {
        (1..=6u8)
            .filter(|d| self.has(*d))
            .map(|d| (b'0' + d) as char)
            .collect()
    }
    /// Parses "123", " 1 3", "0" or "" (both mean none). Any other character is an error.
    pub fn from_digits(s: &str) -> Option<Dofs> {
        let mut out = Dofs::NONE;
        for c in s.chars() {
            match c {
                '1'..='6' => out = out.with(c as u8 - b'0'),
                '0' | ' ' => {}
                _ => return None,
            }
        }
        Some(out)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Dialect {
    Nastran,
    CalculiX,
}

/// Deck text the importer did not understand. Written back unchanged when
/// exporting to the same dialect, so nothing the user had is silently lost.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Passthrough {
    pub dialect: Dialect,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub title: String,
    /// Free-text label such as "N, mm, t, s". Never used in a calculation.
    pub units: String,
    pub coord_systems: BTreeMap<Id, CoordSys>,
    pub nodes: BTreeMap<Id, Node>,
    pub elements: BTreeMap<Id, Element>,
    pub properties: BTreeMap<Id, Property>,
    pub materials: BTreeMap<Id, Material>,
    pub load_sets: BTreeMap<Id, LoadSet>,
    pub load_combinations: BTreeMap<Id, LoadCombination>,
    pub constraint_sets: BTreeMap<Id, ConstraintSet>,
    pub groups: BTreeMap<Id, Group>,
    pub analyses: BTreeMap<Id, Analysis>,
    pub passthrough: Vec<Passthrough>,
    /// Time and frequency functions that analyses apply load sets with.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub functions: BTreeMap<Id, Function>,
    /// Points, curves and surfaces, their mesh links, and loads and
    /// constraints applied to them. Left out of files that have none.
    #[serde(default, skip_serializing_if = "sf_geom::Geometry::is_empty")]
    pub geometry: sf_geom::Geometry,
    /// Connections between parts (rigid, interpolation, spring, glued, fastener).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub connections: BTreeMap<Id, crate::assembly::Connection>,
    /// Groups whose members follow rules, by group id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_rules: BTreeMap<Id, Vec<crate::assembly::GroupRule>>,
    /// Colours given to elements and properties.
    #[serde(
        default,
        skip_serializing_if = "crate::assembly::EntityColors::is_empty"
    )]
    pub colors: crate::assembly::EntityColors,
    /// Solid element options of `PSOLID` beyond the material, by property id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub solid_options: BTreeMap<Id, SolidOptions>,
    /// Coordinate system and spring location of bush elements, by element id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bush_data: BTreeMap<Id, BushData>,
}

/// `PSOLID` fields 5 to 8, kept as written. An empty field is the solver's
/// default.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SolidOptions {
    /// `IN`: integration network or order ("2", "3", "TWO", "BUBBLE", ...).
    pub integration: String,
    /// `STRESS`: where stresses are reported ("GRID", "GAUSS", ...).
    pub stress: String,
    /// `ISOP`: integration scheme ("REDUCED", "FULL", ...).
    pub isop: String,
    /// `FCTN`: "SMECH" or "PFLUID".
    pub fctn: String,
}

impl SolidOptions {
    pub fn is_blank(&self) -> bool {
        self == &SolidOptions::default()
    }
}

/// `CBUSH` fields that place the element system and the spring.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BushData {
    /// `CID`: element coordinate system, which replaces the orientation vector.
    pub cid: Option<Id>,
    /// `S`: location of the spring along the line from end A to end B (0.5 when
    /// not given).
    pub s: Option<f64>,
    /// `OCID`: system of `offset`; `None` (or -1 on the card) places the spring
    /// by `s` on the line between the ends.
    pub ocid: Option<Id>,
    /// `S1`..`S3`: location of the spring in `ocid`, from end A.
    pub offset: V3,
}

// ---------------------------------------------------------------- geometry

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum CoordKind {
    #[default]
    Rectangular,
    /// (r, theta, z)
    Cylindrical,
    /// (r, theta, phi): theta from the z axis, phi about it
    Spherical,
}

/// Defined Nastran CORD2 style by three points given in `ref_cs`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CoordSys {
    pub id: Id,
    pub title: String,
    pub kind: CoordKind,
    pub ref_cs: Id,
    pub origin: V3,
    /// A point on the +z axis.
    pub z_point: V3,
    /// A point in the x-z plane, on the +x side.
    pub xz_point: V3,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    /// Coordinate system `xyz` is given in.
    pub cs: Id,
    pub xyz: V3,
    /// Coordinate system of this node's displacements, loads and constraints.
    pub out_cs: Id,
    /// Permanent single-point constraints (GRID field 8).
    pub permanent_spc: Dofs,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ElementKind {
    /// 2 nodes, axial + torsion (CROD / CONROD).
    Rod,
    /// 2 nodes, prismatic beam (CBAR).
    Bar,
    /// 2 nodes, general beam (CBEAM).
    Beam,
    /// 1 or 2 nodes, scalar spring (CELAS1 / CELAS2).
    Spring,
    /// 1 or 2 nodes, six-dof spring-damper (CBUSH).
    Bush,
    /// 1 node, concentrated mass (CONM2).
    Mass,
    Tria3,
    Quad4,
    Tria6,
    Quad8,
    /// 4 nodes, shear panel (CSHEAR).
    Shear,
    Tetra4,
    Tetra10,
    Penta6,
    Penta15,
    Hexa8,
    Hexa20,
    /// RBE2: `nodes[0]` is the independent node, the rest are dependent.
    Rigid,
    /// RBE3: `nodes[0]` is the reference (dependent) node, the rest independent.
    Interp,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Element {
    pub id: Id,
    pub kind: ElementKind,
    /// Property id, 0 for kinds that have none (Mass, Rigid, Interp, inline Spring).
    pub pid: Id,
    pub nodes: Vec<Id>,
    pub extra: ElementExtra,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Orient {
    /// Vector in the displacement system of end A.
    Vector(V3),
    /// Third node: the vector runs from end A to it.
    Node(Id),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum MaterialAngle {
    /// Degrees from the element's G1-G2 edge.
    Theta(f64),
    /// Material x is the projection of this coordinate system's x axis.
    Cs(Id),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct InterpTerm {
    pub weight: f64,
    pub dofs: Dofs,
    pub nodes: Vec<Id>,
}

/// Per-element data that is not part of the property.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum ElementExtra {
    #[default]
    None,
    /// Bar, Beam, Bush.
    Line {
        orient: Orient,
        offset_a: V3,
        offset_b: V3,
        pins_a: Dofs,
        pins_b: Dofs,
    },
    /// Tria3, Quad4, Tria6, Quad8.
    Shell {
        material_angle: MaterialAngle,
        z_offset: f64,
        corner_thickness: Option<[f64; 4]>,
    },
    /// `dof_*` is 1..=6, or 0 for a grounded / scalar-point end. `k` is set for CELAS2 (inline stiffness).
    Spring {
        dof_a: u8,
        dof_b: u8,
        k: Option<f64>,
        ge: f64,
        s: f64,
    },
    /// `inertia` is I11, I21, I22, I31, I32, I33 about the mass centre, in `cs`.
    Mass {
        cs: Id,
        mass: f64,
        offset: V3,
        inertia: [f64; 6],
    },
    Rigid {
        dependent_dofs: Dofs,
        alpha: f64,
    },
    /// `Element::nodes` is the reference node followed by every node of every term.
    Interp {
        ref_dofs: Dofs,
        terms: Vec<InterpTerm>,
    },
}

// -------------------------------------------------------------- properties

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Property {
    pub id: Id,
    pub title: String,
    pub data: PropertyData,
}

/// Cross-section constants of a bar or one end of a beam.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BarSection {
    pub area: f64,
    pub i1: f64,
    pub i2: f64,
    pub i12: f64,
    pub j: f64,
    pub nsm: f64,
    /// Stress recovery points C, D, E, F as (y, z) in the element system.
    pub stress_points: [[f64; 2]; 4],
}

/// A named library shape (PBARL / PBEAML / *BEAM SECTION): "BAR", "ROD",
/// "TUBE", "I", "BOX", "L", "T", "CHAN", "Z", "HAT" ... with its dimensions.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SectionShape {
    pub kind: String,
    pub dims: Vec<f64>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Ply {
    pub mid: Id,
    pub thickness: f64,
    pub angle: f64,
    pub output: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum PropertyData {
    Rod {
        mid: Id,
        area: f64,
        j: f64,
        c: f64,
        nsm: f64,
    },
    /// `k1`, `k2`: shear area factors; `None` means infinite shear stiffness.
    Bar {
        mid: Id,
        section: BarSection,
        k1: Option<f64>,
        k2: Option<f64>,
        shape: Option<SectionShape>,
    },
    /// `b` is the far-end section of a tapered beam.
    Beam {
        mid: Id,
        a: BarSection,
        b: Option<BarSection>,
        k1: Option<f64>,
        k2: Option<f64>,
        shape: Option<SectionShape>,
    },
    /// PSHELL. `bend_ratio` is 12I/T^3 (1.0 for a solid plate), `shear_ratio` is Ts/T (0.833333).
    Shell {
        mid: Id,
        thickness: f64,
        mid_bend: Option<Id>,
        bend_ratio: f64,
        mid_shear: Option<Id>,
        shear_ratio: f64,
        nsm: f64,
        z1: Option<f64>,
        z2: Option<f64>,
        mid_coupling: Option<Id>,
    },
    /// PCOMP. `layup` is "" or one of "SYM", "MEM", "BEND", "SMEAR", "SMCORE".
    Laminate {
        plies: Vec<Ply>,
        z0: Option<f64>,
        nsm: f64,
        allowable_shear: f64,
        failure_theory: String,
        tref: f64,
        ge: f64,
        layup: String,
    },
    Solid {
        mid: Id,
        material_cs: Option<Id>,
    },
    Shear {
        mid: Id,
        thickness: f64,
        nsm: f64,
    },
    Spring {
        k: f64,
        ge: f64,
        s: f64,
    },
    Bush {
        k: [f64; 6],
        b: [f64; 6],
        ge: f64,
    },
}

// --------------------------------------------------------------- materials

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Material {
    pub id: Id,
    pub title: String,
    pub data: MaterialData,
    /// Heat transfer constants, when the material has them.
    #[serde(default)]
    pub thermal: Option<Thermal>,
    /// Isotropic hardening: (true stress, plastic strain) points, the first at
    /// zero plastic strain. Empty for a material that stays elastic.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plastic: Vec<[f64; 2]>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Thermal {
    pub conductivity: f64,
    pub specific_heat: f64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum MaterialData {
    /// MAT1. Two of `e`, `g`, `nu` are enough; the third follows from E = 2G(1+nu).
    Isotropic {
        e: Option<f64>,
        g: Option<f64>,
        nu: Option<f64>,
        rho: f64,
        alpha: f64,
        tref: f64,
        ge: f64,
        /// Tension, compression, shear allowables (0 = not given).
        allowables: [f64; 3],
    },
    /// MAT8.
    Orthotropic2d {
        e1: f64,
        e2: f64,
        nu12: f64,
        g12: f64,
        g1z: f64,
        g2z: f64,
        rho: f64,
        alpha: [f64; 2],
        tref: f64,
        /// Xt, Xc, Yt, Yc, S (0 = not given).
        allowables: [f64; 5],
        ge: f64,
    },
    /// MAT2. `g` is G11, G12, G13, G22, G23, G33.
    Anisotropic2d {
        g: [f64; 6],
        rho: f64,
        alpha: [f64; 3],
        tref: f64,
        ge: f64,
        allowables: [f64; 3],
    },
    /// Engineering constants: `e` = E1,E2,E3; `nu` = nu12,nu23,nu31; `g` = G12,G23,G31.
    Orthotropic3d {
        e: [f64; 3],
        nu: [f64; 3],
        g: [f64; 3],
        rho: f64,
        alpha: [f64; 3],
        tref: f64,
        ge: f64,
    },
}

// ------------------------------------------------------ loads, constraints

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct LoadSet {
    pub id: Id,
    pub title: String,
    pub loads: Vec<Load>,
}

/// Nastran LOAD card: overall `scale` times the sum of `(factor, load set id)`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct LoadCombination {
    pub id: Id,
    pub title: String,
    pub scale: f64,
    pub terms: Vec<(f64, Id)>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Load {
    /// Components of the force in `cs` (magnitude already multiplied in).
    Force {
        node: Id,
        cs: Id,
        vector: V3,
    },
    Moment {
        node: Id,
        cs: Id,
        vector: V3,
    },
    /// Normal pressure on a shell, or on the solid face holding `face` (a corner
    /// node and the diagonally opposite node, as PLOAD4 G1 and G3/G4).
    /// `direction` overrides the normal: a coordinate system and a vector in it.
    Pressure {
        element: Id,
        pressure: f64,
        face: Option<(Id, Id)>,
        direction: Option<(Id, V3)>,
    },
    /// Acceleration vector in `cs`, applied to the whole model.
    Gravity {
        cs: Id,
        accel: V3,
    },
    NodalTemperature {
        node: Id,
        temperature: f64,
    },
    DefaultTemperature {
        temperature: f64,
    },
    /// Enforced motion of constrained dofs (SPCD).
    EnforcedDisplacement {
        node: Id,
        dofs: Dofs,
        value: f64,
    },
    /// Spin about `axis` (in `cs`) through `node`, `omega` in revolutions per unit time (RFORCE).
    RotationalVelocity {
        node: Id,
        cs: Id,
        omega: f64,
        axis: V3,
    },
    /// Heat into a node per unit time (CFLUX).
    HeatSource {
        node: Id,
        power: f64,
    },
    /// Heat into a solid face or a shell surface per unit area and time;
    /// `face` as for Pressure. `bottom` picks the surface of a shell (against
    /// its normal) and means nothing for a solid.
    HeatFlux {
        element: Id,
        face: Option<(Id, Id)>,
        flux: f64,
        #[serde(default)]
        bottom: bool,
    },
    /// Film condition on a solid face or a shell surface:
    /// q = coefficient (ambient - T). With a `function` of temperature the
    /// coefficient is multiplied by its value at the surface temperature.
    Convection {
        element: Id,
        face: Option<(Id, Id)>,
        coefficient: f64,
        ambient: f64,
        #[serde(default)]
        bottom: bool,
        #[serde(default)]
        function: Option<Id>,
    },
    /// Radiation from a solid face or a shell surface to surroundings at
    /// `ambient`: q = emissivity sigma ((ambient - zero)^4 - (T - zero)^4).
    Radiation {
        element: Id,
        face: Option<(Id, Id)>,
        emissivity: f64,
        ambient: f64,
        #[serde(default)]
        bottom: bool,
    },
    /// Heat generated inside an element per unit volume and time.
    HeatGeneration {
        element: Id,
        power: f64,
    },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Spc {
    pub node: Id,
    pub dofs: Dofs,
    /// Enforced value, normally 0.
    pub value: f64,
}

/// One multi-point constraint equation: sum of coefficient * u(node, dof) = 0.
/// The first term is the dependent one.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Equation {
    /// (node, dof 1..=6, coefficient)
    pub terms: Vec<(Id, u8, f64)>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ConstraintSet {
    pub id: Id,
    pub title: String,
    pub spcs: Vec<Spc>,
    pub equations: Vec<Equation>,
}

/// A named selection. Importers also turn deck sets (SET, *NSET, *ELSET) into groups.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Group {
    pub id: Id,
    pub title: String,
    pub nodes: BTreeSet<Id>,
    pub elements: BTreeSet<Id>,
}

// ---------------------------------------------------------------- analyses

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum AnalysisKind {
    Static,
    /// Normal modes. `method` is solver wording ("LANCZOS", "GIV", ...) or "" for the solver default.
    Modes {
        count: u32,
        f_min: Option<f64>,
        f_max: Option<f64>,
        method: String,
    },
    /// Linear buckling about the subcase's static load.
    Buckling {
        count: u32,
    },
    NonlinearStatic {
        large_displacement: bool,
        initial_increment: f64,
        max_increments: u32,
    },
    SteadyHeat,
    FrequencyResponse {
        f_start: f64,
        f_end: f64,
        steps: u32,
        damping: f64,
    },
    Transient {
        time_step: f64,
        steps: u32,
        damping: f64,
    },
    /// Transient heat conduction over `steps` increments of `time_step`.
    TransientHeat {
        time_step: f64,
        steps: u32,
    },
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Subcase {
    pub id: Id,
    pub title: String,
    /// A load set id or a load combination id.
    pub load_set: Option<Id>,
    pub constraint_set: Option<Id>,
    /// Constraint set whose `equations` apply (Nastran MPC = ...).
    pub mpc_set: Option<Id>,
    /// Load set holding the temperatures.
    pub temperature_set: Option<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputRequests {
    pub displacement: bool,
    pub constraint_forces: bool,
    pub applied_loads: bool,
    pub stress: bool,
    pub strain: bool,
    pub element_forces: bool,
    pub strain_energy: bool,
    /// Grid point force balance (Nastran GPFORCE), for freebody displays.
    pub grid_point_forces: bool,
}

impl Default for OutputRequests {
    fn default() -> Self {
        OutputRequests {
            displacement: true,
            constraint_forces: true,
            applied_loads: false,
            stress: true,
            strain: false,
            element_forces: true,
            strain_energy: false,
            grid_point_forces: false,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Analysis {
    pub id: Id,
    pub title: String,
    /// Solver key: "mystran", "calculix", "nastran95", ...
    pub solver: String,
    pub kind: AnalysisKind,
    pub subcases: Vec<Subcase>,
    pub outputs: OutputRequests,
    /// Solver parameters by name (Nastran PARAM, ...), written as given.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// Text the user wants added to the deck verbatim. Never altered.
    #[serde(default)]
    pub extra_lines: Vec<String>,
    /// Solution-method choices; the default leaves everything to the solver.
    #[serde(default)]
    pub solution: SolutionOptions,
    /// Increments, damping, functions and initial conditions.
    #[serde(default)]
    pub settings: AnalysisSettings,
}

/// A static analysis with no solver and no subcase, for `..Default::default()`.
impl Default for Analysis {
    fn default() -> Self {
        Analysis {
            id: 0,
            title: String::new(),
            solver: String::new(),
            kind: AnalysisKind::Static,
            subcases: Vec::new(),
            outputs: OutputRequests::default(),
            params: BTreeMap::new(),
            extra_lines: Vec::new(),
            solution: SolutionOptions::default(),
            settings: AnalysisSettings::default(),
        }
    }
}

/// How element mass is formed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MassFormulation {
    Lumped,
    Coupled,
}

/// Solution-method choices. Every field is optional and `None` means "leave it
/// to the solver"; with everything unset the deck and the process are the same
/// as without this struct.
///
/// Which values a solver offers is listed in `sf_solve::SolverDef::methods`.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SolutionOptions {
    /// A `sf_solve::MethodOption::value` of the equation-solver field, such as
    /// `"banded"` or `"iterative-scaling"`.
    pub equation_solver: Option<String>,
    /// Processor threads. 0 is treated as unset.
    pub threads: Option<u32>,
    /// Eigenvalue extraction method for modes and buckling (`"LANCZOS"`,
    /// `"MGIV"`, ...). Wins over the method named in [`AnalysisKind::Modes`].
    pub eigen_method: Option<String>,
    /// Mass formulation, where the solver has a choice.
    pub mass: Option<MassFormulation>,
    /// Solver-specific settings, written as given. MYSTRAN: `PARAM` name and
    /// value. CalculiX: environment variable name and value. A `PARAM` set on
    /// the analysis itself wins over the same name here.
    pub extra: BTreeMap<String, String>,
    /// CalculiX: solve linear shells (3 and 4 nodes) as quadratic ones (S6,
    /// S8R) on a temporary copy of the model, the results being brought back to
    /// the original nodes. `None` follows `sf_solve::QUADRATIC_SHELLS_DEFAULT`.
    #[serde(default)]
    pub quadratic_shells: Option<bool>,
    /// CalculiX: let the SPOOLES factorisation run on more than one thread.
    /// The bundled build then gives wrong results now and then.
    #[serde(default)]
    pub allow_multithreaded_spooles: bool,
    /// Element formulation by solver and element kind, keyed "<solver>:<Kind>"
    /// (`"calculix:Hexa8"` = `"C3D8I"`, `"mystran:Hexa8"` = `"IN=3"`). A kind with
    /// no entry takes the default of `sf_solve::formulations`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub elements: BTreeMap<String, String>,
}

// -------------------------------------------------- time and frequency data

/// What the abscissa of a [`Function`] is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum FunctionDomain {
    /// Time (Nastran TABLEDi, CalculiX *AMPLITUDE).
    #[default]
    Time,
    /// Frequency in cycles per time unit.
    Frequency,
    /// Temperature, for a film coefficient that depends on it.
    Temperature,
}

/// A factor against time or frequency, joined point to point by straight lines
/// on linear or logarithmic axes (the four TABLED1 cases).
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Function {
    pub id: Id,
    pub title: String,
    pub domain: FunctionDomain,
    /// (abscissa, factor), abscissa increasing. Held constant outside.
    pub points: Vec<[f64; 2]>,
    /// Interpolate along the logarithm of the abscissa.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub x_log: bool,
    /// Interpolate the logarithm of the factor.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub y_log: bool,
}

impl Function {
    /// The factor at `x`: interpolated between points, constant outside them. A
    /// logarithmic axis applies to a segment only where both of its ends are
    /// positive on that axis; the segment is linear otherwise.
    /// `None` for a function with no points.
    pub fn value(&self, x: f64) -> Option<f64> {
        let first = self.points.first()?;
        let mut last = first;
        for p in &self.points {
            if x <= p[0] {
                if p[0] == last[0] {
                    return Some(p[1]);
                }
                let t = if self.x_log && last[0] > 0.0 && x > 0.0 {
                    (x / last[0]).ln() / (p[0] / last[0]).ln()
                } else {
                    (x - last[0]) / (p[0] - last[0])
                };
                return Some(if self.y_log && last[1] > 0.0 && p[1] > 0.0 {
                    last[1] * (p[1] / last[1]).powf(t)
                } else {
                    last[1] + t * (p[1] - last[1])
                });
            }
            last = p;
        }
        Some(last[1])
    }

    /// Points that straight lines on linear axes can stand in for the function
    /// with: each segment of a logarithmic function is cut into `pieces`.
    pub fn linearised(&self, pieces: u32) -> Vec<[f64; 2]> {
        if !(self.x_log || self.y_log) || pieces < 2 {
            return self.points.clone();
        }
        let mut out: Vec<[f64; 2]> = self.points.first().copied().into_iter().collect();
        for w in self.points.windows(2) {
            let ([a, _], [b, end]) = (w[0], w[1]);
            if b > a {
                for i in 1..pieces {
                    let s = f64::from(i) / f64::from(pieces);
                    let x = if self.x_log && a > 0.0 {
                        a * (b / a).powf(s)
                    } else {
                        a + s * (b - a)
                    };
                    if let Some(y) = self.value(x) {
                        out.push([x, y]);
                    }
                }
            }
            out.push([b, end]);
        }
        out
    }
}

/// How a dynamic response is computed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum DynamicMethod {
    /// Superposition of the retained normal modes.
    #[default]
    Modal,
    /// Direct integration of the equations of motion.
    Direct,
}

/// Critical damping ratio of a range of modes (numbered from 1).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ModalDamping {
    pub first_mode: u32,
    pub last_mode: u32,
    pub ratio: f64,
}

/// What the values of a damping table against frequency are (TABDMP1 TYPE).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum DampingForm {
    /// Fraction of critical damping (CRIT).
    #[default]
    Critical,
    /// Quality factor Q; the critical ratio is 1 / (2 Q).
    Q,
    /// Structural damping G; the critical ratio is G / 2.
    Structural,
}

impl DampingForm {
    /// The fraction of critical damping a table value stands for.
    pub fn critical_ratio(self, value: f64) -> f64 {
        match self {
            DampingForm::Critical => value,
            DampingForm::Q if value > 0.0 => 0.5 / value,
            DampingForm::Q => 0.0,
            DampingForm::Structural => 0.5 * value,
        }
    }
}

/// Modal damping tabulated against frequency: each retained mode takes the
/// value of the function at its own natural frequency.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FrequencyDamping {
    /// A [`Function`] of frequency.
    pub function: Id,
    pub form: DampingForm,
}

/// Everything about an analysis beyond its [`AnalysisKind`]. `None` / empty
/// means the solver's own default.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisSettings {
    /// Period of a nonlinear static step (unset: 1, the load factor).
    pub step_time: Option<f64>,
    pub min_increment: Option<f64>,
    pub max_increment: Option<f64>,
    /// Keep the increment fixed (CalculiX DIRECT).
    pub fixed_increment: bool,
    /// Write results every n-th increment.
    pub output_every: Option<u32>,
    /// Convergence tolerance on the largest residual force, relative.
    pub residual_tolerance: Option<f64>,
    /// Convergence tolerance on the largest correction, relative.
    pub correction_tolerance: Option<f64>,
    /// Modes: solve the subcase loads first and include their stress stiffness.
    pub prestressed: bool,
    /// Frequency response and transient.
    pub method: DynamicMethod,
    /// Modes retained for a modal solution.
    pub modes: Option<u32>,
    /// Damping ratios by mode range. Where empty, the uniform ratio of the
    /// [`AnalysisKind`] applies.
    pub damping_table: Vec<ModalDamping>,
    /// Uniform structural damping coefficient G of a modal solution, on top of
    /// the damping ratios. Solved as the viscous ratio G/2 of every mode, which
    /// is exact at each resonance.
    pub structural_damping: Option<f64>,
    /// Rayleigh damping C = alpha M + beta K.
    pub rayleigh: Option<[f64; 2]>,
    /// Load set id -> function id: that set is multiplied by the function.
    pub load_functions: BTreeMap<Id, Id>,
    /// Clustering of response frequencies towards the natural ones (1: none).
    pub frequency_bias: Option<f64>,
    /// Uniform temperature of the initial state.
    pub initial_temperature: Option<f64>,
    /// Transient: the materials follow their yield curves (a nonlinear
    /// solution). Off, a transient analysis is linear and the curves are left
    /// out. Only a solver that integrates explicitly takes it.
    pub plasticity: bool,
    /// Initial velocity of every node, basic system (direct transient).
    pub initial_velocity: Option<V3>,
    /// Modal damping against frequency; takes the place of the ratios by mode
    /// range and of the uniform ratio.
    pub frequency_damping: Option<FrequencyDamping>,
    /// Stefan-Boltzmann constant in the model's units, for radiation.
    pub stefan_boltzmann: Option<f64>,
    /// Absolute zero on the model's temperature scale, for radiation.
    pub absolute_zero: Option<f64>,
    /// Response frequencies listed one by one (Nastran FREQ, FREQ1, FREQ2),
    /// rising. The range of the analysis kind spans them.
    pub frequencies: Vec<f64>,
    /// Most solver passes of a temperature-dependent film coefficient.
    pub film_passes: Option<u32>,
    /// Relative change of the film coefficient at which the passes stop.
    pub film_tolerance: Option<f64>,
}

impl Load {
    /// The element and face of a load that acts on an element face.
    pub fn face_target(&self) -> Option<(Id, Option<(Id, Id)>)> {
        match *self {
            Load::Pressure { element, face, .. }
            | Load::HeatFlux { element, face, .. }
            | Load::Radiation { element, face, .. }
            | Load::Convection { element, face, .. } => Some((element, face)),
            _ => None,
        }
    }

    /// As [`Load::face_target`], for editing.
    pub fn face_target_mut(&mut self) -> Option<(&mut Id, &mut Option<(Id, Id)>)> {
        match self {
            Load::Pressure { element, face, .. }
            | Load::HeatFlux { element, face, .. }
            | Load::Radiation { element, face, .. }
            | Load::Convection { element, face, .. } => Some((element, face)),
            _ => None,
        }
    }
}

impl PropertyData {
    /// Every material the property refers to.
    pub fn material_ids(&self) -> Vec<Id> {
        match self {
            PropertyData::Rod { mid, .. }
            | PropertyData::Bar { mid, .. }
            | PropertyData::Beam { mid, .. }
            | PropertyData::Solid { mid, .. }
            | PropertyData::Shear { mid, .. } => vec![*mid],
            PropertyData::Shell {
                mid,
                mid_bend,
                mid_shear,
                mid_coupling,
                ..
            } => [Some(*mid), *mid_bend, *mid_shear, *mid_coupling]
                .into_iter()
                .flatten()
                .collect(),
            PropertyData::Laminate { plies, .. } => plies.iter().map(|p| p.mid).collect(),
            PropertyData::Spring { .. } | PropertyData::Bush { .. } => Vec::new(),
        }
    }
}
