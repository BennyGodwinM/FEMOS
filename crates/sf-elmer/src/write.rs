//! The writer: `mesh/mesh.header`, `mesh.nodes`, `mesh.elements`,
//! `mesh.boundary` and the solver input file.
//!
//! Sources of the formats and keywords: ElmerSolver Manual (26.1) appendix A
//! and chapters 2, 4, 6, 7, 8, 12; Elmer Models Manual chapters 1 (heat), 6
//! (linear elasticity), 63 (result output); `fem/src/elements.def` for the node
//! order of each element code. `docs/SOLVERS.md` lists them keyword by keyword.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use sf_model::coords::Frames;
use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, AnalysisKind, Dofs, Element, ElementKind, Id, Load, MassFormulation, MaterialData,
    Model, PropertyData, Subcase, V3,
};

/// Base name of the VTU files (`case_t0001.vtu`, ...).
pub const OUTPUT_BASE: &str = "case";

/// Element kinds this translator refuses, with the reason.
pub const UNSUPPORTED_ELEMENTS: &[(ElementKind, &str)] = &[
    (ElementKind::Tria3, SHELL),
    (ElementKind::Quad4, SHELL),
    (ElementKind::Tria6, SHELL),
    (ElementKind::Quad8, SHELL),
    (ElementKind::Shear, "Elmer has no shear panel element"),
    (ElementKind::Rod, LINE),
    (ElementKind::Bar, LINE),
    (ElementKind::Beam, LINE),
    (ElementKind::Spring, "springs are not translated for Elmer"),
    (
        ElementKind::Bush,
        "bush elements are not translated for Elmer",
    ),
    (
        ElementKind::Mass,
        "point masses are not translated for Elmer",
    ),
    (
        ElementKind::Rigid,
        "rigid elements are not translated for Elmer",
    ),
    (
        ElementKind::Interp,
        "interpolation elements are not translated for Elmer",
    ),
];

const SHELL: &str = "shells are not translated for Elmer: its ShellSolver needs director data \
                     and a set-up of its own that could not be checked without the executable";
const LINE: &str = "rods, bars and beams are not translated for Elmer";

/// Said when a lumped mass is asked for.
pub const LUMPED_MASS: &str = "the consistent mass is used: a lumped mass matrix stops the eigen \
                               solver of Elmer 26.1 (DNAUPD, info -9999)";

/// Most problems listed.
const MAX: usize = 20;

/// Something Elmer (or this translator) cannot run.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    pub message: String,
    pub entity: Option<(EntityKind, Id)>,
}

/// The deck could not be written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Error(pub Vec<Refusal>);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text: Vec<&str> = self.0.iter().map(|r| r.message.as_str()).collect();
        f.write_str(&text.join("; "))
    }
}

impl std::error::Error for Error {}

/// A deck: the `.sif` text and the files beside it, by relative path.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub sif: String,
    pub files: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Physics {
    Elastic,
    Modes,
    Heat,
    TransientHeat,
}

/// What acts on one face: traction, heat flux, film coefficient and its
/// ambient temperature.
#[derive(Clone, Copy, Default)]
struct FaceLoad {
    traction: V3,
    flux: f64,
    coefficient: f64,
    ambient_times: f64,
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

/// Elmer element code and, for each Elmer node, the index in FEMOS's
/// (Nastran) node order.
fn code(kind: ElementKind) -> Option<(u32, &'static [usize])> {
    const ORDER: [usize; 20] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
    ];
    // Elmer's 15-node wedge lists the top midsides before the vertical ones.
    const WEDGE15: [usize; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 9, 10, 11];
    use ElementKind::*;
    Some(match kind {
        Tetra4 => (504, &ORDER[..4]),
        Tetra10 => (510, &ORDER[..10]),
        Penta6 => (706, &ORDER[..6]),
        Penta15 => (715, &WEDGE15[..]),
        Hexa8 => (808, &ORDER[..8]),
        Hexa20 => (820, &ORDER[..20]),
        _ => return None,
    })
}

