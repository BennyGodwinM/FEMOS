//! Strength checks on solver results. No egui here.
//!
//! A check is a [`CheckDef`]: a type, a selection, the output sets to envelope
//! and a map of named input values exactly as the user typed them. Nothing is
//! assumed that the user cannot see: factors and allowables are blank until
//! entered, and a blank required input blocks the run by name. [`run`] turns a
//! definition into a [`CheckResult`] with a margin per entity, the working for
//! the critical one, and warnings.

mod buckling;
pub mod calc;
mod fastener;
pub(crate) mod geometry;
mod isotropic;
mod laminate;
pub mod report;
pub mod store;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use sf_model::{
    Element, Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet, Results,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const MARGIN: &str = "Margin of Safety";
pub const STRENGTH_RATIO: &str = "Strength Ratio";
pub const FAILURE_INDEX: &str = "Failure Index";
pub const GOVERNING_PLY: &str = "Governing Ply";
pub const GOVERNING_SET: &str = "Governing Output Set";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum CheckType {
    Laminate,
    Isotropic,
    Buckling,
    Fastener,
}

impl CheckType {
    pub const ALL: [CheckType; 4] = [
        CheckType::Laminate,
        CheckType::Isotropic,
        CheckType::Buckling,
        CheckType::Fastener,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CheckType::Laminate => "Laminate ply failure",
            CheckType::Isotropic => "Isotropic strength",
            CheckType::Buckling => "Panel buckling",
            CheckType::Fastener => "Fasteners",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Selection {
    #[default]
    All,
    Group(Id),
    Elements(Vec<Id>),
    Nodes(Vec<Id>),
}

/// The elements a selection covers, and the nodes of the nodal results it covers.
pub struct Picked {
    pub elements: BTreeSet<Id>,
    pub nodes: BTreeSet<Id>,
}

impl Selection {
    pub fn describe(&self, model: &Model) -> String {
        match self {
            Selection::All => "Whole model".into(),
            Selection::Group(g) => match model.groups.get(g) {
                Some(_) => format!(
                    "Group {g} {}",
                    crate::entity::shown_title(model, crate::entity::Kind::Group, *g)
                ),
                None => format!("Group {g} (not in the model)"),
            },
            Selection::Elements(v) => format!("{} element(s): {}", v.len(), list(v)),
            Selection::Nodes(v) => format!("{} node(s): {}", v.len(), list(v)),
        }
    }

    pub fn resolve(&self, model: &Model) -> Result<Picked, String> {
        let nodes_of = |elements: &BTreeSet<Id>| -> BTreeSet<Id> {
            elements
                .iter()
                .filter_map(|e| model.elements.get(e))
                .flat_map(|e| e.nodes.iter().copied())
                .collect()
        };
        let picked = match self {
            Selection::All => {
                let elements = model.elements.keys().copied().collect();
                Picked {
                    nodes: model.nodes.keys().copied().collect(),
                    elements,
                }
            }
            Selection::Group(g) => {
                let group = model
                    .groups
                    .get(g)
                    .ok_or_else(|| format!("group {g} is not in the model"))?;
                let elements: BTreeSet<Id> = group
                    .elements
                    .iter()
                    .copied()
                    .filter(|e| model.elements.contains_key(e))
                    .collect();
                let mut nodes = nodes_of(&elements);
                nodes.extend(group.nodes.iter().copied());
                Picked { elements, nodes }
            }
            Selection::Elements(v) => {
                let elements: BTreeSet<Id> = v
                    .iter()
                    .copied()
                    .filter(|e| model.elements.contains_key(e))
                    .collect();
                Picked {
                    nodes: nodes_of(&elements),
                    elements,
                }
            }
            Selection::Nodes(v) => {
                let nodes: BTreeSet<Id> = v.iter().copied().collect();
                let elements = model
                    .elements
                    .values()
                    .filter(|e| e.nodes.iter().any(|n| nodes.contains(n)))
                    .map(|e| e.id)
                    .collect();
                Picked { elements, nodes }
            }
        };
        if picked.elements.is_empty() {
            return Err("the selection holds no elements of this model".into());
        }
        Ok(picked)
    }
}

fn list(v: &[Id]) -> String {
    let mut s: Vec<String> = v.iter().take(12).map(Id::to_string).collect();
    if v.len() > 12 {
        s.push("...".into());
    }
    s.join(", ")
}

/// "1, 4-9 12" to ids.
pub fn parse_ids(text: &str) -> Result<Vec<Id>, String> {
    let mut out = BTreeSet::new();
    for part in text
        .split([',', ' ', ';', '\n', '\t'])
        .filter(|p| !p.is_empty())
    {
        let bad = || format!("'{part}' is not an id or a range such as 4-9");
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (Id, Id) =
                    (a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?);
                if b < a || b - a > 2_000_000 {
                    return Err(bad());
                }
                out.extend(a..=b);
            }
            None => {
                out.insert(part.parse().map_err(|_| bad())?);
            }
        }
    }
    Ok(out.into_iter().collect())
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CheckDef {
    pub id: u32,
    pub name: String,
    pub kind: Option<CheckType>,
    pub selection: Selection,
    /// Output sets to envelope, numbered from 1; empty means every static or
    /// time-step set the solver produced.
    pub sets: Vec<u32>,
    /// Inputs by key, as typed. A missing or empty entry is "not given".
    pub values: BTreeMap<String, String>,
}

impl CheckDef {
    pub fn new(id: u32, kind: CheckType) -> CheckDef {
        CheckDef {
            id,
            name: kind.label().to_string(),
            kind: Some(kind),
            ..CheckDef::default()
        }
    }

