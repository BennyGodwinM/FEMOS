//! Frequency response and transient analyses: rigid formats 8, 9, 11 and 12 of
//! the displacement approach (um/EXEC.TXT; bulk data um/BULK.TXT §2.4.2).

use std::collections::{BTreeMap, BTreeSet};

use sf_model::validate::EntityKind;
use sf_model::{
    AnalysisKind, DampingForm, DynamicMethod, FunctionDomain, Id, Load, MaterialData, Subcase,
};

use super::{plain, Deck, TITLE_WIDTH};
use crate::card::{dofs, F};
use crate::Error;

/// Modes retained by a modal solution when the analysis gives no number.
const DEFAULT_RETAINED_MODES: u32 = 20;
/// Pieces a table segment with a logarithmic axis is cut into: TABLED1 is
/// linear (um/BULK.TXT, TABLED1).
const LOG_PIECES: u32 = 32;
/// EIGR methods that give a number of modes without a frequency range.
const DYNAMIC_METHODS: &[&str] = &["FEER", "GIV", "MGIV"];

/// What one dynamic load entry applies.
struct Excitation {
    /// Set id of the DAREA entries.
    area: Id,
    /// TABLED1 id.
    table: Id,
}

/// A table that stays at its end values outside its range: TABLED1 and TABDMP1
/// extrapolate along their last two points, so each end gets one more point
/// with the same value.
pub(super) fn held(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return vec![[0.0, 0.0], [1.0, 0.0]];
    };
    let span = last[0] - first[0];
    let span = if span > 0.0 { span } else { 1.0 };
    let mut out = vec![[first[0] - span, first[1]]];
    out.extend_from_slice(points);
    out.push([last[0] + span, last[1]]);
    out
}

