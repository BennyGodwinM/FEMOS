//! The element formulation each solver is given for each FEMOS element
//! kind. This table is the one source of the defaults: Analyze, Preview, Export
//! and the benchmark suite all go through [`element_type`]. The evidence for
//! the defaults of the solids is in `docs/BENCHMARKS.md`, "Solid element
//! formulations".

use sf_model::{ElementKind, SolutionOptions};

/// One choice of a formulation: the text the solver knows it by, and what it is.
pub type Choice = (&'static str, &'static str);

/// The formulations one solver offers for one element kind.
#[derive(Debug)]
pub struct Formulation {
    pub solver: &'static str,
    pub kind: ElementKind,
    pub choices: &'static [Choice],
    pub default: &'static str,
}

impl Formulation {
    /// The key this entry has in `SolutionOptions::elements`.
    pub fn key(&self) -> String {
        key(self.solver, self.kind)
    }
}

/// `"<solver>:<Kind>"`.
pub fn key(solver: &str, kind: ElementKind) -> String {
    format!("{solver}:{}", kind.name())
}

const HEXA8: &[Choice] = &[
    ("C3D8I", "Incompatible modes: accurate in bending"),
    ("C3D8", "Full integration: stiff in bending (shear locking)"),
    (
        "C3D8R",
        "Reduced integration with hourglass control: soft on coarse meshes",
    ),
];
const HEXA20: &[Choice] = &[
    ("C3D20", "Full integration"),
    (
        "C3D20R",
        "Reduced integration: spurious modes with one element through a section",
    ),
];
const TETRA10: &[Choice] = &[
    ("C3D10", "10-node tetrahedron"),
    (
        "C3D10T",
        "As C3D10, with temperatures interpolated linearly (thermal stress)",
    ),
];
const STRESS_AT: &[Choice] = &[
    ("CENTER", "Shell stresses at element centres"),
    (
        "CORNER",
        "Stresses at centres and corners: STRESS(CORNER) and STRAIN(CORNER)",
    ),
];
const PSOLID_IN: &[Choice] = &[
    ("IN=2", "PSOLID IN=2: reduced integration"),
    ("IN=3", "PSOLID IN=3: full integration"),
    (
        "ISOP=FULL",
        "PSOLID ISOP=FULL: full integration, stiff in bending",
    ),
];

macro_rules! entry {
    ($solver:literal, $kind:ident, $choices:expr, $default:literal) => {
        Formulation {
            solver: $solver,
            kind: ElementKind::$kind,
            choices: $choices,
            default: $default,
        }
    };
}

static TABLE: &[Formulation] = &[
    entry!("calculix", Hexa8, HEXA8, "C3D8I"),
    entry!("calculix", Hexa20, HEXA20, "C3D20R"),
    entry!(
        "calculix",
        Tetra4,
        &[("C3D4", "4-node tetrahedron")],
        "C3D4"
    ),
    entry!("calculix", Tetra10, TETRA10, "C3D10"),
    entry!("calculix", Penta6, &[("C3D6", "6-node wedge")], "C3D6"),
    entry!("calculix", Penta15, &[("C3D15", "15-node wedge")], "C3D15"),
    entry!(
        "calculix",
        Quad4,
        &[("S4", "Full integration"), ("S4R", "Reduced integration")],
        "S4"
    ),
    entry!(
        "calculix",
        Quad8,
        &[("S8R", "Reduced integration"), ("S8", "Full integration")],
        "S8R"
    ),
    entry!("calculix", Tria3, &[("S3", "3-node shell")], "S3"),
    entry!("calculix", Tria6, &[("S6", "6-node shell")], "S6"),
    entry!("mystran", Hexa8, PSOLID_IN, "IN=2"),
    entry!("mystran", Quad4, STRESS_AT, "CENTER"),
    entry!("code_aster", Hexa20, sf_aster::HEXA20_CHOICES, "3D"),
    entry!("code_aster", Tria3, sf_aster::SHELL_CHOICES, "DKT"),
    entry!("code_aster", Quad4, sf_aster::SHELL_CHOICES, "DKT"),
    entry!("code_aster", Bar, sf_aster::BEAM_CHOICES, "POU_D_E"),
    entry!("code_aster", Beam, sf_aster::BEAM_CHOICES, "POU_D_E"),
];

/// Every entry of one solver.
pub fn formulations(solver: &str) -> impl Iterator<Item = &'static Formulation> + '_ {
    TABLE.iter().filter(move |f| f.solver == solver)
}

/// The entry of a solver for an element kind, if it has one.
pub fn formulation(solver: &str, kind: ElementKind) -> Option<&'static Formulation> {
    TABLE.iter().find(|f| f.solver == solver && f.kind == kind)
}

/// What the analysis chose for this kind, when it is one the solver offers.
pub fn chosen(solver: &str, kind: ElementKind, solution: &SolutionOptions) -> Option<&'static str> {
    let f = formulation(solver, kind)?;
    let wanted = solution.elements.get(&f.key())?;
    f.choices
        .iter()
        .map(|c| c.0)
        .find(|c| c.eq_ignore_ascii_case(wanted))
}

/// The formulation a deck is written with: the choice, else the default.
pub fn element_type(
    solver: &str,
    kind: ElementKind,
    solution: &SolutionOptions,
) -> Option<&'static str> {
    chosen(solver, kind, solution).or_else(|| formulation(solver, kind).map(|f| f.default))
}

