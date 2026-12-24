//! Equations, boundary conditions, initial conditions and steps.

use super::mesh::Plan;
use super::Writer;
use crate::order;
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

const INITIAL: &str = "INITIAL CONDITIONS";

/// Straight pieces each segment of a logarithmic function is written with.
const LOG_PIECES: u32 = 32;

/// Modes retained by a modal solution when the analysis does not say.
pub const DEFAULT_RETAINED_MODES: u32 = 20;

/// Stands in the deck for the modal damping of a table against frequency until
/// the natural frequencies are known.
pub const DAMPING_MARK: &str = "** FEMOS: modal damping from a table against frequency";

/// The `*MODAL DAMPING` card of an analysis whose damping is tabulated against
/// frequency, one line for each mode: the table is read at the mode's own
/// frequency. `None` when the analysis has no such table, or the function it
/// names cannot be read.
pub fn modal_damping_block(
    model: &Model,
    analysis: &Analysis,
    frequencies: &[f64],
    precision: Option<usize>,
) -> Option<String> {
    let s = &analysis.settings;
    let table = s.frequency_damping?;
    let function = model
        .functions
        .get(&table.function)
        .filter(|f| f.domain == FunctionDomain::Frequency)?;
    let extra = s.structural_damping.unwrap_or(0.0) / 2.0;
    let mut out = String::from("*MODAL DAMPING");
    for (i, &f) in frequencies.iter().enumerate() {
        let ratio = table.form.critical_ratio(function.value(f)?) + extra;
        let mode = i + 1;
        out.push_str(&format!(
            "\n{mode}, {mode}, {}",
            super::real(ratio, precision)
        ));
    }
    (!frequencies.is_empty()).then_some(out)
}

/// (node, dof) -> value
type Values = BTreeMap<(Id, u8), f64>;

/// (element, face 1.. or 0 for a shell) -> value
type Faces<T> = BTreeMap<(Id, u8), T>;

#[derive(Default)]
struct Loads {
    cload: Values,
    pressure: Faces<f64>,
    gravity: Option<V3>,
    /// (omega squared, point, axis)
    spins: Vec<(f64, V3, V3)>,
    temps: BTreeMap<Id, f64>,
    default_temp: Option<f64>,
    enforced: Values,
    /// Concentrated heat sources per node.
    cflux: BTreeMap<Id, f64>,
    dflux: Faces<f64>,
    /// (coefficient, ambient temperature)
    film: Faces<(f64, f64)>,
    /// (emissivity, ambient temperature)
    radiate: Faces<(f64, f64)>,
    /// Heat generated per unit volume.
    body: BTreeMap<Id, f64>,
}

impl Loads {
    fn has_temps(&self) -> bool {
        self.default_temp.is_some() || !self.temps.is_empty()
    }
    fn has_mechanical(&self) -> bool {
        !self.cload.is_empty()
            || !self.pressure.is_empty()
            || self.gravity.is_some()
            || !self.spins.is_empty()
    }
    fn has_heat(&self) -> bool {
        !self.cflux.is_empty()
            || !self.dflux.is_empty()
            || !self.film.is_empty()
            || !self.radiate.is_empty()
            || !self.body.is_empty()
    }
}

/// The loads of one subcase: those applied as the procedure applies them, and
/// those that follow a function of time or frequency.
#[derive(Default)]
struct StepLoads {
    plain: Loads,
    with: Vec<(Id, Loads)>,
}

impl StepLoads {
    fn all(&self) -> impl Iterator<Item = &Loads> {
        std::iter::once(&self.plain).chain(self.with.iter().map(|w| &w.1))
    }
}

/// Which kinds of load an earlier step left behind (CalculiX keeps them).
#[derive(Default)]
struct Written {
    cload: bool,
    dload: bool,
    temps: bool,
    cflux: bool,
    dflux: bool,
    film: bool,
    radiate: bool,
}

pub(super) fn is_heat(kind: &AnalysisKind) -> bool {
    matches!(
        kind,
        AnalysisKind::SteadyHeat | AnalysisKind::TransientHeat { .. }
    )
}

/// What the abscissa of a load's function is in this analysis, if it has one.
fn function_domain(kind: &AnalysisKind) -> Option<FunctionDomain> {
    match kind {
        AnalysisKind::NonlinearStatic { .. }
        | AnalysisKind::Transient { .. }
        | AnalysisKind::TransientHeat { .. } => Some(FunctionDomain::Time),
        AnalysisKind::FrequencyResponse { .. } => Some(FunctionDomain::Frequency),
        _ => None,
    }
}

fn amplitude_name(id: Id) -> String {
    format!("SF_F{id}")
}

impl<'a> Writer<'a> {
    /// The loads of a load set or load combination with their factors and the
    /// set each comes from.
    fn load_list(&mut self, id: Id) -> Vec<(f64, Id, &'a Load)> {
        let model = self.model;
        if let Some(set) = model.load_sets.get(&id) {
            return set.loads.iter().map(|l| (1.0, id, l)).collect();
        }
        let Some(c) = model.load_combinations.get(&id) else {
            self.warn(format!("load set {id} does not exist"));
            return Vec::new();
        };
        let mut out = Vec::new();
        for &(factor, set) in &c.terms {
            match model.load_sets.get(&set) {
                Some(s) => out.extend(s.loads.iter().map(|l| (c.scale * factor, set, l))),
                None => self.warn(format!(
                    "load combination {id} refers to the missing load set {set}"
                )),
            }
        }
        out
    }

    /// Independent nodes of rigid bodies whose rotations are loaded or held:
    /// CalculiX puts those on a separate rotation node.
    pub(super) fn rotation_nodes(&mut self) -> BTreeMap<Id, Id> {
        let model = self.model;
        let references: BTreeSet<Id> = model
            .elements
            .values()
            .filter(|e| e.kind == ElementKind::Rigid && self.uses_rigid_body(e))
            .filter_map(|e| e.nodes.first().copied())
            .collect();
        let mut needed = BTreeSet::new();
        for &n in &references {
            if model
                .nodes
                .get(&n)
                .is_some_and(|node| node.permanent_spc.0 & Dofs::ROTATIONS.0 != 0)
            {
                needed.insert(n);
            }
        }
        let held = model.constraint_sets.values();
        for set in held {
            needed.extend(
                set.spcs
                    .iter()
                    .filter(|s| s.dofs.0 & Dofs::ROTATIONS.0 != 0)
                    .map(|s| s.node),
            );
            needed.extend(
                set.equations
                    .iter()
                    .flat_map(|e| &e.terms)
                    .filter(|t| t.1 > 3)
                    .map(|t| t.0),
            );
        }
        for load in model.load_sets.values().flat_map(|s| &s.loads) {
            match load {
                Load::Moment { node, .. } => {
                    needed.insert(*node);
                }
                Load::EnforcedDisplacement { node, dofs, .. }
                    if dofs.0 & Dofs::ROTATIONS.0 != 0 =>
                {
                    needed.insert(*node);
                }
                _ => {}
            }
        }
        let mut out = BTreeMap::new();
        for n in needed.intersection(&references) {
            out.insert(*n, self.next_node);
            self.next_node = self.next_node.saturating_add(1);
        }
        out
    }

