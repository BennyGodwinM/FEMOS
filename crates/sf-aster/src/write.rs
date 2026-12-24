//! The writer: `study.mail`, `study.comm` and the `.export` file.
//!
//! Sources: mesh file U3.01.00; `LIRE_MAILLAGE` U4.21.01; `MODI_MAILLAGE`
//! U4.23.04; `AFFE_MODELE` U4.41.01; `AFFE_CARA_ELEM` U4.42.01;
//! `DEFI_MATERIAU` U4.43.01; `AFFE_MATERIAU` U4.43.03; `AFFE_CHAR_MECA`
//! U4.44.01; `AFFE_CHAR_THER` U4.44.02; `SOLVEUR` U4.50.01; `MECA_STATIQUE`
//! U4.51.01; `CALC_MODES` U4.52.02; `THER_LINEAIRE` U4.54.01;
//! `CALC_MATR_ELEM` U4.61.01; `NUME_DDL` U4.61.11; `ASSE_MATRICE` U4.61.22;
//! `CREA_CHAMP` U4.72.04; `CALC_CHAMP` U4.81.04; `IMPR_RESU` U4.91.01;
//! `DEBUT` U4.11.01; `FIN` U4.11.02; `.export` and `run_aster` U1.04.00.
//! `docs/SOLVERS.md` lists them keyword by keyword.
//!
//! The node order of every element written here is FEMOS's (Nastran) order:
//! the figures of U3.01.00 show the same numbering for TETRA4/10, PENTA6/15 and
//! HEXA8/20. The order of the middle nodes of TRIA6 and QUAD8 (used only as
//! faces of loaded quadratic solids) is unverified without the executable.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use sf_model::coords::Frames;
use sf_model::topology::{bar_frame, Shape};
use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, AnalysisKind, Dofs, Element, ElementExtra, ElementKind, Id, Load, MassFormulation,
    Model, PropertyData, Subcase,
};

/// The names of the files, as the `.export` gives them.
pub const COMM_FILE: &str = "study.comm";
pub const MAIL_FILE: &str = "study.mail";
pub const MESSAGE_FILE: &str = "study.mess";
pub const RESULT_FILE: &str = "study.resu";

/// Modellings of the 20-node hexahedron (U4.41.01); the other solids are `3D`.
pub const HEXA20_CHOICES: &[(&str, &str)] = &[
    ("3D", "3D: full integration"),
    ("3D_SI", "3D_SI: reduced integration"),
];
/// Modellings of the linear shells (U4.41.01).
pub const SHELL_CHOICES: &[(&str, &str)] = &[
    ("DKT", "DKT: thin shell, no transverse shear"),
    ("DST", "DST: with transverse shear"),
    ("Q4GG", "Q4GG: with transverse shear"),
];
/// Modellings of bars and beams (U4.41.01).
pub const BEAM_CHOICES: &[(&str, &str)] = &[
    ("POU_D_E", "POU_D_E: Euler beam, no transverse shear"),
    ("POU_D_T", "POU_D_T: Timoshenko beam"),
];

/// Element kinds this translator refuses, with the reason.
pub const UNSUPPORTED_ELEMENTS: &[(ElementKind, &str)] = &[
    (ElementKind::Tria6, CURVED_SHELL),
    (ElementKind::Quad8, CURVED_SHELL),
    (ElementKind::Shear, "Code_Aster has no shear panel element"),
    (
        ElementKind::Spring,
        "springs are not translated for Code_Aster",
    ),
    (
        ElementKind::Bush,
        "bush elements are not translated for Code_Aster",
    ),
    (
        ElementKind::Mass,
        "point masses are not translated for Code_Aster",
    ),
    (
        ElementKind::Rigid,
        "rigid elements are not translated for Code_Aster",
    ),
    (
        ElementKind::Interp,
        "interpolation elements are not translated for Code_Aster",
    ),
];

const CURVED_SHELL: &str = "quadratic shells are not translated for Code_Aster: COQUE_3D needs \
                            elements with a centre node";

/// Most problems listed.
const MAX: usize = 20;
/// Longest line of a mesh file (U3.01.00: what follows column 80 is ignored).
const COLUMNS: usize = 80;
/// Largest id that fits a name of 8 characters.
const MAX_ID: Id = 9_999_999;

/// Something Code_Aster (or this translator) cannot run.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    pub message: String,
    pub entity: Option<(EntityKind, Id)>,
}

/// The files could not be written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Error(pub Vec<Refusal>);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text: Vec<&str> = self.0.iter().map(|r| r.message.as_str()).collect();
        f.write_str(&text.join("; "))
    }
}

impl std::error::Error for Error {}

/// A study: the `.export` text and the two files it names.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub export: String,
    pub comm: String,
    pub mail: String,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Physics {
    Static,
    Modes,
    Buckling,
    Heat,
}

#[derive(Default)]
struct Plan {
    refusals: Vec<Refusal>,
    warnings: Vec<String>,
}

impl Plan {
    fn refuse(&mut self, message: impl Into<String>, entity: Option<(EntityKind, Id)>) {
        let r = Refusal {
            message: message.into(),
            entity,
        };
        if self.refusals.len() < MAX && !self.refusals.iter().any(|x| x.message == r.message) {
            self.refusals.push(r);
        }
    }
    fn warn(&mut self, message: impl Into<String>) {
        let message = message.into();
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }
}

/// The mesh file's name of an element kind (U3.01.00).
fn keyword(kind: ElementKind) -> Option<&'static str> {
    use ElementKind::*;
    Some(match kind {
        Rod | Bar | Beam => "SEG2",
        Tria3 => "TRIA3",
        Quad4 => "QUAD4",
        Tetra4 => "TETRA4",
        Tetra10 => "TETRA10",
        Penta6 => "PENTA6",
        Penta15 => "PENTA15",
        Hexa8 => "HEXA8",
        Hexa20 => "HEXA20",
        _ => return None,
    })
}

/// Name and nodes of the skin element on face `face` of a solid: corners first,
/// then the middle nodes of edges 1-2, 2-3, ...
fn skin(e: &Element, face: usize) -> Option<(&'static str, Vec<Id>)> {
    let ring = *e.kind.face_rings().get(face)?;
    let quadratic = matches!(
        e.kind,
        ElementKind::Tetra10 | ElementKind::Penta15 | ElementKind::Hexa20
    );
    let index: Vec<usize> = if quadratic {
        let corners = ring.iter().step_by(2);
        corners
            .chain(ring.iter().skip(1).step_by(2))
            .copied()
            .collect()
    } else {
        ring.to_vec()
    };
    let name = match index.len() {
        3 => "TRIA3",
        4 => "QUAD4",
        6 => "TRIA6",
        8 => "QUAD8",
        _ => return None,
    };
    let nodes = index
        .iter()
        .map(|&i| e.nodes.get(i).copied())
        .collect::<Option<Vec<_>>>()?;
    Some((name, nodes))
}