/// Sets the CalculiX writer's element types. Solids always follow this table;
/// shells follow it only where the analysis chose, so that the shell choices of
/// the deck options stand otherwise.
pub fn apply_calculix(
    options: &mut sf_calculix::Options,
    solution: &SolutionOptions,
    buckling: bool,
) {
    use sf_calculix::{Hexa20Type, Hexa8Type, Quad4Type, Quad8Type, Tetra10Type};
    let solid = |kind| element_type("calculix", kind, solution);
    options.hexa8 = match solid(ElementKind::Hexa8) {
        Some("C3D8") => Hexa8Type::C3D8,
        Some("C3D8R") => Hexa8Type::C3D8R,
        _ => Hexa8Type::C3D8I,
    };
    // With one element through a section C3D20R has spurious modes that come out
    // as buckling factors near zero, so a buckling run takes C3D20 unless told
    // otherwise.
    options.hexa20 = match chosen("calculix", ElementKind::Hexa20, solution) {
        Some("C3D20") => Hexa20Type::C3D20,
        None if buckling => Hexa20Type::C3D20,
        _ => Hexa20Type::C3D20R,
    };
    options.tetra10 = match solid(ElementKind::Tetra10) {
        Some("C3D10T") => Tetra10Type::C3D10T,
        _ => Tetra10Type::C3D10,
    };
    match chosen("calculix", ElementKind::Quad4, solution) {
        Some("S4") => options.quad4 = Quad4Type::S4,
        Some("S4R") => options.quad4 = Quad4Type::S4R,
        _ => {}
    }
    match chosen("calculix", ElementKind::Quad8, solution) {
        Some("S8") => options.quad8 = Quad8Type::S8,
        Some("S8R") => options.quad8 = Quad8Type::S8R,
        _ => {}
    }
}

/// Sets the integration of MYSTRAN's 8-node hexahedra and 6-node wedges (one
/// choice for both: a `PSOLID` holds one). Returns true when the analysis
/// chose, which then overrides what the properties hold.
pub fn apply_mystran(options: &mut sf_nastran::Options, solution: &SolutionOptions) -> bool {
    let choice = element_type("mystran", ElementKind::Hexa8, solution);
    (options.mystran_solid_in, options.mystran_solid_isop) = match choice {
        Some("IN=3") => (Some(3), None),
        Some("ISOP=FULL") => (Some(2), Some("FULL".to_string())),
        _ => (Some(2), None),
    };
    chosen("mystran", ElementKind::Hexa8, solution).is_some()
}

/// The element formulations a deck of `model` is written with, in words
/// ("Hexa8 C3D8I, Quad8 S8R"), for provenance. `calculix` are the writer's
/// options after [`apply_calculix`]; `model` is the model that is written.
pub fn used(
    solver: &str,
    model: &sf_model::Model,
    solution: &SolutionOptions,
    calculix: &sf_calculix::Options,
) -> String {
    let mut kinds: Vec<ElementKind> = model.elements.values().map(|e| e.kind).collect();
    kinds.sort_by_key(|k| k.name());
    kinds.dedup();
    let parts: Vec<String> = kinds
        .into_iter()
        .filter_map(|kind| {
            let written = match (solver, kind) {
                ("calculix", ElementKind::Quad4) => Some(format!("{:?}", calculix.quad4)),
                ("calculix", ElementKind::Quad8) => Some(format!("{:?}", calculix.quad8)),
                ("mystran", ElementKind::Penta6) => {
                    element_type(solver, ElementKind::Hexa8, solution).map(str::to_string)
                }
                ("calculix", ElementKind::Hexa20) => Some(format!("{:?}", calculix.hexa20)),
                _ => element_type(solver, kind, solution).map(str::to_string),
            };
            written.map(|w| format!("{} {w}", kind.name()))
        })
        .collect();
    parts.join(", ")
}

/// Choices of this solver that it does not offer, as messages.
pub fn unknown_choices(solver: &str, solution: &SolutionOptions) -> Vec<String> {
    let prefix = format!("{solver}:");
    solution
        .elements
        .iter()
        .filter(|(key, value)| {
            key.starts_with(&prefix)
                && !formulations(solver).any(|f| {
                    f.key() == **key && f.choices.iter().any(|c| c.0.eq_ignore_ascii_case(value))
                })
        })
        .map(|(key, value)| {
            format!("no element formulation \"{value}\" for {key}: the default is used")
        })
        .collect()
}

/// Asks for CQUAD4 corner stresses and strains in a written MYSTRAN deck, when
/// the analysis chose them.
pub fn mystran_corner_requests(deck: &str, solution: &SolutionOptions) -> Option<String> {
    if element_type("mystran", ElementKind::Quad4, solution) != Some("CORNER") {
        return None;
    }
    let mut bulk = false;
    let lines: Vec<String> = deck
        .lines()
        .map(|line| {
            bulk |= line.trim_start().starts_with("BEGIN BULK");
            let request = line.trim_start();
            let name = ["STRESS", "STRAIN"].into_iter().find(|name| {
                request
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.trim_start().starts_with(['=', '(']))
            });
            match (bulk, name, line.split_once('=')) {
                (false, Some(name), Some((_, set))) => {
                    format!("{name}(CORNER) = {}", set.trim())
                }
                _ => line.to_string(),
            }
        })
        .collect();
    Some(lines.join("\n") + "\n")
}
