//! Dynamic and heat transfer analyses: the case control selections and the
//! bulk cards behind them.

use std::collections::{BTreeMap, BTreeSet};

use sf_model::*;

use super::card::{Entry, F};
use super::Writer;
use crate::bulk::dynamic::side_of;
use crate::{Error, Flavor};

/// What a dynamic or heat analysis adds to the deck.
#[derive(Default)]
pub(super) struct Plan {
    /// Case control lines of each subcase, in place of the static ones.
    pub cases: BTreeMap<Id, Vec<String>>,
    /// Lines for a deck without subcases.
    pub global: Vec<String>,
    /// Bulk entries.
    pub cards: Vec<Entry>,
    /// Load sets and combinations whose forces are written as dynamic loads.
    pub dynamic_sets: BTreeSet<Id>,
    /// Constraint entries the heat solution adds.
    pub spcs: Vec<(Id, Spc)>,
}

pub(super) fn is_heat(kind: &AnalysisKind) -> bool {
    matches!(
        kind,
        AnalysisKind::SteadyHeat | AnalysisKind::TransientHeat { .. }
    )
}

/// The SOL number of a dynamic or heat analysis.
pub(super) fn solution(a: &Analysis) -> Option<u32> {
    let direct = a.settings.method == DynamicMethod::Direct;
    Some(match a.kind {
        AnalysisKind::SteadyHeat => 153,
        AnalysisKind::TransientHeat { .. } => 159,
        AnalysisKind::FrequencyResponse { .. } => {
            if direct {
                108
            } else {
                111
            }
        }
        AnalysisKind::Transient { .. } => {
            if direct {
                109
            } else {
                112
            }
        }
        _ => return None,
    })
}

struct Ids {
    table: Id,
    set: Id,
    element: Id,
    node: Id,
    material: Id,
}

fn after(last: Option<&Id>) -> Id {
    last.copied().unwrap_or(0).saturating_add(1)
}

impl Ids {
    fn take(next: &mut Id) -> Id {
        let id = *next;
        *next = next.saturating_add(1);
        id
    }
}

fn reals_entry(name: &'static str, id: Id, values: &[f64]) -> Entry {
    let mut e = Entry::new(name);
    e.id(id).reals(values);
    e
}

/// TABLED1 or TABDMP1: a head, then the points on continuation lines.
fn table(mut head: Entry, points: &[[f64; 2]]) -> Entry {
    head.new_line();
    for p in points {
        head.reals(p);
    }
    head.text("ENDT");
    head
}