    pub fn kind(&self) -> CheckType {
        self.kind.unwrap_or(CheckType::Isotropic)
    }

    #[cfg(test)]
    pub fn set(&mut self, key: &str, value: impl Into<String>) -> &mut Self {
        self.values.insert(key.to_string(), value.into());
        self
    }

    /// The text of an input, or its default.
    pub fn text(&self, field: &Field) -> String {
        self.values
            .get(&field.key)
            .cloned()
            .unwrap_or_else(|| field.default.to_string())
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum FieldKind {
    Number,
    /// Typed in like a number, but kept as text.
    Text,
    Choice(&'static [&'static str]),
    Flag,
}

/// One input of a check or calculator: how it is shown and what it starts as.
#[derive(Clone, Debug)]
pub struct Field {
    /// Heading the field is listed under.
    pub group: &'static str,
    pub key: String,
    pub label: String,
    pub kind: FieldKind,
    /// What the number measures, for scripts; "-" has no dimension. Only the
    /// calculators say.
    pub unit: &'static str,
    pub default: Cow<'static, str>,
    /// A value from the model that is used when the field is left blank.
    pub from_model: Option<String>,
}

impl Field {
    pub fn number(
        group: &'static str,
        key: impl Into<String>,
        label: impl Into<String>,
        default: impl Into<Cow<'static, str>>,
    ) -> Field {
        let default = default.into();
        Field {
            group,
            key: key.into(),
            label: label.into(),
            kind: FieldKind::Number,
            unit: "",
            default,
            from_model: None,
        }
    }
    pub fn choice(
        group: &'static str,
        key: &str,
        label: &str,
        options: &'static [&'static str],
    ) -> Field {
        let default = options.first().copied().unwrap_or("").into();
        Field {
            group,
            key: key.into(),
            label: label.into(),
            kind: FieldKind::Choice(options),
            unit: "",
            default,
            from_model: None,
        }
    }
    pub fn flag(group: &'static str, key: &str, label: &str, on: bool) -> Field {
        let default = if on { "yes" } else { "no" }.into();
        Field {
            group,
            key: key.into(),
            label: label.into(),
            kind: FieldKind::Flag,
            unit: "",
            default,
            from_model: None,
        }
    }
}

/// The fields a definition offers; some depend on the model and on other values.
pub fn fields(def: &CheckDef, model: &Model) -> Vec<Field> {
    match def.kind() {
        CheckType::Laminate => laminate::fields(def, model),
        CheckType::Isotropic => isotropic::fields(def, model),
        CheckType::Buckling => buckling::fields(def, model),
        CheckType::Fastener => fastener::fields(def),
    }
}

/// Typed access to the inputs of a definition or a calculator. Errors name the
/// input by its label.
pub struct Inputs<'a> {
    values: &'a BTreeMap<String, String>,
    fields: BTreeMap<&'a str, &'a Field>,
}

impl<'a> Inputs<'a> {
    pub fn new(values: &'a BTreeMap<String, String>, fields: &'a [Field]) -> Inputs<'a> {
        Inputs {
            values,
            fields: fields.iter().map(|f| (f.key.as_str(), f)).collect(),
        }
    }

