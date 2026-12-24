//! Neutral model to deck text.

mod card;
mod dynamic;
mod entities;
mod flavor;
mod foreign;

use sf_model::{Analysis, AnalysisKind, Dialect, Id, Model, Subcase};

use crate::control::{N95_APP, N95_ID};
use crate::{deck, Error, Options, Warnings, Written};
use card::{Entry, Layout, F};
use flavor::Traits;

struct Writer<'a> {
    model: &'a Model,
    opts: &'a Options,
    /// Extraction method of a buckling analysis; `None` writes the default.
    buckling_method: Option<&'a str>,
    traits: Traits,
    layout: Layout,
    out: String,
    warnings: Warnings,
    /// The cards of a dynamic or heat analysis.
    plan: Option<dynamic::Plan>,
}

/// Single-line form of free text.
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

pub(crate) fn write(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
) -> Result<Written, Error> {
    write_solution(model, analysis, opts, None)
}

pub(crate) fn write_solution(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
    buckling_method: Option<&str>,
) -> Result<Written, Error> {
    // Loads and constraints on geometry become ones on nodes and elements.
    let (expanded, notes) = model.expand_geometry();
    let model = &*expanded;
    let traits = flavor::traits(opts.flavor);
    let layout = Layout {
        format: opts.field,
        auto_large: opts.auto_large,
        named: traits.named_continuations,
        counter: 0,
    };
    let mut w = Writer {
        model,
        opts,
        buckling_method,
        traits,
        layout,
        out: String::new(),
        warnings: Warnings::default(),
        plan: None,
    };
    notes.into_iter().for_each(|n| w.warnings.add(n));
    w.deck(analysis)?;
    Ok(Written {
        text: w.out,
        warnings: w.warnings.finish(),
    })
}

