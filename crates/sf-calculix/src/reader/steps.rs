//! Loads, boundary conditions and `*STEP` blocks.

use super::{Reader, State, Touched};
use crate::deck::{self, Block};
use crate::{order, Error};
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

struct Step {
    kind: Option<AnalysisKind>,
    state: State,
    outputs: OutputRequests,
}

fn no_outputs() -> OutputRequests {
    OutputRequests {
        displacement: false,
        constraint_forces: false,
        applied_loads: false,
        stress: false,
        strain: false,
        element_forces: false,
        strain_energy: false,
        grid_point_forces: false,
    }
}

fn union(a: &mut OutputRequests, b: OutputRequests) {
    a.displacement |= b.displacement;
    a.constraint_forces |= b.constraint_forces;
    a.applied_loads |= b.applied_loads;
    a.stress |= b.stress;
    a.strain |= b.strain;
    a.element_forces |= b.element_forces;
    a.strain_energy |= b.strain_energy;
    a.grid_point_forces |= b.grid_point_forces;
}

impl Reader {
    /// Applies `OP=NEW` once per step and keyword.
    fn op_new(&mut self, b: &Block, touched: &mut Touched, what: &'static str) -> bool {
        b.param("OP")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("NEW"))
            && touched.cleared.insert(what)
    }

    pub(super) fn boundary(
        &mut self,
        b: &Block,
        state: &mut State,
        touched: &mut Touched,
        heat: bool,
    ) -> Result<(), Error> {
        if b.has("FIXED")
            || b.has("SUBMODEL")
            || b.param("TYPE")
                .is_some_and(|t| !t.eq_ignore_ascii_case("DISPLACEMENT"))
        {
            self.keep(b);
            return Ok(());
        }
        self.check_params(b, &["OP", "TYPE"]);
        if self.op_new(b, touched, "BOUNDARY") {
            state.bc.clear();
        }
        for ref d in b.lines() {
            let nodes = self.nodes_named(b, d, d.fields[0])?;
            let label = d
                .fields
                .get(1)
                .map(|s| s.to_ascii_uppercase())
                .unwrap_or_default();
            let named: Option<&[u8]> = match label.as_str() {
                "ENCASTRE" => Some(&[1, 2, 3, 4, 5, 6]),
                "PINNED" => Some(&[1, 2, 3]),
                "XSYMM" => Some(&[1, 5, 6]),
                "YSYMM" => Some(&[2, 4, 6]),
                "ZSYMM" => Some(&[3, 4, 5]),
                _ => None,
            };
            let (dofs, value): (Vec<u32>, f64) = match named {
                Some(n) => (n.iter().map(|&v| u32::from(v)).collect(), 0.0),
                None => {
                    let from = b.int(d, 1)?;
                    let to = if d.fields.get(2).is_some_and(|f| !f.is_empty()) {
                        b.int(d, 2)?
                    } else {
                        from
                    };
                    if to > 20 || from > to {
                        return Err(b.error_at(d, "invalid degree of freedom range"));
                    }
                    ((from..=to).collect(), b.real(d, 3)?)
                }
            };
            let mut unmapped = false;
            for &node in &nodes {
                for &dof in &dofs {
                    let dof = if heat && dof == 11 { 1 } else { dof };
                    if !(1..=6).contains(&dof) {
                        unmapped = true;
                        continue;
                    }
                    let dof = dof as u8;
                    let key = match self.rot_nodes.get(&node) {
                        Some(&r) if dof <= 3 => (r, dof + 3),
                        _ => (node, dof),
                    };
                    state.bc.insert(key, value);
                }
            }
            if unmapped {
                self.keep_text("BOUNDARY", format!("*BOUNDARY\n{}", d.fields.join(", ")));
            }
        }
        Ok(())
    }

    /// `*CLOAD`, `*DLOAD` and `*TEMPERATURE`.
    pub(super) fn load_block(
        &mut self,
        b: &Block,
        state: &mut State,
        touched: &mut Touched,
    ) -> Result<(), Error> {
        match b.keyword.as_str() {
            "CLOAD" => {
                self.check_params(b, &["OP"]);
                if self.op_new(b, touched, "CLOAD") {
                    state.cload.clear();
                }
                for ref d in b.lines() {
                    let dof = b.int(d, 1)?;
                    if !(1..=6).contains(&dof) {
                        return Err(
                            b.error_at(d, format!("load degree of freedom {dof} is not 1 to 6"))
                        );
                    }
                    let value = b.real(d, 2)?;
                    for node in self.nodes_named(b, d, d.fields[0])? {
                        let dof = dof as u8;
                        let key = match self.rot_nodes.get(&node) {
                            Some(&r) if dof <= 3 => (r, dof + 3),
                            _ => (node, dof),
                        };
                        // Repeats within a step add up; a later step replaces.
                        let slot = state.cload.entry(key).or_default();
                        *slot = if touched.cload.insert(key) {
                            value
                        } else {
                            *slot + value
                        };
                        if !slot.is_finite() {
                            return Err(b.error_at(
                                d,
                                "the loads on this node add up to more than a number can hold",
                            ));
                        }
                    }
                }
            }
            "DLOAD" => {
                self.check_params(b, &["OP"]);
                if self.op_new(b, touched, "DLOAD") {
                    state.pressure.clear();
                    state.gravity.clear();
                    state.centrif.clear();
                }
                for ref d in b.lines() {
                    self.dload_line(b, d, state, touched)?;
                }
            }
            "TEMPERATURE" => {
                self.check_params(b, &["OP"]);
                if self.op_new(b, touched, "TEMPERATURE") {
                    state.temps.clear();
                    state.default_temp = None;
                }
                for ref d in b.lines() {
                    let t = b.real(d, 1)?;
                    if d.fields[0].eq_ignore_ascii_case("SF_NALL") {
                        state.default_temp = Some(t);
                        state.temps.clear();
                        continue;
                    }
                    for n in self.nodes_named(b, d, d.fields[0])? {
                        state.temps.insert(n, t);
                    }
                }
            }
            _ => self.keep(b),
        }
        Ok(())
    }

    fn dload_line(
        &mut self,
        b: &Block,
        d: &deck::DataLine,
        state: &mut State,
        touched: &mut Touched,
    ) -> Result<(), Error> {
        use ElementKind::*;
        let label = d
            .fields
            .get(1)
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_default();
        let value = b.real(d, 2)?;
        let triple = |i: usize| -> Result<V3, Error> {
            Ok([b.real(d, i)?, b.real(d, i + 1)?, b.real(d, i + 2)?])
        };
        let mut unmapped = false;
        match label.as_str() {
            "GRAV" => {
                let n = order::unit(triple(3)?)
                    .ok_or_else(|| b.error_at(d, "the gravity direction is zero"))?;
                let elset = d.fields[0].to_ascii_uppercase();
                let accel = order::scale(n, value);
                self.budget.charge(b, state.gravity.len())?;
                state.gravity.retain(|g| g.0 != elset);
                state.gravity.push((elset, accel));
            }
            "CENTRIF" => {
                let point = triple(3)?;
                let n = order::unit(triple(6)?)
                    .ok_or_else(|| b.error_at(d, "the rotation axis is zero"))?;
                self.budget.charge(b, state.centrif.len())?;
                state.centrif.retain(|c| !(c.1 == point && c.2 == n));
                state.centrif.push((value, point, n));
            }
            _ => {
                for id in self.elements_named(b, d, d.fields[0])? {
                    let Some(kind) = self.model.elements.get(&id).map(|e| e.kind) else {
                        unmapped = true;
                        continue;
                    };
                    let shell = matches!(kind, Tria3 | Quad4 | Tria6 | Quad8);
                    let faces = order::solid_faces(kind).len();
                    let entry = match (shell, label.strip_prefix('P')) {
                        (true, Some("" | "1")) => Some((0, value)),
                        (true, Some("2")) => Some((0, -value)),
                        (false, Some(n)) => n
                            .parse::<u8>()
                            .ok()
                            .filter(|&n| n >= 1 && usize::from(n) <= faces)
                            .map(|n| (n, value)),
                        _ => None,
                    };
                    let Some((face, value)) = entry else {
                        unmapped = true;
                        continue;
                    };
                    let key = (id, face);
                    let slot = state.pressure.entry(key).or_default();
                    *slot = if touched.pressure.insert(key) {
                        value
                    } else {
                        *slot + value
                    };
                    if !slot.is_finite() {
                        return Err(b.error_at(
                            d,
                            "the pressures on this face add up to more than a number can hold",
                        ));
                    }
                }
            }
        }
        if unmapped {
            self.keep_text("DLOAD", format!("*DLOAD\n{}", d.fields.join(", ")));
        }
        Ok(())
    }

    fn outputs(&mut self, b: &Block, out: &mut OutputRequests) {
        self.check_params(b, &["NSET", "ELSET", "SECTION FORCES", "OUTPUT"]);
        let sections = b.has("SECTION FORCES");
        for ref d in b.lines() {
            for v in d.fields.iter().filter(|v| !v.is_empty()) {
                match v.to_ascii_uppercase().as_str() {
                    "U" | "NT" => out.displacement = true,
                    "RF" | "RFL" => out.constraint_forces = true,
                    "S" if sections => out.element_forces = true,
                    "S" => out.stress = true,
                    "E" => out.strain = true,
                    "ENER" | "ELSE" => out.strain_energy = true,
                    "SF" | "HFL" => out.element_forces = true,
                    other => {
                        *self
                            .ignored
                            .entry(format!("*{} variable {other}", b.keyword))
                            .or_default() += 1
                    }
                }
            }
        }
    }

    fn step(
        &mut self,
        number: usize,
        head: &Block,
        blocks: &[&Block],
        state: &mut State,
        outputs: &mut OutputRequests,
        nlgeom: &mut bool,
    ) -> Result<Option<AnalysisKind>, Error> {
        self.check_params(head, &["NLGEOM", "INC"]);
        if head.has("NLGEOM") {
            *nlgeom = head
                .param("NLGEOM")
                .is_none_or(|v| !v.eq_ignore_ascii_case("NO"));
        }
        let max = match head.param("INC") {
            Some(v) => Some(
                v.parse::<u32>()
                    .map_err(|_| head.error("INC should be a whole number"))?,
            ),
            None => None,
        };
        let heat = self.heat;
        self.current_step = Some(number);
        let mut touched = Touched::default();
        let mut kind = None;
        let mut requested = no_outputs();
        let mut any_output = false;
        for b in blocks {
            let first = b.lines().next();
            let field = |i: usize| -> Result<Option<f64>, Error> {
                match first {
                    Some(ref d) => b.opt_real(d, i),
                    None => Ok(None),
                }
            };
            match b.keyword.as_str() {
                "STATIC" => {
                    self.check_params(b, &[]);
                    kind = Some(if *nlgeom || max.is_some() {
                        AnalysisKind::NonlinearStatic {
                            large_displacement: *nlgeom,
                            initial_increment: field(0)?.unwrap_or(0.0),
                            max_increments: max.unwrap_or(100),
                        }
                    } else {
                        AnalysisKind::Static
                    });
                }
                "FREQUENCY" => {
                    self.check_params(b, &[]);
                    kind = Some(AnalysisKind::Modes {
                        count: field(0)?.unwrap_or(1.0) as u32,
                        f_min: field(1)?,
                        f_max: field(2)?,
                        method: String::new(),
                    });
                }
                "BUCKLE" => {
                    self.check_params(b, &[]);
                    kind = Some(AnalysisKind::Buckling {
                        count: field(0)?.unwrap_or(1.0) as u32,
                    });
                }
                "HEAT TRANSFER" if b.has("STEADY STATE") => {
                    self.check_params(b, &["STEADY STATE"]);
                    kind = Some(AnalysisKind::SteadyHeat);
                }
                "NODE FILE" | "EL FILE" | "NODE PRINT" | "EL PRINT" => {
                    any_output = true;
                    self.outputs(b, &mut requested);
                }
                "BOUNDARY" => self.boundary(b, state, &mut touched, heat)?,
                "CLOAD" | "DLOAD" | "TEMPERATURE" => self.load_block(b, state, &mut touched)?,
                _ => self.keep(b),
            }
        }
        self.current_step = None;
        if any_output {
            *outputs = requested;
        }
        if kind.is_none() {
            self.warn(format!(
                "line {}: step {number} has no supported procedure; no subcase is created for it",
                head.line
            ));
        }
        Ok(kind)
    }

    pub(super) fn run_steps(&mut self, step_blocks: &[(&Block, Vec<&Block>)]) -> Result<(), Error> {
        // Model level boundary conditions were read before the rigid bodies
        // were known; move those on rotation nodes now.
        let rot = self.rot_nodes.clone();
        for map in [&mut self.base.bc, &mut self.base.cload] {
            for (&node, &reference) in &rot {
                for dof in 1..=3 {
                    if let Some(v) = map.remove(&(node, dof)) {
                        map.insert((reference, dof + 3), v);
                    }
                }
            }
        }
        for eq in &mut self.equations {
            for t in &mut eq.terms {
                if let Some(&r) = rot.get(&t.0).filter(|_| t.1 <= 3) {
                    *t = (r, t.1 + 3, t.2);
                }
            }
        }

        let mut state = self.base.clone();
        let mut outputs = no_outputs();
        let mut nlgeom = false;
        let mut steps = Vec::new();
        for (i, (head, blocks)) in step_blocks.iter().enumerate() {
            let kind = self.step(i + 1, head, blocks, &mut state, &mut outputs, &mut nlgeom)?;
            // Each step carries everything set before it.
            let carried = state.bc.len()
                + state.cload.len()
                + state.pressure.len()
                + state.temps.len()
                + state.gravity.len()
                + state.centrif.len();
            self.budget.charge(head, carried)?;
            steps.push(Step {
                kind,
                state: state.clone(),
                outputs,
            });
        }
        self.build(steps, step_blocks)?;
        Ok(())
    }

    fn constraint_set(
        &mut self,
        bc: &BTreeMap<(Id, u8), f64>,
        title: &str,
        at: Option<&Block>,
    ) -> Result<Option<Id>, Error> {
        let mut spcs: Vec<Spc> = Vec::new();
        for (&(node, dof), &value) in bc {
            match spcs
                .iter_mut()
                .rev()
                .take_while(|s| s.node == node)
                .find(|s| s.value == value)
            {
                Some(s) => s.dofs = s.dofs.with(dof),
                None => spcs.push(Spc {
                    node,
                    dofs: Dofs::NONE.with(dof),
                    value,
                }),
            }
        }
        if spcs.is_empty() && self.equations.is_empty() {
            return Ok(None);
        }
        let sets = &self.model.constraint_sets;
        if let Some(s) = sets.values().find(|s| s.spcs == spcs) {
            return Ok(Some(s.id));
        }
        let id = sets.len() as Id + 1;
        // Every set holds its own copy of the equations; the first is free.
        if let Some(b) = at.filter(|_| id > 1) {
            self.budget
                .charge(b, self.equations.iter().map(|e| e.terms.len() + 1).sum())?;
        }
        let set = ConstraintSet {
            id,
            title: title.into(),
            spcs,
            equations: self.equations.clone(),
        };
        self.model.constraint_sets.insert(id, set);
        Ok(Some(id))
    }

    fn load_set(&mut self, loads: Vec<Load>, title: String) -> Option<Id> {
        if loads.is_empty() {
            return None;
        }
        if let Some(s) = self.model.load_sets.values().find(|s| s.loads == loads) {
            return Some(s.id);
        }
        let id = self.model.load_sets.len() as Id + 1;
        self.model
            .load_sets
            .insert(id, LoadSet { id, title, loads });
        Some(id)
    }

    /// The node at `point` for a rotation axis; 0 is the origin.
    fn axis_node(&mut self, point: V3) -> Id {
        if point == [0.0; 3] {
            return 0;
        }
        let near = |p: V3| {
            let d = order::sub(p, point);
            order::dot(d, d).sqrt() <= 1e-9 * (1.0 + order::dot(point, point).sqrt())
        };
        let key = point.map(f64::to_bits);
        if let Some(&id) = self.axis_nodes.get(&key) {
            return id;
        }
        let id = match self.model.nodes.values().find(|n| near(n.xyz)) {
            Some(n) => n.id,
            None => {
                let id = self
                    .model
                    .nodes
                    .keys()
                    .next_back()
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(1);
                self.model.nodes.insert(
                    id,
                    Node {
                        id,
                        xyz: point,
                        ..Node::default()
                    },
                );
                self.warn(format!(
                    "node {id} was added on the rotation axis of *DLOAD CENTRIF"
                ));
                id
            }
        };
        self.axis_nodes.insert(key, id);
        id
    }

    fn mechanical_loads(&mut self, state: &State, at: Option<&Block>) -> Result<Vec<Load>, Error> {
        let mut loads = Vec::new();
        let mut nodal: BTreeMap<(Id, bool), V3> = BTreeMap::new();
        for (&(node, dof), &value) in &state.cload {
            let moment = dof > 3;
            nodal.entry((node, moment)).or_default()[usize::from((dof - 1) % 3)] = value;
        }
        for ((node, moment), vector) in nodal {
            let cs = self.model.nodes.get(&node).map_or(0, |n| n.out_cs);
            loads.push(if moment {
                Load::Moment { node, cs, vector }
            } else {
                Load::Force { node, cs, vector }
            });
        }
        for (&(element, face), &pressure) in &state.pressure {
            let pair = self.model.elements.get(&element).and_then(|e| match face {
                0 => None,
                f => order::face_pair(e.kind, &e.nodes, usize::from(f) - 1),
            });
            loads.push(Load::Pressure {
                element,
                pressure,
                face: pair,
                direction: None,
            });
        }
        // Gravity acts on the whole model: identical vectors on several element
        // sets are one load.
        let mut gravity: Vec<(V3, BTreeSet<Id>)> = Vec::new();
        for (elset, accel) in &state.gravity {
            if let Some(b) = at {
                self.budget.charge(
                    b,
                    self.sets.get(elset).map_or(1, |s| s.elements.len()) + gravity.len(),
                )?;
            }
            let members: BTreeSet<Id> = match self.sets.get(elset) {
                Some(s) => s.elements.clone(),
                None => elset.parse().into_iter().collect(),
            };
            match gravity.iter_mut().find(|g| g.0 == *accel) {
                Some(g) => g.1.extend(members),
                None => gravity.push((*accel, members)),
            }
        }
        for (accel, members) in gravity {
            if let Some(b) = at {
                self.budget.charge(b, self.model.elements.len())?;
            }
            let left_out = self
                .model
                .elements
                .values()
                .filter(|e| {
                    !matches!(
                        e.kind,
                        ElementKind::Spring | ElementKind::Rigid | ElementKind::Interp
                    )
                })
                .filter(|e| !members.contains(&e.id))
                .count();
            if left_out > 0 {
                self.warn(format!("gravity applies to the whole model here; the deck leaves out {left_out} element(s)"));
            }
            loads.push(Load::Gravity { cs: 0, accel });
        }
        for &(value, point, axis) in &state.centrif {
            let node = self.axis_node(point);
            let omega = value.max(0.0).sqrt() / (2.0 * PI);
            loads.push(Load::RotationalVelocity {
                node,
                cs: 0,
                omega,
                axis,
            });
        }
        Ok(loads)
    }

    fn temperature_loads(state: &State) -> Vec<Load> {
        let default = state
            .default_temp
            .map(|temperature| Load::DefaultTemperature { temperature });
        default
            .into_iter()
            .chain(
                state
                    .temps
                    .iter()
                    .map(|(&node, &temperature)| Load::NodalTemperature { node, temperature }),
            )
            .collect()
    }

    fn apply_initial_temperatures(&mut self) {
        if self.initial_temps.is_empty() {
            return;
        }
        let values: Vec<f64> = self.initial_temps.values().copied().collect();
        let first = values[0];
        let everywhere = self
            .model
            .elements
            .values()
            .flat_map(|e| e.nodes.iter())
            .all(|n| self.initial_temps.contains_key(n));
        if everywhere && values.iter().all(|&v| v == first) {
            // A uniform initial temperature is the stress free reference.
            for m in self.model.materials.values_mut() {
                match &mut m.data {
                    MaterialData::Isotropic { alpha, tref, .. } if *alpha != 0.0 => *tref = first,
                    MaterialData::Orthotropic3d { alpha, tref, .. } if *alpha != [0.0; 3] => {
                        *tref = first
                    }
                    _ => {}
                }
            }
        }
        let loads = self
            .initial_temps
            .iter()
            .map(|(&node, &temperature)| Load::NodalTemperature { node, temperature })
            .collect();
        let id = self.model.load_sets.len() as Id + 1;
        let title = "INITIAL CONDITIONS".into();
        self.model
            .load_sets
            .insert(id, LoadSet { id, title, loads });
    }

    fn build(&mut self, steps: Vec<Step>, blocks: &[(&Block, Vec<&Block>)]) -> Result<(), Error> {
        let no_steps = steps.is_empty();
        for (i, step) in steps.into_iter().enumerate() {
            let number = i + 1;
            let title = format!("STEP {number}");
            let head = blocks.get(i).map(|s| s.0);
            let constraint_set = self.constraint_set(&step.state.bc, &title, head)?;
            let loads = self.mechanical_loads(&step.state, head)?;
            let load_set = self.load_set(loads, title.clone());
            let temperature_set = self.load_set(
                Self::temperature_loads(&step.state),
                format!("{title} TEMPERATURE"),
            );
            let Some(kind) = step.kind else { continue };
            let mpc_set = constraint_set.filter(|_| !self.equations.is_empty());
            let subcase = Subcase {
                id: number as Id,
                title,
                load_set,
                constraint_set,
                mpc_set,
                temperature_set,
            };
            match self.model.analyses.values_mut().find(|a| a.kind == kind) {
                Some(a) => {
                    union(&mut a.outputs, step.outputs);
                    a.subcases.push(subcase);
                }
                None => {
                    let id = self.model.analyses.len() as Id + 1;
                    let title = match &kind {
                        AnalysisKind::Static => "Static",
                        AnalysisKind::Modes { .. } => "Modes",
                        AnalysisKind::Buckling { .. } => "Buckling",
                        AnalysisKind::NonlinearStatic { .. } => "Nonlinear static",
                        AnalysisKind::SteadyHeat => "Steady heat",
                        _ => "Analysis",
                    };
                    let analysis = Analysis {
                        id,
                        title: title.into(),
                        solver: "calculix".into(),
                        kind,
                        subcases: vec![subcase],
                        outputs: step.outputs,
                        params: BTreeMap::new(),
                        extra_lines: Vec::new(),
                        solution: Default::default(),
                        settings: Default::default(),
                    };
                    self.model.analyses.insert(id, analysis);
                }
            }
        }
        // Model level conditions that no step uses must not disappear.
        let base = self.base.clone();
        if no_steps {
            let loads = self.mechanical_loads(&base, None)?;
            self.load_set(loads, "MODEL".into());
            self.load_set(Self::temperature_loads(&base), "MODEL TEMPERATURE".into());
        }
        if no_steps || self.model.constraint_sets.is_empty() {
            self.constraint_set(&base.bc, "MODEL", None)?;
        }
        self.apply_initial_temperatures();
        Ok(())
    }
}