    pub fn label(&self, key: &str) -> String {
        self.fields
            .get(key)
            .map_or_else(|| key.to_string(), |f| f.label.clone())
    }

    pub fn text(&self, key: &str) -> &str {
        match self.values.get(key) {
            Some(v) => v.trim(),
            None => self.fields.get(key).map_or("", |f| &f.default),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        self.text(key) == "yes"
    }

    /// A blank field is `None`; anything else must be a finite number.
    pub fn opt(&self, key: &str) -> Result<Option<f64>, String> {
        let t = self.text(key);
        if t.is_empty() {
            return Ok(None);
        }
        match t.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(Some(v)),
            _ => Err(format!("{}: '{t}' is not a number", self.label(key))),
        }
    }

    pub fn num(&self, key: &str) -> Result<f64, String> {
        self.opt(key)?
            .ok_or_else(|| format!("{} is required and has not been entered", self.label(key)))
    }

    /// A required number greater than zero.
    pub fn positive(&self, key: &str) -> Result<f64, String> {
        let v = self.num(key)?;
        if v > 0.0 {
            Ok(v)
        } else {
            Err(format!("{} must be greater than zero", self.label(key)))
        }
    }

    pub fn opt_positive(&self, key: &str) -> Result<Option<f64>, String> {
        match self.opt(key)? {
            None => Ok(None),
            Some(_) => self.positive(key).map(Some),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Num(f64),
    Text(String),
    /// A sub-heading in the working.
    Heading,
}

/// One line of the working.
#[derive(Clone, PartialEq, Debug)]
pub struct Step {
    pub label: String,
    pub value: Value,
}

/// The working of one evaluation.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Trail(pub Vec<Step>);

impl Trail {
    pub fn head(&mut self, label: impl Into<String>) {
        self.0.push(Step {
            label: label.into(),
            value: Value::Heading,
        });
    }
    pub fn num(&mut self, label: impl Into<String>, v: f64) {
        self.0.push(Step {
            label: label.into(),
            value: Value::Num(v),
        });
    }
    pub fn text(&mut self, label: impl Into<String>, v: impl Into<String>) {
        self.0.push(Step {
            label: label.into(),
            value: Value::Text(v.into()),
        });
    }
    pub fn list(&mut self, label: impl Into<String>, v: &[f64]) {
        let s = v
            .iter()
            .map(|x| format_number(*x))
            .collect::<Vec<_>>()
            .join(", ");
        self.text(label, s);
    }
    /// The first number with this label.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn get(&self, label: &str) -> Option<f64> {
        self.0.iter().find_map(|s| match s.value {
            Value::Num(v) if s.label == label => Some(v),
            _ => None,
        })
    }
}

/// Six significant figures, without trailing zeros.
pub fn format_number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "NaN".into()
        } else if v > 0.0 {
            "infinite".into()
        } else {
            "-infinite".into()
        };
    }
    let a = v.abs();
    if !(1e-4..1e9).contains(&a) {
        return format!("{v:.5e}");
    }
    let decimals = (5 - a.log10().floor() as i32).clamp(0, 10) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// What one entity came to in one output set.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Eval {
    /// Infinite when nothing loads the entity.
    pub margin: f64,
    pub ratio: f64,
    pub index: f64,
    /// Ply number from 1; 0 where plies do not apply.
    pub ply: u32,
    pub mode: &'static str,
    pub place: &'static str,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Outcome {
    pub id: Id,
    pub eval: Eval,
    /// Governing output set, numbered from 1.
    pub set: u32,
}