    fn redirect(plan: &Plan, node: Id, dof: u8) -> (Id, u8) {
        match plan.rot_nodes.get(&node) {
            Some(&r) if dof > 3 => (r, dof - 3),
            _ => (node, dof),
        }
    }

    /// Permanent constraints, the constraint set and enforced values.
    fn boundary_values(
        &mut self,
        plan: &Plan,
        set: Option<Id>,
        enforced: &Values,
        heat: bool,
    ) -> Values {
        let model = self.model;
        let mut all = Values::new();
        for n in model.nodes.values() {
            for dof in (1..=6).filter(|&d| n.permanent_spc.has(d)) {
                all.insert((n.id, dof), 0.0);
            }
        }
        if let Some(id) = set {
            match model.constraint_sets.get(&id) {
                Some(s) => {
                    for spc in &s.spcs {
                        for dof in (1..=6).filter(|&d| spc.dofs.has(d)) {
                            all.insert((spc.node, dof), spc.value);
                        }
                    }
                }
                None => self.warn(format!("constraint set {id} does not exist")),
            }
        }
        all.extend(enforced.iter().map(|(k, v)| (*k, *v)));
        let mut out = Values::new();
        for ((node, dof), value) in all {
            if !self.positions.contains_key(&node) {
                self.count("constraints on missing nodes are not written");
                continue;
            }
            if heat {
                if dof == 1 {
                    out.insert((node, 11), value);
                } else {
                    self.count("structural constraints are not written in a heat transfer step");
                }
                continue;
            }
            out.insert(Self::redirect(plan, node, dof), value);
        }
        out
    }

    fn boundary_lines(&mut self, values: &Values) {
        let entries: Vec<((Id, u8), f64)> = values.iter().map(|(k, v)| (*k, *v)).collect();
        let mut i = 0;
        while i < entries.len() {
            let ((node, from), value) = entries[i];
            let mut to = from;
            while let Some(&((n, d), v)) = entries.get(i + 1) {
                if n != node || d != to + 1 || v != value {
                    break;
                }
                to = d;
                i += 1;
            }
            i += 1;
            let tail = if value != 0.0 {
                format!(", {}", self.real(value))
            } else {
                String::new()
            };
            self.line(format!("{node}, {from}, {to}{tail}"));
        }
    }

    /// A vector given in `cs` expressed in the node's displacement system.
    fn local_vector(&mut self, node: Id, cs: Id, v: V3) -> Option<V3> {
        let out_cs = self.model.nodes.get(&node)?.out_cs;
        let at = *self.positions.get(&node)?;
        if cs == out_cs {
            return Some(v);
        }
        let basic = self.frames.vector_to_basic(cs, at, v)?;
        match out_cs {
            0 => Some(basic),
            c => self.frames.vector_from_basic(c, at, basic).or(Some(basic)),
        }
    }