/// Code and nodes of the boundary element on face `face` of a solid: corners
/// first, then the midsides.
fn face_element(e: &Element, face: usize) -> Option<(u32, Vec<Id>)> {
    let ring = *e.kind.face_rings().get(face)?;
    let quadratic = matches!(
        e.kind,
        ElementKind::Tetra10 | ElementKind::Penta15 | ElementKind::Hexa20
    );
    let corners = if quadratic {
        ring.len() / 2
    } else {
        ring.len()
    };
    let index: Vec<usize> = if quadratic {
        let even = ring.iter().step_by(2);
        even.chain(ring.iter().skip(1).step_by(2))
            .copied()
            .collect()
    } else {
        ring.to_vec()
    };
    let code = match (corners, quadratic) {
        (3, false) => 303,
        (3, true) => 306,
        (4, false) => 404,
        (4, true) => 408,
        _ => return None,
    };
    let nodes = index
        .iter()
        .map(|&i| e.nodes.get(i).copied())
        .collect::<Option<Vec<_>>>()?;
    Some((code, nodes))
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

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Unit normal of a face from its corners (outward for `faces()` order).
fn normal(corners: &[V3]) -> Option<V3> {
    let (a, b) = match corners {
        [p, q, r] => (sub(*q, *p), sub(*r, *p)),
        [p, q, r, s] => (sub(*r, *p), sub(*s, *q)),
        _ => return None,
    };
    let n = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    (length > 0.0 && length.is_finite()).then(|| n.map(|v| v / length))
}

/// A number as the SIF and mesh files take it.
fn num(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    if v == 0.0 || (1e-3..1e7).contains(&v.abs()) {
        format!("{v}")
    } else {
        format!("{v:e}")
    }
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

/// Everything Elmer cannot run of this model and analysis.
pub fn refusals(model: &Model, analysis: &Analysis) -> Vec<Refusal> {
    match write(model, analysis) {
        Ok(_) => Vec::new(),
        Err(e) => e.0,
    }
}

/// The deck of one analysis with one subcase.
pub fn write(model: &Model, analysis: &Analysis) -> Result<Written, Error> {
    let mut plan = Plan::default();
    let physics = match analysis.kind {
        AnalysisKind::Static => Physics::Elastic,
        AnalysisKind::Modes { .. } => Physics::Modes,
        AnalysisKind::SteadyHeat => Physics::Heat,
        AnalysisKind::TransientHeat { .. } => Physics::TransientHeat,
        _ => {
            plan.refuse(
                "the Elmer translator writes statics, natural frequencies and heat conduction only",
                Some((EntityKind::Analysis, analysis.id)),
            );
            return Err(Error(plan.refusals));
        }
    };
    let heat = matches!(physics, Physics::Heat | Physics::TransientHeat);
    if analysis.settings.prestressed {
        plan.refuse("prestressed modes are not translated for Elmer", None);
    }
    if analysis.outputs.grid_point_forces {
        plan.warn("Elmer gives no grid point force balance: freebody displays are not available");
    }
    if analysis.subcases.len() > 1 {
        plan.refuse(
            "the Elmer translator runs one subcase at a time: make one analysis per subcase",
            Some((EntityKind::Analysis, analysis.id)),
        );
    }
    let none = Subcase::default();
    let subcase = analysis.subcases.first().unwrap_or(&none);
    let (frames, _) = Frames::new(model);
    let positions = model.node_positions();

    // Elements, their bodies (one per property) and the nodes they use.
    let mut bodies: Vec<Id> = Vec::new();
    let mut elements: Vec<(&Element, u32, &[usize], usize)> = Vec::new();
    let mut used: BTreeSet<Id> = BTreeSet::new();
    for e in model.elements.values() {
        let Some((number, order)) = code(e.kind) else {
            let reason = UNSUPPORTED_ELEMENTS
                .iter()
                .find(|u| u.0 == e.kind)
                .map_or("not translated for Elmer", |u| u.1);
            plan.refuse(
                format!("{} elements: {reason}", e.kind.name()),
                Some((EntityKind::Element, e.id)),
            );
            continue;
        };
        if e.nodes.len() < order.len() || e.nodes.iter().any(|n| !positions.contains_key(n)) {
            plan.refuse(
                format!("element {} has missing nodes", e.id),
                Some((EntityKind::Element, e.id)),
            );
            continue;
        }
        let body = match bodies.iter().position(|&p| p == e.pid) {
            Some(i) => i,
            None => {
                bodies.push(e.pid);
                bodies.len() - 1
            }
        };
        used.extend(e.nodes.iter().take(order.len()));
        elements.push((e, number, order, body + 1));
    }
    if elements.is_empty() {
        plan.refuse("there is no solid element to solve", None);
    }
    let node_number: BTreeMap<Id, usize> = used.iter().copied().zip(1..).collect();

    // One material per body.
    let mut materials: Vec<String> = Vec::new();
    let mut densities: Vec<f64> = Vec::new();
    for &pid in &bodies {
        let mid = match model.properties.get(&pid).map(|p| &p.data) {
            Some(PropertyData::Solid { mid, material_cs }) => {
                if material_cs.is_some_and(|c| c != 0) {
                    plan.warn("material coordinate systems are ignored for isotropic materials");
                }
                *mid
            }
            _ => {
                plan.refuse(
                    format!("property {pid} is not a solid property"),
                    Some((EntityKind::Property, pid)),
                );
                continue;
            }
        };
        let Some(m) = model.materials.get(&mid) else {
            plan.refuse(
                format!("material {mid} does not exist"),
                Some((EntityKind::Property, pid)),
            );
            continue;
        };
        let rho = m.data.density();
        densities.push(rho);
        let mut text = format!("  Density = Real {}\n", num(rho));
        if heat {
            match &m.thermal {
                Some(t) if t.conductivity > 0.0 => {
                    let _ = writeln!(text, "  Heat Conductivity = Real {}", num(t.conductivity));
                    let _ = writeln!(text, "  Heat Capacity = Real {}", num(t.specific_heat));
                }
                _ => plan.refuse(
                    format!("material {mid} has no thermal conductivity"),
                    Some((EntityKind::Material, mid)),
                ),
            }
        } else {
            match m.data.isotropic_constants() {
                Some(c) => {
                    let _ = writeln!(text, "  Youngs Modulus = Real {}", num(c.e));
                    let _ = writeln!(text, "  Poisson Ratio = Real {}", num(c.nu));
                }
                None => plan.refuse(
                    format!("material {mid}: only isotropic materials are translated for Elmer"),
                    Some((EntityKind::Material, mid)),
                ),
            }
        }
        if physics == Physics::Modes && rho <= 0.0 {
            plan.refuse(
                format!("material {mid} has no density"),
                Some((EntityKind::Material, mid)),
            );
        }
        if matches!(m.data, MaterialData::Isotropic { ge, .. } if ge != 0.0) {
            plan.warn("structural damping of materials is ignored");
        }
        materials.push(text);
    }

    // Prescribed values by (node, dof); heat uses dof 1 for the temperature.
    let mut fixed: BTreeMap<(usize, u8), f64> = BTreeMap::new();
    let components: u8 = if heat { 1 } else { 3 };
    let mut fix = |plan: &mut Plan, node: Id, dofs: Dofs, value: f64| {
        let Some(&n) = node_number.get(&node) else {
            if model.nodes.contains_key(&node) {
                plan.warn("constraints on nodes of no solid element are left out");
            }
            return;
        };
        let out_cs = model.nodes.get(&node).map_or(0, |x| x.out_cs);
        let translations = (1..=3).filter(|&d| dofs.has(d)).count();
        if !heat && out_cs != 0 && translations > 0 && (translations < 3 || value != 0.0) {
            plan.refuse(
                format!(
                    "node {node} is constrained in coordinate system {out_cs}: only basic directions \
                     (or all three translations held at zero) can be written for Elmer"
                ),
                Some((EntityKind::Node, node)),
            );
            return;
        }
        for d in 1..=components {
            if dofs.has(d) {
                fixed.insert((n, d), value);
            }
        }
    };
    let constraints = subcase
        .constraint_set
        .and_then(|id| model.constraint_sets.get(&id));
    for (&id, node) in &model.nodes {
        if !heat && !node.permanent_spc.is_empty() && node_number.contains_key(&id) {
            fix(&mut plan, id, node.permanent_spc, 0.0);
        }
    }
    for spc in constraints.iter().flat_map(|c| &c.spcs) {
        fix(&mut plan, spc.node, spc.dofs, spc.value);
    }
    if constraints.is_some_and(|c| !c.equations.is_empty()) {
        plan.refuse("constraint equations are not translated for Elmer", None);
    }

    // Loads.
    let mut nodal: BTreeMap<(usize, u8), f64> = BTreeMap::new();
    let mut faces: BTreeMap<(Id, usize), FaceLoad> = BTreeMap::new();
    let mut gravity = [0.0; 3];
    let mut initial = analysis.settings.initial_temperature;
    let sets = [subcase.load_set, subcase.temperature_set];
    for (factor, load) in sets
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
            Load::Force { node, cs, vector } => {
                let at = positions.get(&node).copied();
                let basic = at.and_then(|p| frames.vector_to_basic(cs, p, vector));
                match (node_number.get(&node), basic) {
                    (Some(&n), Some(v)) => {
                        for (d, v) in (1..).zip(v) {
                            *nodal.entry((n, d)).or_default() += factor * v;
                        }
                    }
                    _ => plan.refuse(
                        format!("the force on node {node} is on no solid element"),
                        Some((EntityKind::Node, node)),
                    ),
                }
            }
            Load::Moment { node, .. } => plan.refuse(
                "moments cannot be applied to solid elements: they have no rotations",
                Some((EntityKind::Node, node)),
            ),
            Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } => {
                if direction.is_some() {
                    plan.refuse(
                        "pressure with a direction vector is not translated for Elmer",
                        Some((EntityKind::Element, element)),
                    );
                    continue;
                }
                let Some(key) = on_face(&mut plan, element, face) else {
                    continue;
                };
                let outward = model.elements.get(&element).and_then(|e| {
                    let ids = e.kind.faces().get(key.1)?;
                    let corners: Vec<V3> = ids
                        .iter()
                        .filter_map(|&i| positions.get(e.nodes.get(i)?).copied())
                        .collect();
                    normal(&corners)
                });
                match outward {
                    Some(n) => {
                        let t = &mut faces.entry(key).or_default().traction;
                        for k in 0..3 {
                            t[k] -= factor * pressure * n[k];
                        }
                    }
                    None => plan.refuse(
                        format!("element {element}: the loaded face has no area"),
                        Some((EntityKind::Element, element)),
                    ),
                }
            }
            Load::Gravity { cs, accel } => match frames.vector_to_basic(cs, [0.0; 3], accel) {
                Some(a) => {
                    for k in 0..3 {
                        gravity[k] += factor * a[k];
                    }
                }
                None => plan.refuse("the gravity load names no usable coordinate system", None),
            },
            Load::HeatSource { node, power } => match node_number.get(&node) {
                Some(&n) => *nodal.entry((n, 1)).or_default() += factor * power,
                None => plan.refuse(
                    format!("the heat source on node {node} is on no solid element"),
                    Some((EntityKind::Node, node)),
                ),
            },
            Load::HeatFlux {
                element,
                face,
                flux,
                ..
            } => {
                if let Some(key) = on_face(&mut plan, element, face) {
                    faces.entry(key).or_default().flux += factor * flux;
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
                        "a film coefficient that depends on temperature is not translated for Elmer",
                        Some((EntityKind::Element, element)),
                    );
                }
                if let Some(key) = on_face(&mut plan, element, face) {
                    let f = faces.entry(key).or_default();
                    f.coefficient += factor * coefficient;
                    f.ambient_times += factor * coefficient * ambient;
                }
            }
            Load::NodalTemperature { node, temperature } => {
                if heat {
                    fix(&mut plan, node, Dofs(1), temperature);
                } else {
                    plan.refuse("thermal stress loads are not translated for Elmer", None);
                }
            }
            Load::DefaultTemperature { temperature } => {
                if heat {
                    initial.get_or_insert(temperature);
                } else {
                    plan.refuse("thermal stress loads are not translated for Elmer", None);
                }
            }
            Load::EnforcedDisplacement { node, dofs, value } => {
                fix(&mut plan, node, dofs, factor * value);
            }
            Load::RotationalVelocity { .. } => {
                plan.refuse("rotational velocity is not translated for Elmer", None);
            }
            Load::Radiation { element, .. } => plan.refuse(
                "radiation is not translated for Elmer",
                Some((EntityKind::Element, element)),
            ),
            Load::HeatGeneration { element, .. } => plan.refuse(
                "heat generation is not translated for Elmer",
                Some((EntityKind::Element, element)),
            ),
        }
    }
    nodal.retain(|_, v| *v != 0.0);

    if !plan.refusals.is_empty() {
        return Err(Error(plan.refusals));
    }

    // ---- boundary elements: one boundary number per distinct face condition
    let mut conditions: Vec<String> = Vec::new();
    let mut boundary = Vec::new();
    for (&(element, face), load) in &faces {
        let Some((number, nodes)) = model
            .elements
            .get(&element)
            .and_then(|e| face_element(e, face))
        else {
            continue;
        };
        let mut text = String::new();
        for (k, t) in load.traction.iter().enumerate() {
            if *t != 0.0 {
                let _ = writeln!(text, "  Force {} = Real {}", k + 1, num(*t));
            }
        }
        if load.flux != 0.0 || load.coefficient != 0.0 {
            text.push_str("  Heat Flux BC = Logical True\n");
        }
        if load.flux != 0.0 {
            let _ = writeln!(text, "  Heat Flux = Real {}", num(load.flux));
        }
        if load.coefficient != 0.0 {
            let _ = writeln!(
                text,
                "  Heat Transfer Coefficient = Real {}\n  External Temperature = Real {}",
                num(load.coefficient),
                num(load.ambient_times / load.coefficient)
            );
        }
        if text.is_empty() {
            continue;
        }
        let index = match conditions.iter().position(|c| *c == text) {
            Some(i) => i,
            None => {
                conditions.push(text);
                conditions.len() - 1
            }
        };
        boundary.push((index + 1, element, number, nodes));
    }
    let element_number: BTreeMap<Id, usize> = elements.iter().map(|e| e.0.id).zip(1..).collect();

    // ---- mesh files
    let mut types: BTreeMap<u32, usize> = BTreeMap::new();
    for (_, number, ..) in &elements {
        *types.entry(*number).or_default() += 1;
    }
    for (_, _, number, _) in &boundary {
        *types.entry(*number).or_default() += 1;
    }
    let mut header = format!(
        "{} {} {}\n{}\n",
        node_number.len(),
        elements.len(),
        boundary.len(),
        types.len()
    );
    for (number, count) in &types {
        let _ = writeln!(header, "{number} {count}");
    }
    let mut nodes = String::new();
    for (&id, &n) in &node_number {
        let p = positions.get(&id).copied().unwrap_or_default();
        let _ = writeln!(nodes, "{n} -1 {} {} {}", num(p[0]), num(p[1]), num(p[2]));
    }
    let list = |ids: &mut dyn Iterator<Item = &Id>| {
        let v: Vec<String> = ids
            .filter_map(|n| node_number.get(n))
            .map(ToString::to_string)
            .collect();
        v.join(" ")
    };
    let mut body_file = String::new();
    for (i, (e, number, order, body)) in elements.iter().enumerate() {
        let text = list(&mut order.iter().filter_map(|&k| e.nodes.get(k)));
        let _ = writeln!(body_file, "{} {body} {number} {text}", i + 1);
    }
    let mut boundary_file = String::new();
    for (i, (index, element, number, ids)) in boundary.iter().enumerate() {
        let parent = element_number.get(element).copied().unwrap_or(0);
        let text = list(&mut ids.iter());
        let _ = writeln!(
            boundary_file,
            "{} {index} {parent} 0 {number} {text}",
            i + 1
        );
    }

    // ---- conditions on nodes, grouped by identical content
    let mut pointwise: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let name = |d: u8| {
        if heat {
            "Temperature".to_string()
        } else {
            format!("Displacement {d}")
        }
    };
    let mut per_node: BTreeMap<usize, String> = BTreeMap::new();
    for (&(n, d), &v) in &fixed {
        let _ = writeln!(
            per_node.entry(n).or_default(),
            "  {} = Real {}",
            name(d),
            num(v)
        );
    }
    for (n, text) in per_node {
        pointwise.entry(text).or_default().push(n);
    }
    let mut per_node: BTreeMap<usize, String> = BTreeMap::new();
    for (&(n, d), &v) in &nodal {
        let _ = writeln!(
            per_node.entry(n).or_default(),
            "  {} Load = Real {}",
            name(d),
            num(v)
        );
    }
    for (n, text) in per_node {
        pointwise.entry(text).or_default().push(n);
    }

    // ---- the solver input file
    let mut sif = format!(
        "! Written by FEMOS for ElmerSolver.\n! {}\nHeader\n  Mesh DB \".\" \"mesh\"\n  Results Directory \".\"\nEnd\n\n",
        model.title.replace(['\n', '\r'], " ")
    );
    sif.push_str(
        "Simulation\n  Max Output Level = 5\n  Coordinate System = \"Cartesian 3D\"\n  Coordinate Mapping(3) = 1 2 3\n  Steady State Max Iterations = 1\n",
    );
    if let AnalysisKind::TransientHeat { time_step, steps } = analysis.kind {
        let _ = writeln!(
            sif,
            "  Simulation Type = Transient\n  Timestepping Method = \"BDF\"\n  BDF Order = 2\n  \
             Timestep Sizes(1) = {}\n  Timestep Intervals(1) = {steps}\n  Output Intervals(1) = 1",
            num(time_step)
        );
    } else {
        sif.push_str("  Simulation Type = Steady State\n  Output Intervals(1) = 1\n");
    }
    let _ = writeln!(
        sif,
        "  Post File = \"{OUTPUT_BASE}.vtu\"\nEnd\n\nConstants\nEnd\n"
    );
    let has_gravity = gravity != [0.0; 3];
    for i in 0..bodies.len() {
        let n = i + 1;
        let _ = writeln!(sif, "Body {n}\n  Equation = 1\n  Material = {n}");
        if has_gravity {
            let _ = writeln!(sif, "  Body Force = {n}");
        }
        if heat && initial.is_some() {
            sif.push_str("  Initial Condition = 1\n");
        }
        sif.push_str("End\n\n");
    }
    for (i, text) in materials.iter().enumerate() {
        let _ = writeln!(sif, "Material {}\n{text}End\n", i + 1);
    }
    if has_gravity {
        for (i, rho) in densities.iter().enumerate() {
            let _ = writeln!(sif, "Body Force {}", i + 1);
            for (k, a) in gravity.iter().enumerate() {
                let _ = writeln!(sif, "  Stress Bodyforce {} = Real {}", k + 1, num(rho * a));
            }
            sif.push_str("End\n\n");
        }
    }
    if let (true, Some(t)) = (heat, initial) {
        let _ = writeln!(
            sif,
            "Initial Condition 1\n  Temperature = Real {}\nEnd\n",
            num(t)
        );
    }
    sif.push_str("Equation 1\n  Active Solvers(1) = 1\nEnd\n\nSolver 1\n");
    if heat {
        sif.push_str(
            "  Equation = \"Heat Equation\"\n  Procedure = \"HeatSolve\" \"HeatSolver\"\n  \
             Variable = \"Temperature\"\n",
        );
    } else {
        sif.push_str(
            "  Equation = \"Linear elasticity\"\n  Procedure = \"StressSolve\" \"StressSolver\"\n  \
             Variable = -dofs 3 \"Displacement\"\n  Calculate Stresses = Logical True\n  \
             Displace Mesh = Logical False\n",
        );
    }
    if let AnalysisKind::Modes {
        count,
        f_min,
        f_max,
        ..
    } = analysis.kind
    {
        if f_min.is_some() || f_max.is_some() {
            plan.warn("the frequency window is ignored: the lowest modes are computed");
        }
        let _ = writeln!(
            sif,
            "  Eigen Analysis = Logical True\n  Eigen System Values = Integer {}\n  \
             Eigen System Select = String \"Smallest Magnitude\"",
            count.max(1)
        );
    }
    // `Lumped Mass Matrix = Logical True` stops the eigen solver of Elmer 26.1
    // (DNAUPD, info -9999), on a bar and on a cantilever alike: not written.
    if analysis.solution.mass == Some(MassFormulation::Lumped) {
        plan.warn(LUMPED_MASS);
    }
    sif.push_str(
        "  Linear System Solver = \"Direct\"\n  Linear System Direct Method = \"Umfpack\"\n  \
         Steady State Convergence Tolerance = 1.0e-6\n",
    );
    for (key, value) in &analysis.solution.extra {
        let _ = writeln!(sif, "  {key} = {value}");
    }
    sif.push_str("End\n\n");
    let mut number = 0;
    for (i, text) in conditions.iter().enumerate() {
        number += 1;
        let _ = writeln!(
            sif,
            "Boundary Condition {number}\n  Target Boundaries(1) = {}\n{text}End\n",
            i + 1
        );
    }
    for (text, ids) in &pointwise {
        number += 1;
        let ids_text: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let _ = writeln!(
            sif,
            "Boundary Condition {number}\n  Target Nodes({}) = {}\n{text}End\n",
            ids.len(),
            ids_text.join(" ")
        );
    }
    // Lines marked as Nastran executive, case or model control belong to that
    // dialect (ElmerSolver stops at them); every other line is the user's.
    let nastran = |l: &&String| {
        ["EXEC:", "CASE:", "MODEL:"]
            .iter()
            .any(|p| l.starts_with(p))
    };
    if analysis.extra_lines.iter().any(|l| nastran(&l)) {
        plan.warn("Nastran control lines of the imported deck are left out");
    }
    for line in analysis.extra_lines.iter().filter(|l| !nastran(l)) {
        sif.push_str(line);
        sif.push('\n');
    }

    Ok(Written {
        sif,
        files: vec![
            ("mesh/mesh.header".to_string(), header),
            ("mesh/mesh.nodes".to_string(), nodes),
            ("mesh/mesh.elements".to_string(), body_file),
            ("mesh/mesh.boundary".to_string(), boundary_file),
        ],
        warnings: plan.warnings,
    })
}