/// One kind of check, ready to evaluate entities.
pub(crate) trait Evaluator {
    /// The entities with data in output set `set` (from 1), and where they are.
    /// `Err` says why the set cannot be used at all.
    fn entities(&mut self, set: u32, r: &ResultSet) -> Result<(Location, Vec<Id>), String>;
    /// `Err` says why this entity cannot be checked.
    fn eval(
        &mut self,
        set: u32,
        r: &ResultSet,
        id: Id,
        trail: Option<&mut Trail>,
    ) -> Result<Eval, String>;
    fn warnings(&self) -> Vec<String>;
}

/// Progress of a run, shared with the thread doing it.
#[derive(Default, Debug)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed).max(1);
        (self.done.load(Ordering::Relaxed) as f32 / total as f32).min(1.0)
    }
}

/// How many skipped entities are kept by name.
const SKIPS_KEPT: usize = 200;

#[derive(Clone, PartialEq, Debug)]
pub struct CheckResult {
    pub def: CheckDef,
    pub location: Location,
    /// Sorted by id.
    pub outcomes: Vec<Outcome>,
    /// The first few entities that could not be checked, with the reason.
    pub skipped: Vec<(Id, String)>,
    pub skipped_count: usize,
    pub warnings: Vec<String>,
    /// Index into `outcomes` of the smallest margin.
    pub critical: Option<usize>,
    pub trail: Trail,
    /// The output sets used: number and title.
    pub sets: Vec<(u32, String)>,
}

impl CheckResult {
    pub fn critical(&self) -> Option<&Outcome> {
        self.critical.and_then(|i| self.outcomes.get(i))
    }

    pub fn entity_word(&self) -> &'static str {
        match self.location {
            Location::Node => "Node",
            Location::Element => "Element",
        }
    }

    /// The output vectors of this run as a derived output set.
    pub fn result_set(&self) -> ResultSet {
        let vector = |name: &str, pairs: Vec<(Id, f64)>| {
            let (ids, values) = pairs.into_iter().filter(|(_, v)| v.is_finite()).unzip();
            OutputVector {
                name: name.into(),
                quantity: Quantity::Other,
                location: self.location,
                ids,
                values,
            }
        };
        let column = |f: &dyn Fn(&Outcome) -> f64| {
            self.outcomes
                .iter()
                .map(|o| (o.id, f(o)))
                .collect::<Vec<_>>()
        };
        let mut vectors = vec![
            vector(MARGIN, column(&|o| o.eval.margin)),
            vector(STRENGTH_RATIO, column(&|o| o.eval.ratio)),
            vector(FAILURE_INDEX, column(&|o| o.eval.index)),
        ];
        if self.outcomes.iter().any(|o| o.eval.ply > 0) {
            vectors.push(vector(GOVERNING_PLY, column(&|o| f64::from(o.eval.ply))));
        }
        vectors.push(vector(GOVERNING_SET, column(&|o| f64::from(o.set))));
        ResultSet {
            title: format!("{}{}", derived_prefix(self.def.id), self.def.name),
            subcase: 0,
            kind: ResultKind::Static,
            vectors,
            provenance: None,
            grid_forces: Vec::new(),
        }
    }
}

fn derived_prefix(id: u32) -> String {
    format!("Check {id}: ")
}

/// Whether a set was made by a check rather than read from a solver.
pub fn is_derived(r: &ResultSet) -> bool {
    if r.subcase == 0 && r.title == crate::meshing::QUALITY_TITLE {
        return true;
    }
    r.subcase == 0
        && r.title
            .strip_prefix("Check ")
            .and_then(|t| t.split_once(':'))
            .is_some_and(|(n, _)| n.parse::<u32>().is_ok())
}