    fn step_loads(&mut self, plan: &Plan, sub: &Subcase) -> StepLoads {
        let mut list = Vec::new();
        if let Some(id) = sub.load_set {
            list = self.load_list(id);
        }
        if let Some(id) = sub.temperature_set.filter(|&t| Some(t) != sub.load_set) {
            let temps = self.load_list(id);
            let before = temps.len();
            let temps: Vec<_> = temps
                .into_iter()
                .filter(|(_, _, l)| {
                    matches!(
                        l,
                        Load::NodalTemperature { .. } | Load::DefaultTemperature { .. }
                    )
                })
                .collect();
            if temps.len() < before {
                self.warn(format!(
                    "temperature set {id} holds other loads, which are not written"
                ));
            }
            list.extend(temps);
        }
        let mut parts: BTreeMap<Option<Id>, Vec<(f64, &'a Load)>> = BTreeMap::new();
        for (factor, set, load) in list {
            let function = self.function_of(set);
            parts.entry(function).or_default().push((factor, load));
        }
        let mut out = StepLoads::default();
        for (function, list) in parts {
            let loads = self.accumulate(plan, list);
            match function {
                Some(id) => out.with.push((id, loads)),
                None => out.plain = loads,
            }
        }
        let mut seen = BTreeSet::new();
        if out
            .all()
            .flat_map(|l| l.cload.keys())
            .any(|k| !seen.insert(*k))
        {
            self.warn(format!(
                "subcase {}: a node and direction carries loads with different functions; CalculiX keeps only one of them",
                sub.id
            ));
        }
        out
    }

    /// The function a load set follows in this analysis.
    fn function_of(&mut self, set: Id) -> Option<Id> {
        let a = self.analysis?;
        let id = *a.settings.load_functions.get(&set)?;
        let wanted = function_domain(&a.kind);
        match (self.model.functions.get(&id), wanted) {
            (_, None) => {
                self.count("load functions do not apply to this analysis type and are ignored");
                None
            }
            (None, _) => {
                self.warn(format!(
                    "function {id} does not exist; load set {set} is applied without it"
                ));
                None
            }
            (Some(f), Some(domain)) if f.domain != domain => {
                self.warn(format!("function {id} is not a {domain:?} function; load set {set} is applied without it"));
                None
            }
            (Some(f), _) if f.points.is_empty() => {
                self.warn(format!(
                    "function {id} has no points; load set {set} is applied without it"
                ));
                None
            }
            _ => Some(id),
        }
    }

    fn face_of(&self, plan: &Plan, element: Id, face: Option<(Id, Id)>) -> Option<u8> {
        self.model
            .elements
            .get(&element)
            .filter(|e| plan.emitted.contains(&e.id))
            .and_then(|e| {
                use ElementKind::*;
                match e.kind {
                    Tria3 | Quad4 | Tria6 | Quad8 => Some(0),
                    _ => face
                        .and_then(|f| order::face_from_pair(e.kind, &e.nodes, f))
                        .map(|f| f as u8 + 1),
                }
            })
    }

    /// The face of a heat load: a shell's surfaces are faces 1 (against the
    /// normal) and 2.
    fn heat_face(
        &self,
        plan: &Plan,
        element: Id,
        face: Option<(Id, Id)>,
        bottom: bool,
    ) -> Option<u8> {
        match self.face_of(plan, element, face)? {
            0 => Some(if bottom { 1 } else { 2 }),
            f => Some(f),
        }
    }

    fn accumulate(&mut self, plan: &Plan, list: Vec<(f64, &'a Load)>) -> Loads {
        let mut out = Loads::default();
        let mut gravity: Option<V3> = None;
        for (factor, load) in list {
            match load {
                Load::Force { node, cs, vector } | Load::Moment { node, cs, vector } => {
                    let first = if matches!(load, Load::Force { .. }) {
                        1
                    } else {
                        4
                    };
                    let Some(v) = self.local_vector(*node, *cs, *vector) else {
                        self.count("forces on missing nodes or coordinate systems are not written");
                        continue;
                    };
                    for (i, value) in v.iter().enumerate() {
                        if *value != 0.0 {
                            let key = Self::redirect(plan, *node, first + i as u8);
                            *out.cload.entry(key).or_default() += factor * value;
                        }
                    }
                }
                Load::Pressure {
                    element,
                    pressure,
                    face,
                    direction,
                } => {
                    if direction.is_some() {
                        self.count("pressures with a direction vector cannot be expressed");
                        continue;
                    }
                    match self.face_of(plan, *element, *face) {
                        Some(f) => {
                            *out.pressure.entry((*element, f)).or_default() += factor * pressure
                        }
                        None => {
                            self.count("pressures without a matching element face are not written")
                        }
                    }
                }
                Load::HeatSource { node, power } => {
                    if self.positions.contains_key(node) {
                        *out.cflux.entry(*node).or_default() += factor * power;
                    } else {
                        self.count("heat sources on missing nodes are not written");
                    }
                }
                Load::HeatFlux {
                    element,
                    face,
                    flux,
                    bottom,
                } => match self.heat_face(plan, *element, *face, *bottom) {
                    Some(f) => *out.dflux.entry((*element, f)).or_default() += factor * flux,
                    None => {
                        self.count("heat fluxes without a matching element face are not written")
                    }
                },
                Load::Convection {
                    element,
                    face,
                    coefficient,
                    ambient,
                    bottom,
                    function,
                } => match self.heat_face(plan, *element, *face, *bottom) {
                    Some(f) => {
                        let mut h = factor * coefficient;
                        if let Some(id) = function {
                            let scale = self
                                .model
                                .functions
                                .get(id)
                                .filter(|g| g.domain == FunctionDomain::Temperature)
                                .and_then(|g| g.value(*ambient));
                            match scale {
                                Some(v) => {
                                    h *= v;
                                    self.warn(format!("function {id}: the film coefficient is written at the ambient temperature; FEMOS repeats the solution with it at the surface temperature when it runs"));
                                }
                                None => self.warn(format!(
                                    "function {id} is not a function of temperature; the film coefficient is written without it"
                                )),
                            }
                        }
                        out.film.insert((*element, f), (h, *ambient));
                    }
                    None => self.count("convection without a matching element face is not written"),
                },
                Load::Radiation {
                    element,
                    face,
                    emissivity,
                    ambient,
                    bottom,
                } => match self.heat_face(plan, *element, *face, *bottom) {
                    Some(f) => {
                        out.radiate
                            .insert((*element, f), (factor * emissivity, *ambient));
                    }
                    None => self.count("radiation without a matching element face is not written"),
                },
                Load::HeatGeneration { element, power } => {
                    if plan.emitted.contains(element) {
                        *out.body.entry(*element).or_default() += factor * power;
                    } else {
                        self.count("heat generation in missing elements is not written");
                    }
                }
                Load::Gravity { cs, accel } => {
                    let at = [0.0; 3];
                    let basic = if *cs == 0 {
                        Some(*accel)
                    } else {
                        self.frames.vector_to_basic(*cs, at, *accel)
                    };
                    match basic {
                        Some(a) => {
                            gravity = Some(order::add(
                                gravity.unwrap_or_default(),
                                order::scale(a, factor),
                            ))
                        }
                        None => self.count("gravity in a missing coordinate system is not written"),
                    }
                }
                Load::RotationalVelocity {
                    node,
                    cs,
                    omega,
                    axis,
                } => {
                    let point = if *node == 0 {
                        Some([0.0; 3])
                    } else {
                        self.positions.get(node).copied()
                    };
                    let basic = point.and_then(|p| {
                        let a = if *cs == 0 {
                            Some(*axis)
                        } else {
                            self.frames.vector_to_basic(*cs, p, *axis)
                        };
                        a.map(|a| (p, a))
                    });
                    match basic
                        .and_then(|(p, a)| order::unit(a).map(|n| (p, n, order::dot(a, a).sqrt())))
                    {
                        Some((p, n, size)) => {
                            let w = 2.0 * PI * omega * factor * size;
                            out.spins.push((w * w, p, n));
                        }
                        None => self
                            .count("rotational loads with a missing node or axis are not written"),
                    }
                }
                Load::NodalTemperature { node, temperature } => {
                    if self.positions.contains_key(node) {
                        out.temps.insert(*node, *temperature);
                    } else {
                        self.count("temperatures on missing nodes are not written");
                    }
                }
                Load::DefaultTemperature { temperature } => out.default_temp = Some(*temperature),
                Load::EnforcedDisplacement { node, dofs, value } => {
                    for dof in (1..=6).filter(|&d| dofs.has(d)) {
                        out.enforced.insert((*node, dof), factor * value);
                    }
                }
            }
        }
        out.gravity = gravity.filter(|g| *g != [0.0; 3]);
        out
    }

    fn equations(&mut self, plan: &Plan, sets: &[Id]) {
        let model = self.model;
        let mut equations: Vec<&Equation> = Vec::new();
        for id in sets {
            match model.constraint_sets.get(id) {
                Some(s) => {
                    for e in &s.equations {
                        if !equations.contains(&e) {
                            equations.push(e);
                        }
                    }
                }
                None => self.warn(format!("constraint set {id} does not exist")),
            }
        }
        for e in equations {
            if e.terms.is_empty() || e.terms.iter().any(|t| !self.positions.contains_key(&t.0)) {
                self.count("equations with missing nodes are not written");
                continue;
            }
            self.line("*EQUATION");
            self.line(e.terms.len().to_string());
            for chunk in e.terms.chunks(4) {
                let line: Vec<String> = chunk
                    .iter()
                    .map(|&(node, dof, c)| {
                        let (node, dof) = Self::redirect(plan, node, dof);
                        format!("{node}, {dof}, {}", self.real(c))
                    })
                    .collect();
                self.line(line.join(", "));
            }
        }
    }

    /// The stress free temperature, from the materials that expand.
    fn reference_temperature(&mut self) -> f64 {
        let mut found: Vec<f64> = self
            .model
            .materials
            .values()
            .filter_map(|m| match m.data {
                MaterialData::Isotropic { alpha, tref, .. } if alpha != 0.0 => Some(tref),
                MaterialData::Orthotropic3d { alpha, tref, .. } if alpha != [0.0; 3] => Some(tref),
                MaterialData::Orthotropic2d { alpha, tref, .. } if alpha != [0.0; 2] => Some(tref),
                _ => None,
            })
            .collect();
        found.dedup();
        if found.len() > 1 {
            self.warn(format!(
                "materials have different reference temperatures; CalculiX uses the initial temperature {} for all",
                found[0]
            ));
        }
        found.first().copied().unwrap_or(0.0)
    }

    pub(super) fn conditions_and_steps(&mut self, plan: &Plan) {
        let model = self.model;
        let analysis = self.analysis;
        let heat = analysis.is_some_and(|a| is_heat(&a.kind));
        let settings = analysis.map(|a| a.settings.clone()).unwrap_or_default();
        let subcases: &[Subcase] = analysis.map_or(&[], |a| &a.subcases);
        let initial = model.load_sets.values().find(|s| s.title == INITIAL);

        self.amplitudes();
        let loads: Vec<StepLoads> = subcases.iter().map(|s| self.step_loads(plan, s)).collect();

        // Constraints shared by every step are written once at model level.
        let mut boundaries: Vec<Values> = subcases
            .iter()
            .zip(&loads)
            .map(|(s, l)| {
                let l = &l.plain;
                let mut values = self.boundary_values(plan, s.constraint_set, &l.enforced, heat);
                if heat {
                    if l.default_temp.is_some() {
                        self.count(
                            "a default temperature cannot be prescribed in a heat transfer step",
                        );
                    }
                    values.extend(l.temps.iter().map(|(&n, &t)| ((n, 11), t)));
                }
                values
            })
            .collect();
        if analysis.is_none() {
            let only = model
                .constraint_sets
                .keys()
                .next()
                .copied()
                .filter(|_| model.constraint_sets.len() == 1);
            boundaries = vec![self.boundary_values(plan, only, &Values::new(), false)];
            if model.constraint_sets.len() > 1 {
                self.warn("no analysis: none of the several constraint sets is written");
            }
        }
        let shared = boundaries.windows(2).all(|w| w[0] == w[1])
            && loads
                .iter()
                .flat_map(StepLoads::all)
                .all(|l| l.enforced.is_empty());

        let equation_sets: Vec<Id> = match analysis {
            None => model.constraint_sets.keys().copied().collect(),
            Some(_) => {
                for s in subcases {
                    let unapplied = s.mpc_set.is_none()
                        && s.constraint_set
                            .and_then(|c| model.constraint_sets.get(&c))
                            .is_some_and(|c| !c.equations.is_empty());
                    if unapplied {
                        self.warn(format!(
                            "subcase {}: the constraint set holds equations but mpc_set is not set",
                            s.id
                        ));
                    }
                }
                let sets: BTreeSet<Option<Id>> = subcases.iter().map(|s| s.mpc_set).collect();
                if sets.len() > 1 {
                    self.warn("subcases use different MPC sets; CalculiX applies all equations to every step");
                }
                sets.into_iter().flatten().collect()
            }
        };
        self.equations(plan, &equation_sets);
        if loads
            .iter()
            .flat_map(StepLoads::all)
            .any(|l| !l.radiate.is_empty())
        {
            if let (Some(zero), Some(sigma)) = (settings.absolute_zero, settings.stefan_boltzmann) {
                let (zero, sigma) = (self.real(zero), self.real(sigma));
                self.line(format!(
                    "*PHYSICAL CONSTANTS, ABSOLUTE ZERO={zero}, STEFAN BOLTZMANN={sigma}"
                ));
            }
        }

        if let (true, Some(values)) = (shared, boundaries.first()) {
            if !values.is_empty() {
                self.line("*BOUNDARY");
                self.boundary_lines(values);
            }
        }

        let thermal = !heat && loads.iter().flat_map(StepLoads::all).any(Loads::has_temps);
        let reference = match settings.initial_temperature {
            Some(t) => t,
            None if thermal => self.reference_temperature(),
            None => 0.0,
        };
        let transient_heat =
            analysis.is_some_and(|a| matches!(a.kind, AnalysisKind::TransientHeat { .. }));
        if initial.is_some()
            || thermal
            || transient_heat
            || (heat && settings.initial_temperature.is_some())
        {
            self.line("*INITIAL CONDITIONS, TYPE=TEMPERATURE");
            match initial {
                Some(set) => {
                    for l in &set.loads {
                        match l {
                            Load::NodalTemperature { node, temperature } if self.positions.contains_key(node) => {
                                let t = self.real(*temperature);
                                self.line(format!("{node}, {t}"));
                            }
                            Load::DefaultTemperature { temperature } => {
                                let t = self.real(*temperature);
                                self.line(format!("SF_NALL, {t}"));
                            }
                            _ => self.count("initial condition entries that are not temperatures are not written"),
                        }
                    }
                }
                None => {
                    let t = self.real(reference);
                    self.line(format!("SF_NALL, {t}"));
                }
            }
        }

        if let Some(v) = settings.initial_velocity.filter(|v| *v != [0.0; 3]) {
            if analysis.is_some_and(|a| {
                matches!(a.kind, AnalysisKind::Transient { .. })
                    && a.settings.method == DynamicMethod::Direct
            }) {
                self.line("*INITIAL CONDITIONS, TYPE=VELOCITY");
                for (dof, value) in v.iter().enumerate() {
                    if *value != 0.0 {
                        let value = self.real(*value);
                        self.line(format!("SF_NALL, {}, {value}", dof + 1));
                    }
                }
            } else {
                self.warn("an initial velocity is written for a direct transient analysis only");
            }
        }

        self.not_written(initial.map(|s| s.id));

        for l in std::mem::take(&mut self.model_lines) {
            self.line(l);
        }

        if let Some(a) = analysis {
            if !a.params.is_empty() {
                let names: Vec<&str> = a.params.keys().map(String::as_str).collect();
                self.warn(format!(
                    "solver parameters are not written: {}",
                    names.join(", ")
                ));
            }
            if a.subcases.is_empty() {
                self.warn("the analysis has no subcases, so no step is written");
            }
            let needs_all = loads
                .iter()
                .flat_map(StepLoads::all)
                .any(|l| l.gravity.is_some() || !l.spins.is_empty())
                || self.opts.print_dat;
            if needs_all && !plan.loaded.is_empty() {
                self.line("*ELSET, ELSET=SF_ALL");
                self.id_lines(&plan.loaded);
            }
            let mut written = Written::default();
            // Constraints persist from step to step; `OP=NEW` is needed only to
            // remove one.
            let mut held = Values::new();
            let quirk =
                plan.has_couplings(self) && self.model.nodes.values().any(|n| n.out_cs != 0);
            for (i, ((sub, load), values)) in
                subcases.iter().zip(&loads).zip(&boundaries).enumerate()
            {
                let own = (!shared).then(|| {
                    let removes = held.keys().any(|k| !values.contains_key(k));
                    let lines: Values = values
                        .iter()
                        .filter(|&(k, v)| removes || held.get(k) != Some(v))
                        .map(|(k, v)| (*k, *v))
                        .collect();
                    held.clone_from(values);
                    if removes && quirk {
                        self.warn(format!(
                            "subcase {}: CalculiX 2.24 rejects *BOUNDARY, OP=NEW in decks with both *TRANSFORM and *COUPLING",
                            sub.id
                        ));
                    }
                    (removes, lines)
                });
                self.step(
                    plan,
                    a,
                    i,
                    sub,
                    load,
                    own.as_ref(),
                    thermal.then_some(reference),
                    &mut written,
                );
            }
        }
        for n in std::mem::take(&mut self.passthrough.steps).into_keys() {
            self.warn(format!(
                "kept keywords of step {n} are not written: there is no such step"
            ));
        }
    }

    fn not_written(&mut self, initial: Option<Id>) {
        let model = self.model;
        let mut used = BTreeSet::new();
        for s in self.analysis.iter().flat_map(|a| &a.subcases) {
            for id in [s.load_set, s.temperature_set].into_iter().flatten() {
                used.insert(id);
                if let Some(c) = model.load_combinations.get(&id) {
                    used.extend(c.terms.iter().map(|t| t.1));
                }
            }
        }
        let idle = model
            .load_sets
            .keys()
            .filter(|&&id| !used.contains(&id) && Some(id) != initial)
            .count();
        if idle > 0 {
            let why = if self.analysis.is_some() {
                "not used by this analysis"
            } else {
                "not written without an analysis"
            };
            self.warn(format!("{idle} load set(s) {why}"));
        }
    }

    /// `*AMPLITUDE` for every function the analysis applies a load set with.
    fn amplitudes(&mut self) {
        let Some(a) = self.analysis else { return };
        let ids: BTreeSet<Id> = a.settings.load_functions.values().copied().collect();
        let Some(domain) = function_domain(&a.kind) else {
            return;
        };
        for id in ids {
            let Some(f) = self.model.functions.get(&id) else {
                continue;
            };
            if f.domain != domain || f.points.is_empty() {
                continue;
            }
            self.line(format!("*AMPLITUDE, NAME={}", amplitude_name(id)));
            // *AMPLITUDE knows straight lines only.
            for chunk in f.linearised(LOG_PIECES).chunks(4) {
                let line: Vec<String> = chunk.iter().map(|p| self.reals(p)).collect();
                self.line(line.join(", "));
            }
        }
    }

    /// A procedure card with the chosen equation solver.
    fn procedure(&self, card: &str) -> String {
        match self.solver {
            Some(s) => format!("{card}, SOLVER={s}"),
            None => card.to_string(),
        }
    }

    /// The data line of an incremented procedure: first increment, period, and
    /// the bounds where given.
    fn increments(&mut self, first: f64, period: f64, a: &Analysis) {
        let s = &a.settings;
        let mut line = self.reals(&[first, period]);
        match (s.min_increment, s.max_increment) {
            (None, None) => {}
            (Some(low), None) => line += &format!(", {}", self.real(low)),
            (low, Some(high)) => {
                let low = low.map(|v| self.real(v)).unwrap_or_default();
                line += &format!(", {low}, {}", self.real(high));
            }
        }
        self.line(line);
    }

    fn controls(&mut self, a: &Analysis) {
        let s = &a.settings;
        if s.residual_tolerance.is_none() && s.correction_tolerance.is_none() {
            return;
        }
        self.line("*CONTROLS, PARAMETERS=FIELD");
        // CalculiX's own values where only one is given.
        let line = self.reals(&[
            s.residual_tolerance.unwrap_or(0.005),
            s.correction_tolerance.unwrap_or(0.01),
        ]);
        self.line(line);
    }

    fn modal_damping(&mut self, a: &Analysis, ratio: f64, modes: u32) {
        let s = &a.settings;
        if let (Some(table), None) = (s.frequency_damping, s.rayleigh) {
            let extra = s.structural_damping.unwrap_or(0.0);
            if extra != 0.0 {
                self.warn("structural damping G is solved as the viscous ratio G/2 of every mode: exact at each resonance, not away from it");
            }
            let block = modal_damping_block(
                self.model,
                a,
                &self.opts.mode_frequencies,
                self.opts.precision,
            );
            match block {
                Some(b) => self.line(b),
                None if self.opts.mode_frequencies.is_empty() => {
                    self.line(DAMPING_MARK);
                    self.warn("the damping table against frequency needs the natural frequencies: this deck holds NO modal damping; FEMOS solves the modes first and fills it in when it runs the analysis");
                }
                None => self.warn(format!(
                    "function {} is not a function of frequency with points: no modal damping is written",
                    table.function
                )),
            }
            return;
        }
        if let Some([alpha, beta]) = s.rayleigh {
            self.line("*MODAL DAMPING, RAYLEIGH");
            let line = self.reals(&[alpha, beta]);
            self.line(format!(",, {line}"));
            if ratio != 0.0
                || !s.damping_table.is_empty()
                || s.structural_damping.is_some()
                || s.frequency_damping.is_some()
            {
                self.warn(
                    "Rayleigh damping is given, so the damping ratios and structural damping are not written".to_string(),
                );
            }
            return;
        }
        let extra = s.structural_damping.unwrap_or(0.0) / 2.0;
        if extra != 0.0 {
            self.warn(
                "structural damping G is solved as the viscous ratio G/2 of every mode: exact at each resonance, not away from it".to_string(),
            );
        }
        if !s.damping_table.is_empty() {
            self.line("*MODAL DAMPING");
            for d in &s.damping_table {
                let value = self.real(d.ratio + extra);
                self.line(format!("{}, {}, {value}", d.first_mode, d.last_mode));
            }
        } else if ratio + extra != 0.0 {
            self.line("*MODAL DAMPING");
            let value = self.real(ratio + extra);
            self.line(format!("1, {modes}, {value}"));
        }
    }

    /// The first step of a modal solution: the modes it superposes.
    fn mode_step(&mut self, a: &Analysis, boundary: Option<&(bool, Values)>) -> u32 {
        let modes = a.settings.modes.unwrap_or(DEFAULT_RETAINED_MODES).max(1);
        self.line("*STEP");
        self.line(self.procedure("*FREQUENCY, STORAGE=YES"));
        self.line(modes.to_string());
        self.boundary_change(boundary);
        self.line("*END STEP");
        modes
    }

    fn boundary_change(&mut self, boundary: Option<&(bool, Values)>) {
        if let Some((removes, values)) = boundary {
            if *removes {
                self.line("*BOUNDARY, OP=NEW");
                self.boundary_lines(values);
            } else if !values.is_empty() {
                self.line("*BOUNDARY");
                self.boundary_lines(values);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        plan: &Plan,
        a: &Analysis,
        index: usize,
        sub: &Subcase,
        load: &StepLoads,
        boundary: Option<&(bool, Values)>,
        reference: Option<f64>,
        written: &mut Written,
    ) {
        if !sub.title.is_empty() {
            let title = sub.title.replace(['\n', '\r'], " ");
            self.line(format!("** {title}"));
        }
        let heat = is_heat(&a.kind);
        let mut mechanical = !heat;
        let mut boundary = boundary;
        match &a.kind {
            AnalysisKind::Static => {
                self.line("*STEP");
                self.line(self.procedure("*STATIC"));
            }
            AnalysisKind::NonlinearStatic {
                large_displacement,
                initial_increment,
                max_increments,
            } => {
                let nlgeom = if *large_displacement { ", NLGEOM" } else { "" };
                self.line(format!("*STEP, INC={max_increments}{nlgeom}"));
                let fixed = if a.settings.fixed_increment {
                    ", DIRECT"
                } else {
                    ""
                };
                self.line(self.procedure(&format!("*STATIC{fixed}")));
                let period = a.settings.step_time.unwrap_or(1.0);
                let s = &a.settings;
                if *initial_increment > 0.0 {
                    self.increments(*initial_increment, period, a);
                } else if s.step_time.is_some()
                    || s.min_increment.is_some()
                    || s.max_increment.is_some()
                {
                    // CalculiX's own first increment is the whole step.
                    self.increments(period, period, a);
                }
                self.controls(a);
            }
            AnalysisKind::Modes {
                count,
                f_min,
                f_max,
                method,
            } => {
                mechanical = false;
                if !method.is_empty() && !method.eq_ignore_ascii_case("LANCZOS") {
                    self.warn(format!("eigenvalue method {method} is not available; CalculiX uses Lanczos (ARPACK)"));
                }
                let preload = a.settings.prestressed;
                if preload {
                    let all = load.all().any(|l| l.has_mechanical() || l.has_temps());
                    if !all {
                        self.warn(format!(
                            "subcase {}: prestressed modes without a load to stress the structure",
                            sub.id
                        ));
                    }
                    self.line("** Preload of the prestressed modes");
                    self.line("*STEP");
                    self.line(self.procedure("*STATIC"));
                    self.boundary_change(boundary.take());
                    self.step_body(plan, &load.plain, &[], true, reference, written);
                    self.line("*END STEP");
                    self.line("*STEP, PERTURBATION");
                } else {
                    if load.all().any(|l| l.has_mechanical() || l.has_temps()) {
                        self.count("loads of a frequency subcase are not written");
                    }
                    self.line("*STEP");
                }
                self.line(self.procedure("*FREQUENCY"));
                let mut line = count.to_string();
                if f_min.is_some() || f_max.is_some() {
                    let low = f_min.map(|v| self.real(v)).unwrap_or_default();
                    let high = f_max.map(|v| self.real(v)).unwrap_or_default();
                    line += &format!(", {low}, {high}");
                }
                self.line(line.trim_end_matches([' ', ',']));
            }
            AnalysisKind::Buckling { count } => {
                if !load.plain.has_mechanical() && !load.plain.has_temps() {
                    self.warn(format!("subcase {}: buckling without a load", sub.id));
                }
                self.line("*STEP");
                self.line(self.procedure("*BUCKLE"));
                self.line(count.to_string());
            }
            AnalysisKind::SteadyHeat => {
                if load.all().any(Loads::has_mechanical) {
                    self.count("mechanical loads are not written in a heat transfer step");
                }
                self.line("*STEP");
                self.line(self.procedure("*HEAT TRANSFER, STEADY STATE"));
            }
            AnalysisKind::TransientHeat { time_step, steps } => {
                if load.all().any(Loads::has_mechanical) {
                    self.count("mechanical loads are not written in a heat transfer step");
                }
                let period = time_step * f64::from(*steps);
                let fixed = if a.settings.max_increment.is_none() {
                    ", DIRECT"
                } else {
                    ""
                };
                self.line(format!("*STEP, INC={}", increment_limit(*steps)));
                self.line(self.procedure(&format!("*HEAT TRANSFER{fixed}")));
                self.increments(*time_step, period, a);
            }
            AnalysisKind::Transient {
                time_step,
                steps,
                damping,
            } => {
                let period = time_step * f64::from(*steps);
                if a.settings.method == DynamicMethod::Modal {
                    let modes = self.mode_step(a, boundary.take());
                    self.line(format!("*STEP, INC={}", increment_limit(*steps)));
                    self.line("*MODAL DYNAMIC");
                    let line = self.reals(&[*time_step, period]);
                    self.line(line);
                    self.modal_damping(a, *damping, modes);
                } else {
                    if *damping != 0.0
                        || !a.settings.damping_table.is_empty()
                        || a.settings.structural_damping.is_some()
                    {
                        self.warn("modal damping ratios have no meaning in direct integration: use Rayleigh damping".to_string());
                    }
                    let fixed = if a.settings.max_increment.is_none() {
                        ", DIRECT"
                    } else {
                        ""
                    };
                    self.line(format!("*STEP, INC={}", increment_limit(*steps)));
                    self.line(self.procedure(&format!("*DYNAMIC{fixed}")));
                    self.increments(*time_step, period, a);
                }
            }
            AnalysisKind::FrequencyResponse {
                f_start,
                f_end,
                steps,
                damping,
            } => {
                let modes = self.mode_step(a, boundary.take());
                self.line("*STEP");
                self.line("*STEADY STATE DYNAMICS");
                let mut line = format!("{}, {}", self.real(*f_start), self.real(*f_end));
                line += &format!(", {}", (*steps).max(2));
                if let Some(bias) = a.settings.frequency_bias {
                    line += &format!(", {}", self.real(bias));
                }
                self.line(line);
                self.modal_damping(a, *damping, modes);
            }
        }

        self.boundary_change(boundary);
        if heat {
            self.heat_body(&load.plain, &load.with, written);
        } else {
            let empty = StepLoads::default();
            let applied = if mechanical { load } else { &empty };
            self.step_body(
                plan,
                &applied.plain,
                &applied.with,
                mechanical,
                reference,
                written,
            );
        }
        for block in self
            .passthrough
            .steps
            .remove(&(index + 1))
            .unwrap_or_default()
        {
            self.line(block);
        }
        if index + 1 == a.subcases.len() {
            for l in std::mem::take(&mut self.step_lines) {
                self.line(l);
            }
        }
        self.output_requests(plan, a, heat);
        self.line("*END STEP");
    }

    /// Heat loads and time-dependent prescribed temperatures of one step.
    fn heat_body(&mut self, plain: &Loads, with: &[(Id, Loads)], written: &mut Written) {
        for (function, l) in with {
            let temps: Values = l.temps.iter().map(|(&n, &t)| ((n, 11), t)).collect();
            if !temps.is_empty() {
                self.line(format!(
                    "*BOUNDARY, AMPLITUDE={}",
                    amplitude_name(*function)
                ));
                self.boundary_lines(&temps);
            }
        }
        let parts: Vec<(Option<Id>, &Loads)> = std::iter::once((None, plain))
            .chain(with.iter().map(|(f, l)| (Some(*f), l)))
            .collect();
        let tail = |function: Option<Id>| {
            function.map_or_else(String::new, |f| {
                format!(", AMPLITUDE={}", amplitude_name(f))
            })
        };
        // Loads persist from step to step, so later steps replace them.
        if written.cflux || parts.iter().any(|p| !p.1.cflux.is_empty()) {
            let mut op = if written.cflux { ", OP=NEW" } else { "" };
            written.cflux = true;
            for &(function, l) in &parts {
                if l.cflux.is_empty() && op.is_empty() {
                    continue;
                }
                self.line(format!("*CFLUX{op}{}", tail(function)));
                op = "";
                for (&node, &q) in &l.cflux {
                    let q = self.real(q);
                    self.line(format!("{node}, 11, {q}"));
                }
            }
        }
        if written.dflux
            || parts
                .iter()
                .any(|p| !p.1.dflux.is_empty() || !p.1.body.is_empty())
        {
            let mut op = if written.dflux { ", OP=NEW" } else { "" };
            written.dflux = true;
            for &(function, l) in &parts {
                if l.dflux.is_empty() && l.body.is_empty() && op.is_empty() {
                    continue;
                }
                self.line(format!("*DFLUX{op}{}", tail(function)));
                op = "";
                for (&(element, face), &q) in &l.dflux {
                    let q = self.real(q);
                    self.line(format!("{element}, S{face}, {q}"));
                }
                for (&element, &q) in &l.body {
                    let q = self.real(q);
                    self.line(format!("{element}, BF, {q}"));
                }
            }
        }
        if written.radiate || parts.iter().any(|p| !p.1.radiate.is_empty()) {
            let mut op = if written.radiate { ", OP=NEW" } else { "" };
            written.radiate = true;
            for &(function, l) in &parts {
                if l.radiate.is_empty() && op.is_empty() {
                    continue;
                }
                self.line(format!("*RADIATE{op}{}", tail(function)));
                op = "";
                for (&(element, face), &(emissivity, ambient)) in &l.radiate {
                    let line = self.reals(&[ambient, emissivity]);
                    self.line(format!("{element}, R{face}, {line}"));
                }
            }
        }
        if written.film || parts.iter().any(|p| !p.1.film.is_empty()) {
            let mut op = if written.film { ", OP=NEW" } else { "" };
            written.film = true;
            for &(function, l) in &parts {
                if l.film.is_empty() && op.is_empty() {
                    continue;
                }
                self.line(format!("*FILM{op}{}", tail(function)));
                op = "";
                for (&(element, face), &(h, ambient)) in &l.film {
                    let line = self.reals(&[ambient, h]);
                    self.line(format!("{element}, F{face}, {line}"));
                }
            }
        }
    }

    /// Mechanical loads and temperatures of one step.
    fn step_body(
        &mut self,
        plan: &Plan,
        plain: &Loads,
        with: &[(Id, Loads)],
        mechanical: bool,
        reference: Option<f64>,
        written: &mut Written,
    ) {
        let parts: Vec<(Option<Id>, &Loads)> = std::iter::once((None, plain))
            .chain(with.iter().map(|(f, l)| (Some(*f), l)))
            .collect();
        let tail = |function: Option<Id>| {
            function.map_or_else(String::new, |f| {
                format!(", AMPLITUDE={}", amplitude_name(f))
            })
        };
        if parts.iter().any(|p| p.1.has_heat()) {
            self.count("heat loads are not written in a structural step");
        }
        // Loads persist from step to step in CalculiX, so later steps replace them.
        if written.cload || parts.iter().any(|p| !p.1.cload.is_empty()) {
            let mut op = if written.cload { ", OP=NEW" } else { "" };
            written.cload = true;
            for &(function, l) in &parts {
                if l.cload.is_empty() && op.is_empty() {
                    continue;
                }
                self.line(format!("*CLOAD{op}{}", tail(function)));
                op = "";
                for (&(node, dof), &v) in &l.cload {
                    let v = self.real(v);
                    self.line(format!("{node}, {dof}, {v}"));
                }
            }
        }
        if plan.loaded.is_empty()
            && parts
                .iter()
                .any(|p| p.1.gravity.is_some() || !p.1.spins.is_empty())
        {
            self.count("gravity and rotation loads are not written: no element carries mass");
        }
        let any_dload =
            |l: &Loads| !l.pressure.is_empty() || l.gravity.is_some() || !l.spins.is_empty();
        if written.dload || parts.iter().any(|p| any_dload(p.1)) {
            let mut op = if written.dload { ", OP=NEW" } else { "" };
            written.dload = true;
            for &(function, l) in &parts {
                if !any_dload(l) && op.is_empty() {
                    continue;
                }
                self.line(format!("*DLOAD{op}{}", tail(function)));
                op = "";
                for (&(element, face), &p) in &l.pressure {
                    let label = if face == 0 {
                        "P".to_string()
                    } else {
                        format!("P{face}")
                    };
                    let p = self.real(p);
                    self.line(format!("{element}, {label}, {p}"));
                }
                if plan.loaded.is_empty() {
                    continue;
                }
                if let Some(g) = l.gravity {
                    let size = order::dot(g, g).sqrt();
                    let line = format!(
                        "SF_ALL, GRAV, {}, {}",
                        self.real(size),
                        self.reals(&order::scale(g, 1.0 / size))
                    );
                    self.line(line);
                }
                for &(w2, p, n) in &l.spins {
                    let line = format!(
                        "SF_ALL, CENTRIF, {}, {}, {}",
                        self.real(w2),
                        self.reals(&p),
                        self.reals(&n)
                    );
                    self.line(line);
                }
            }
        }
        // Enforced motion that follows a function.
        for (function, l) in with {
            if !l.enforced.is_empty() {
                let values: Values = l
                    .enforced
                    .iter()
                    .map(|(&(n, d), &v)| (Self::redirect(plan, n, d), v))
                    .collect();
                self.line(format!(
                    "*BOUNDARY, AMPLITUDE={}",
                    amplitude_name(*function)
                ));
                self.boundary_lines(&values);
            }
        }
        if let Some(reference) = reference {
            let temps = parts.iter().any(|p| p.1.has_temps());
            if mechanical && (temps || written.temps) {
                written.temps = true;
                for &(function, l) in &parts {
                    if function.is_some() && !l.has_temps() {
                        continue;
                    }
                    self.line(format!("*TEMPERATURE{}", tail(function)));
                    // Nodes without a value go back to the stress free state.
                    if function.is_none() || l.default_temp.is_some() {
                        let t = self.real(l.default_temp.unwrap_or(reference));
                        self.line(format!("SF_NALL, {t}"));
                    }
                    for (&node, &t) in &l.temps {
                        let t = self.real(t);
                        self.line(format!("{node}, {t}"));
                    }
                }
            }
        }
    }

    fn output_requests(&mut self, plan: &Plan, a: &Analysis, heat: bool) {
        let o = a.outputs;
        let beams = self
            .model
            .elements
            .values()
            .any(|e| matches!(e.kind, ElementKind::Bar | ElementKind::Beam));
        if o.applied_loads {
            self.count("applied load output is not available");
        }
        if o.grid_point_forces {
            self.count("CalculiX has no grid point force balance; none is requested");
        }
        let pick = |list: &[(bool, &'static str)]| -> String {
            list.iter()
                .filter(|v| v.0)
                .map(|v| v.1)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let section_forces = !heat && o.element_forces && !o.stress && beams;
        if !heat && o.element_forces && o.stress && beams {
            self.count("CalculiX replaces beam stresses with section forces, so only stresses are requested");
        }
        let plastic = matches!(a.kind, AnalysisKind::NonlinearStatic { .. })
            && self.model.materials.values().any(|m| !m.plastic.is_empty());
        let (node, element) = if heat {
            (
                pick(&[(o.displacement, "NT"), (o.constraint_forces, "RFL")]),
                pick(&[(o.element_forces, "HFL")]),
            )
        } else {
            (
                pick(&[(o.displacement, "U"), (o.constraint_forces, "RF")]),
                pick(&[
                    (o.stress || section_forces, "S"),
                    (o.strain, "E"),
                    (o.strain_energy, "ENER"),
                ]),
            )
        };
        let every = match a.settings.output_every {
            Some(n) if n > 1 => format!(", FREQUENCY={n}"),
            _ => String::new(),
        };
        let two_d = if section_forces { ", OUTPUT=2D" } else { "" };
        if !node.is_empty() {
            self.line(format!("*NODE FILE{two_d}{every}"));
            self.line(&node);
        }
        // PEEQ goes to the .frd only.
        let filed = match (plastic && !section_forces, element.is_empty()) {
            (false, _) => element.clone(),
            (true, true) => "PEEQ".to_string(),
            (true, false) => format!("{element}, PEEQ"),
        };
        if !filed.is_empty() {
            let forces = if section_forces {
                ", SECTION FORCES"
            } else {
                ""
            };
            self.line(format!("*EL FILE{forces}{every}"));
            self.line(&filed);
        }
        if self.opts.print_dat {
            if !node.is_empty() {
                self.line(format!("*NODE PRINT, NSET=SF_NALL{every}"));
                self.line(&node);
            }
            if !element.is_empty() && !plan.loaded.is_empty() && !section_forces {
                self.line(format!("*EL PRINT, ELSET=SF_ALL{every}"));
                self.line(&element);
            }
        }
    }
}

/// `INC` of a step of `steps` increments, with room for cut-backs.
fn increment_limit(steps: u32) -> u64 {
    u64::from(steps).saturating_mul(10).max(100)
}
