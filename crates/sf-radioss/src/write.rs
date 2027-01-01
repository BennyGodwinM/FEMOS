//! The writer: the Starter file (`femos_0000.rad`) and the Engine file
//! (`femos_0001.rad`) of one direct transient analysis.
//!
//! Fixed format, fields of 10 characters (numbers of 20). Block format 2022.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use sf_model::coords::Frames;
use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, AnalysisKind, Dofs, Element, ElementKind, FunctionDomain, Id, Load, MaterialData,
    Model, PropertyData, Subcase, V3,
};

/// Root name of the run: the solver takes it from the file names.
pub const ROOT: &str = "femos";
/// The Starter's input file. The name must end in `_0000.rad`.
pub const STARTER_FILE: &str = "femos_0000.rad";
/// The Engine's input file.
pub const ENGINE_FILE: &str = "femos_0001.rad";

/// Element kinds this translator refuses, with the reason.
pub const UNSUPPORTED_ELEMENTS: &[(ElementKind, &str)] = &[
    (ElementKind::Tria3, SHELL),
    (ElementKind::Quad4, SHELL),
    (ElementKind::Tria6, SHELL),
    (ElementKind::Quad8, SHELL),
    (ElementKind::Penta6, OTHER_SOLID),
    (ElementKind::Penta15, OTHER_SOLID),
    (ElementKind::Hexa20, OTHER_SOLID),
    (ElementKind::Shear, NOT),
    (ElementKind::Rod, NOT),
    (ElementKind::Bar, NOT),
    (ElementKind::Beam, NOT),
    (ElementKind::Spring, NOT),
    (ElementKind::Bush, NOT),
    (ElementKind::Mass, NOT),
    (ElementKind::Rigid, NOT),
    (ElementKind::Interp, NOT),
];

const SHELL: &str = "shells are not translated for OpenRadioss yet";
const OTHER_SOLID: &str = "only 8-node bricks and 4- and 10-node tetrahedra are translated for \
                           OpenRadioss";
const NOT: &str = "not translated for OpenRadioss";

/// Most problems listed.
const MAX: usize = 20;

/// Something OpenRadioss (or this translator) cannot run.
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

/// A deck: the Starter and the Engine texts.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub starter: String,
    pub engine: String,
    /// Time states the Engine is asked to write, the one at time zero included.
    pub states: u32,
    pub warnings: Vec<String>,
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

/// An integer field.
fn int(v: impl std::fmt::Display) -> String {
    format!("{v:>10}")
}

/// A number field of 20 characters, with all the digits of an f64.
fn num(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    let plain = format!("{v}");
    let text = if plain.len() <= 19 && (v == 0.0 || (1e-4..1e15).contains(&v.abs())) {
        plain
    } else {
        format!("{v:.12E}")
    };
    format!("{text:>20}")
}

/// Ids, ten to a line.
fn id_lines(out: &mut String, ids: impl IntoIterator<Item = Id>) {
    let mut n = 0;
    for id in ids {
        out.push_str(&int(id));
        n += 1;
        if n % 10 == 0 {
            out.push('\n');
        }
    }
    if n % 10 != 0 {
        out.push('\n');
    }
}

/// A title line: printable ASCII, at most 100 characters, never a keyword.
fn title(text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c.is_ascii_graphic() { c } else { ' ' })
        .take(100)
        .collect();
    let clean = clean.trim().to_string();
    if clean.is_empty() || clean.starts_with(['/', '#', '$']) {
        format!("- {clean}").trim().to_string()
    } else {
        clean
    }
}

/// The loads of a load set or combination, with their factors and the set
/// each belongs to (which decides the time function).
fn loads_of(model: &Model, id: Id) -> Vec<(f64, Id, &Load)> {
    if let Some(set) = model.load_sets.get(&id) {
        return set.loads.iter().map(|l| (1.0, id, l)).collect();
    }
    let Some(c) = model.load_combinations.get(&id) else {
        return Vec::new();
    };
    c.terms
        .iter()
        .filter_map(|&(factor, set)| Some((factor * c.scale, set, model.load_sets.get(&set)?)))
        .flat_map(|(factor, id, set)| set.loads.iter().map(move |l| (factor, id, l)))
        .collect()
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
    let b = b?;
    faces
        .iter()
        .position(|f| f.len() == 4 && (0..4).any(|i| f[i] == a && f[(i + 2) % 4] == b))
}