/// Puts a check's output set into the results, replacing its earlier one.
/// Returns the set's number.
pub fn apply(results: &mut Results, result: &CheckResult) -> u32 {
    let set = result.result_set();
    let prefix = derived_prefix(result.def.id);
    let at = results
        .sets
        .iter()
        .position(|s| is_derived(s) && s.title.starts_with(&prefix));
    let at = match at {
        Some(i) => {
            results.sets[i] = set;
            i
        }
        None => {
            results.sets.push(set);
            results.sets.len() - 1
        }
    };
    u32::try_from(at + 1).unwrap_or(u32::MAX)
}

/// The number of the derived set of check `id`, if it has been run.
pub fn derived_set(results: &Results, id: u32) -> Option<u32> {
    let prefix = derived_prefix(id);
    let at = results
        .sets
        .iter()
        .position(|s| is_derived(s) && s.title.starts_with(&prefix))?;
    u32::try_from(at + 1).ok()
}

/// The output sets a definition runs over.
fn input_sets<'r>(
    def: &CheckDef,
    results: &'r Results,
) -> Result<Vec<(u32, &'r ResultSet)>, String> {
    let all = results.sets.iter().zip(1u32..).map(|(s, i)| (i, s));
    let sets: Vec<(u32, &ResultSet)> = if def.sets.is_empty() {
        all.filter(|(_, s)| {
            !is_derived(s) && matches!(s.kind, ResultKind::Static | ResultKind::Step { .. })
        })
        .collect()
    } else {
        let mut chosen = Vec::new();
        for &n in &def.sets {
            let s = (n as usize)
                .checked_sub(1)
                .and_then(|i| results.sets.get(i));
            match s {
                Some(s) if !is_derived(s) => chosen.push((n, s)),
                _ => {
                    return Err(format!(
                        "output set {n} is not a solver output set of this model"
                    ))
                }
            }
        }
        chosen
    };
    if sets.is_empty() {
        return Err(
            "there are no static or time-step output sets: import or run results first".into(),
        );
    }
    Ok(sets)
}

fn evaluator(def: &CheckDef, model: &Model) -> Result<Box<dyn Evaluator>, String> {
    let fields = fields(def, model);
    let inputs = Inputs::new(&def.values, &fields);
    Ok(match def.kind() {
        CheckType::Laminate => Box::new(laminate::prepare(def, model, &inputs)?),
        CheckType::Isotropic => Box::new(isotropic::prepare(def, model, &inputs)?),
        CheckType::Buckling => Box::new(buckling::prepare(def, model, &inputs)?),
        CheckType::Fastener => Box::new(fastener::prepare(def, model, &inputs)?),
    })
}

