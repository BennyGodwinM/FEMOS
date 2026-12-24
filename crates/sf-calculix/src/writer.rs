//! Deck writer. Model data here, elements and sections in `mesh`, boundary
//! conditions and steps in `step`.

mod foreign;
mod mesh;
mod step;

pub use step::{modal_damping_block, DAMPING_MARK, DEFAULT_RETAINED_MODES};

use crate::{Error, Options, Written};
use sf_model::coords::Frames;
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet};

/// Writes `model` as a CalculiX deck with one `*STEP` per subcase of
/// `analysis`. Without an analysis only the model definition is written.
pub fn write_inp(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
) -> Result<Written, Error> {
    write_inp_solver(model, analysis, opts, None)
}

/// As [`write_inp`], also putting `SOLVER=<solver>` on every `*STATIC`,
/// `*FREQUENCY`, `*BUCKLE` and `*HEAT TRANSFER` card. The text is written as
/// given (for example `SPOOLES` or `ITERATIVE SCALING`); `None` or blank leaves
/// the choice to CalculiX, which gives the same deck as [`write_inp`].
pub fn write_inp_solver(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
    solver: Option<&str>,
) -> Result<Written, Error> {
    if let Some(a) = analysis {
        if matches!(a.kind, AnalysisKind::FrequencyResponse { .. })
            && a.settings.method == DynamicMethod::Direct
        {
            return Err(Error::Unsupported(
                "a direct frequency response (CalculiX has only the modal one)".into(),
            ));
        }
    }
    if let Some(a) = analysis.filter(|a| step::is_heat(&a.kind)) {
        let radiates = model
            .load_sets
            .values()
            .flat_map(|s| &s.loads)
            .any(|l| matches!(l, Load::Radiation { .. }));
        let s = &a.settings;
        if radiates && (s.stefan_boltzmann.is_none() || s.absolute_zero.is_none()) {
            return Err(Error::Unsupported(
                "radiation without the Stefan-Boltzmann constant and absolute zero of the analysis"
                    .into(),
            ));
        }
    }
    // Loads and constraints on geometry become ones on nodes and elements.
    let (expanded, notes) = model.expand_geometry();
    let model = &*expanded;
    let (frames, errors) = Frames::new(model);
    let mut w = Writer {
        model,
        opts,
        solver: solver.map(str::trim).filter(|s| !s.is_empty()),
        analysis,
        frames,
        positions: model.node_positions(),
        out: String::new(),
        warnings: Vec::new(),
        counted: BTreeMap::new(),
        next_node: model
            .nodes
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
            .saturating_add(1),
        materials: BTreeMap::new(),
        passthrough: Passed::default(),
        left_out: foreign::LeftOut::default(),
        model_lines: Vec::new(),
        step_lines: Vec::new(),
    };
    if !errors.is_empty() {
        w.warn(format!(
            "{} coordinate system(s) cannot be resolved",
            errors.len()
        ));
    }
    w.warnings.extend(notes);
    w.name_materials();
    w.sort_passthrough();
    if let Some(a) = analysis {
        (w.model_lines, w.step_lines) = foreign::extra_lines(a, &mut w.left_out);
    }
    w.deck()?;
    let mut warnings = w.warnings;
    warnings.extend(w.left_out.message());
    warnings.extend(
        w.counted
            .into_iter()
            .map(|(what, n)| format!("{what} ({n})")),
    );
    Ok(Written {
        text: w.out,
        warnings,
    })
}

#[derive(Default)]
struct Passed {
    elements: Vec<String>,
    model: Vec<String>,
    /// Upper-case material name -> blocks.
    materials: BTreeMap<String, Vec<String>>,
    steps: BTreeMap<usize, Vec<String>>,
}

struct Writer<'a> {
    model: &'a Model,
    opts: &'a Options,
    solver: Option<&'a str>,
    analysis: Option<&'a Analysis>,
    frames: Frames,
    positions: BTreeMap<Id, V3>,
    out: String,
    warnings: Vec<String>,
    counted: BTreeMap<String, usize>,
    next_node: Id,
    materials: BTreeMap<Id, String>,
    left_out: foreign::LeftOut,
    /// The analysis' own lines, for the model and for the last step.
    model_lines: Vec<&'a str>,
    step_lines: Vec<&'a str>,
    passthrough: Passed,
}

/// CalculiX reads real numbers from at most 20 characters.
const FIELD: usize = 20;