/// Everything OpenRadioss cannot run of this model and analysis.
pub fn refusals(model: &Model, analysis: &Analysis) -> Vec<Refusal> {
    match write(model, analysis) {
        Ok(_) => Vec::new(),
        Err(e) => e.0,
    }
}

/// Key of a group of nodes that share a load or a constraint.
type Bits = u64;

/// The deck of one direct transient analysis with one subcase.
pub fn write(model: &Model, analysis: &Analysis) -> Result<Written, Error> {
    let mut plan = Plan::default();
    let AnalysisKind::Transient {
        time_step,
        steps,
        damping,
    } = analysis.kind
    else {
        plan.refuse(
            "the OpenRadioss translator runs the direct transient analysis only",
            Some((EntityKind::Analysis, analysis.id)),
        );
        return Err(Error(plan.refusals));
    };
    if !(time_step.is_finite() && time_step > 0.0) || steps == 0 {
        plan.refuse(
            "the time step and the number of steps must be positive",
            Some((EntityKind::Analysis, analysis.id)),
        );
    }
    if analysis.subcases.len() > 1 {
        plan.refuse(
            "the OpenRadioss translator runs one subcase at a time: make one analysis per subcase",
            Some((EntityKind::Analysis, analysis.id)),
        );
    }
    let settings = &analysis.settings;
    if settings.method != Default::default() {
        plan.warn("the modal method is not used: OpenRadioss integrates the whole model directly");
    }
    if damping != 0.0
        || !settings.damping_table.is_empty()
        || settings.structural_damping.is_some()
        || settings.frequency_damping.is_some()
    {
        plan.warn(
            "damping ratios and structural damping are not applied: an explicit solution has no \
             modes to damp; give Rayleigh damping instead",
        );
    }
    let none = Subcase::default();
    let subcase = analysis.subcases.first().unwrap_or(&none);
    let (frames, _) = Frames::new(model);
    let positions = model.node_positions();

    // Parts: one for each property and element kind.
    let mut parts: Vec<(Id, ElementKind)> = Vec::new();
    let mut elements: Vec<(&Element, usize)> = Vec::new();
    let mut used: BTreeSet<Id> = BTreeSet::new();
    for e in model.elements.values() {
        let count = match e.kind {
            ElementKind::Hexa8 => 8,
            ElementKind::Tetra4 => 4,
            ElementKind::Tetra10 => 10,
            _ => {
                let reason = UNSUPPORTED_ELEMENTS
                    .iter()
                    .find(|u| u.0 == e.kind)
                    .map_or(NOT, |u| u.1);
                plan.refuse(
                    format!("{} elements: {reason}", e.kind.name()),
                    Some((EntityKind::Element, e.id)),
                );
                continue;
            }
        };
        if e.nodes.len() < count || e.nodes.iter().any(|n| !positions.contains_key(n)) {
            plan.refuse(
                format!("element {} has missing nodes", e.id),
                Some((EntityKind::Element, e.id)),
            );
            continue;
        }
        let key = (e.pid, e.kind);
        let part = match parts.iter().position(|p| *p == key) {
            Some(i) => i,
            None => {
                parts.push(key);
                parts.len() - 1
            }
        };
        used.extend(e.nodes.iter().take(count));
        elements.push((e, part + 1));
    }
    if elements.is_empty() {
        plan.refuse("there is no solid element to solve", None);
    }

    // Materials: one for each material in use.
    let mut materials: BTreeMap<Id, String> = BTreeMap::new();
    let mut part_material: Vec<Id> = Vec::new();
    for &(pid, _) in &parts {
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
                part_material.push(0);
                continue;
            }
        };
        part_material.push(mid);
        if materials.contains_key(&mid) {
            continue;
        }
        let Some(m) = model.materials.get(&mid) else {
            plan.refuse(
                format!("material {mid} does not exist"),
                Some((EntityKind::Property, pid)),
            );
            continue;
        };
        let rho = m.data.density();
        if rho.is_nan() || rho <= 0.0 {
            plan.refuse(
                format!("material {mid} has no density: an explicit solution needs mass"),
                Some((EntityKind::Material, mid)),
            );
        }
        if !m.plastic.is_empty() {
            plan.warn("plasticity curves are left out: the materials are written as elastic");
        }
        if matches!(m.data, MaterialData::Isotropic { ge, .. } if ge != 0.0) {
            plan.warn("structural damping of materials is ignored");
        }
        match m.data.isotropic_constants() {
            Some(c) => {
                let text = format!(
                    "/MAT/LAW1/{mid}\n{}\n{}\n{}{}\n",
                    title(&format!("material {mid} {}", m.title)),
                    num(rho),
                    num(c.e),
                    num(c.nu)
                );
                materials.insert(mid, text);
            }
            None => plan.refuse(
                format!("material {mid}: only isotropic materials are translated for OpenRadioss"),
                Some((EntityKind::Material, mid)),
            ),
        }
    }

    // Constraints: nodes by the translations held.
    let mut held: BTreeMap<Id, u8> = BTreeMap::new();
    let mut hold = |plan: &mut Plan, node: Id, dofs: Dofs, value: f64| {
        if !used.contains(&node) {
            if model.nodes.contains_key(&node) {
                plan.warn("constraints on nodes of no solid element are left out");
            }
            return;
        }
        let translations = (1..=3).filter(|&d| dofs.has(d)).count();
        if translations == 0 {
            return;
        }
        if value != 0.0 {
            plan.refuse(
                "prescribed displacements other than zero are not translated for OpenRadioss",
                Some((EntityKind::Node, node)),
            );
            return;
        }
        let out_cs = model.nodes.get(&node).map_or(0, |x| x.out_cs);
        if out_cs != 0 && translations < 3 {
            plan.refuse(
                format!(
                    "node {node} is constrained in coordinate system {out_cs}: only basic \
                     directions (or all three translations) can be written for OpenRadioss"
                ),
                Some((EntityKind::Node, node)),
            );
            return;
        }
        let bits = (1..=3).fold(0u8, |b, d| b | (u8::from(dofs.has(d)) << (d - 1)));
        *held.entry(node).or_default() |= bits;
    };
    let constraints = subcase
        .constraint_set
        .and_then(|id| model.constraint_sets.get(&id));
    for (&id, node) in &model.nodes {
        if !node.permanent_spc.is_empty() {
            hold(&mut plan, id, node.permanent_spc, 0.0);
        }
    }
    for spc in constraints.iter().flat_map(|c| &c.spcs) {
        hold(&mut plan, spc.node, spc.dofs, spc.value);
    }
    if constraints.is_some_and(|c| !c.equations.is_empty()) {
        plan.refuse(
            "constraint equations are not translated for OpenRadioss",
            None,
        );
    }

    // Loads, by the time function each follows (0: constant from time zero).
    let function_of = |set: Id| settings.load_functions.get(&set).copied().unwrap_or(0);
    let mut nodal: BTreeMap<(Id, usize, Bits), Vec<Id>> = BTreeMap::new();
    let mut nodal_sum: BTreeMap<(Id, Id, usize), f64> = BTreeMap::new();
    let mut pressures: BTreeMap<(Id, Bits), Vec<Vec<Id>>> = BTreeMap::new();
    let mut gravity: BTreeMap<Id, V3> = BTreeMap::new();
    let sets = [subcase.load_set, subcase.temperature_set];
    for (factor, set, load) in sets
        .into_iter()
        .flatten()
        .flat_map(|id| loads_of(model, id))
    {
        let function = function_of(set);
        match *load {
            Load::Force { node, cs, vector } => {
                let at = positions.get(&node).copied();
                let basic = at.and_then(|p| frames.vector_to_basic(cs, p, vector));
                match (used.contains(&node), basic) {
                    (true, Some(v)) => {
                        for (d, v) in v.into_iter().enumerate() {
                            *nodal_sum.entry((function, node, d)).or_default() += factor * v;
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
                        "pressure with a direction vector is not translated for OpenRadioss",
                        Some((EntityKind::Element, element)),
                    );
                    continue;
                }
                let found = model.elements.get(&element).and_then(|e| {
                    let index = face.and_then(|f| face_of(e, f))?;
                    let corners = e.kind.faces().get(index)?;
                    corners
                        .iter()
                        .map(|&i| e.nodes.get(i).copied())
                        .collect::<Option<Vec<Id>>>()
                        .map(|nodes| (e.kind, nodes))
                });
                match found {
                    Some((kind, nodes)) => {
                        if kind == ElementKind::Tetra10 {
                            plan.warn(
                                "pressure on 10-node tetrahedra is applied to the corner nodes \
                                 of each face: the total force is right, its spread is not",
                            );
                        }
                        let p = factor * pressure;
                        if p != 0.0 {
                            pressures
                                .entry((function, p.to_bits()))
                                .or_default()
                                .push(nodes);
                        }
                    }
                    None => plan.refuse(
                        format!("a face load on element {element} names no face of a solid"),
                        Some((EntityKind::Element, element)),
                    ),
                }
            }
            Load::Gravity { cs, accel } => match frames.vector_to_basic(cs, [0.0; 3], accel) {
                Some(a) => {
                    let g = gravity.entry(function).or_default();
                    for k in 0..3 {
                        g[k] += factor * a[k];
                    }
                }
                None => plan.refuse("the gravity load names no usable coordinate system", None),
            },
            Load::EnforcedDisplacement { node, .. } => plan.refuse(
                "prescribed displacements other than zero are not translated for OpenRadioss",
                Some((EntityKind::Node, node)),
            ),
            Load::RotationalVelocity { .. } => {
                plan.refuse(
                    "rotational velocity is not translated for OpenRadioss",
                    None,
                );
            }
            Load::NodalTemperature { .. } | Load::DefaultTemperature { .. } => {
                plan.refuse("thermal loads are not translated for OpenRadioss", None);
            }
            Load::HeatSource { .. }
            | Load::HeatFlux { .. }
            | Load::Convection { .. }
            | Load::Radiation { .. }
            | Load::HeatGeneration { .. } => plan.warn("heat loads are left out"),
        }
    }
    for ((function, node, d), v) in nodal_sum {
        if v != 0.0 {
            nodal
                .entry((function, d, v.to_bits()))
                .or_default()
                .push(node);
        }
    }

    // Time functions. Radioss extends a curve along its end slopes, FEMOS holds
    // the end values: a point is added on each side.
    let end_time = time_step * f64::from(steps);
    let far = (end_time * 1e3).max(1.0);
    let mut functions: BTreeMap<Id, Vec<[f64; 2]>> = BTreeMap::new();
    let in_use: BTreeSet<Id> = nodal
        .keys()
        .map(|k| k.0)
        .chain(pressures.keys().map(|k| k.0))
        .chain(gravity.keys().copied())
        .collect();
    for &id in &in_use {
        if id == 0 {
            functions.insert(0, vec![[0.0, 1.0], [far, 1.0]]);
            continue;
        }
        let Some(f) = model.functions.get(&id) else {
            plan.refuse(format!("time function {id} does not exist"), None);
            continue;
        };
        if f.domain != FunctionDomain::Time || f.x_log || f.points.is_empty() {
            plan.refuse(
                format!("function {id} is not a plain table against time"),
                None,
            );
            continue;
        }
        let rising = f.points.windows(2).all(|w| w[1][0] > w[0][0]);
        if !rising || f.points.iter().flatten().any(|v| !v.is_finite()) {
            plan.refuse(
                format!("function {id}: the times must rise and every value be a number"),
                None,
            );
            continue;
        }
        let mut points = f.points.clone();
        let (first, last) = (points[0], points[points.len() - 1]);
        if first[0] > 0.0 {
            points.insert(0, [0.0, first[1]]);
        }
        points.push([last[0].max(end_time) + far, last[1]]);
        functions.insert(id, points);
    }

    if !plan.refusals.is_empty() {
        return Err(Error(plan.refusals));
    }

    // Radioss ids: functions keep theirs, the constant one takes a free id.
    let constant = functions.keys().max().copied().unwrap_or(0) + 1;
    let fid = |id: Id| if id == 0 { constant } else { id };

    // ---- the Starter file
    let mut s = String::new();
    let _ = writeln!(s, "#RADIOSS STARTER\n# Written by FEMOS.\n/BEGIN\n{ROOT}");
    // The Starter refuses a deck without units (error 574). The same system
    // is named for the input and for the work, so nothing is converted and the
    // numbers stay in the model's own consistent units, whatever they are.
    let units = format!("{:>20}{:>20}{:>20}", "kg", "m", "s");
    let _ = writeln!(s, "{}{}\n{units}\n{units}", int(2022), int(0));
    let _ = writeln!(s, "/TITLE\n{}", title(&model.title));
    for text in materials.values() {
        s.push_str(text);
    }
    for (i, &(pid, kind)) in parts.iter().enumerate() {
        let n = i + 1;
        // Fully integrated bricks (Isolid 14); small strain from time zero
        // (Ismstr 1), as a linear analysis has it. The artificial bulk viscosity
        // (q_a 1.1, q_b 0.05 by default) is for shocks: it took 3.7 % off a
        // reflected elastic wave, so it is switched off (0 would mean the default).
        let isolid = if kind == ElementKind::Hexa8 { 14 } else { 0 };
        let _ = writeln!(
            s,
            "/PROP/SOLID/{n}\n{}\n{}{}\n               1E-20               1E-20\n",
            title(&format!("property {pid} {}", kind.name())),
            int(isolid),
            int(1)
        );
        let _ = writeln!(
            s,
            "/PART/{n}\n{}\n{}{}",
            title(&format!("property {pid} {}", kind.name())),
            int(n),
            int(part_material[i])
        );
    }
    s.push_str("/NODE\n");
    for &id in &used {
        let p = positions.get(&id).copied().unwrap_or_default();
        let _ = writeln!(s, "{}{}{}{}", int(id), num(p[0]), num(p[1]), num(p[2]));
    }
    for (i, &(_, kind)) in parts.iter().enumerate() {
        let n = i + 1;
        let keyword = match kind {
            ElementKind::Hexa8 => "BRICK",
            ElementKind::Tetra4 => "TETRA4",
            _ => "TETRA10",
        };
        let _ = writeln!(s, "/{keyword}/{n}");
        for (e, _) in elements.iter().filter(|e| e.1 == n) {
            let field = |range: std::ops::Range<usize>| -> String {
                e.nodes[range].iter().map(int).collect()
            };
            match kind {
                ElementKind::Hexa8 => {
                    let _ = writeln!(s, "{}{}", int(e.id), field(0..8));
                }
                ElementKind::Tetra4 => {
                    let _ = writeln!(s, "{}{}", int(e.id), field(0..4));
                }
                _ => {
                    // The id on a line of its own, then the ten nodes.
                    let _ = writeln!(s, "{}\n{}", int(e.id), field(0..10));
                }
            }
        }
    }

    let mut group = 0;
    let mut grnod = |s: &mut String, what: &str, ids: &mut dyn Iterator<Item = Id>| -> Id {
        group += 1;
        let _ = writeln!(s, "/GRNOD/NODE/{group}\n{what}");
        id_lines(s, ids);
        group
    };
    let all = grnod(&mut s, "all nodes", &mut used.iter().copied());

    let mut by_pattern: BTreeMap<u8, Vec<Id>> = BTreeMap::new();
    for (&node, &bits) in &held {
        by_pattern.entry(bits).or_default().push(node);
    }
    for (n, (bits, nodes)) in (1..).zip(&by_pattern) {
        let g = grnod(&mut s, "held", &mut nodes.iter().copied());
        let code: String = (0..3)
            .map(|d| if bits & (1 << d) != 0 { '1' } else { '0' })
            .collect();
        let _ = writeln!(
            s,
            "/BCS/{n}\nheld {code}\n   {code} 000{}{}",
            int(0),
            int(g)
        );
    }

    for (&id, points) in &functions {
        let _ = writeln!(s, "/FUNCT/{}\nfunction {id}", fid(id));
        for p in points {
            let _ = writeln!(s, "{}{}", num(p[0]), num(p[1]));
        }
    }

    for (n, (&(function, d, bits), nodes)) in (1..).zip(&nodal) {
        let g = grnod(&mut s, "loaded", &mut nodes.iter().copied());
        let _ = writeln!(
            s,
            "/CLOAD/{n}\nforce\n{}{:>10}{}{}{}          {}{}",
            int(fid(function)),
            ["X", "Y", "Z"][d],
            int(0),
            int(0),
            int(g),
            num(1.0),
            num(f64::from_bits(bits))
        );
    }
    let mut segment = 0;
    for (n, (&(function, bits), faces)) in (1..).zip(&pressures) {
        let _ = writeln!(s, "/SURF/SEG/{n}\npressure");
        for nodes in faces {
            segment += 1;
            let text: String = nodes.iter().map(int).collect();
            let _ = writeln!(s, "{}{text}", int(segment));
        }
        let _ = writeln!(
            s,
            "/PLOAD/{n}\npressure\n{}{}{}{}{}          {}{}",
            int(n),
            int(fid(function)),
            int(0),
            int(0),
            int(0),
            num(1.0),
            num(PRESSURE_SIGN * f64::from_bits(bits))
        );
    }
    let mut n = 0;
    for (&function, g) in &gravity {
        for (d, &a) in g.iter().enumerate() {
            if a == 0.0 {
                continue;
            }
            n += 1;
            let _ = writeln!(
                s,
                "/GRAV/{n}\ngravity\n{}{:>10}{}{}{}          {}{}",
                int(fid(function)),
                ["X", "Y", "Z"][d],
                int(0),
                int(0),
                int(all),
                num(1.0),
                num(a)
            );
        }
    }
    if let Some(v) = settings.initial_velocity.filter(|v| *v != [0.0; 3]) {
        let moving: Vec<Id> = used
            .iter()
            .copied()
            .filter(|n| held.get(n).copied().unwrap_or(0) != 0b111)
            .collect();
        let g = grnod(&mut s, "moving", &mut moving.into_iter());
        let _ = writeln!(
            s,
            "/INIVEL/TRA/1\ninitial velocity\n{}{}{}{}{}",
            num(v[0]),
            num(v[1]),
            num(v[2]),
            int(g),
            int(0)
        );
    }
    if let Some([alpha, beta]) = settings.rayleigh.filter(|r| *r != [0.0; 2]) {
        let _ = writeln!(
            s,
            "/DAMP/1\nRayleigh\n{}{}{}{}{}{}",
            num(alpha),
            num(beta),
            int(all),
            int(0),
            num(0.0),
            num(0.0)
        );
    }
    s.push_str("/END\n");

    // ---- the Engine file. A state is written at the first cycle at or past
    // each multiple of the interval, and none when the run ends: the run goes
    // on for half an interval so that the last state is among them.
    let stop = end_time + 0.5 * time_step;
    let mut e = String::new();
    let _ = writeln!(e, "/RUN/{ROOT}/1\n{stop:.15E}");
    let _ = writeln!(e, "/ANIM/DT\n0 {time_step:.15E}");
    e.push_str("/ANIM/VECT/DISP\n/ANIM/VECT/VEL\n");
    if analysis.outputs.constraint_forces {
        e.push_str("/ANIM/VECT/FREAC\n");
    }
    if analysis.outputs.stress {
        e.push_str("/ANIM/ELEM/VONM\n/ANIM/BRICK/TENS/STRESS\n");
    }
    let _ = writeln!(e, "/TFILE\n{:.15E}", time_step / 10.0);
    e.push_str("/PRINT/-100\n");
    for line in &analysis.extra_lines {
        // Lines marked as Nastran control belong to that dialect.
        if ["EXEC:", "CASE:", "MODEL:"]
            .iter()
            .any(|p| line.starts_with(p))
        {
            plan.warn("Nastran control lines of the imported deck are left out");
        } else {
            e.push_str(line);
            e.push('\n');
        }
    }

    Ok(Written {
        starter: s,
        engine: e,
        states: steps + 1,
        warnings: plan.warnings,
    })
}

/// A positive FEMOS pressure pushes on the face. The segments are written with
/// their nodes in the order of the face seen from outside; with that order
/// Radioss takes a positive value as a pull, hence the sign (shown by the bar
/// in tension of the benchmarks).
const PRESSURE_SIGN: f64 = -1.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_have_their_widths() {
        assert_eq!(int(12), "        12");
        for v in [0.0, -0.0, 1.0, 210000.0, 7.85e-9, -1.0 / 3.0, 1e30, 12.5] {
            let text = num(v);
            assert_eq!(text.len(), 20, "{text}");
            assert_eq!(text.trim().parse::<f64>().unwrap(), v + 0.0, "{text}");
        }
        assert_eq!(title("/BEGIN"), "- /BEGIN");
        assert_eq!(title("  a\tb  "), "a b");
        assert_eq!(title(""), "-");
        let mut s = String::new();
        id_lines(&mut s, 1..=12);
        assert_eq!(s.lines().count(), 2);
    }
}