/// The face a PLOAD4-style node pair names, as an index into `faces()`.
fn face_of(e: &Element, pair: (Id, Id)) -> Option<usize> {
    let faces = e.kind.faces();
    let pos = |n: Id| e.nodes.iter().position(|&x| x == n);
    let a = pos(pair.0)?;
    let b = pos(pair.1);
    if matches!(e.kind, ElementKind::Tetra4 | ElementKind::Tetra10) {
        let b = b.filter(|&b| b < 4)?;
        return faces.iter().position(|f| f.contains(&a) && !f.contains(&b));
    }
    if let Some(b) = b {
        let diagonal =
            |f: &&[usize]| f.len() == 4 && (0..4).any(|i| f[i] == a && f[(i + 2) % 4] == b);
        if let Some(i) = faces.iter().position(diagonal) {
            return Some(i);
        }
    }
    faces
        .iter()
        .position(|f| f.len() == 3 && f.contains(&a) && b.is_none_or(|b| f.contains(&b)))
}

/// A real number as the mesh and command files take it.
fn num(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    if v == 0.0 || (1e-3..1e7).contains(&v.abs()) {
        let text = format!("{v}");
        if text.contains('.') {
            text
        } else {
            text + ".0"
        }
    } else {
        format!("{v:e}")
    }
}

/// `words` on lines of at most 80 characters, each starting with a blank.
fn wrap(out: &mut String, words: impl IntoIterator<Item = String>) {
    let mut line = String::new();
    for word in words {
        if !line.is_empty() && line.len() + 1 + word.len() > COLUMNS {
            out.push_str(&line);
            out.push('\n');
            line.clear();
        }
        line.push(' ');
        line.push_str(&word);
    }
    if !line.is_empty() {
        out.push_str(&line);
        out.push('\n');
    }
}

/// `('a', 'b',)`, a Python tuple of names.
fn names(list: &[String]) -> String {
    let inner: Vec<String> = list.iter().map(|n| format!("'{n}'")).collect();
    format!("({},)", inner.join(", "))
}

/// `KEY=(\n    _F(...),\n),` for the occurrences of a factor keyword.
fn factor(out: &mut String, key: &str, occurrences: &[String]) {
    if occurrences.is_empty() {
        return;
    }
    let _ = writeln!(out, "    {key}=(");
    for o in occurrences {
        let _ = writeln!(out, "        _F({o}),");
    }
    out.push_str("    ),\n");
}

/// The loads of a load set or combination, with their factors.
fn loads_of(model: &Model, id: Id) -> Vec<(f64, &Load)> {
    if let Some(set) = model.load_sets.get(&id) {
        return set.loads.iter().map(|l| (1.0, l)).collect();
    }
    let Some(c) = model.load_combinations.get(&id) else {
        return Vec::new();
    };
    c.terms
        .iter()
        .filter_map(|&(factor, set)| Some((factor * c.scale, model.load_sets.get(&set)?)))
        .flat_map(|(factor, set)| set.loads.iter().map(move |l| (factor, l)))
        .collect()
}

/// Everything Code_Aster cannot run of this model and analysis.
pub fn refusals(model: &Model, analysis: &Analysis) -> Vec<Refusal> {
    match write(model, analysis) {
        Ok(_) => Vec::new(),
        Err(e) => e.0,
    }
}