fn real(v: f64, precision: Option<usize>) -> String {
    if v == 0.0 {
        return "0.".into();
    }
    let mut s = match precision {
        Some(p) => format!("{:.*e}", p.clamp(1, 17) - 1, v),
        None => {
            let plain = format!("{v}");
            if plain.len() < FIELD {
                plain
            } else {
                format!("{v:e}")
            }
        }
    };
    let mut digits = 14;
    while s.len() > FIELD && digits > 0 {
        s = format!("{v:.digits$e}");
        digits -= 1;
    }
    if !s.contains(['.', 'e']) {
        s.push('.');
    }
    s
}

/// A name CalculiX accepts as a set or material name.
fn clean_name(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect()
}

impl Writer<'_> {
    fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    fn count(&mut self, what: impl Into<String>) {
        *self.counted.entry(what.into()).or_default() += 1;
    }

    fn line(&mut self, s: impl AsRef<str>) {
        self.out.push_str(s.as_ref());
        self.out.push('\n');
    }

    fn real(&self, v: f64) -> String {
        real(v, self.opts.precision)
    }

    fn reals(&self, values: &[f64]) -> String {
        values
            .iter()
            .map(|&v| self.real(v))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Ids, eight to a line.
    fn id_lines(&mut self, ids: &[Id]) {
        for chunk in ids.chunks(8) {
            let line = chunk
                .iter()
                .map(Id::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            self.line(line);
        }
    }

    fn name_materials(&mut self) {
        let mut taken = BTreeSet::new();
        for m in self.model.materials.values() {
            let title = m.title.trim();
            let valid = !title.is_empty()
                && clean_name(title) == title
                && !title.to_ascii_uppercase().starts_with("SF_");
            let mut name = if valid {
                title.to_string()
            } else {
                format!("M{}", m.id)
            };
            let mut k = 1;
            while !taken.insert(name.to_ascii_uppercase()) {
                k += 1;
                name = format!("M{}_{k}", m.id);
            }
            if !title.is_empty() && name != title {
                self.warnings.push(format!(
                    "material {} \"{title}\" is written under the name {name}",
                    m.id
                ));
            }
            self.materials.insert(m.id, name);
        }
    }

    fn sort_passthrough(&mut self) {
        for p in &self.model.passthrough {
            if p.dialect != Dialect::CalculiX {
                self.left_out.block(p);
                continue;
            }
            let (first, rest) = p.text.split_once('\n').unwrap_or((&p.text, ""));
            if let Some(name) = first.strip_prefix("** SF-MATERIAL: ") {
                self.passthrough
                    .materials
                    .entry(name.trim().to_ascii_uppercase())
                    .or_default()
                    .push(rest.to_string());
            } else if let Some(n) = first
                .strip_prefix("** SF-STEP: ")
                .and_then(|n| n.trim().parse().ok())
            {
                self.passthrough
                    .steps
                    .entry(n)
                    .or_default()
                    .push(rest.to_string());
            } else if first
                .trim_start()
                .to_ascii_uppercase()
                .starts_with("*ELEMENT")
            {
                self.passthrough.elements.push(p.text.clone());
            } else {
                self.passthrough.model.push(p.text.clone());
            }
        }
    }

    fn materials(&mut self) {
        let model = self.model;
        for m in model.materials.values() {
            let name = self.materials.get(&m.id).cloned().unwrap_or_default();
            self.line(format!("*MATERIAL, NAME={name}"));
            self.material_data(m);
            if let Some(t) = &m.thermal {
                self.line("*CONDUCTIVITY");
                let k = self.real(t.conductivity);
                self.line(k);
                self.line("*SPECIFIC HEAT");
                let c = self.real(t.specific_heat);
                self.line(c);
            }
            self.plasticity(m);
            for block in self
                .passthrough
                .materials
                .remove(&name.to_ascii_uppercase())
                .unwrap_or_default()
            {
                self.line(block);
            }
        }
        for name in std::mem::take(&mut self.passthrough.materials).into_keys() {
            self.warn(format!(
                "kept keywords of material {name} are not written: no material has that name"
            ));
        }
    }

    /// `*PLASTIC` for a nonlinear analysis and `*DAMPING` for direct
    /// integration: a linear analysis must not pick up a yield curve.
    fn plasticity(&mut self, m: &Material) {
        let kind = self.analysis.map(|a| &a.kind);
        if !m.plastic.is_empty()
            && matches!(kind, None | Some(AnalysisKind::NonlinearStatic { .. }))
        {
            self.line("*PLASTIC");
            for p in &m.plastic {
                let line = self.reals(p);
                self.line(line);
            }
        }
        let direct = self.analysis.filter(|a| {
            matches!(a.kind, AnalysisKind::Transient { .. })
                && a.settings.method == DynamicMethod::Direct
        });
        if let Some([alpha, beta]) = direct.and_then(|a| a.settings.rayleigh) {
            let (alpha, beta) = (self.real(alpha), self.real(beta));
            self.line(format!("*DAMPING, ALPHA={alpha}, BETA={beta}"));
        }
    }

    fn engineering(&mut self, c: [f64; 9]) {
        self.line("*ELASTIC, TYPE=ENGINEERING CONSTANTS");
        let first = self.reals(&c[..8]);
        self.line(format!("{first},"));
        let last = self.real(c[8]);
        self.line(last);
    }

    fn density(&mut self, rho: f64) {
        if rho != 0.0 {
            self.line("*DENSITY");
            let rho = self.real(rho);
            self.line(rho);
        }
    }

    fn expansion(&mut self, alpha: &[f64], tref: f64) {
        if alpha.iter().all(|&a| a == 0.0) && tref == 0.0 {
            return;
        }
        let kind = if alpha.len() > 1 { ", TYPE=ORTHO" } else { "" };
        let zero = self.real(tref);
        self.line(format!("*EXPANSION{kind}, ZERO={zero}"));
        let values = self.reals(alpha);
        self.line(values);
    }

    fn material_data(&mut self, m: &Material) {
        match m.data {
            MaterialData::Isotropic {
                e,
                g,
                nu,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } => {
                let constants = match (e, g, nu) {
                    (Some(e), _, Some(nu)) => Some((e, nu)),
                    (Some(e), Some(g), None) if g != 0.0 => Some((e, e / (2.0 * g) - 1.0)),
                    (None, Some(g), Some(nu)) => Some((2.0 * g * (1.0 + nu), nu)),
                    (Some(e), _, None) => Some((e, 0.0)),
                    _ => None,
                };
                if let Some((e, nu)) = constants {
                    self.line("*ELASTIC");
                    let line = self.reals(&[e, nu]);
                    self.line(line);
                }
                self.density(rho);
                self.expansion(&[alpha], tref);
                if ge != 0.0 || allowables != [0.0; 3] {
                    self.count("material damping and allowables are not written");
                }
            }
            MaterialData::Orthotropic3d {
                e: [e1, e2, e3],
                nu: [nu12, nu23, nu31],
                g: [g12, g23, g31],
                rho,
                alpha,
                tref,
                ge,
            } => {
                let nu13 = if e3 != 0.0 { nu31 * e1 / e3 } else { 0.0 };
                self.engineering([e1, e2, e3, nu12, nu13, nu23, g12, g31, g23]);
                self.density(rho);
                self.expansion(&alpha, tref);
                if ge != 0.0 {
                    self.count("material damping and allowables are not written");
                }
            }
            MaterialData::Orthotropic2d {
                e1,
                e2,
                nu12,
                g12,
                g1z,
                g2z,
                rho,
                alpha,
                tref,
                allowables,
                ge,
            } => {
                let g13 = if g1z != 0.0 { g1z } else { g12 };
                let g23 = if g2z != 0.0 { g2z } else { g12 };
                self.warn(format!(
                    "material {}: plane-stress orthotropy written as engineering constants with E3 = E2, nu13 = nu23 = nu12",
                    m.id
                ));
                self.engineering([e1, e2, e2, nu12, nu12, nu12, g12, g13, g23]);
                self.density(rho);
                self.expansion(&[alpha[0], alpha[1], alpha[1]], tref);
                if ge != 0.0 || allowables != [0.0; 5] {
                    self.count("material damping and allowables are not written");
                }
            }
            MaterialData::Anisotropic2d { rho, .. } => {
                self.warn(format!("material {}: 2D anisotropic stiffness cannot be expressed; only density is written", m.id));
                self.density(rho);
            }
        }
    }

    fn deck(&mut self) -> Result<(), Error> {
        if !self.model.title.is_empty() {
            self.line("*HEADING");
            for l in self.model.title.lines() {
                let l = l.trim_start_matches('*').to_string();
                self.line(l);
            }
        }
        let plan = self.plan()?;
        self.mesh(&plan)?;
        self.sets(&plan);
        let transforms = self.transforms(&plan)?;
        self.orientations(&plan);
        self.lines_of(transforms);
        self.materials();
        self.sections(&plan);
        self.constraint_elements(&plan);
        for block in std::mem::take(&mut self.passthrough.model) {
            self.line(block);
        }
        self.conditions_and_steps(&plan);
        self.unused();
        Ok(())
    }

    fn lines_of(&mut self, lines: Vec<String>) {
        for l in lines {
            self.line(l);
        }
    }

    fn unused(&mut self) {
        let used: BTreeSet<Id> = self.model.elements.values().map(|e| e.pid).collect();
        let idle = self
            .model
            .properties
            .keys()
            .filter(|id| !used.contains(id))
            .count();
        if idle > 0 {
            self.warn(format!(
                "{idle} property(ies) used by no element are not written"
            ));
        }
    }
}
