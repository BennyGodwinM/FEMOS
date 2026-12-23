//! Equations, boundary conditions, initial temperatures and steps.

use super::mesh::Plan;
use super::Writer;
use crate::order;
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

const INITIAL: &str = "INITIAL CONDITIONS";

/// (node, dof) -> value
type Values = BTreeMap<(Id, u8), f64>;

#[derive(Default)]
struct Loads {
    cload: Values,
    /// (element, face 1.. or 0 for a shell)
    pressure: BTreeMap<(Id, u8), f64>,
    gravity: Option<V3>,
    /// (omega squared, point, axis)
    spins: Vec<(f64, V3, V3)>,
    temps: BTreeMap<Id, f64>,
    default_temp: Option<f64>,
    enforced: Values,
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
}

#[derive(Default)]
struct Written {
    cload: bool,
    dload: bool,
    temps: bool,
}

impl<'a> Writer<'a> {
    /// The loads of a load set or load combination with their factors.
    fn load_list(&mut self, id: Id) -> Vec<(f64, &'a Load)> {
        let model = self.model;
        if let Some(set) = model.load_sets.get(&id) {
            return set.loads.iter().map(|l| (1.0, l)).collect();
        }
        let Some(c) = model.load_combinations.get(&id) else {
            self.warn(format!("load set {id} does not exist"));
            return Vec::new();
        };
        let mut out = Vec::new();
        for &(factor, set) in &c.terms {
            match model.load_sets.get(&set) {
                Some(s) => out.extend(s.loads.iter().map(|l| (c.scale * factor, l))),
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

    fn step_loads(&mut self, plan: &Plan, sub: &Subcase) -> Loads {
        let mut out = Loads::default();
        let mut list = Vec::new();
        if let Some(id) = sub.load_set {
            list = self.load_list(id);
        }
        if let Some(id) = sub.temperature_set.filter(|&t| Some(t) != sub.load_set) {
            let temps = self.load_list(id);
            let before = temps.len();
            let temps: Vec<_> = temps
                .into_iter()
                .filter(|(_, l)| {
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
                    let found = self
                        .model
                        .elements
                        .get(element)
                        .filter(|e| plan.emitted.contains(&e.id))
                        .and_then(|e| {
                            use ElementKind::*;
                            match e.kind {
                                Tria3 | Quad4 | Tria6 | Quad8 => Some(0),
                                _ => face
                                    .and_then(|f| order::face_from_pair(e.kind, &e.nodes, f))
                                    .map(|f| f as u8 + 1),
                            }
                        });
                    match found {
                        Some(f) => {
                            *out.pressure.entry((*element, f)).or_default() += factor * pressure
                        }
                        None => {
                            self.count("pressures without a matching element face are not written")
                        }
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
        let heat = analysis.is_some_and(|a| a.kind == AnalysisKind::SteadyHeat);
        let subcases: &[Subcase] = analysis.map_or(&[], |a| &a.subcases);
        let initial = model.load_sets.values().find(|s| s.title == INITIAL);

        let loads: Vec<Loads> = subcases.iter().map(|s| self.step_loads(plan, s)).collect();

        // Constraints shared by every step are written once at model level.
        let mut boundaries: Vec<Values> = subcases
            .iter()
            .zip(&loads)
            .map(|(s, l)| {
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
            && loads.iter().all(|l| l.enforced.is_empty());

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

        if let (true, Some(values)) = (shared, boundaries.first()) {
            if !values.is_empty() {
                self.line("*BOUNDARY");
                self.boundary_lines(values);
            }
        }

        let thermal = !heat && loads.iter().any(Loads::has_temps);
        let reference = if thermal {
            self.reference_temperature()
        } else {
            0.0
        };
        if initial.is_some() || thermal {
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

    /// A procedure card with the chosen equation solver.
    fn procedure(&self, card: &str) -> String {
        match self.solver {
            Some(s) => format!("{card}, SOLVER={s}"),
            None => card.to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        plan: &Plan,
        a: &Analysis,
        index: usize,
        sub: &Subcase,
        load: &Loads,
        boundary: Option<&(bool, Values)>,
        reference: Option<f64>,
        written: &mut Written,
    ) {
        if !sub.title.is_empty() {
            let title = sub.title.replace(['\n', '\r'], " ");
            self.line(format!("** {title}"));
        }
        let heat = a.kind == AnalysisKind::SteadyHeat;
        let mut mechanical = !heat;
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
                self.line(self.procedure("*STATIC"));
                if *initial_increment > 0.0 {
                    let line = self.reals(&[*initial_increment, 1.0]);
                    self.line(line);
                }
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
                if load.has_mechanical() || load.has_temps() {
                    self.count("loads of a frequency subcase are not written");
                }
                self.line("*STEP");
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
                if !load.has_mechanical() && !load.has_temps() {
                    self.warn(format!("subcase {}: buckling without a load", sub.id));
                }
                self.line("*STEP");
                self.line(self.procedure("*BUCKLE"));
                self.line(count.to_string());
            }
            AnalysisKind::SteadyHeat => {
                if load.has_mechanical() {
                    self.count("mechanical loads are not written in a heat transfer step");
                }
                self.line("*STEP");
                self.line(self.procedure("*HEAT TRANSFER, STEADY STATE"));
            }
            // Rejected before writing started.
            AnalysisKind::FrequencyResponse { .. } | AnalysisKind::Transient { .. } => return,
        }

        if let Some((removes, values)) = boundary {
            if *removes {
                self.line("*BOUNDARY, OP=NEW");
                self.boundary_lines(values);
            } else if !values.is_empty() {
                self.line("*BOUNDARY");
                self.boundary_lines(values);
            }
        }
        let empty = Loads::default();
        let applied = if mechanical { load } else { &empty };
        // Loads persist from step to step in CalculiX, so later steps replace them.
        if written.cload || !applied.cload.is_empty() {
            self.line(if written.cload {
                "*CLOAD, OP=NEW"
            } else {
                "*CLOAD"
            });
            written.cload = true;
            for (&(node, dof), &v) in &applied.cload {
                let v = self.real(v);
                self.line(format!("{node}, {dof}, {v}"));
            }
        }
        if plan.loaded.is_empty() && (applied.gravity.is_some() || !applied.spins.is_empty()) {
            self.count("gravity and rotation loads are not written: no element carries mass");
        }
        let any_dload =
            !applied.pressure.is_empty() || applied.gravity.is_some() || !applied.spins.is_empty();
        if written.dload || any_dload {
            self.line(if written.dload {
                "*DLOAD, OP=NEW"
            } else {
                "*DLOAD"
            });
            written.dload = true;
            for (&(element, face), &p) in &applied.pressure {
                let label = if face == 0 {
                    "P".to_string()
                } else {
                    format!("P{face}")
                };
                let p = self.real(p);
                self.line(format!("{element}, {label}, {p}"));
            }
            if !plan.loaded.is_empty() {
                if let Some(g) = applied.gravity {
                    let size = order::dot(g, g).sqrt();
                    let line = format!(
                        "SF_ALL, GRAV, {}, {}",
                        self.real(size),
                        self.reals(&order::scale(g, 1.0 / size))
                    );
                    self.line(line);
                }
                for &(w2, p, n) in &applied.spins {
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
        if let Some(reference) = reference {
            if mechanical && (load.has_temps() || written.temps) {
                written.temps = true;
                self.line("*TEMPERATURE");
                // Nodes without a value go back to the stress free state.
                let t = self.real(load.default_temp.unwrap_or(reference));
                self.line(format!("SF_NALL, {t}"));
                for (&node, &t) in &load.temps {
                    let t = self.real(t);
                    self.line(format!("{node}, {t}"));
                }
            }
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
        if !node.is_empty() {
            self.line(if section_forces {
                "*NODE FILE, OUTPUT=2D"
            } else {
                "*NODE FILE"
            });
            self.line(&node);
        }
        if !element.is_empty() {
            self.line(if section_forces {
                "*EL FILE, SECTION FORCES"
            } else {
                "*EL FILE"
            });
            self.line(&element);
        }
        if self.opts.print_dat {
            if !node.is_empty() {
                self.line("*NODE PRINT, NSET=SF_NALL");
                self.line(&node);
            }
            if !element.is_empty() && !plan.loaded.is_empty() && !section_forces {
                self.line("*EL PRINT, ELSET=SF_ALL");
                self.line(&element);
            }
        }
    }
}