/// The choice of the analysis for a kind, else the first of `choices`.
fn choice(
    analysis: &Analysis,
    kind: ElementKind,
    choices: &[(&'static str, &str)],
) -> &'static str {
    let wanted = analysis
        .solution
        .elements
        .get(&format!("code_aster:{}", kind.name()));
    choices
        .iter()
        .find(|c| wanted.is_some_and(|w| w.eq_ignore_ascii_case(c.0)))
        .unwrap_or(&choices[0])
        .0
}

/// What the property of an element says, for `AFFE_CARA_ELEM`.
#[derive(Default)]
struct Sections {
    shells: Vec<String>,
    beams: Vec<String>,
    rods: Vec<String>,
    orientations: Vec<String>,
}

/// The study of one analysis with one subcase.
pub fn write(model: &Model, analysis: &Analysis) -> Result<Written, Error> {
    let mut plan = Plan::default();
    let (physics, count, band) = match &analysis.kind {
        AnalysisKind::Static => (Physics::Static, 0, None),
        AnalysisKind::Modes {
            count,
            f_min,
            f_max,
            ..
        } => (Physics::Modes, *count, Some((*f_min, *f_max))),
        AnalysisKind::Buckling { count } => (Physics::Buckling, *count, None),
        AnalysisKind::SteadyHeat => (Physics::Heat, 0, None),
        _ => {
            plan.refuse(
                "the Code_Aster translator writes linear statics, natural frequencies, linear \
                 buckling and steady heat conduction only",
                Some((EntityKind::Analysis, analysis.id)),
            );
            return Err(Error(plan.refusals));
        }
    };
    let heat = physics == Physics::Heat;
    let mass_needed = physics == Physics::Modes;
    if analysis.settings.prestressed {
        plan.refuse("prestressed modes are not translated for Code_Aster", None);
    }
    if analysis
        .params
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("WTMASS") && v.trim().parse() != Ok(1.0_f64))
    {
        plan.refuse(
            "PARAM,WTMASS is not translated for Code_Aster: give densities in consistent units",
            None,
        );
    }
    if analysis.outputs.grid_point_forces {
        plan.warn(
            "Code_Aster results are read without a grid point force balance: freebody \
             displays are not available",
        );
    }
    if analysis.outputs.stress || analysis.outputs.strain || analysis.outputs.element_forces {
        plan.warn(
            "stresses, strains and element forces are not yet read from Code_Aster: only \
             displacements and reactions",
        );
    }
    if analysis.subcases.len() > 1 {
        plan.refuse(
            "the Code_Aster translator runs one subcase at a time: make one analysis per subcase",
            Some((EntityKind::Analysis, analysis.id)),
        );
    }
    let none = Subcase::default();
    let subcase = analysis.subcases.first().unwrap_or(&none);
    let (frames, _) = Frames::new(model);
    let positions = model.node_positions();

    // ---- elements, their groups and their sections
    let mut meshed: BTreeMap<&'static str, Vec<(Id, &[Id])>> = BTreeMap::new();
    let mut by_property: BTreeMap<Id, Vec<&Element>> = BTreeMap::new();
    let mut used: BTreeSet<Id> = BTreeSet::new();
    let mut rotating: BTreeSet<Id> = BTreeSet::new();
    for e in model.elements.values() {
        let Some(name) = keyword(e.kind) else {
            let reason = UNSUPPORTED_ELEMENTS
                .iter()
                .find(|u| u.0 == e.kind)
                .map_or("not translated for Code_Aster", |u| u.1);
            plan.refuse(
                format!("{} elements: {reason}", e.kind.name()),
                Some((EntityKind::Element, e.id)),
            );
            continue;
        };
        let size = e.kind.node_count().unwrap_or(2);
        if e.nodes.len() != size || e.nodes.iter().any(|n| !positions.contains_key(n)) {
            plan.refuse(
                format!("element {} has missing nodes", e.id),
                Some((EntityKind::Element, e.id)),
            );
            continue;
        }
        if e.id > MAX_ID || e.nodes.iter().any(|&n| n > MAX_ID) {
            plan.refuse(
                format!("ids above {MAX_ID} do not fit the 8-character names of the mesh file"),
                Some((EntityKind::Element, e.id)),
            );
        }
        used.extend(e.nodes.iter().copied());
        if matches!(
            e.kind,
            ElementKind::Tria3 | ElementKind::Quad4 | ElementKind::Bar | ElementKind::Beam
        ) {
            rotating.extend(e.nodes.iter().copied());
        }
        meshed.entry(name).or_default().push((e.id, &e.nodes));
        by_property.entry(e.pid).or_default().push(e);
    }
    if by_property.is_empty() {
        plan.refuse("there is no element to solve", None);
    }

    let mut element_groups: Vec<(String, Vec<Id>)> = Vec::new();
    let mut modelled: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut materials: BTreeMap<Id, Vec<String>> = BTreeMap::new();
    let mut sections = Sections::default();
    for (&pid, elements) in &by_property {
        let property = (EntityKind::Property, pid);
        let Some(data) = model.properties.get(&pid).map(|p| &p.data) else {
            plan.refuse(format!("property {pid} does not exist"), Some(property));
            continue;
        };
        // Elements of one property by kind, so that each takes its own choice.
        let mut kinds: BTreeMap<&str, Vec<&Element>> = BTreeMap::new();
        for &e in elements {
            kinds.entry(e.kind.name()).or_default().push(e);
        }
        for (number, members) in kinds.values().enumerate() {
            let kind = members[0].kind;
            let group = if number == 0 {
                format!("P{pid}")
            } else {
                format!("P{pid}_{number}")
            };
            let mid = match (data, kind) {
                (PropertyData::Solid { mid, material_cs }, k) if k.shape() == Shape::Solid => {
                    if material_cs.is_some_and(|c| c != 0) {
                        plan.warn(
                            "material coordinate systems are ignored for isotropic materials",
                        );
                    }
                    *mid
                }
                (
                    PropertyData::Shell {
                        mid,
                        thickness,
                        mid_bend,
                        bend_ratio,
                        mid_shear,
                        nsm,
                        mid_coupling,
                        ..
                    },
                    ElementKind::Tria3 | ElementKind::Quad4,
                ) => {
                    let modelling = choice(analysis, kind, SHELL_CHOICES);
                    if *mid_bend != Some(*mid)
                        || (*bend_ratio - 1.0).abs() > 1e-9
                        || mid_shear.is_some_and(|m| m != *mid)
                        || mid_coupling.is_some()
                    {
                        plan.refuse(
                            format!(
                                "property {pid}: only homogeneous plates (one material, \
                                 12I/T^3 = 1, no coupling) are translated for Code_Aster"
                            ),
                            Some(property),
                        );
                    }
                    if modelling == "DKT" && mid_shear.is_some() {
                        plan.warn(
                            "DKT shells neglect transverse shear: choose DST or Q4GG to keep it",
                        );
                    }
                    if *nsm != 0.0 {
                        plan.refuse(
                            format!("property {pid}: non-structural mass is not translated"),
                            Some(property),
                        );
                    }
                    for e in members {
                        if let ElementExtra::Shell {
                            z_offset,
                            corner_thickness,
                            ..
                        } = e.extra
                        {
                            if z_offset != 0.0 || corner_thickness.is_some() {
                                plan.refuse(
                                    "shell offsets and corner thicknesses are not translated \
                                     for Code_Aster",
                                    Some((EntityKind::Element, e.id)),
                                );
                            }
                        }
                    }
                    let mut text = format!("GROUP_MA='{group}', EPAIS={}", num(*thickness));
                    if let Some(k) = analysis
                        .solution
                        .extra
                        .iter()
                        .find(|x| x.0.eq_ignore_ascii_case("coef_rigi_drz"))
                    {
                        match k.1.trim().parse() {
                            Ok(v) => {
                                let _ = write!(text, ", COEF_RIGI_DRZ={}", num(v));
                            }
                            Err(_) => plan.refuse("coef_rigi_drz is not a number", None),
                        }
                    }
                    sections.shells.push(text);
                    *mid
                }
                (
                    PropertyData::Rod {
                        mid, area, j, nsm, ..
                    },
                    ElementKind::Rod,
                ) => {
                    if *j != 0.0 {
                        plan.warn("rods are BARRE elements: their torsion stiffness is left out");
                    }
                    if *nsm != 0.0 {
                        plan.refuse(
                            format!("property {pid}: non-structural mass is not translated"),
                            Some(property),
                        );
                    }
                    sections.rods.push(format!(
                        "GROUP_MA='{group}', SECTION='GENERALE', CARA='A', VALE={}",
                        num(*area)
                    ));
                    *mid
                }
                (
                    PropertyData::Bar {
                        mid,
                        section,
                        k1,
                        k2,
                        ..
                    },
                    ElementKind::Bar | ElementKind::Beam,
                )
                | (
                    PropertyData::Beam {
                        mid,
                        a: section,
                        k1,
                        k2,
                        ..
                    },
                    ElementKind::Bar | ElementKind::Beam,
                ) => {
                    if let PropertyData::Beam { a, b: Some(b), .. } = data {
                        if a.area != b.area || a.i1 != b.i1 || a.i2 != b.i2 || a.j != b.j {
                            plan.refuse(
                                format!("property {pid}: tapered beams are not translated"),
                                Some(property),
                            );
                        }
                    }
                    if section.i12 != 0.0 || section.nsm != 0.0 {
                        plan.refuse(
                            format!(
                                "property {pid}: a product of inertia or non-structural mass \
                                 is not translated"
                            ),
                            Some(property),
                        );
                    }
                    let timoshenko = choice(analysis, kind, BEAM_CHOICES) == "POU_D_T";
                    // Local y is FEMOS's plane 1, so I1 is about z and I2 about y.
                    let mut cara = String::from("CARA=('A', 'IY', 'IZ', 'JX'");
                    let mut vale = format!(
                        "VALE=({}, {}, {}, {}",
                        num(section.area),
                        num(section.i2),
                        num(section.i1),
                        num(section.j)
                    );
                    if timoshenko {
                        match (k1, k2) {
                            (Some(k1), Some(k2)) if *k1 > 0.0 && *k2 > 0.0 => {
                                // AY is the area over the sheared area.
                                cara.push_str(", 'AY', 'AZ'");
                                let _ = write!(vale, ", {}, {}", num(1.0 / k1), num(1.0 / k2));
                            }
                            _ => plan.refuse(
                                format!(
                                    "property {pid}: POU_D_T needs shear factors K1 and K2; \
                                     give them or choose POU_D_E"
                                ),
                                Some(property),
                            ),
                        }
                    } else if k1.is_some() || k2.is_some() {
                        plan.warn("POU_D_E beams neglect transverse shear: K1 and K2 are left out");
                    }
                    sections.beams.push(format!(
                        "GROUP_MA='{group}', SECTION='GENERALE', {cara}), {vale})"
                    ));
                    *mid
                }
                _ => {
                    plan.refuse(
                        format!(
                            "property {pid} does not suit {} elements in Code_Aster (laminates \
                             are not translated)",
                            kind.name()
                        ),
                        Some(property),
                    );
                    continue;
                }
            };
            let modelling = match kind {
                ElementKind::Tria3 | ElementKind::Quad4 => choice(analysis, kind, SHELL_CHOICES),
                ElementKind::Bar | ElementKind::Beam => choice(analysis, kind, BEAM_CHOICES),
                ElementKind::Rod => "BARRE",
                ElementKind::Hexa20 => choice(analysis, kind, HEXA20_CHOICES),
                _ => "3D",
            };
            match modelled.iter_mut().find(|m| m.0 == modelling) {
                Some(m) => m.1.push(group.clone()),
                None => modelled.push((modelling, vec![group.clone()])),
            }
            materials.entry(mid).or_default().push(group.clone());
            element_groups.push((group, members.iter().map(|e| e.id).collect()));
        }
    }
    let solids_only = model
        .elements
        .values()
        .all(|e| e.kind.shape() == Shape::Solid);
    if physics == Physics::Buckling && !solids_only {
        plan.refuse(
            "buckling is translated for Code_Aster on solid models only: its geometric \
             stiffness for the shell and beam modellings could not be confirmed",
            None,
        );
    }
    if heat && !solids_only {
        plan.refuse(
            "heat conduction is translated for Code_Aster on solid models only",
            None,
        );
    }

    // ---- orientation of bars and beams, one group per local y direction
    let mut oriented: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    for e in model
        .elements
        .values()
        .filter(|e| matches!(e.kind, ElementKind::Bar | ElementKind::Beam))
    {
        if let ElementExtra::Line {
            offset_a,
            offset_b,
            pins_a,
            pins_b,
            ..
        } = &e.extra
        {
            if *offset_a != [0.0; 3]
                || *offset_b != [0.0; 3]
                || !pins_a.is_empty()
                || !pins_b.is_empty()
            {
                plan.refuse(
                    "beam offsets and pin flags are not translated for Code_Aster",
                    Some((EntityKind::Element, e.id)),
                );
            }
        }
        match bar_frame(model, &frames, e, &positions) {
            Some([_, y, _]) => {
                let text = format!("{}, {}, {}", num(y[0]), num(y[1]), num(y[2]));
                oriented.entry(text).or_default().push(e.id);
            }
            None => plan.refuse(
                format!("element {} has no usable orientation vector", e.id),
                Some((EntityKind::Element, e.id)),
            ),
        }
    }
    for (number, (y, ids)) in (1..).zip(oriented) {
        let group = format!("B{number}");
        sections
            .orientations
            .push(format!("GROUP_MA='{group}', CARA='VECT_Y', VALE=({y})"));
        element_groups.push((group, ids));
    }

    // ---- materials
    let mut material_text = String::new();
    let mut assigned: Vec<String> = Vec::new();
    for (number, (&mid, groups)) in (1..).zip(&materials) {
        let entity = (EntityKind::Material, mid);
        let Some(m) = model.materials.get(&mid) else {
            plan.refuse(format!("material {mid} does not exist"), Some(entity));
            continue;
        };
        if heat {
            match &m.thermal {
                Some(t) if t.conductivity > 0.0 => {
                    let _ = writeln!(
                        material_text,
                        "MAT{number} = DEFI_MATERIAU(THER=_F(LAMBDA={}))",
                        num(t.conductivity)
                    );
                }
                _ => plan.refuse(
                    format!("material {mid} has no thermal conductivity"),
                    Some(entity),
                ),
            }
        } else {
            let rho = m.data.density();
            if mass_needed && rho <= 0.0 {
                plan.refuse(format!("material {mid} has no density"), Some(entity));
            }
            match m.data.isotropic_constants() {
                Some(c) => {
                    let density = if rho > 0.0 {
                        format!(", RHO={}", num(rho))
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        material_text,
                        "MAT{number} = DEFI_MATERIAU(ELAS=_F(E={}, NU={}{density}))",
                        num(c.e),
                        num(c.nu)
                    );
                }
                None => plan.refuse(
                    format!("material {mid}: only isotropic materials are translated"),
                    Some(entity),
                ),
            }
            if matches!(m.data, sf_model::MaterialData::Isotropic { ge, .. } if ge != 0.0) {
                plan.warn("structural damping of materials is ignored");
            }
        }
        assigned.push(format!("GROUP_MA={}, MATER=MAT{number}", names(groups)));
    }

    // ---- constraints: component values by node
    let mut fixed: BTreeMap<Id, BTreeMap<u8, f64>> = BTreeMap::new();
    let mut fix = |plan: &mut Plan, node: Id, dofs: Dofs, value: f64| {
        if !used.contains(&node) {
            if model.nodes.contains_key(&node) {
                plan.warn("constraints on nodes of no element are left out");
            }
            return;
        }
        let out_cs = model.nodes.get(&node).map_or(0, |x| x.out_cs);
        let turned = |base: u8| (base..base + 3).filter(|&d| dofs.has(d)).count();
        let partial = |base: u8| matches!(turned(base), 1 | 2);
        if !heat && out_cs != 0 && (partial(1) || partial(4) || value != 0.0) {
            plan.refuse(
                format!(
                    "node {node} is constrained in coordinate system {out_cs}: only basic \
                     directions (or all three held at zero) can be written for Code_Aster"
                ),
                Some((EntityKind::Node, node)),
            );
            return;
        }
        let last = if heat { 1 } else { 6 };
        for d in 1..=last {
            if !dofs.has(d) {
                continue;
            }
            if d > 3 && !rotating.contains(&node) {
                if value != 0.0 {
                    plan.refuse(
                        format!("node {node} has no rotation to prescribe"),
                        Some((EntityKind::Node, node)),
                    );
                }
                continue;
            }
            fixed.entry(node).or_default().insert(d, value);
        }
    };
    let constraints = subcase
        .constraint_set
        .and_then(|id| model.constraint_sets.get(&id));
    if !heat {
        for (&id, node) in &model.nodes {
            if !node.permanent_spc.is_empty() && used.contains(&id) {
                fix(&mut plan, id, node.permanent_spc, 0.0);
            }
        }
    }
    for spc in constraints.iter().flat_map(|c| &c.spcs) {
        fix(&mut plan, spc.node, spc.dofs, spc.value);
    }
    if constraints.is_some_and(|c| !c.equations.is_empty()) || subcase.mpc_set.is_some() {
        plan.refuse(
            "constraint equations are not translated for Code_Aster",
            None,
        );
    }

    // ---- loads
    let mut forces: BTreeMap<Id, [f64; 6]> = BTreeMap::new();
    // Pressure on shells, and on solid faces (element, face).
    let mut shell_pressure: BTreeMap<Id, f64> = BTreeMap::new();
    let mut face_pressure: BTreeMap<(Id, usize), f64> = BTreeMap::new();
    let mut flux: BTreeMap<(Id, usize), f64> = BTreeMap::new();
    let mut film: BTreeMap<(Id, usize), (f64, f64)> = BTreeMap::new();
    let mut generation: BTreeMap<Id, f64> = BTreeMap::new();
    let mut gravity = [0.0; 3];
    let sets = [subcase.load_set, subcase.temperature_set];
    for (scale, load) in sets
        .into_iter()
        .flatten()
        .flat_map(|id| loads_of(model, id))
    {
        let structural = matches!(
            load,
            Load::Force { .. }
                | Load::Moment { .. }
                | Load::Pressure { .. }
                | Load::Gravity { .. }
                | Load::RotationalVelocity { .. }
        );
        let thermal = matches!(
            load,
            Load::HeatSource { .. }
                | Load::HeatFlux { .. }
                | Load::Convection { .. }
                | Load::Radiation { .. }
                | Load::HeatGeneration { .. }
        );
        if (heat && structural) || (!heat && thermal) {
            plan.warn("loads of the other physics are left out");
            continue;
        }
        if physics == Physics::Modes && !matches!(load, Load::EnforcedDisplacement { .. }) {
            plan.warn("loads play no part in natural frequencies");
            continue;
        }
        let on_face = |plan: &mut Plan, element: Id, face: Option<(Id, Id)>| {
            let found = model
                .elements
                .get(&element)
                .filter(|e| e.kind.shape() == Shape::Solid)
                .and_then(|e| face.and_then(|f| face_of(e, f)));
            if found.is_none() {
                plan.refuse(
                    format!("a face load on element {element} names no face of a solid"),
                    Some((EntityKind::Element, element)),
                );
            }
            found.map(|f| (element, f))
        };
        match *load {
            Load::Force { node, cs, vector } | Load::Moment { node, cs, vector } => {
                let first = if matches!(load, Load::Force { .. }) {
                    0
                } else {
                    3
                };
                if first == 3 && !rotating.contains(&node) {
                    plan.refuse(
                        format!("the moment on node {node} is on no shell or beam element"),
                        Some((EntityKind::Node, node)),
                    );
                    continue;
                }
                let at = positions.get(&node).copied();
                let basic = at.and_then(|p| frames.vector_to_basic(cs, p, vector));
                match basic.filter(|_| used.contains(&node)) {
                    Some(v) => {
                        let total = forces.entry(node).or_default();
                        for k in 0..3 {
                            total[first + k] += scale * v[k];
                        }
                    }
                    None => plan.refuse(
                        format!("the load on node {node} is on no element"),
                        Some((EntityKind::Node, node)),
                    ),
                }
            }
            Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } => {
                if direction.is_some() {
                    plan.refuse(
                        "pressure with a direction vector is not translated for Code_Aster",
                        Some((EntityKind::Element, element)),
                    );
                    continue;
                }
                let shell = model
                    .elements
                    .get(&element)
                    .is_some_and(|e| matches!(e.kind, ElementKind::Tria3 | ElementKind::Quad4));
                if shell {
                    *shell_pressure.entry(element).or_default() += scale * pressure;
                } else if let Some(key) = on_face(&mut plan, element, face) {
                    *face_pressure.entry(key).or_default() += scale * pressure;
                }
            }
            Load::Gravity { cs, accel } => match frames.vector_to_basic(cs, [0.0; 3], accel) {
                Some(a) => {
                    for k in 0..3 {
                        gravity[k] += scale * a[k];
                    }
                }
                None => plan.refuse("the gravity load names no usable coordinate system", None),
            },
            Load::HeatFlux {
                element,
                face,
                flux: value,
                ..
            } => {
                if let Some(key) = on_face(&mut plan, element, face) {
                    *flux.entry(key).or_default() += scale * value;
                }
            }
            Load::Convection {
                element,
                face,
                coefficient,
                ambient,
                function,
                ..
            } => {
                if function.is_some() {
                    plan.refuse(
                        "a film coefficient that depends on temperature is not translated",
                        Some((EntityKind::Element, element)),
                    );
                }
                if let Some(key) = on_face(&mut plan, element, face) {
                    let entry = film.entry(key).or_default();
                    entry.0 += scale * coefficient;
                    entry.1 += scale * coefficient * ambient;
                }
            }
            Load::HeatGeneration { element, power } => {
                *generation.entry(element).or_default() += scale * power;
            }
            Load::NodalTemperature { node, temperature } if heat => {
                fix(&mut plan, node, Dofs(1), temperature);
            }
            Load::DefaultTemperature { .. } if heat => {}
            Load::NodalTemperature { .. } | Load::DefaultTemperature { .. } => {
                plan.refuse(
                    "thermal stress loads are not translated for Code_Aster",
                    None,
                );
            }
            Load::EnforcedDisplacement { node, dofs, value } => {
                fix(&mut plan, node, dofs, scale * value);
            }
            Load::RotationalVelocity { .. } => {
                plan.refuse("rotational velocity is not translated for Code_Aster", None);
            }
            Load::HeatSource { node, .. } => plan.refuse(
                "heat sources at nodes are not translated for Code_Aster",
                Some((EntityKind::Node, node)),
            ),
            Load::Radiation { element, .. } => plan.refuse(
                "radiation is not translated for Code_Aster",
                Some((EntityKind::Element, element)),
            ),
        }
    }
    forces.retain(|_, v| v.iter().any(|x| *x != 0.0));

    if fixed.is_empty() {
        match physics {
            Physics::Modes => plan.warn(
                "the model is not constrained: rigid-body modes may make the eigenvalue \
                 extraction fail",
            ),
            _ => plan.warn("the model is not constrained: the solution will be singular"),
        }
    }
    if !plan.refusals.is_empty() {
        return Err(Error(plan.refusals));
    }

    // ---- node and load groups
    let mut node_groups: Vec<(String, Vec<Id>)> = Vec::new();
    // Nodes that take the same values share one group and one occurrence.
    let mut supports: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    for (&node, values) in &fixed {
        let text: Vec<String> = values
            .iter()
            .map(|(&d, &v)| {
                let component = if heat {
                    "TEMP"
                } else {
                    ["DX", "DY", "DZ", "DRX", "DRY", "DRZ"][usize::from(d) - 1]
                };
                format!("{component}={}", num(v))
            })
            .collect();
        supports.entry(text.join(", ")).or_default().push(node);
    }
    let mut held: Vec<String> = Vec::new();
    for (number, (values, nodes)) in (1..).zip(supports) {
        let group = format!("C{number}");
        held.push(format!("GROUP_NO='{group}', {values}"));
        node_groups.push((group, nodes));
    }
    if !fixed.is_empty() && physics == Physics::Static {
        node_groups.push(("SPC".to_string(), fixed.keys().copied().collect()));
    }
    let mut pushed: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    for (&node, values) in &forces {
        let text: Vec<String> = values
            .iter()
            .zip(["FX", "FY", "FZ", "MX", "MY", "MZ"])
            .filter(|(v, _)| **v != 0.0)
            .map(|(v, name)| format!("{name}={}", num(*v)))
            .collect();
        pushed.entry(text.join(", ")).or_default().push(node);
    }
    let mut nodal: Vec<String> = Vec::new();
    for (number, (values, nodes)) in (1..).zip(pushed) {
        let group = format!("F{number}");
        nodal.push(format!("GROUP_NO='{group}', {values}"));
        node_groups.push((group, nodes));
    }

    // Shell pressure acts along the element normal in FEMOS, against it in
    // FORCE_COQUE (U4.44.01).
    let mut shell_loads: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    for (&element, &p) in shell_pressure.iter().filter(|x| *x.1 != 0.0) {
        shell_loads
            .entry(format!("PRES={}", num(-p)))
            .or_default()
            .push(element);
    }
    let mut coque: Vec<String> = Vec::new();
    for (number, (values, ids)) in (1..).zip(shell_loads) {
        let group = format!("Q{number}");
        coque.push(format!("GROUP_MA='{group}', {values}"));
        element_groups.push((group, ids));
    }

    // Skin elements on the loaded faces, grouped by what acts on them.
    let mut faces: BTreeMap<(u8, String), Vec<(Id, usize)>> = BTreeMap::new();
    for (&key, &p) in face_pressure.iter().filter(|x| *x.1 != 0.0) {
        faces
            .entry((0, format!("PRES={}", num(p))))
            .or_default()
            .push(key);
    }
    for (&key, &q) in flux.iter().filter(|x| *x.1 != 0.0) {
        faces
            .entry((1, format!("FLUN={}", num(q))))
            .or_default()
            .push(key);
    }
    for (&key, &(h, hot)) in film.iter().filter(|x| x.1 .0 != 0.0) {
        let text = format!("COEF_H={}, TEMP_EXT={}", num(h), num(hot / h));
        faces.entry((2, text)).or_default().push(key);
    }
    let mut skin_of: BTreeMap<(Id, usize), Id> = BTreeMap::new();
    let mut skins: BTreeMap<&'static str, Vec<(Id, Vec<Id>)>> = BTreeMap::new();
    let mut skin_groups: Vec<String> = Vec::new();
    let mut pressed: Vec<String> = Vec::new();
    let mut fluxes: Vec<String> = Vec::new();
    let mut films: Vec<String> = Vec::new();
    for (number, ((what, values), keys)) in (1..).zip(faces) {
        let group = format!("S{number}");
        let mut ids = Vec::new();
        for key in keys {
            let next = skin_of.len() as Id + 1;
            let id = *skin_of.entry(key).or_insert(next);
            if id == next {
                if let Some((name, nodes)) = model.elements.get(&key.0).and_then(|e| skin(e, key.1))
                {
                    skins.entry(name).or_default().push((id, nodes));
                }
            }
            ids.push(id);
        }
        let text = format!("GROUP_MA='{group}', {values}");
        match what {
            0 => pressed.push(text),
            1 => fluxes.push(text),
            _ => films.push(text),
        }
        skin_groups.push(group.clone());
        element_groups.push((
            // Skin elements are told apart by a marker the mesh writer reads.
            group,
            ids.iter().map(|&i| SKIN + i).collect(),
        ));
    }
    let mut sources: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    for (&element, &s) in generation.iter().filter(|x| *x.1 != 0.0) {
        sources
            .entry(format!("SOUR={}", num(s)))
            .or_default()
            .push(element);
    }
    let mut heated: Vec<String> = Vec::new();
    for (number, (values, ids)) in (1..).zip(sources) {
        let group = format!("H{number}");
        heated.push(format!("GROUP_MA='{group}', {values}"));
        element_groups.push((group, ids));
    }
    if !skin_groups.is_empty() {
        match modelled.iter_mut().find(|m| m.0 == "3D") {
            Some(m) => m.1.extend(skin_groups.iter().cloned()),
            None => modelled.push(("3D", skin_groups.clone())),
        }
    }

    // ---- mesh file
    let mut mail = String::from("TITRE\n FEMOS model\nFINSF\nCOOR_3D\n");
    for id in &used {
        let p = positions.get(id).copied().unwrap_or([0.0; 3]);
        wrap(
            &mut mail,
            std::iter::once(format!("N{id}")).chain(p.iter().map(|&v| num(v))),
        );
    }
    mail.push_str("FINSF\n");
    let mut kinds: BTreeMap<&str, Vec<(String, &[Id])>> = BTreeMap::new();
    for (name, list) in &meshed {
        kinds
            .entry(name)
            .or_default()
            .extend(list.iter().map(|(id, nodes)| (format!("E{id}"), *nodes)));
    }
    for (name, list) in &skins {
        kinds.entry(name).or_default().extend(
            list.iter()
                .map(|(id, nodes)| (format!("S{id}"), &nodes[..])),
        );
    }
    for (name, list) in kinds {
        let _ = writeln!(mail, "{name}");
        for (element, nodes) in list {
            wrap(
                &mut mail,
                std::iter::once(element).chain(nodes.iter().map(|n| format!("N{n}"))),
            );
        }
        mail.push_str("FINSF\n");
    }
    for (name, ids) in &element_groups {
        mail.push_str("GROUP_MA\n");
        let member = |id: &Id| {
            if *id > SKIN {
                format!("S{}", id - SKIN)
            } else {
                format!("E{id}")
            }
        };
        wrap(
            &mut mail,
            std::iter::once(name.clone()).chain(ids.iter().map(member)),
        );
        mail.push_str("FINSF\n");
    }
    for (name, ids) in &node_groups {
        mail.push_str("GROUP_NO\n");
        wrap(
            &mut mail,
            std::iter::once(name.clone()).chain(ids.iter().map(|n| format!("N{n}"))),
        );
        mail.push_str("FINSF\n");
    }
    mail.push_str("FIN\n");

    // ---- command file
    let solver = equation_solver(analysis, &mut plan);
    let method = eigen_method(analysis, &mut plan);
    let title: String = analysis
        .title
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .collect();
    let mut comm = format!(
        "# Written by FEMOS from the Code_Aster documentation; never run by the authors.\n\
         # {title}\n\
         DEBUT()\n\n\
         MA = LIRE_MAILLAGE(UNITE=20, FORMAT='ASTER')\n"
    );
    if !skin_groups.is_empty() {
        let _ = writeln!(
            comm,
            "MA = MODI_MAILLAGE(reuse=MA, MAILLAGE=MA, ORIE_PEAU_3D=_F(GROUP_MA={}))",
            names(&skin_groups)
        );
    }
    let phenomenon = if heat { "THERMIQUE" } else { "MECANIQUE" };
    comm.push_str("\nMO = AFFE_MODELE(\n    MAILLAGE=MA,\n");
    let assigned_models: Vec<String> = modelled
        .iter()
        .map(|(modelling, groups)| {
            format!(
                "GROUP_MA={}, PHENOMENE='{phenomenon}', MODELISATION='{modelling}'",
                names(groups)
            )
        })
        .collect();
    factor(&mut comm, "AFFE", &assigned_models);
    comm.push_str(")\n");

    let elementary =
        !(sections.shells.is_empty() && sections.beams.is_empty() && sections.rods.is_empty());
    if elementary {
        comm.push_str("\nCE = AFFE_CARA_ELEM(\n    MODELE=MO,\n");
        factor(&mut comm, "COQUE", &sections.shells);
        factor(&mut comm, "POUTRE", &sections.beams);
        factor(&mut comm, "BARRE", &sections.rods);
        factor(&mut comm, "ORIENTATION", &sections.orientations);
        comm.push_str(")\n");
    }
    let cara = if elementary { ", CARA_ELEM=CE" } else { "" };

    comm.push('\n');
    comm.push_str(&material_text);
    comm.push_str("CM = AFFE_MATERIAU(\n    MAILLAGE=MA,\n");
    factor(&mut comm, "AFFE", &assigned);
    comm.push_str(")\n");

    let (command, keyword_supports) = if heat {
        ("AFFE_CHAR_THER", "TEMP_IMPO")
    } else {
        ("AFFE_CHAR_MECA", "DDL_IMPO")
    };
    let mut charges: Vec<&str> = Vec::new();
    if !held.is_empty() {
        let _ = writeln!(comm, "\nBC = {command}(\n    MODELE=MO,");
        factor(&mut comm, keyword_supports, &held);
        comm.push_str(")\n");
        charges.push("BC");
    }
    let weight = gravity.iter().map(|g| g * g).sum::<f64>().sqrt();
    let loaded = !(nodal.is_empty()
        && coque.is_empty()
        && pressed.is_empty()
        && fluxes.is_empty()
        && films.is_empty()
        && heated.is_empty())
        || weight > 0.0;
    if loaded {
        let _ = writeln!(comm, "\nLD = {command}(\n    MODELE=MO,");
        factor(&mut comm, "FORCE_NODALE", &nodal);
        factor(&mut comm, "FORCE_COQUE", &coque);
        factor(&mut comm, "PRES_REP", &pressed);
        factor(&mut comm, "FLUX_REP", &fluxes);
        factor(&mut comm, "ECHANGE", &films);
        factor(&mut comm, "SOURCE", &heated);
        if weight > 0.0 {
            let _ = writeln!(
                comm,
                "    PESANTEUR=_F(GRAVITE={}, DIRECTION=({}, {}, {})),",
                num(weight),
                num(gravity[0] / weight),
                num(gravity[1] / weight),
                num(gravity[2] / weight)
            );
        }
        comm.push_str(")\n");
        charges.push("LD");
    }
    if physics == Physics::Buckling && !loaded {
        plan.refuse("buckling needs a load on the model", None);
    }
    if charges.is_empty() && physics != Physics::Modes {
        plan.refuse("there is no constraint or load", None);
    }
    let excitations: Vec<String> = charges.iter().map(|c| format!("CHARGE={c}")).collect();
    let support = if held.is_empty() { "" } else { ", CHARGE=BC" };

    let mut printed: Vec<String> = Vec::new();
    match physics {
        Physics::Static | Physics::Buckling => {
            let _ = writeln!(
                comm,
                "\nRES = MECA_STATIQUE(\n    MODELE=MO,\n    CHAM_MATER=CM,{}",
                if elementary {
                    "\n    CARA_ELEM=CE,"
                } else {
                    ""
                }
            );
            factor(&mut comm, "EXCIT", &excitations);
            let _ = writeln!(comm, "    SOLVEUR=_F(METHODE='{solver}'),\n)");
        }
        Physics::Heat => {
            comm.push_str("\nRES = THER_LINEAIRE(\n    MODELE=MO,\n    CHAM_MATER=CM,\n");
            factor(&mut comm, "EXCIT", &excitations);
            let _ = writeln!(comm, "    SOLVEUR=_F(METHODE='{solver}'),\n)");
        }
        Physics::Modes => {}
    }
    match physics {
        Physics::Static => {
            printed.push("RESULTAT=RES, NOM_CHAM='DEPL'".to_string());
            if !fixed.is_empty() {
                comm.push_str("\nRES = CALC_CHAMP(reuse=RES, RESULTAT=RES, FORCE='REAC_NODA')\n");
                printed.push("RESULTAT=RES, NOM_CHAM='REAC_NODA', GROUP_NO='SPC'".to_string());
            }
        }
        Physics::Heat => printed.push("RESULTAT=RES, NOM_CHAM='TEMP'".to_string()),
        Physics::Modes => {
            let mass = if analysis.solution.mass == Some(MassFormulation::Lumped) {
                "MASS_MECA_DIAG"
            } else {
                "MASS_MECA"
            };
            let _ = write!(
                comm,
                "\nMK = CALC_MATR_ELEM(OPTION='RIGI_MECA', MODELE=MO, CHAM_MATER=CM{cara}{support})\n\
                 MM = CALC_MATR_ELEM(OPTION='{mass}', MODELE=MO, CHAM_MATER=CM{cara}{support})\n\
                 NU = NUME_DDL(MATR_RIGI=MK)\n\
                 KA = ASSE_MATRICE(MATR_ELEM=MK, NUME_DDL=NU)\n\
                 MA2 = ASSE_MATRICE(MATR_ELEM=MM, NUME_DDL=NU)\n"
            );
            let search = match band {
                Some((low, Some(high))) => {
                    plan.warn(
                        "Code_Aster computes every mode of the frequency band: the number of \
                         modes is not passed on",
                    );
                    format!(
                        "OPTION='BANDE', CALC_FREQ=_F(FREQ=({}, {}))",
                        num(low.unwrap_or(0.0)),
                        num(high)
                    )
                }
                other => {
                    if other.is_some_and(|b| b.0.is_some()) {
                        plan.refuse(
                            "a lower frequency without an upper one is not translated for \
                             Code_Aster",
                            None,
                        );
                    }
                    format!("OPTION='PLUS_PETITE', CALC_FREQ=_F(NMAX_FREQ={count})")
                }
            };
            let _ = write!(
                comm,
                "\nMODES = CALC_MODES(\n    TYPE_RESU='DYNAMIQUE',\n    MATR_RIGI=KA,\n    \
                 MATR_MASS=MA2,\n    {search},\n    SOLVEUR_MODAL=_F(METHODE='{method}'),\n    \
                 SOLVEUR=_F(METHODE='{solver}'),\n)\n"
            );
            printed.push("RESULTAT=MODES, NOM_CHAM='DEPL', TOUT_ORDRE='OUI'".to_string());
        }
        Physics::Buckling => {
            let _ = write!(
                comm,
                "\nSIG = CREA_CHAMP(TYPE_CHAM='ELGA_SIEF_R', OPERATION='EXTR', RESULTAT=RES,\n    \
                 NOM_CHAM='SIEF_ELGA', INST=0.0)\n\
                 MK = CALC_MATR_ELEM(OPTION='RIGI_MECA', MODELE=MO, CHAM_MATER=CM{support})\n\
                 MG = CALC_MATR_ELEM(OPTION='RIGI_GEOM', MODELE=MO, SIEF_ELGA=SIG)\n\
                 NU = NUME_DDL(MATR_RIGI=MK)\n\
                 KA = ASSE_MATRICE(MATR_ELEM=MK, NUME_DDL=NU)\n\
                 KG = ASSE_MATRICE(MATR_ELEM=MG, NUME_DDL=NU)\n\n\
                 BUCK = CALC_MODES(\n    TYPE_RESU='MODE_FLAMB',\n    MATR_RIGI=KA,\n    \
                 MATR_RIGI_GEOM=KG,\n    OPTION='PLUS_PETITE',\n    \
                 CALC_CHAR_CRIT=_F(NMAX_CHAR_CRIT={count}),\n    \
                 SOLVEUR_MODAL=_F(METHODE='{method}'),\n    \
                 SOLVEUR=_F(METHODE='{solver}'),\n)\n"
            );
            printed.push("RESULTAT=BUCK, NOM_CHAM='DEPL', TOUT_ORDRE='OUI'".to_string());
        }
    }
    comm.push_str("\nIMPR_RESU(\n    FORMAT='RESULTAT',\n    UNITE=8,\n    MODELE=MO,\n");
    factor(&mut comm, "RESU", &printed);
    comm.push_str(")\n");
    // Lines marked as Nastran executive, case or model control belong to that
    // dialect; every other line is the user's and goes in as it is.
    let nastran = |l: &&String| {
        ["EXEC:", "CASE:", "MODEL:"]
            .iter()
            .any(|p| l.starts_with(p))
    };
    if analysis.extra_lines.iter().any(|l| nastran(&l)) {
        plan.warn("Nastran control lines of the imported deck are left out");
    }
    for line in analysis.extra_lines.iter().filter(|l| !nastran(l)) {
        comm.push('\n');
        comm.push_str(line);
        comm.push('\n');
    }
    comm.push_str("\nFIN()\n");

    let export = export(analysis, &mut plan);
    if !plan.refusals.is_empty() {
        return Err(Error(plan.refusals));
    }
    Ok(Written {
        export,
        comm,
        mail,
        warnings: plan.warnings,
    })
}