impl Writer<'_> {
    /// The plan of an analysis; `None` when it is static, modes or buckling,
    /// or its statements are given as text.
    pub(super) fn plan(&mut self, a: &Analysis, method: Id) -> Result<Option<Plan>, Error> {
        // MYSTRAN and NASTRAN-95 run none of these.
        if solution(a).is_none() || self.opts.flavor != Flavor::Msc {
            return Ok(None);
        }
        let model = self.model;
        let mut ids = Ids {
            table: after(model.functions.keys().next_back()),
            set: after(
                model
                    .load_sets
                    .keys()
                    .next_back()
                    .max(model.load_combinations.keys().next_back()),
            ),
            element: after(model.elements.keys().next_back()),
            node: after(model.nodes.keys().next_back()),
            material: after(model.materials.keys().next_back()),
        };
        let mut plan = Plan::default();
        if is_heat(&a.kind) {
            self.heat_plan(a, &mut plan, &mut ids)?;
        } else {
            self.dynamic_plan(a, method, &mut plan, &mut ids)?;
        }
        Ok(Some(plan))
    }

    /// The `(factor, set)` parts and the overall scale of a load selection.
    fn parts(&self, set: Id) -> (f64, Vec<(f64, Id)>) {
        match self.model.load_combinations.get(&set) {
            Some(c) => (c.scale, c.terms.clone()),
            None => (1.0, vec![(1.0, set)]),
        }
    }

    fn dynamic_plan(
        &mut self,
        a: &Analysis,
        method: Id,
        plan: &mut Plan,
        ids: &mut Ids,
    ) -> Result<(), Error> {
        let model = self.model;
        let settings = &a.settings;
        let frequency = matches!(a.kind, AnalysisKind::FrequencyResponse { .. });
        let modal = settings.method == DynamicMethod::Modal;
        let mut selections = Vec::new();

        match a.kind {
            AnalysisKind::FrequencyResponse {
                f_start,
                f_end,
                steps,
                ..
            } => {
                selections.push(format!("FREQUENCY = {method}"));
                if settings.frequency_bias.is_some_and(|b| b != 1.0) {
                    self.warnings
                        .add("the clustering of frequencies about the resonances is not written");
                }
                let mut e = Entry::new("FREQ");
                e.id(method);
                if !settings.frequencies.is_empty() {
                    for &f in &settings.frequencies {
                        e.real(f);
                    }
                } else if steps < 2 {
                    e.real(f_start);
                } else {
                    let count = steps - 1;
                    e = Entry::new("FREQ1");
                    e.id(method)
                        .real(f_start)
                        .real((f_end - f_start) / f64::from(count))
                        .id(count);
                }
                plan.cards.push(e);
            }
            AnalysisKind::Transient {
                time_step, steps, ..
            } => {
                selections.push(format!("TSTEP = {method}"));
                let mut e = Entry::new("TSTEP");
                e.id(method)
                    .id(steps)
                    .real(time_step)
                    .id(settings.output_every.unwrap_or(1));
                plan.cards.push(e);
                if settings.initial_velocity.is_some_and(|v| v != [0.0; 3]) {
                    self.warnings
                        .add("the initial velocity is not written: give it as TIC cards");
                }
            }
            _ => {}
        }

        if modal {
            selections.push(format!("METHOD = {method}"));
            let mut e = Entry::new("EIGRL");
            e.id(method).blanks(2);
            match settings.modes {
                Some(n) => {
                    e.id(n);
                }
                None => self
                    .warnings
                    .add("no number of retained modes is set: fill the ND field of EIGRL"),
            }
            plan.cards.push(e);
            let damping = match a.kind {
                AnalysisKind::Transient { damping, .. }
                | AnalysisKind::FrequencyResponse { damping, .. } => damping,
                _ => 0.0,
            };
            if !settings.damping_table.is_empty() {
                self.warnings
                    .add("damping by mode number has no Nastran card: not written");
            }
            let tabdmp = settings
                .frequency_damping
                .and_then(|d| {
                    let f = model.functions.get(&d.function)?;
                    let form = match d.form {
                        DampingForm::Critical => "CRIT",
                        DampingForm::Q => "Q",
                        DampingForm::Structural => "G",
                    };
                    Some((f.id, form, f.points.clone()))
                })
                .or_else(|| {
                    (damping != 0.0).then(|| {
                        let far = [[0.0, damping], [1.0e9, damping]];
                        (Ids::take(&mut ids.table), "CRIT", far.to_vec())
                    })
                });
            if let Some((tid, form, points)) = tabdmp {
                selections.push(format!("SDAMPING = {tid}"));
                let mut head = Entry::new("TABDMP1");
                head.id(tid).text(form);
                plan.cards.push(table(head, &points));
            }
            if let Some(g) = settings.structural_damping.filter(|&g| g != 0.0) {
                plan.cards.push(param("G", g));
            }
        }
        if let Some([alpha, beta]) = settings.rayleigh {
            plan.cards.push(param("ALPHA1", alpha));
            plan.cards.push(param("ALPHA2", beta));
        }

        self.dynamic_loads(a, frequency, plan, ids, &selections)
    }

    /// DAREA, RLOAD1 / TLOAD1 and DLOAD of every subcase.
    fn dynamic_loads(
        &mut self,
        a: &Analysis,
        frequency: bool,
        plan: &mut Plan,
        ids: &mut Ids,
        selections: &[String],
    ) -> Result<(), Error> {
        let model = self.model;
        let mut written = BTreeSet::new();
        let mut tables = BTreeSet::new();
        let mut constant = None;
        for s in &a.subcases {
            let mut lines = selections.to_vec();
            for (name, value) in [("SPC", s.constraint_set), ("MPC", s.mpc_set)] {
                if let Some(v) = value {
                    lines.push(format!("{name} = {v}"));
                }
            }
            if let Some(selected) = s.load_set {
                let (scale, parts) = self.parts(selected);
                let mut any = false;
                for &(_, set) in &parts {
                    let Some(loads) = model.load_sets.get(&set).map(|l| &l.loads) else {
                        continue;
                    };
                    let mut nodal = Vec::new();
                    let mut heat = false;
                    let mut other = 0usize;
                    for load in loads {
                        match load {
                            Load::Force { node, cs, vector } => {
                                nodal.push((*node, *cs, *vector, 0));
                            }
                            Load::Moment { node, cs, vector } => {
                                nodal.push((*node, *cs, *vector, 3));
                            }
                            Load::HeatFlux { .. }
                            | Load::HeatGeneration { .. }
                            | Load::HeatSource { .. } => heat = true,
                            Load::Convection { .. }
                            | Load::Radiation { .. }
                            | Load::NodalTemperature { .. } => {}
                            _ => other += 1,
                        }
                    }
                    if other > 0 {
                        self.warnings.add(
                            "only nodal forces and moments are written as dynamic loads: the others are left out",
                        );
                    }
                    if nodal.is_empty() && !heat {
                        continue;
                    }
                    any = true;
                    if !written.insert(set) {
                        continue;
                    }
                    plan.dynamic_sets.insert(set);
                    for (node, cs, vector, first) in nodal {
                        if model.nodes.get(&node).is_some_and(|n| n.out_cs != cs) {
                            self.warnings.add(
                                "a dynamic load is in another system than its node's: DAREA uses the node's",
                            );
                        }
                        for (i, value) in vector.into_iter().enumerate() {
                            if value != 0.0 {
                                let mut e = Entry::new("DAREA");
                                e.id(set).id(node).id(first + i as u32 + 1).real(value);
                                plan.cards.push(e);
                            }
                        }
                    }
                    let function = a
                        .settings
                        .load_functions
                        .get(&set)
                        .and_then(|f| model.functions.get(f));
                    let tid = match function {
                        Some(f) => {
                            if tables.insert(f.id) {
                                let mut head = Entry::new("TABLED1");
                                let axis = |log: bool| if log { "LOG" } else { "LINEAR" };
                                head.id(f.id).text(axis(f.x_log)).text(axis(f.y_log));
                                plan.cards.push(table(head, &f.points));
                            }
                            Some(f.id)
                        }
                        None if frequency => None,
                        None => Some(*constant.get_or_insert_with(|| {
                            let id = Ids::take(&mut ids.table);
                            let head = {
                                let mut e = Entry::new("TABLED1");
                                e.id(id);
                                e
                            };
                            plan.cards.push(table(head, &[[0.0, 1.0], [1.0e9, 1.0]]));
                            id
                        })),
                    };
                    let mut e = Entry::new(if frequency { "RLOAD1" } else { "TLOAD1" });
                    e.id(set).id(set);
                    if frequency {
                        // DELAY, DPHASE, then the coefficient C.
                        e.blanks(2);
                        match tid {
                            Some(t) => e.id(t),
                            None => e.real(1.0),
                        };
                    } else {
                        e.blanks(2);
                        e.maybe_id(tid);
                    }
                    plan.cards.push(e);
                }
                if any {
                    lines.push(format!("DLOAD = {selected}"));
                    if model.load_combinations.contains_key(&selected) {
                        plan.dynamic_sets.insert(selected);
                        let mut e = Entry::new("DLOAD");
                        e.id(selected).real(scale);
                        for &(factor, set) in &parts {
                            e.real(factor).id(set);
                        }
                        if written.insert(selected) {
                            plan.cards.push(e);
                        }
                    }
                }
            }
            plan.cases.insert(s.id, lines);
        }
        if a.subcases.is_empty() {
            plan.global = selections.to_vec();
        }
        Ok(())
    }

    fn heat_plan(&mut self, a: &Analysis, plan: &mut Plan, ids: &mut Ids) -> Result<(), Error> {
        let model = self.model;
        let settings = &a.settings;
        let transient = matches!(a.kind, AnalysisKind::TransientHeat { .. });
        let mut selections = Vec::new();
        if let AnalysisKind::TransientHeat { time_step, steps } = a.kind {
            let tstep = 1;
            selections.push(format!("TSTEP = {tstep}"));
            let mut e = Entry::new("TSTEP");
            e.id(tstep)
                .id(steps)
                .real(time_step)
                .id(settings.output_every.unwrap_or(1));
            plan.cards.push(e);
            if let Some(t) = settings.initial_temperature {
                let sid = Ids::take(&mut ids.set);
                selections.push(format!("TEMPERATURE(INITIAL) = {sid}"));
                plan.cards.push(reals_entry("TEMPD", sid, &[t]));
            }
        }

        // Surfaces, one per face however many loads it carries.
        let mut surfaces: BTreeMap<(Id, u8, Id), Id> = BTreeMap::new();
        let mut next_element = ids.element;
        let mut surface = |w: &mut Writer,
                           plan: &mut Plan,
                           element: Id,
                           face: Option<(Id, Id)>,
                           bottom: bool,
                           radm: Id|
         -> Option<Id> {
            let e = w.model.elements.get(&element)?;
            let side = match face {
                Some(pair) => side_of(e, pair)? as u8 + 1,
                None if matches!(
                    e.kind,
                    ElementKind::Tria3
                        | ElementKind::Quad4
                        | ElementKind::Tria6
                        | ElementKind::Quad8
                ) =>
                {
                    1 + u8::from(bottom)
                }
                None => return None,
            };
            Some(*surfaces.entry((element, side, radm)).or_insert_with(|| {
                let id = Ids::take(&mut next_element);
                let mut card = Entry::new("CHBDYE");
                card.id(id).id(element).id(u32::from(side));
                if radm > 0 {
                    card.blanks(2).id(radm);
                }
                plan.cards.push(card);
                id
            }))
        };

        // Constraint set each subcase holds temperatures with.
        let mut held: BTreeMap<Id, Id> = BTreeMap::new();
        for s in &a.subcases {
            let set = s.constraint_set.unwrap_or_else(|| Ids::take(&mut ids.set));
            held.insert(s.id, set);
        }
        let mut ambients: Vec<(f64, Id)> = Vec::new();
        let mut materials: BTreeMap<u64, Id> = BTreeMap::new();
        let mut radms: BTreeMap<u64, Id> = BTreeMap::new();
        let mut conditions: Vec<Load> = Vec::new();
        let mut done = BTreeSet::new();
        let mut node_ids = ids.node;
        let mut ambient = |w: &mut Writer, plan: &mut Plan, t: f64| -> Id {
            if let Some(&(_, n)) = ambients.iter().find(|a| a.0 == t) {
                return n;
            }
            let node = Ids::take(&mut node_ids);
            ambients.push((t, node));
            let mut e = Entry::new("GRID");
            e.id(node).blanks(1).vector([0.0; 3]);
            plan.cards.push(e);
            let sets: BTreeSet<Id> = held.values().copied().collect();
            for set in sets {
                plan.spcs.push((
                    set,
                    Spc {
                        node,
                        dofs: Dofs(1),
                        value: t,
                    },
                ));
            }
            let _ = w;
            node
        };
        for s in &a.subcases {
            let mut lines = selections.clone();
            let constraint = held.get(&s.id).copied();
            let mut applies = false;
            let mut temperatures = false;
            if let Some(selected) = s.load_set {
                let (_, parts) = self.parts(selected);
                for &(_, set) in &parts {
                    let Some(loads) = model.load_sets.get(&set).map(|l| l.loads.clone()) else {
                        continue;
                    };
                    for load in &loads {
                        match *load {
                            Load::Convection { ref function, .. } => {
                                if function.is_some() {
                                    self.warnings.add(
                                        "a film coefficient that depends on temperature is written at its constant value",
                                    );
                                }
                                if !conditions.contains(load) {
                                    conditions.push(load.clone());
                                }
                            }
                            Load::Radiation { .. } => {
                                if !conditions.contains(load) {
                                    conditions.push(load.clone());
                                }
                            }
                            Load::NodalTemperature { node, temperature } => {
                                temperatures = true;
                                if a.settings.load_functions.contains_key(&set) {
                                    self.warnings.add(
                                        "a temperature that follows a function is written as constant",
                                    );
                                }
                                if let Some(c) = constraint {
                                    plan.spcs.push((
                                        c,
                                        Spc {
                                            node,
                                            dofs: Dofs(1),
                                            value: temperature,
                                        },
                                    ));
                                }
                            }
                            Load::HeatSource { .. }
                            | Load::HeatFlux { .. }
                            | Load::HeatGeneration { .. } => applies = true,
                            Load::DefaultTemperature { .. } => {}
                            _ => self
                                .warnings
                                .add("mechanical loads are not used by a heat solution"),
                        }
                    }
                    if !done.insert(set) {
                        continue;
                    }
                    for load in &loads {
                        match *load {
                            Load::HeatFlux {
                                element,
                                face,
                                flux,
                                bottom,
                            } => match surface(self, plan, element, face, bottom, 0) {
                                Some(id) => {
                                    let mut e = Entry::new("QBDY3");
                                    e.id(set).real(flux).blanks(1).id(id);
                                    plan.cards.push(e);
                                }
                                None => self
                                    .warnings
                                    .add("a heat flux names no face of its element: left out"),
                            },
                            Load::HeatGeneration { element, power } => {
                                let mut e = Entry::new("QVOL");
                                e.id(set).real(power).blanks(1).id(element);
                                plan.cards.push(e);
                            }
                            _ => {}
                        }
                    }
                }
                if applies {
                    if transient {
                        let flux_sets: Vec<Id> = parts
                            .iter()
                            .map(|p| p.1)
                            .filter(|set| {
                                model.load_sets.get(set).is_some_and(|l| {
                                    l.loads.iter().any(|x| {
                                        matches!(
                                            x,
                                            Load::HeatSource { .. }
                                                | Load::HeatFlux { .. }
                                                | Load::HeatGeneration { .. }
                                        )
                                    })
                                })
                            })
                            .collect();
                        let mut only = s.clone();
                        only.constraint_set = None;
                        only.mpc_set = None;
                        only.load_set = match flux_sets[..] {
                            [one] => Some(one),
                            _ => Some(selected),
                        };
                        let mut one = a.clone();
                        one.subcases = vec![only];
                        let mut transient_loads = Plan::default();
                        self.dynamic_loads(&one, false, &mut transient_loads, ids, &[])?;
                        lines.extend(transient_loads.cases.remove(&s.id).unwrap_or_default());
                        plan.cards.append(&mut transient_loads.cards);
                        plan.dynamic_sets.append(&mut transient_loads.dynamic_sets);
                    } else {
                        lines.push(format!("LOAD = {selected}"));
                    }
                }
            }
            if let Some(c) = constraint {
                if temperatures || s.constraint_set.is_some() || !conditions.is_empty() {
                    lines.push(format!("SPC = {c}"));
                }
            }
            if let Some(m) = s.mpc_set {
                lines.push(format!("MPC = {m}"));
            }
            plan.cases.insert(s.id, lines);
        }

        let mut next_material = ids.material;
        for load in conditions {
            match load {
                Load::Convection {
                    element,
                    face,
                    coefficient,
                    ambient: t,
                    bottom,
                    ..
                } => {
                    let node = ambient(self, plan, t);
                    let mid = *materials.entry(coefficient.to_bits()).or_insert_with(|| {
                        let mid = Ids::take(&mut next_material);
                        let mut mat = Entry::new("MAT4");
                        mat.id(mid).blanks(3).real(coefficient);
                        plan.cards.push(mat);
                        let mut pconv = Entry::new("PCONV");
                        pconv.id(mid).id(mid);
                        plan.cards.push(pconv);
                        mid
                    });
                    match surface(self, plan, element, face, bottom, 0) {
                        Some(id) => {
                            let mut e = Entry::new("CONV");
                            e.id(id).id(mid).blanks(2).id(node);
                            plan.cards.push(e);
                        }
                        None => self
                            .warnings
                            .add("a convection names no face of its element: left out"),
                    }
                }
                Load::Radiation {
                    element,
                    face,
                    emissivity,
                    ambient: t,
                    bottom,
                } => {
                    let node = ambient(self, plan, t);
                    let radm = *radms.entry(emissivity.to_bits()).or_insert_with(|| {
                        let id = Ids::take(&mut next_material);
                        let mut e = Entry::new("RADM");
                        e.id(id).real(0.0).real(emissivity);
                        plan.cards.push(e);
                        id
                    });
                    match surface(self, plan, element, face, bottom, radm) {
                        Some(id) => {
                            let mut e = Entry::new("RADBC");
                            e.id(node).real(1.0).blanks(1).id(id);
                            plan.cards.push(e);
                        }
                        None => self
                            .warnings
                            .add("a radiation names no face of its element: left out"),
                    }
                }
                _ => {}
            }
        }
        if let Some(zero) = settings.absolute_zero {
            plan.cards.push(param("TABS", -zero));
        }
        if let Some(sigma) = settings.stefan_boltzmann {
            plan.cards.push(param("SIGMA", sigma));
        }
        if a.subcases.is_empty() {
            plan.global = selections;
        }
        Ok(())
    }
}

fn param(name: &str, value: f64) -> Entry {
    let mut e = Entry::new("PARAM");
    e.text(name).push(F::R(value));
    e
}