/// Runs a check. `Err` means it could not be run at all; problems with single
/// entities are reported in the result.
pub fn run(
    def: &CheckDef,
    model: &Model,
    results: &Results,
    progress: &Progress,
) -> Result<CheckResult, String> {
    let mut ev = evaluator(def, model)?;
    let sets = input_sets(def, results)?;
    let mut warnings = Vec::new();
    let mut usable = Vec::new();
    let mut location = None;
    let mut reasons = Vec::new();
    for (n, r) in sets {
        match ev.entities(n, r) {
            Ok((l, ids)) if location.is_none_or(|x| x == l) => {
                location = Some(l);
                usable.push((n, r, ids));
            }
            Ok(_) => warnings.push(format!(
                "Output set {n} '{}' was left out: its results are at a different location (nodes or elements) from the others.",
                r.title
            )),
            Err(why) => reasons.push(format!("Output set {n} '{}' was not used: {why}.", r.title)),
        }
    }
    let Some(location) = location else {
        return Err(if reasons.is_empty() {
            "no output set holds data for this check".into()
        } else {
            reasons.join(" ")
        });
    };
    warnings.append(&mut reasons);
    progress
        .total
        .store(usable.iter().map(|u| u.2.len()).sum(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);

    let mut best: BTreeMap<Id, (Eval, u32)> = BTreeMap::new();
    let mut failed: BTreeMap<Id, String> = BTreeMap::new();
    for (n, r, ids) in &usable {
        for (i, &id) in ids.iter().enumerate() {
            if i % 256 == 0 {
                if progress.cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                progress
                    .done
                    .fetch_add(256.min(ids.len() - i), Ordering::Relaxed);
            }
            match ev.eval(*n, r, id, None) {
                Ok(e) if e.margin.is_nan() => {
                    failed
                        .entry(id)
                        .or_insert_with(|| format!("set {n}: the margin is not a number"));
                }
                Ok(e) => match best.get(&id) {
                    Some((old, _)) if old.margin <= e.margin => {}
                    _ => {
                        best.insert(id, (e, *n));
                    }
                },
                Err(why) => {
                    failed
                        .entry(id)
                        .or_insert_with(|| format!("set {n}: {why}"));
                }
            }
        }
    }
    let outcomes: Vec<Outcome> = best
        .into_iter()
        .map(|(id, (eval, set))| Outcome { id, eval, set })
        .collect();
    let skipped_count = failed.len();
    let skipped: Vec<(Id, String)> = failed.into_iter().take(SKIPS_KEPT).collect();
    if outcomes.is_empty() {
        let why = skipped.first().map_or_else(
            || "nothing in the selection has results".to_string(),
            |(id, w)| format!("{id}: {w}"),
        );
        return Err(format!("nothing could be checked; first reason: {why}"));
    }
    // Smallest margin; among equals (nothing loaded) the largest index.
    let critical = (0..outcomes.len()).min_by(|&a, &b| {
        let (x, y) = (&outcomes[a].eval, &outcomes[b].eval);
        x.margin
            .total_cmp(&y.margin)
            .then(y.index.total_cmp(&x.index))
    });
    let mut trail = Trail::default();
    if let Some(o) = critical.and_then(|i| outcomes.get(i)) {
        if let Some((n, r, _)) = usable.iter().find(|u| u.0 == o.set) {
            ev.eval(*n, r, o.id, Some(&mut trail))?;
        }
    }
    if skipped_count > 0 {
        warnings.push(format!(
            "{skipped_count} entit{} could not be checked; see the list.",
            if skipped_count == 1 { "y" } else { "ies" }
        ));
    }
    warnings.extend(ev.warnings());
    Ok(CheckResult {
        def: def.clone(),
        location,
        outcomes,
        skipped,
        skipped_count,
        warnings,
        critical,
        trail,
        sets: usable.iter().map(|u| (u.0, u.1.title.clone())).collect(),
    })
}

/// The working for one entity in the output set that governs it.
pub fn explain(
    result: &CheckResult,
    model: &Model,
    results: &Results,
    id: Id,
) -> Result<Trail, String> {
    let at = result
        .outcomes
        .binary_search_by_key(&id, |o| o.id)
        .map_err(|_| "that entity was not checked".to_string())?;
    let set = result.outcomes[at].set;
    let r = (set as usize)
        .checked_sub(1)
        .and_then(|i| results.sets.get(i))
        .ok_or("the output set is gone")?;
    let mut ev = evaluator(&result.def, model)?;
    ev.entities(set, r)?;
    let mut trail = Trail::default();
    ev.eval(set, r, id, Some(&mut trail))?;
    Ok(trail)
}

/// The value of a named vector for `id`.
fn value(r: &ResultSet, name: &str, id: Id) -> Result<f64, String> {
    let v = r
        .vector(name)
        .and_then(|v| v.get(id))
        .ok_or_else(|| format!("no '{name}' value"))?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("'{name}' is not a finite number"))
    }
}

/// Margin from a strength ratio on unfactored load and the total factor.
fn margin_of(ratio: f64, factor: f64) -> f64 {
    ratio / factor - 1.0
}

fn element(model: &Model, id: Id) -> Result<&Element, String> {
    model
        .elements
        .get(&id)
        .ok_or_else(|| "the element is not in the model".to_string())
}