impl Writer<'_> {
    fn line(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn comment(&mut self, s: &str) {
        if self.opts.comments {
            self.line(&format!("$ {}", one_line(s)));
        }
    }

    /// Writes one bulk entry.
    fn emit(&mut self, entry: &Entry) -> Result<(), Error> {
        if self.traits.unknown_cards.contains(&entry.name) {
            self.warnings.add(format!(
                "{}: {} does not run this card, written unchanged",
                entry.name, self.traits.name
            ));
        }
        self.layout.render(entry, &mut self.out)
    }

    fn deck(&mut self, analysis: Option<&Analysis>) -> Result<(), Error> {
        let model = self.model;
        let method = self.free_method_id();
        if !model.units.is_empty() {
            self.comment(&format!("FEMOS Units : {}", model.units));
        }
        if let Some(a) = analysis {
            self.plan = self.plan(a, method)?;
        }
        match analysis {
            Some(a) => {
                if a.title != model.title {
                    self.comment(&format!("FEMOS Analysis : {}", a.title));
                }
                self.executive(a)?;
                self.case_control(a, method)?;
            }
            None => {
                if !model.title.is_empty() {
                    self.comment(&format!("FEMOS Title : {}", model.title));
                }
            }
        }
        self.line("BEGIN BULK");
        if let Some(a) = analysis {
            self.solution_data(a, method)?;
        }
        self.entities()?;
        if let Some(cards) = self.plan.as_mut().map(|p| std::mem::take(&mut p.cards)) {
            for e in &cards {
                self.emit(e)?;
            }
        }
        let mut left_out = foreign::LeftOut::default();
        for p in &model.passthrough {
            if p.dialect == Dialect::Nastran {
                self.line(&p.text);
            } else {
                left_out.block(p);
            }
        }
        if let Some(a) = analysis {
            for l in foreign::bulk_lines(a, &mut left_out) {
                self.line(l);
            }
        }
        if let Some(message) = left_out.message() {
            self.warnings.add(message);
        }
        self.groups();
        self.line("ENDDATA");
        Ok(())
    }

    /// An EIGRL / EIGR set id no passthrough card is using.
    fn free_method_id(&self) -> Id {
        let mut used: Vec<Id> = Vec::new();
        let mut fields = deck::Fields::default();
        for p in self
            .model
            .passthrough
            .iter()
            .filter(|p| p.dialect == Dialect::Nastran)
        {
            let lines = deck::from_text(&p.text);
            let Ok(cards) = deck::cards(&lines) else {
                continue;
            };
            for k in (0..cards.len()).filter(|&k| cards.name(k).starts_with("EIG")) {
                cards.fields(k, &mut fields);
                used.extend(fields.get(0).parse::<Id>().ok());
            }
        }
        (1..).find(|id| !used.contains(id)).unwrap_or(1)
    }

    fn executive(&mut self, a: &Analysis) -> Result<(), Error> {
        let extra: Vec<&str> = a
            .extra_lines
            .iter()
            .filter_map(|l| l.strip_prefix("EXEC:"))
            .collect();
        let has = |word: &str| {
            extra.iter().any(|l| {
                l.trim()
                    .split([' ', '\t', ','])
                    .next()
                    .is_some_and(|w| w.eq_ignore_ascii_case(word))
            })
        };
        let (msc, rigid) = match a.kind {
            AnalysisKind::Static => (101, 1),
            AnalysisKind::Modes { .. } => (103, 3),
            AnalysisKind::Buckling { .. } => (105, 5),
            _ if has("SOL") => (0, 0),
            _ => match dynamic::solution(a).filter(|_| self.opts.flavor == crate::Flavor::Msc) {
                Some(sol) => (sol, 0),
                None => return Err(Error::Write(
                    "this analysis cannot be written for this solver (or give an EXEC:SOL line)"
                        .into(),
                )),
            },
        };
        let n95 = self.traits.rigid_formats;
        if n95 && !has("ID") {
            self.line(N95_ID);
        }
        if n95 && !has("APP") {
            self.line(N95_APP);
        }
        for l in &extra {
            self.line(l);
        }
        if !has("SOL") {
            if n95 {
                self.line(&format!("SOL {rigid},0"));
            } else {
                self.line(&format!("SOL {msc}"));
            }
        }
        if n95 && !has("TIME") {
            self.line(&format!("TIME {}", self.opts.nastran95_time));
        }
        self.line("CEND");
        Ok(())
    }

    fn case_control(&mut self, a: &Analysis, method: Id) -> Result<(), Error> {
        if !self.model.title.is_empty() {
            let title = one_line(&self.model.title);
            self.line(&format!("TITLE = {title}"));
        }
        for l in a.extra_lines.iter().filter_map(|l| l.strip_prefix("CASE:")) {
            self.line(l);
        }
        let o = a.outputs;
        let strain = o.strain && self.traits.strain_output;
        if o.strain && !strain {
            self.warnings
                .add("STRAIN output is not available in NASTRAN-95");
        }
        let options = match self.opts.output_options.as_str() {
            "" => String::new(),
            s => format!("({s})"),
        };
        for (on, name) in [
            (o.displacement, "DISPLACEMENT"),
            (o.constraint_forces, "SPCFORCES"),
            (o.applied_loads, "OLOAD"),
            (o.stress, "STRESS"),
            (strain, "STRAIN"),
            (o.element_forces, self.traits.force_request),
            (o.strain_energy, "ESE"),
        ] {
            if on {
                self.line(&format!("{name}{options} = ALL"));
            }
        }
        if o.grid_point_forces {
            self.line("GPFORCE = ALL");
        }

        if let Some(plan) = &self.plan {
            let global = plan.global.clone();
            let cases = plan.cases.clone();
            global.iter().for_each(|l| self.line(l));
            for s in &a.subcases {
                self.line(&format!("SUBCASE {}", s.id));
                if !s.title.is_empty() {
                    let title = one_line(&s.title);
                    self.line(&format!("  SUBTITLE = {title}"));
                }
                for l in cases.get(&s.id).into_iter().flatten() {
                    self.line(&format!("  {l}"));
                }
            }
            return Ok(());
        }

        let modes = matches!(a.kind, AnalysisKind::Modes { .. });
        let buckling = matches!(a.kind, AnalysisKind::Buckling { .. });
        if a.subcases.is_empty() && (modes || buckling) {
            self.line(&format!("METHOD = {method}"));
        }
        for s in &a.subcases {
            self.subcase(s, modes.then_some(method))?;
        }
        if buckling && !a.subcases.is_empty() {
            let next = a
                .subcases
                .iter()
                .map(|s| s.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            let first = a.subcases.first().cloned().unwrap_or_default();
            let eigen = Subcase {
                id: next,
                constraint_set: first.constraint_set,
                mpc_set: first.mpc_set,
                ..Default::default()
            };
            self.subcase(&eigen, Some(method))?;
        }
        Ok(())
    }

    fn subcase(&mut self, s: &Subcase, method: Option<Id>) -> Result<(), Error> {
        if s.id == 0 {
            return Err(Error::Write("subcase id 0".into()));
        }
        self.line(&format!("SUBCASE {}", s.id));
        if !s.title.is_empty() {
            let title = one_line(&s.title);
            self.line(&format!("  SUBTITLE = {title}"));
        }
        for (name, value) in [
            ("LOAD", s.load_set),
            ("SPC", s.constraint_set),
            ("MPC", s.mpc_set),
            ("TEMPERATURE(LOAD)", s.temperature_set),
            ("METHOD", method),
        ] {
            if let Some(v) = value {
                self.line(&format!("  {name} = {v}"));
            }
        }
        Ok(())
    }

    /// PARAM and the eigenvalue extraction entry.
    fn solution_data(&mut self, a: &Analysis, method: Id) -> Result<(), Error> {
        for (name, value) in &a.params {
            let mut e = Entry::new("PARAM");
            e.text(name);
            for part in value.split(',') {
                e.text(part.trim());
            }
            self.emit(&e)?;
        }
        let count_field = |count: u32| {
            if count == 0 {
                F::Blank
            } else {
                F::I(i64::from(count))
            }
        };
        match &a.kind {
            AnalysisKind::Modes {
                count,
                f_min,
                f_max,
                method: how,
            } => {
                let lanczos = how.is_empty() || how.eq_ignore_ascii_case("LANCZOS");
                if lanczos && self.traits.lanczos {
                    let mut e = Entry::new("EIGRL");
                    e.id(method)
                        .maybe_real(*f_min)
                        .maybe_real(*f_max)
                        .push(count_field(*count));
                    self.emit(&e)?;
                } else {
                    let how = if self.traits.rigid_formats && lanczos {
                        self.warnings
                            .add("NASTRAN-95 has no Lanczos method: EIGR FEER written");
                        if f_max.is_some() {
                            self.warnings
                                .add("EIGR FEER takes no upper frequency: check F1 / F2");
                        }
                        "FEER".to_string()
                    } else if how.is_empty() {
                        "LANCZOS".to_string()
                    } else {
                        how.to_ascii_uppercase()
                    };
                    let mut e = Entry::new("EIGR");
                    e.id(method)
                        .text(&how)
                        .maybe_real(*f_min)
                        .maybe_real(*f_max)
                        .blanks(1)
                        .push(count_field(*count));
                    if self.traits.rigid_formats {
                        e.new_line().text("MASS");
                    }
                    self.emit(&e)?;
                }
            }
            AnalysisKind::Buckling { count } => {
                let chosen = self
                    .buckling_method
                    .map(str::trim)
                    .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("LANCZOS"));
                if let (Some(how), false) = (chosen, self.traits.rigid_formats) {
                    let mut e = Entry::new("EIGR");
                    e.id(method)
                        .text(&how.to_ascii_uppercase())
                        .blanks(3)
                        .push(count_field(*count));
                    self.emit(&e)?;
                } else if self.traits.lanczos {
                    let mut e = Entry::new("EIGRL");
                    e.id(method).blanks(2).push(count_field(*count));
                    self.emit(&e)?;
                } else {
                    self.warnings
                        .add("NASTRAN-95 buckling: EIGB FEER written, check its range fields");
                    let mut e = Entry::new("EIGB");
                    e.id(method)
                        .text("FEER")
                        .blanks(3)
                        .push(count_field(*count));
                    e.new_line().text("MAX");
                    self.emit(&e)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn groups(&mut self) {
        if !self.opts.comments {
            if !self.model.groups.is_empty() {
                self.warnings
                    .add("groups are stored in comments and comments are off: not written");
            }
            return;
        }
        let model = self.model;
        for (id, group) in &model.groups {
            self.comment(&format!("FEMOS Group {id} : {}", group.title));
            for (kind, ids) in [
                ("GroupNodes", &group.nodes),
                ("GroupElements", &group.elements),
            ] {
                let ids: Vec<Id> = ids.iter().copied().collect();
                let mut text = String::new();
                let mut i = 0;
                while i < ids.len() {
                    let mut j = i;
                    while j + 1 < ids.len() && ids[j].checked_add(1) == Some(ids[j + 1]) {
                        j += 1;
                    }
                    let piece = if j >= i + 2 {
                        format!("{} THRU {}", ids[i], ids[j])
                    } else {
                        j = i;
                        ids[i].to_string()
                    };
                    if !text.is_empty() && text.len() + piece.len() > 48 {
                        self.comment(&format!("FEMOS {kind} {id} : {text}"));
                        text.clear();
                    }
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&piece);
                    i = j + 1;
                }
                if !text.is_empty() {
                    self.comment(&format!("FEMOS {kind} {id} : {text}"));
                }
            }
        }
    }
}