/// Marks the ids of skin elements in the element groups until the mesh is
/// written; above every id that can be named.
const SKIN: Id = MAX_ID + 1;

/// `SOLVEUR=_F(METHODE=...)` (U4.50.01).
fn equation_solver(analysis: &Analysis, plan: &mut Plan) -> &'static str {
    let Some(wanted) = &analysis.solution.equation_solver else {
        return "MUMPS";
    };
    ["MUMPS", "MULT_FRONT", "LDLT", "GCPC"]
        .into_iter()
        .find(|m| m.eq_ignore_ascii_case(wanted))
        .unwrap_or_else(|| {
            plan.warn(format!(
                "Code_Aster has no equation solver {wanted}: MUMPS is used"
            ));
            "MUMPS"
        })
}

/// `SOLVEUR_MODAL=_F(METHODE=...)` (U4.52.02).
fn eigen_method(analysis: &Analysis, plan: &mut Plan) -> &'static str {
    let named = match &analysis.kind {
        AnalysisKind::Modes { method, .. } if !method.is_empty() => Some(method),
        _ => None,
    };
    let Some(wanted) = analysis.solution.eigen_method.as_ref().or(named) else {
        return "SORENSEN";
    };
    ["SORENSEN", "TRI_DIAG", "JACOBI", "QZ"]
        .into_iter()
        .find(|m| m.eq_ignore_ascii_case(wanted))
        .unwrap_or_else(|| {
            plan.warn(format!(
                "Code_Aster has no eigenvalue method {wanted}: SORENSEN is used"
            ));
            "SORENSEN"
        })
}

