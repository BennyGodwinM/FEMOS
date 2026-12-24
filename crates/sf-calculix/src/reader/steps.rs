//! Loads, boundary conditions and `*STEP` blocks.

use super::heat::{Key, Procedure};
use super::{Reader, State, Touched};
use crate::deck::{self, Block};
use crate::{order, Error};
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

struct Step {
    kind: Option<AnalysisKind>,
    settings: AnalysisSettings,
    state: State,
    outputs: OutputRequests,
}

/// The loads of a step, each with the amplitude it follows.
type Loads = Vec<(Load, Option<String>)>;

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
    pub(super) fn op_new(&mut self, b: &Block, touched: &mut Touched, what: &'static str) -> bool {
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
        self.check_params(b, &["OP", "TYPE", "AMPLITUDE"]);
        let amplitude = b.param("AMPLITUDE").map(str::to_string);
        let amplitude = amplitude.as_deref();
        if self.op_new(b, touched, "BOUNDARY") {
            state.bc.clear();
            state.enforced.clear();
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
                    if amplitude.is_none() {
                        state.bc.insert(key, value);
                    } else if heat && dof == 1 {
                        // A temperature that follows an amplitude is a load.
                        state.temps.insert(node, value);
                        state.follow(Key::Temperature(node), amplitude);
                    } else {
                        // Held by the constraint, moved by the load.
                        state.bc.insert(key, 0.0);
                        state.enforced.insert(key, value);
                        state.follow(Key::Enforced(key.0, key.1), amplitude);
                    }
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
        let amplitude = b.param("AMPLITUDE").map(str::to_string);
        let amplitude = amplitude.as_deref();
        match b.keyword.as_str() {
            "CLOAD" => {
                self.check_params(b, &["OP", "AMPLITUDE"]);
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
                        state.follow(Key::Cload(key.0, key.1), amplitude);
                    }
                }
            }
            "DLOAD" => {
                self.check_params(b, &["OP", "AMPLITUDE"]);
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
                self.check_params(b, &["OP", "AMPLITUDE"]);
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
                        state.follow(Key::Temperature(n), amplitude);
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
                    state.follow(Key::Pressure(key.0, key.1), b.param("AMPLITUDE"));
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
    ) -> Result<Procedure, Error> {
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
        let mut procedure = Procedure::default();
        let mut kind = None;
        let mut every = None;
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
                "FREQUENCY" if !b.has("STORAGE") => {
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
                    every = b
                        .param("FREQUENCY")
                        .and_then(|v| v.trim().parse::<u32>().ok())
                        .or(every);
                    any_output = true;
                    self.outputs(b, &mut requested);
                }
                "BOUNDARY" => self.boundary(b, state, &mut touched, heat)?,
                "CLOAD" | "DLOAD" | "TEMPERATURE" => self.load_block(b, state, &mut touched)?,
                "CFLUX" | "DFLUX" | "FILM" | "RADIATE" => {
                    self.heat_block(b, state, &mut touched)?
                }
                "MODAL DAMPING" => self.modal_damping_block(b, &mut procedure)?,
                _ => {
                    if !self.procedure_block(b, &mut procedure)? {
                        self.keep(b);
                    }
                }
            }
        }
        self.current_step = None;
        if any_output {
            *outputs = requested;
        }
        procedure.kind = procedure.kind.take().or(kind);
        procedure.settings.output_every = every.filter(|&n| n > 1);
        if procedure.kind.is_none() && procedure.stored_modes.is_none() {
            self.warn(format!(
                "line {}: step {number} has no supported procedure; no subcase is created for it",
                head.line
            ));
        }
        Ok(procedure)
    }

    /// `*DAMPING`, the same on every material, is the Rayleigh damping of the
    /// direct transient analyses.
    fn apply_damping(&mut self) {
        let direct = |a: &Analysis| {
            matches!(a.kind, AnalysisKind::Transient { .. })
                && a.settings.method == DynamicMethod::Direct
        };
        if !self.model.analyses.values().any(direct) {
            return;
        }
        let damping = |text: &str| -> Option<[f64; 2]> {
            let (tag, card) = text.split_once('\n')?;
            if !tag.starts_with("** SF-MATERIAL:") || card.trim().lines().count() != 1 {
                return None;
            }
            let mut parts = card.trim().split(',').map(str::trim);
            if !parts.next()?.eq_ignore_ascii_case("*DAMPING") {
                return None;
            }
            let mut out = [0.0; 2];
            for p in parts {
                let (name, value) = p.split_once('=')?;
                let at = match name.trim().to_ascii_uppercase().as_str() {
                    "ALPHA" => 0,
                    "BETA" => 1,
                    _ => return None,
                };
                out[at] = deck::parse_real(value.trim())?;
            }
            Some(out)
        };
        let found: Vec<[f64; 2]> = self
            .model
            .passthrough
            .iter()
            .filter_map(|p| damping(&p.text))
            .collect();
        let Some(&first) = found.first() else { return };
        if found.len() != self.model.materials.len() || found.iter().any(|&f| f != first) {
            return;
        }
        self.model
            .passthrough
            .retain(|p| damping(&p.text).is_none());
        self.unknown.remove("DAMPING");
        for a in self.model.analyses.values_mut() {
            if direct(a) {
                a.settings.rayleigh = Some(first);
            }
        }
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
        let mut modes = None;
        for (i, (head, blocks)) in step_blocks.iter().enumerate() {
            // Passthrough is tagged with the number of the subcase it sits in:
            // the modes step of a modal solution makes none of its own.
            let number = steps.len() + 1;
            let mut procedure =
                self.step(number, head, blocks, &mut state, &mut outputs, &mut nlgeom)?;
            if let Some(count) = procedure.stored_modes {
                let followed = step_blocks.get(i + 1).is_some_and(|s| {
                    s.1.iter().any(|b| {
                        matches!(
                            b.keyword.as_str(),
                            "MODAL DYNAMIC" | "STEADY STATE DYNAMICS"
                        )
                    })
                });
                if followed {
                    modes = Some(count);
                    continue;
                }
                procedure.kind = Some(AnalysisKind::Modes {
                    count,
                    f_min: None,
                    f_max: None,
                    method: String::new(),
                });
            }
            let mut settings = procedure.settings;
            let mut kind = procedure.kind;
            if settings.method == DynamicMethod::Modal {
                if let Some(
                    AnalysisKind::Transient { damping, .. }
                    | AnalysisKind::FrequencyResponse { damping, .. },
                ) = &mut kind
                {
                    settings.modes = modes;
                    // One ratio over every mode is the uniform ratio.
                    let all = modes.unwrap_or(1);
                    if let [d] = settings.damping_table[..] {
                        if d.first_mode == 1 && d.last_mode >= all {
                            *damping = d.ratio;
                            settings.damping_table.clear();
                        }
                    }
                }
            }
            if matches!(kind, Some(AnalysisKind::Transient { .. }))
                && settings.method == DynamicMethod::Direct
            {
                settings.initial_velocity = self.initial_velocity;
            }
            // Each step carries everything set before it.
            let carried = state.bc.len()
                + state.cload.len()
                + state.pressure.len()
                + state.temps.len()
                + state.gravity.len()
                + state.centrif.len()
                + state.enforced.len()
                + state.cflux.len()
                + state.dflux.len()
                + state.body.len()
                + state.film.len()
                + state.radiate.len();
            self.budget.charge(head, carried)?;
            steps.push(Step {
                kind,
                settings,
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
        let id = self.next_load_id();
        self.model
            .load_sets
            .insert(id, LoadSet { id, title, loads });
        Some(id)
    }

    /// An id no load set or combination has.
    fn next_load_id(&self) -> Id {
        let sets = self.model.load_sets.keys().next_back();
        let combinations = self.model.load_combinations.keys().next_back();
        sets.max(combinations)
            .copied()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// The function of an amplitude, made the first time it is used.
    fn function_for(&mut self, amplitude: &str, domain: FunctionDomain) -> Option<Id> {
        if let Some(&id) = self.functions.get(amplitude) {
            let same = self
                .model
                .functions
                .get(&id)
                .is_some_and(|f| f.domain == domain);
            if !same {
                self.warn(format!(
                    "amplitude {amplitude} is used against both time and frequency"
                ));
            }
            return Some(id);
        }
        let Some((name, points, _)) = self.amplitudes.get(amplitude) else {
            self.warn(format!(
                "amplitude {amplitude} is not defined in a form that can be read; its load is taken as constant"
            ));
            return None;
        };
        let (name, points) = (name.clone(), points.clone());
        let written = name
            .to_ascii_uppercase()
            .strip_prefix("SF_F")
            .and_then(|n| n.parse::<Id>().ok());
        let id = super::free_id(&self.model.functions, written.filter(|&n| n > 0));
        let title = if written.is_some() {
            String::new()
        } else {
            name
        };
        self.model.functions.insert(
            id,
            Function {
                id,
                title,
                domain,
                points,
                ..Function::default()
            },
        );
        self.functions.insert(amplitude.to_string(), id);
        Some(id)
    }

    /// The load set, or combination of sets, of the loads of one step, and the
    /// function each set follows.
    fn step_set(
        &mut self,
        loads: Loads,
        title: &str,
        domain: Option<FunctionDomain>,
    ) -> (Option<Id>, BTreeMap<Id, Id>) {
        let mut parts: BTreeMap<Option<Id>, Vec<Load>> = BTreeMap::new();
        for (load, amplitude) in loads {
            let function = match (amplitude, domain) {
                (Some(a), Some(d)) => self.function_for(&a, d),
                (Some(a), None) => {
                    self.warn(format!(
                        "amplitude {a} has no effect in this kind of analysis; the load is taken at its full value"
                    ));
                    None
                }
                (None, _) => None,
            };
            parts.entry(function).or_default().push(load);
        }
        let mut followed = BTreeMap::new();
        let mut sets = Vec::new();
        for (function, loads) in parts {
            let title = match function {
                Some(f) => format!("{title} FUNCTION {f}"),
                None => title.to_string(),
            };
            let Some(id) = self.load_set(loads, title) else {
                continue;
            };
            if let Some(f) = function {
                followed.insert(id, f);
            }
            sets.push(id);
        }
        match sets[..] {
            [] => (None, followed),
            [one] => (Some(one), followed),
            _ => {
                let terms: Vec<(f64, Id)> = sets.iter().map(|&s| (1.0, s)).collect();
                let found = self
                    .model
                    .load_combinations
                    .values()
                    .find(|c| c.terms == terms)
                    .map(|c| c.id);
                let id = found.unwrap_or_else(|| {
                    let id = self.next_load_id();
                    self.model.load_combinations.insert(
                        id,
                        LoadCombination {
                            id,
                            title: title.to_string(),
                            scale: 1.0,
                            terms,
                        },
                    );
                    id
                });
                (Some(id), followed)
            }
        }
    }

    /// The loads of the heat part of a state.
    fn heat_loads(&self, state: &State) -> Loads {
        let amp = |key: Key| state.amps.get(&key).cloned();
        let mut out = Loads::new();
        for (&node, &power) in &state.cflux {
            out.push((Load::HeatSource { node, power }, amp(Key::Cflux(node))));
        }
        for (&(element, face), &flux) in &state.dflux {
            let (pair, bottom) = self.face_place(element, face);
            let load = Load::HeatFlux {
                element,
                face: pair,
                flux,
                bottom,
            };
            out.push((load, amp(Key::Dflux(element, face))));
        }
        for (&element, &power) in &state.body {
            let load = Load::HeatGeneration { element, power };
            out.push((load, amp(Key::Body(element))));
        }
        for (&(element, face), &(coefficient, ambient)) in &state.film {
            let (pair, bottom) = self.face_place(element, face);
            let load = Load::Convection {
                element,
                face: pair,
                coefficient,
                ambient,
                bottom,
                function: None,
            };
            out.push((load, amp(Key::Film(element, face))));
        }
        for (&(element, face), &(emissivity, ambient)) in &state.radiate {
            let (pair, bottom) = self.face_place(element, face);
            let load = Load::Radiation {
                element,
                face: pair,
                emissivity,
                ambient,
                bottom,
            };
            out.push((load, amp(Key::Radiate(element, face))));
        }
        out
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

    fn mechanical_loads(&mut self, state: &State, at: Option<&Block>) -> Result<Loads, Error> {
        let mut loads = Loads::new();
        for (&(node, dof), &value) in &state.enforced {
            let load = Load::EnforcedDisplacement {
                node,
                dofs: Dofs::NONE.with(dof),
                value,
            };
            loads.push((load, state.amps.get(&Key::Enforced(node, dof)).cloned()));
        }
        let mut nodal: BTreeMap<(Id, bool), V3> = BTreeMap::new();
        for (&(node, dof), &value) in &state.cload {
            let moment = dof > 3;
            nodal.entry((node, moment)).or_default()[usize::from((dof - 1) % 3)] = value;
        }
        for ((node, moment), vector) in nodal {
            let cs = self.model.nodes.get(&node).map_or(0, |n| n.out_cs);
            let load = if moment {
                Load::Moment { node, cs, vector }
            } else {
                Load::Force { node, cs, vector }
            };
            let first = if moment { 4 } else { 1 };
            let mut names = (first..first + 3)
                .filter(|&d| state.cload.contains_key(&(node, d)))
                .map(|d| state.amps.get(&Key::Cload(node, d)));
            let amplitude = names.next().flatten();
            if names.any(|n| n != amplitude) {
                self.warn(format!(
                    "node {node}: the components of a load follow different amplitudes; the first is used"
                ));
            }
            loads.push((load, amplitude.cloned()));
        }
        for (&(element, face), &pressure) in &state.pressure {
            let pair = self.model.elements.get(&element).and_then(|e| match face {
                0 => None,
                f => order::face_pair(e.kind, &e.nodes, usize::from(f) - 1),
            });
            let load = Load::Pressure {
                element,
                pressure,
                face: pair,
                direction: None,
            };
            loads.push((load, state.amps.get(&Key::Pressure(element, face)).cloned()));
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
            loads.push((Load::Gravity { cs: 0, accel }, None));
        }
        for &(value, point, axis) in &state.centrif {
            let node = self.axis_node(point);
            let omega = value.max(0.0).sqrt() / (2.0 * PI);
            let load = Load::RotationalVelocity {
                node,
                cs: 0,
                omega,
                axis,
            };
            loads.push((load, None));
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
        // One value on every node is written back as one line.
        let loads = if everywhere && values.iter().all(|&v| v == first) {
            vec![Load::DefaultTemperature { temperature: first }]
        } else {
            self.initial_temps
                .iter()
                .map(|(&node, &temperature)| Load::NodalTemperature { node, temperature })
                .collect()
        };
        let id = self.next_load_id();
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
            let domain = match &step.kind {
                Some(AnalysisKind::FrequencyResponse { .. }) => Some(FunctionDomain::Frequency),
                Some(
                    AnalysisKind::Transient { .. }
                    | AnalysisKind::TransientHeat { .. }
                    | AnalysisKind::NonlinearStatic { .. },
                ) => Some(FunctionDomain::Time),
                _ => None,
            };
            let mut loads = self.mechanical_loads(&step.state, head)?;
            loads.extend(self.heat_loads(&step.state));
            let mut temperatures = Self::temperature_loads(&step.state);
            if self.heat {
                // Prescribed temperatures are loads of the heat step.
                for load in temperatures.drain(..) {
                    let amplitude = match load {
                        Load::NodalTemperature { node, .. } => {
                            step.state.amps.get(&Key::Temperature(node)).cloned()
                        }
                        _ => None,
                    };
                    loads.push((load, amplitude));
                }
            }
            let (load_set, followed) = self.step_set(loads, &title, domain);
            let temperature_set = self.load_set(temperatures, format!("{title} TEMPERATURE"));
            let Some(kind) = step.kind else { continue };
            let mut settings = step.settings;
            settings.load_functions = followed;
            if matches!(
                kind,
                AnalysisKind::SteadyHeat | AnalysisKind::TransientHeat { .. }
            ) {
                settings.absolute_zero = self.absolute_zero;
                settings.stefan_boltzmann = self.stefan_boltzmann;
            }
            let mpc_set = constraint_set.filter(|_| !self.equations.is_empty());
            let subcase = Subcase {
                id: number as Id,
                title,
                load_set,
                constraint_set,
                mpc_set,
                temperature_set,
            };
            let same = |a: &&mut Analysis| {
                let mut other = a.settings.clone();
                other.load_functions = settings.load_functions.clone();
                a.kind == kind
                    && other == settings
                    && settings
                        .load_functions
                        .iter()
                        .all(|(set, f)| a.settings.load_functions.get(set).is_none_or(|g| g == f))
            };
            match self.model.analyses.values_mut().find(same) {
                Some(a) => {
                    union(&mut a.outputs, step.outputs);
                    a.settings.load_functions.extend(settings.load_functions);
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
                        AnalysisKind::TransientHeat { .. } => "Transient heat",
                        AnalysisKind::Transient { .. } => "Transient",
                        AnalysisKind::FrequencyResponse { .. } => "Frequency response",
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
                        settings,
                    };
                    self.model.analyses.insert(id, analysis);
                }
            }
        }
        // Model level conditions that no step uses must not disappear.
        let base = self.base.clone();
        if no_steps {
            let mut loads = self.mechanical_loads(&base, None)?;
            loads.extend(self.heat_loads(&base));
            self.load_set(loads.into_iter().map(|l| l.0).collect(), "MODEL".into());
            self.load_set(Self::temperature_loads(&base), "MODEL TEMPERATURE".into());
        }
        if no_steps || self.model.constraint_sets.is_empty() {
            self.constraint_set(&base.bc, "MODEL", None)?;
        }
        self.apply_initial_temperatures();
        self.apply_damping();
        Ok(())
    }
}