impl Deck<'_> {
    /// TABLED1 or TABDMP1: the id on the first line, the points on continuations,
    /// closed by ENDT.
    pub(super) fn table(&mut self, name: &str, id: Id, points: &[[f64; 2]]) -> Result<(), Error> {
        let mut fields = vec![F::from(id)];
        fields.resize(8, F::Blank);
        for p in points {
            fields.extend([F::R(p[0]), F::R(p[1])]);
        }
        fields.push(F::S("ENDT".into()));
        self.cards.entry(name, &fields)
    }

    pub(super) fn dynamic(&mut self) -> Result<(), Error> {
        let analysis = self.analysis;
        let settings = &analysis.settings;
        let (frequency, damping) = match analysis.kind {
            AnalysisKind::FrequencyResponse { damping, .. } => (true, damping),
            AnalysisKind::Transient { damping, .. } => (false, damping),
            _ => return Ok(()),
        };
        let modal = settings.method == DynamicMethod::Modal;
        let solution = match (frequency, modal) {
            (true, false) => 8,
            (false, false) => 9,
            (true, true) => 11,
            (false, true) => 12,
        };
        self.executive_control("DISPLACEMENT", solution);

        let Some(first) = analysis.subcases.first() else {
            self.refuse("a dynamic analysis needs a subcase with a load", None);
            return Ok(());
        };
        if !frequency && analysis.subcases.len() > 1 {
            self.refuse(
                "a NASTRAN-95 transient run takes one subcase: make one analysis per load case",
                None,
            );
        }
        if analysis
            .subcases
            .iter()
            .any(|s| s.constraint_set != first.constraint_set || s.mpc_set != first.mpc_set)
        {
            self.refuse(
                "every subcase of a NASTRAN-95 dynamic run uses the same constraints",
                None,
            );
        }
        self.check_dynamic_constraints(first);
        if settings.rayleigh.is_some() {
            self.refuse(
                "NASTRAN-95 has no Rayleigh damping parameters (no PARAM ALPHA1 or ALPHA2 in um/BULK.TXT)",
                None,
            );
        }
        let velocity = settings.initial_velocity.filter(|v| *v != [0.0; 3]);
        if velocity.is_some() && (frequency || modal) {
            self.refuse(
                "NASTRAN-95 takes initial velocities in the direct transient solution only (TIC, rigid format 9)",
                None,
            );
        }

        let mut next = self.free_load_id();
        let mut fresh = || {
            let id = next;
            next = next.saturating_add(1);
            id
        };
        let method_id = fresh();
        let range_id = fresh();
        let damping_id = fresh();
        let velocity_id = fresh();

        // The damping of a modal solution: structural g against frequency.
        let damping_points = if modal {
            self.modal_damping_points(damping)
        } else {
            None
        };
        if !modal {
            self.direct_damping(damping, frequency);
        }

        // Case control.
        self.case_header();
        if let Some(id) = first.constraint_set.filter(|&id| self.has_spcs(id)) {
            self.cards.line(&format!("SPC = {id}"));
        }
        if let Some(id) = first.mpc_set.filter(|&id| self.has_equations(id)) {
            self.cards.line(&format!("MPC = {id}"));
        }
        let selector = if frequency { "FREQUENCY" } else { "TSTEP" };
        self.cards.line(&format!("{selector} = {range_id}"));
        if modal {
            self.cards.line(&format!("METHOD = {method_id}"));
        }
        if damping_points.is_some() {
            self.cards.line(&format!("SDAMPING = {damping_id}"));
        }
        if velocity.is_some() {
            self.cards.line(&format!("IC = {velocity_id}"));
        }
        self.dynamic_outputs(frequency);
        for s in &analysis.subcases {
            self.cards.line(&format!("SUBCASE {}", s.id.max(1)));
            if !s.title.is_empty() {
                self.cards
                    .line(&format!("  SUBTITLE = {}", plain(&s.title, TITLE_WIDTH)));
            }
            match s.load_set {
                Some(id) => self.cards.line(&format!("  DLOAD = {id}")),
                None if velocity.is_some() => {}
                None => self.refuse(format!("subcase {} has no load set", s.id), None),
            }
        }

        // Bulk data.
        self.cards.line("BEGIN BULK");
        self.dynamic_parameters(frequency, modal)?;
        if modal {
            let count = settings.modes.unwrap_or(DEFAULT_RETAINED_MODES).max(1);
            let asked = analysis.solution.eigen_method.as_deref().unwrap_or("");
            let how = match asked.trim().to_ascii_uppercase().as_str() {
                "" | "LANCZOS" => "FEER".to_string(),
                other => other.to_string(),
            };
            if DYNAMIC_METHODS.contains(&how.as_str()) {
                self.eigr(F::from(method_id), &how, None, None, count)?;
            } else {
                self.refuse(
                    format!(
                        "eigenvalue method {how} is not written for a modal dynamic analysis ({})",
                        DYNAMIC_METHODS.join(", ")
                    ),
                    None,
                );
            }
        }
        self.grids()?;
        self.elements()?;
        self.properties()?;
        self.constraints()?;
        self.range(range_id)?;
        if let Some(points) = damping_points {
            self.table("TABDMP1", damping_id, &points)?;
        }
        self.excitations(frequency, &mut fresh)?;
        if let Some(v) = velocity {
            self.initial_velocity(velocity_id, v, first)?;
        }
        self.passthrough();
        self.cards.line("ENDDATA");
        Ok(())
    }

    fn check_dynamic_constraints(&mut self, s: &Subcase) {
        let moved = s
            .constraint_set
            .and_then(|id| self.model.constraint_sets.get(&id))
            .is_some_and(|c| c.spcs.iter().any(|spc| spc.value != 0.0));
        if moved {
            self.refuse(
                "a non-zero prescribed displacement is not written for a NASTRAN-95 dynamic analysis",
                None,
            );
        }
        if self.model.elements.values().any(|e| {
            matches!(
                e.kind,
                sf_model::ElementKind::Rigid | sf_model::ElementKind::Interp
            )
        }) {
            self.warn("rigid and interpolation elements in NASTRAN-95 dynamics have not been checked against a known answer");
        }
    }

    /// TABDMP1 values are structural damping g against frequency; a mode takes
    /// the viscous ratio g/2 (checked against the closed form). `None` when
    /// there is no damping.
    fn modal_damping_points(&mut self, ratio: f64) -> Option<Vec<[f64; 2]>> {
        let settings = &self.analysis.settings;
        let structural = settings.structural_damping.unwrap_or(0.0);
        if let Some(table) = settings.frequency_damping {
            let Some(function) = self
                .model
                .functions
                .get(&table.function)
                .filter(|f| f.domain == FunctionDomain::Frequency && !f.points.is_empty())
            else {
                self.refuse(
                    format!(
                        "function {} is not a function of frequency with points",
                        table.function
                    ),
                    None,
                );
                return None;
            };
            let factor = match table.form {
                DampingForm::Critical => 2.0,
                DampingForm::Structural => 1.0,
                DampingForm::Q => 0.0,
            };
            let points: Vec<[f64; 2]> = function
                .linearised(LOG_PIECES)
                .into_iter()
                .map(|[f, v]| {
                    let g = if table.form == DampingForm::Q {
                        2.0 * table.form.critical_ratio(v)
                    } else {
                        factor * v
                    };
                    [f, g + structural]
                })
                .collect();
            return Some(held(&points));
        }
        let ratio = match settings.damping_table.as_slice() {
            [] => ratio,
            [one]
                if one.first_mode <= 1
                    && one.last_mode >= settings.modes.unwrap_or(DEFAULT_RETAINED_MODES) =>
            {
                one.ratio
            }
            _ => {
                self.refuse(
                    "NASTRAN-95 tabulates modal damping against frequency (TABDMP1), not by mode number: give a damping table against frequency",
                    None,
                );
                return None;
            }
        };
        let g = 2.0 * ratio + structural;
        (g != 0.0).then(|| vec![[0.0, g], [1.0, g]])
    }

    fn direct_damping(&mut self, ratio: f64, frequency: bool) {
        let settings = &self.analysis.settings;
        if ratio != 0.0
            || !settings.damping_table.is_empty()
            || settings.frequency_damping.is_some()
        {
            self.warn(
                "modal damping ratios have no meaning in a direct solution: they are not written",
            );
        }
        let has = |name: &str| {
            self.analysis
                .params
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case(name))
        };
        let structural = settings.structural_damping.unwrap_or(0.0) != 0.0 || has("G");
        if !frequency && structural && !has("W3") {
            self.refuse(
                "structural damping in a NASTRAN-95 transient solution needs the pivot frequency: set the parameter W3 (radians per unit time)",
                None,
            );
        }
        let material = self
            .model
            .materials
            .values()
            .any(|m| matches!(m.data, MaterialData::Isotropic { ge, .. } if ge != 0.0));
        if !frequency && material && !has("W4") {
            self.warn("material damping GE has no effect in a transient solution without the parameter W4");
        }
    }

    /// Only nodal results are requested and read in a dynamic analysis.
    fn dynamic_outputs(&mut self, frequency: bool) {
        let outputs = self.analysis.outputs;
        // SORT2 prints one table per point, in real and imaginary parts.
        let how = if frequency {
            "(SORT2,PRINT,REAL)"
        } else {
            "(SORT2,PRINT)"
        };
        if outputs.displacement {
            self.cards.line(&format!("DISPLACEMENT{how} = ALL"));
        }
        if outputs.constraint_forces {
            self.cards.line(&format!("SPCFORCES{how} = ALL"));
        }
        if outputs.applied_loads {
            self.cards.line(&format!("OLOAD{how} = ALL"));
        }
        if outputs.stress || outputs.element_forces || outputs.strain {
            self.warn("element results of dynamic analyses are not read from NASTRAN-95 and are not requested");
        }
    }

    fn dynamic_parameters(&mut self, frequency: bool, modal: bool) -> Result<(), Error> {
        let settings = &self.analysis.settings;
        let mut own: Vec<(&str, F)> = Vec::new();
        if modal {
            let count = settings.modes.unwrap_or(DEFAULT_RETAINED_MODES).max(1);
            own.push(("LMODES", F::from(count)));
        } else if let Some(g) = settings.structural_damping.filter(|&g| g != 0.0) {
            own.push(("G", F::R(g)));
        }
        if !frequency && settings.frequency_bias.is_some() {
            self.warn("frequency bias has no meaning in a transient analysis");
        }
        if frequency && settings.frequency_bias.is_some() {
            self.warn("NASTRAN-95 FREQ1 is evenly spaced: the frequency bias is not written");
        }
        self.parameters()?;
        for (name, value) in own {
            if !self
                .analysis
                .params
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case(name))
            {
                self.cards.entry("PARAM", &[F::S(name.into()), value])?;
            }
        }
        Ok(())
    }

    /// FREQ, FREQ1 or TSTEP.
    fn range(&mut self, id: Id) -> Result<(), Error> {
        let settings = &self.analysis.settings;
        match self.analysis.kind {
            AnalysisKind::FrequencyResponse {
                f_start,
                f_end,
                steps,
                ..
            } => {
                if settings.frequencies.is_empty() {
                    let pieces = steps.max(2) - 1;
                    let fields = [
                        F::from(id),
                        F::R(f_start),
                        F::R((f_end - f_start) / f64::from(pieces)),
                        F::from(pieces),
                    ];
                    self.cards.entry("FREQ1", &fields)
                } else {
                    let mut fields = vec![F::from(id)];
                    fields.extend(settings.frequencies.iter().map(|&f| F::R(f)));
                    self.cards.entry("FREQ", &fields)
                }
            }
            AnalysisKind::Transient {
                time_step, steps, ..
            } => {
                let every = settings.output_every.unwrap_or(1).max(1);
                let fields = [F::from(id), F::from(steps), F::R(time_step), F::from(every)];
                self.cards.entry("TSTEP", &fields)
            }
            _ => Ok(()),
        }
    }

    /// The function a load set follows, as TABLED1.
    pub(super) fn load_function(
        &mut self,
        sets: &[Id],
        domain: FunctionDomain,
    ) -> Option<Vec<[f64; 2]>> {
        let id = sets
            .iter()
            .find_map(|s| self.analysis.settings.load_functions.get(s).copied());
        let Some(id) = id else {
            return Some(vec![[0.0, 1.0], [1.0, 1.0]]);
        };
        match self.model.functions.get(&id) {
            Some(f) if f.domain == domain && !f.points.is_empty() => {
                Some(held(&f.linearised(LOG_PIECES)))
            }
            _ => {
                self.refuse(
                    format!(
                        "function {id} is not a function of {} with points",
                        match domain {
                            FunctionDomain::Frequency => "frequency",
                            _ => "time",
                        }
                    ),
                    None,
                );
                None
            }
        }
    }

    /// DAREA, TABLED1 and RLOAD1 or TLOAD1 per load set, and a DLOAD per
    /// selected set or combination (um/BULK.TXT).
    fn excitations(&mut self, frequency: bool, fresh: &mut dyn FnMut() -> Id) -> Result<(), Error> {
        let model = self.model;
        let selected: BTreeSet<Id> = self
            .analysis
            .subcases
            .iter()
            .filter_map(|s| s.load_set)
            .collect();
        let domain = if frequency {
            FunctionDomain::Frequency
        } else {
            FunctionDomain::Time
        };
        let mut table = model.functions.keys().max().copied().unwrap_or(0);
        // (load set, combination it is in) -> entry id
        let mut written: BTreeMap<(Id, Option<Id>), Id> = BTreeMap::new();
        for sid in selected {
            let at = Some((EntityKind::LoadSet, sid));
            let combination = model.load_combinations.get(&sid);
            let (scale, terms) = match combination {
                Some(c) => (c.scale, c.terms.clone()),
                None => (1.0, vec![(1.0, sid)]),
            };
            let mut chain = vec![F::from(sid), F::R(scale)];
            for (factor, part) in terms {
                let shared = (part, combination.map(|c| c.id));
                if let Some(&entry) = written.get(&shared) {
                    chain.extend([F::R(factor), F::from(entry)]);
                    continue;
                }
                let Some(set) = model.load_sets.get(&part) else {
                    self.refuse(format!("load set {part} does not exist"), at);
                    continue;
                };
                let Some(points) = self.load_function(&[part, sid], domain) else {
                    continue;
                };
                let components = self.components(part, &set.loads);
                if components.is_empty() {
                    self.refuse(format!("load set {part} holds no force or moment"), at);
                    continue;
                }
                let entry = fresh();
                table = table.saturating_add(1);
                let excitation = Excitation { area: entry, table };
                for ((node, component), value) in components {
                    let fields = [
                        F::from(excitation.area),
                        F::from(node),
                        F::I(i64::from(component)),
                        F::R(value),
                    ];
                    self.cards.entry("DAREA", &fields)?;
                }
                self.table("TABLED1", excitation.table, &points)?;
                // RLOAD1: SID L M N TC TD. TLOAD1: SID L M blank TF.
                let fields = [
                    F::from(entry),
                    F::from(excitation.area),
                    F::Blank,
                    F::Blank,
                    F::from(excitation.table),
                ];
                let name = if frequency { "RLOAD1" } else { "TLOAD1" };
                self.cards.entry(name, &fields)?;
                written.insert(shared, entry);
                chain.extend([F::R(factor), F::from(entry)]);
            }
            if chain.len() > 2 {
                self.cards.entry("DLOAD", &chain)?;
            }
        }
        Ok(())
    }

    /// The force components of a set, in each node's displacement system.
    fn components(&mut self, set: Id, loads: &[Load]) -> BTreeMap<(Id, u8), f64> {
        let mut out: BTreeMap<(Id, u8), f64> = BTreeMap::new();
        for load in loads {
            let (node, cs, vector, first) = match *load {
                Load::Force { node, cs, vector } => (node, cs, vector, 1),
                Load::Moment { node, cs, vector } => (node, cs, vector, 4),
                Load::NodalTemperature { .. } | Load::DefaultTemperature { .. } => {
                    self.warn(format!(
                        "load set {set}: temperatures have no part in a dynamic solution"
                    ));
                    continue;
                }
                _ => {
                    self.refuse(
                        format!("load set {set}: only forces and moments are written as dynamic loads for NASTRAN-95 (DAREA)"),
                        Some((EntityKind::LoadSet, set)),
                    );
                    continue;
                }
            };
            let out_cs = self.model.nodes.get(&node).map(|n| n.out_cs);
            if out_cs != Some(cs) {
                self.refuse(
                    format!("node {node}: a dynamic load must be given in the node's displacement coordinate system (DAREA)"),
                    Some((EntityKind::Node, node)),
                );
                continue;
            }
            for (i, value) in vector.iter().enumerate() {
                if *value != 0.0 {
                    *out.entry((node, first + i as u8)).or_default() += value;
                }
            }
        }
        out
    }

    /// TIC: the same velocity at every node, in the unconstrained components.
    fn initial_velocity(&mut self, id: Id, v: [f64; 3], s: &Subcase) -> Result<(), Error> {
        let model = self.model;
        if model.nodes.values().any(|n| n.out_cs != 0) {
            self.refuse(
                "an initial velocity needs basic displacement coordinates at every node",
                None,
            );
            return Ok(());
        }
        let mut fixed: BTreeMap<Id, u8> = model
            .nodes
            .iter()
            .map(|(&n, node)| (n, node.permanent_spc.0))
            .collect();
        if let Some(set) = s.constraint_set.and_then(|c| model.constraint_sets.get(&c)) {
            for spc in &set.spcs {
                *fixed.entry(spc.node).or_default() |= spc.dofs.0;
            }
        }
        for (&node, &held) in &fixed {
            for (i, &value) in v.iter().enumerate() {
                let component = 1u8 << i;
                if value != 0.0 && held & component == 0 {
                    let fields = [
                        F::from(id),
                        F::from(node),
                        dofs(sf_model::Dofs(component)),
                        F::Blank,
                        F::R(value),
                    ];
                    self.cards.entry("TIC", &fields)?;
                }
            }
        }
        Ok(())
    }
}