/// The `.export` file (U1.04.00): limits only where the analysis gives them.
fn export(analysis: &Analysis, plan: &mut Plan) -> String {
    let mut out = String::new();
    for (name, value) in &analysis.solution.extra {
        let key = name.to_ascii_lowercase();
        match key.as_str() {
            "time_limit" | "memory_limit" => match value.trim().parse::<f64>() {
                Ok(v) if v > 0.0 => {
                    let _ = writeln!(out, "P {key} {}", value.trim());
                }
                _ => plan.refuse(format!("{name} is not a positive number"), None),
            },
            "coef_rigi_drz" => {}
            _ => plan.warn(format!(
                "Code_Aster takes no setting {name}: it is left out (time_limit, memory_limit \
                 and coef_rigi_drz are known)"
            )),
        }
    }
    if let Some(threads) = analysis.solution.threads.filter(|&t| t > 0) {
        let _ = writeln!(out, "P ncpus {threads}");
    }
    let _ = write!(
        out,
        "F comm {COMM_FILE} D 1\n\
         F mail {MAIL_FILE} D 20\n\
         F mess {MESSAGE_FILE} R 6\n\
         F resu {RESULT_FILE} R 8\n"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(kind: ElementKind) -> Element {
        let size = kind.node_count().unwrap_or(2) as Id;
        Element {
            id: 1,
            kind,
            pid: 1,
            nodes: (1..=size).collect(),
            extra: ElementExtra::None,
        }
    }

    /// The figures of U3.01.00 number the nodes as FEMOS does: nothing is
    /// permuted.
    #[test]
    fn solid_node_order_is_femos_order() {
        use ElementKind::*;
        for kind in [Tetra4, Tetra10, Penta6, Penta15, Hexa8, Hexa20] {
            assert!(keyword(kind).is_some(), "{}", kind.name());
        }
        assert_eq!(keyword(Tetra10), Some("TETRA10"));
        assert_eq!(keyword(Penta15), Some("PENTA15"));
    }

    #[test]
    fn skin_elements_list_corners_then_middle_nodes() {
        let (name, nodes) = skin(&element(ElementKind::Hexa8), 1).unwrap();
        assert_eq!((name, nodes), ("QUAD4", vec![5, 6, 7, 8]));
        // Top face of a 20-node brick: corners 5..8, middles 17..20.
        let (name, nodes) = skin(&element(ElementKind::Hexa20), 1).unwrap();
        assert_eq!(name, "QUAD8");
        assert_eq!(nodes, vec![5, 6, 7, 8, 17, 18, 19, 20]);
        // First face of a 10-node tetrahedron: corners 1,3,2, edges 1-3, 3-2, 2-1.
        let (name, nodes) = skin(&element(ElementKind::Tetra10), 0).unwrap();
        assert_eq!((name, nodes), ("TRIA6", vec![1, 3, 2, 7, 6, 5]));
    }

    #[test]
    fn lines_stay_within_80_columns() {
        let mut out = String::new();
        wrap(&mut out, (1..100).map(|n| format!("N{n}")));
        assert!(out
            .lines()
            .all(|l| l.len() <= COLUMNS && l.starts_with(' ')));
        assert_eq!(out.split_whitespace().count(), 99);
        assert_eq!(num(210000.0), "210000.0");
        assert_eq!(num(7.85e-9), "7.85e-9");
        assert_eq!(num(-0.0), "0.0");
    }
}
