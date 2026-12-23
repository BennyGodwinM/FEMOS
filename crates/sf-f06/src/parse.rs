//! Line scanner over the F06 text.

use crate::output::Set;
use crate::tables::{ElementTable, Kind, Layout, Nodal, BAR_POINTS, ELEMENT, NODAL, SHEAR_COLUMNS, SHEAR_VON_MISES};
use crate::{plane_von_mises, solid_von_mises, Error};
use sf_model::coords::Frames;
use sf_model::results::names as n;
use sf_model::{Id, Location, Model, Quantity, ResultKind, ResultSet, Results, V3};
use std::collections::BTreeMap;

/// One row of the real eigenvalue table. For buckling only `mode` and
/// `eigenvalue` (the load factor) are printed; the rest are `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Eigenvalue {
    pub mode: u32,
    pub eigenvalue: f64,
    pub radians: Option<f64>,
    pub cycles_hz: Option<f64>,
    pub generalized_mass: Option<f64>,
    pub generalized_stiffness: Option<f64>,
    pub buckling: bool,
    /// The subcase named by a buckling table.
    pub subcase: Option<Id>,
}

/// From the grid point weight generator (`PARAM,GRDPNT`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weight {
    pub mass: f64,
    /// Centre of gravity in the basic system.
    pub cg: [f64; 3],
}

pub fn grid_point_weight(text: &str) -> Option<Weight> {
    let mut mass = None;
    for line in text.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("Total mass =") {
            mass = number(v.trim());
        } else if let Some(v) = line.strip_prefix("C.G. location :") {
            let c: Vec<f64> = v.split_whitespace().filter_map(number).collect();
            if let (Some(mass), [x, y, z]) = (mass, c.as_slice()) {
                return Some(Weight { mass, cg: [*x, *y, *z] });
            }
        }
    }
    None
}

/// Every row of every real eigenvalue table, with all printed columns.
pub fn eigenvalues(text: &str) -> Vec<Eigenvalue> {
    let mut reader = Reader::new(None);
    reader.run(text);
    reader.eigen
}

pub fn read(text: &str, model: Option<&Model>) -> Result<(Results, Vec<String>), Error> {
    let mut reader = Reader::new(model);
    reader.run(text);
    if reader.tables == 0 {
        if !text.contains("MYSTRAN") {
            return Err(Error::NotF06);
        }
        reader.warn("No result tables were found in the F06 file".to_string());
    }
    Ok(reader.finish())
}

/// A number as Fortran prints it, including `1.0D+00` and `2.225074-308`.
fn number(token: &str) -> Option<f64> {
    if let Ok(v) = token.parse() {
        return Some(v);
    }
    let t = token.replace(['D', 'd'], "E");
    if let Ok(v) = t.parse() {
        return Some(v);
    }
    let sign = t.char_indices().skip(1).find(|&(_, c)| c == '+' || c == '-')?.0;
    let (mantissa, exponent) = t.split_at(sign);
    format!("{mantissa}E{exponent}").parse().ok()
}

fn integer(token: &str) -> Option<Id> {
    token.parse().ok()
}

fn numbers(tokens: &[&str]) -> Option<Vec<f64>> {
    tokens.iter().map(|t| number(t)).collect()
}

/// Safety margins print with two decimals (`1.00E+10`); results print six or five.
fn is_margin(token: &str) -> bool {
    let t = token.strip_prefix('-').unwrap_or(token);
    let b = t.as_bytes();
    b.len() >= 6 && b[1] == b'.' && b[2].is_ascii_digit() && b[3].is_ascii_digit() && b[4] == b'E'
}

/// The text of a letter-spaced heading ("S P C   F O R C E S"), as
/// (joined, with word breaks).
fn heading(line: &str) -> Option<(String, String)> {
    let mut letters = 0;
    let mut count = 0;
    for (i, t) in line.split_whitespace().enumerate() {
        let mut chars = t.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else { return None };
        if !(c.is_ascii_uppercase() || (i > 0 && c.is_ascii_digit())) {
            return None;
        }
        letters += usize::from(c.is_ascii_uppercase());
        count += 1;
    }
    if count < 5 || letters < 4 {
        return None;
    }
    let words: Vec<String> =
        line.trim().split("  ").map(|w| w.split_whitespace().collect::<String>()).filter(|w| !w.is_empty()).collect();
    Some((words.concat(), words.join(" ")))
}

#[derive(Clone, Copy)]
enum Table {
    None,
    Eigen { buckling: bool, subcase: Option<Id> },
    Nodal(&'static Nodal),
    /// A force or stress heading waiting for its element type line.
    Pending(Kind),
    Element(&'static ElementTable),
}

/// Sets are keyed by subcase and eigenvector number (0 for static).
type Key = (Id, u32);

struct Reader {
    frames: Option<Frames>,
    positions: BTreeMap<Id, V3>,
    have_model: bool,
    sets: Vec<(Key, Set)>,
    labels: BTreeMap<Id, String>,
    eigen: Vec<Eigenvalue>,
    warnings: Vec<String>,
    tables: usize,
    subcase: Id,
    vector: u32,
    /// Lines after "OUTPUT FOR ..." are titles until a heading appears.
    in_titles: bool,
    table: Table,
    /// Element id whose second line is expected.
    second_line: Option<Id>,
    has_von_mises: bool,
    corner_rows: usize,
    bad_rows: BTreeMap<String, usize>,
    table_name: String,
}

impl Reader {
    fn new(model: Option<&Model>) -> Reader {
        let mut warnings = Vec::new();
        let frames = model.map(|m| {
            let (frames, errors) = Frames::new(m);
            if !errors.is_empty() {
                warnings.push(format!("{} coordinate system(s) of the model cannot be resolved", errors.len()));
            }
            frames
        });
        Reader {
            frames,
            positions: model.map(Model::node_positions).unwrap_or_default(),
            have_model: model.is_some(),
            sets: Vec::new(),
            labels: BTreeMap::new(),
            eigen: Vec::new(),
            warnings,
            tables: 0,
            subcase: 1,
            vector: 0,
            in_titles: false,
            table: Table::None,
            second_line: None,
            has_von_mises: true,
            corner_rows: 0,
            bad_rows: BTreeMap::new(),
            table_name: String::new(),
        }
    }

    fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn end_table(&mut self) {
        self.table = Table::None;
        self.second_line = None;
    }

    fn run(&mut self, text: &str) {
        for line in text.lines() {
            self.line(line);
        }
    }

    fn line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(rest) = trimmed.strip_prefix("OUTPUT FOR SUBCASE") {
            self.end_table();
            self.subcase = integer(rest.trim()).unwrap_or(self.subcase);
            self.vector = 0;
            self.in_titles = true;
            return;
        }
        if let Some(rest) = trimmed.strip_prefix("OUTPUT FOR EIGENVECTOR") {
            self.vector = integer(rest.trim()).unwrap_or(0);
            self.in_titles = true;
            return;
        }
        if trimmed.starts_with(">>") {
            self.end_table();
            self.in_titles = false;
            return;
        }
        if let Some((joined, spaced)) = heading(line) {
            self.in_titles = false;
            self.heading(&joined, &spaced);
            return;
        }
        if trimmed.contains("E I G E N V A L U E   A N A L Y S I S") {
            self.in_titles = false;
            return;
        }
        if self.in_titles {
            // The last title line is the LABEL, else SUBTITLE, else TITLE.
            self.labels.insert(self.subcase, trimmed.to_string());
            return;
        }
        match self.table {
            Table::None | Table::Pending(_) => {}
            _ if trimmed.starts_with("---") => self.end_table(),
            Table::Eigen { buckling, subcase } => self.eigen_line(trimmed, buckling, subcase),
            Table::Nodal(spec) => self.nodal_line(trimmed, spec),
            Table::Element(spec) => self.element_line(trimmed, spec),
        }
    }

    fn heading(&mut self, joined: &str, spaced: &str) {
        if let Some(kind) = joined.strip_prefix("FORELEMENTTYPE") {
            let Table::Pending(k) = self.table else { return };
            match ELEMENT.iter().find(|t| t.kind == k && t.types.contains(&kind)) {
                Some(spec) => {
                    self.table = Table::Element(spec);
                    self.second_line = None;
                    self.has_von_mises = false;
                    self.tables += 1;
                }
                None => {
                    let what = if k == Kind::Force { "forces" } else { "stresses" };
                    self.warn(format!("Unparsed table: element {what} for element type {kind}"));
                    self.end_table();
                }
            }
            return;
        }
        self.end_table();
        self.table_name = spaced.to_string();
        if let Some(spec) = NODAL.iter().find(|t| t.title == joined) {
            self.table = Table::Nodal(spec);
            self.tables += 1;
        } else if joined == "REALEIGENVALUES" {
            self.table = Table::Eigen { buckling: false, subcase: None };
            self.tables += 1;
        } else if joined == "ELEMENTENGINEERINGFORCES" {
            self.table = Table::Pending(Kind::Force);
        } else if joined.starts_with("ELEMENTSTRESSESIN") && joined.ends_with("COORDINATESYSTEM") {
            self.table = Table::Pending(Kind::Stress);
        } else if joined == "GRIDPOINTFORCEBALANCE" {
            self.tables += 1;
            self.warn(format!("Skipped table: {spaced}"));
        } else if !joined.starts_with("OUTPUTFROM") {
            self.tables += 1;
            self.warn(format!("Unparsed table: {spaced}"));
        }
    }

    fn bad_row(&mut self) {
        *self.bad_rows.entry(self.table_name.clone()).or_default() += 1;
    }

    fn eigen_line(&mut self, line: &str, buckling: bool, subcase: Option<Id>) {
        if let Some(rest) = line.strip_prefix("(subcase") {
            if rest.contains("buckling") {
                let subcase = rest.split_whitespace().next().and_then(integer);
                self.table = Table::Eigen { buckling: true, subcase };
            }
            return;
        }
        let t: Vec<&str> = line.split_whitespace().collect();
        let (Some(mode), Some(_order)) = (t.first().and_then(|s| integer(s)), t.get(1).and_then(|s| integer(s))) else {
            return;
        };
        let Some(v) = numbers(&t[2..]).filter(|v| !v.is_empty()) else { return self.bad_row() };
        let at = |i: usize| v.get(i).copied();
        self.eigen.push(Eigenvalue {
            mode,
            eigenvalue: v[0],
            radians: at(1),
            cycles_hz: at(2),
            generalized_mass: at(3),
            generalized_stiffness: at(4),
            buckling,
            subcase,
        });
    }

    fn set(&mut self) -> &mut Set {
        let key = (self.subcase, self.vector);
        let i = match self.sets.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                self.sets.push((key, Set::default()));
                self.sets.len() - 1
            }
        };
        &mut self.sets[i].1
    }

    fn element(&mut self, name: &str, quantity: Quantity, id: Id, value: f64) {
        self.set().put(name, quantity, Location::Element, id, value);
    }

    fn nodal_line(&mut self, line: &str, spec: &'static Nodal) {
        let t: Vec<&str> = line.split_whitespace().collect();
        let (Some(node), Some(cs)) = (t.first().and_then(|s| integer(s)), t.get(1).and_then(|s| integer(s))) else {
            return;
        };
        let Some(v) = numbers(&t[2..]).filter(|v| v.len() == 6) else { return self.bad_row() };
        let mut parts = [[v[0], v[1], v[2]], [v[3], v[4], v[5]]];
        if cs != 0 {
            let at = self.positions.get(&node).copied();
            for part in &mut parts {
                let turned = self.frames.as_ref().zip(at).and_then(|(f, at)| f.vector_to_basic(cs, at, *part));
                match turned {
                    Some(basic) => *part = basic,
                    None => {
                        let why = if self.have_model { "the model cannot rotate them" } else { "no model was given" };
                        self.warn(format!(
                            "Nodal results of some grids are in their own output coordinate system, not basic: {why}"
                        ));
                    }
                }
            }
        }
        for (i, part) in parts.iter().enumerate() {
            let q = spec.quantities[i];
            let set = self.set();
            for (k, value) in part.iter().enumerate() {
                set.put(spec.names[3 * i + k], q, Location::Node, node, *value);
            }
            let total = part.iter().map(|x| x * x).sum::<f64>().sqrt();
            set.put(spec.totals[i], q, Location::Node, node, total);
        }
    }

    fn element_line(&mut self, line: &str, spec: &'static ElementTable) {
        // Column headings.
        if line.contains("von Mises") {
            self.has_von_mises = true;
        }
        if line.starts_with("GRD") {
            self.corner_rows += 1;
            self.second_line = None;
            return;
        }
        let t: Vec<&str> = line
            .split_whitespace()
            .filter(|w| !matches!(*w, "CENTER" | "Anywhere" | "in" | "elem") && !is_margin_word(w, spec.layout))
            .collect();
        match spec.layout {
            Layout::Packed(columns) => self.packed(&t, columns.len(), |r, id, v| {
                for ((name, q), value) in columns.iter().zip(v) {
                    r.element(name, *q, id, *value);
                }
            }),
            Layout::ShearStress => self.packed(&t, 3, |r, id, v| {
                for (name, value) in SHEAR_COLUMNS.iter().zip(v) {
                    r.element(name, Quantity::Stress, id, *value);
                }
                if let [x, y, xy] = *v {
                    r.element(SHEAR_VON_MISES, Quantity::Stress, id, plane_von_mises(x, y, xy));
                }
            }),
            Layout::BarStress => self.bar_stress(&t),
            Layout::ShellStress => self.shell_stress(line, &t),
            Layout::SolidStress => self.solid_stress(line, &t),
        }
    }

    /// Lines of `id v1..vn` groups. Lines not starting with an integer are headings.
    fn packed(&mut self, t: &[&str], n: usize, mut emit: impl FnMut(&mut Reader, Id, &[f64])) {
        if t.first().and_then(|s| integer(s)).is_none() {
            return;
        }
        if t.len() % (n + 1) != 0 {
            return self.bad_row();
        }
        for group in t.chunks(n + 1) {
            match (integer(group[0]), numbers(&group[1..])) {
                (Some(id), Some(v)) => emit(self, id, &v),
                _ => self.bad_row(),
            }
        }
    }

    fn bar_stress(&mut self, t: &[&str]) {
        if let (8, Some(id)) = (t.len(), t.first().and_then(|s| integer(s))) {
            let Some(v) = numbers(&t[1..]) else { return self.bad_row() };
            for (name, value) in BAR_POINTS[0].iter().zip(&v) {
                self.element(name, Quantity::Stress, id, *value);
            }
            self.element(n::BAR_AXIAL_STRESS, Quantity::Stress, id, v[4]);
            self.element(n::BAR_A_MAX_STRESS, Quantity::Stress, id, v[5]);
            self.element(n::BAR_A_MIN_STRESS, Quantity::Stress, id, v[6]);
            self.second_line = Some(id);
        } else if let (true, Some(id)) = (is_row(t), self.second_line) {
            self.second_line = None;
            let Some(v) = numbers(t).filter(|v| v.len() == 6) else { return self.bad_row() };
            for (name, value) in BAR_POINTS[1].iter().zip(&v) {
                self.element(name, Quantity::Stress, id, *value);
            }
            self.element(n::BAR_B_MAX_STRESS, Quantity::Stress, id, v[4]);
            self.element(n::BAR_B_MIN_STRESS, Quantity::Stress, id, v[5]);
        }
    }

    /// Columns after the fibre distance: X, Y, XY, angle, major, minor, von Mises.
    fn shell_stress(&mut self, line: &str, t: &[&str]) {
        let centre = line.contains("CENTER") || line.contains("Anywhere");
        let (id, values, face) = if centre {
            let Some(id) = t.first().and_then(|s| integer(s)) else { return };
            (id, &t[1..], "Bot")
        } else if let (true, Some(id)) = (is_row(t), self.second_line) {
            (id, t, "Top")
        } else {
            return;
        };
        self.second_line = None;
        let has_vm = self.has_von_mises;
        let Some(v) = values.get(..8).and_then(numbers) else { return self.bad_row() };
        let (x, y, xy) = (v[1], v[2], v[3]);
        let last = if has_vm { v[7] } else { plane_von_mises(x, y, xy) };
        let mut put = |what: &str, value: f64| self.element(&n::plate(face, what), Quantity::Stress, id, value);
        put(n::X_NORMAL_STRESS, x);
        put(n::Y_NORMAL_STRESS, y);
        put(n::XY_SHEAR_STRESS, xy);
        put(n::MAJOR_PRINCIPAL_STRESS, v[5]);
        put(n::MINOR_PRINCIPAL_STRESS, v[6]);
        put(n::VON_MISES_STRESS, last);
        if !has_vm {
            put("MaxShear Stress", v[7]);
        }
        if centre {
            self.second_line = Some(id);
        }
    }

    fn solid_stress(&mut self, line: &str, t: &[&str]) {
        if !line.contains("CENTER") {
            return;
        }
        let Some(id) = t.first().and_then(|s| integer(s)) else { return };
        let Some(v) = numbers(&t[1..]).filter(|v| v.len() >= 6) else { return self.bad_row() };
        let s = [v[0], v[1], v[2], v[3], v[4], v[5]];
        let what = [
            n::X_NORMAL_STRESS,
            n::Y_NORMAL_STRESS,
            n::Z_NORMAL_STRESS,
            n::XY_SHEAR_STRESS,
            n::YZ_SHEAR_STRESS,
            n::ZX_SHEAR_STRESS,
        ];
        for (name, value) in what.iter().zip(s) {
            self.element(&n::solid(name), Quantity::Stress, id, value);
        }
        let vm = match v.get(6) {
            Some(&printed) if self.has_von_mises => printed,
            _ => solid_von_mises(s),
        };
        self.element(&n::solid(n::VON_MISES_STRESS), Quantity::Stress, id, vm);
    }

    fn finish(mut self) -> (Results, Vec<String>) {
        if self.corner_rows > 0 {
            self.warn(format!(
                "{} corner / grid-point rows of element tables were not kept; element values are at the centre",
                self.corner_rows
            ));
        }
        for (table, count) in std::mem::take(&mut self.bad_rows) {
            self.warn(format!("{count} row(s) of table {table} could not be read"));
        }

        // Modes with an eigenvalue but no printed output still get a set.
        for e in &self.eigen {
            let subcase = e.subcase.or_else(|| self.sets.iter().find(|(k, _)| k.1 > 0).map(|(k, _)| k.0)).unwrap_or(1);
            if !self.sets.iter().any(|(k, _)| k.1 == e.mode && e.subcase.is_none_or(|s| s == k.0)) {
                self.sets.push(((subcase, e.mode), Set::default()));
            }
        }
        let mut sets = std::mem::take(&mut self.sets);
        sets.sort_by_key(|(k, _)| if k.1 == 0 { (false, 0, 0) } else { (true, k.0, k.1) });

        let mut out: Vec<ResultSet> = Vec::with_capacity(sets.len());
        for ((subcase, index), set) in sets {
            let (title, kind) = if index == 0 {
                let title = match self.labels.get(&subcase) {
                    Some(label) => format!("Subcase {subcase}: {label}"),
                    None => format!("Subcase {subcase}"),
                };
                (title, ResultKind::Static)
            } else {
                let row = self
                    .eigen
                    .iter()
                    .find(|e| e.mode == index && e.subcase == Some(subcase))
                    .or_else(|| self.eigen.iter().find(|e| e.mode == index && e.subcase.is_none()));
                match row {
                    Some(e) if e.buckling => (
                        format!("Buckling {index}, factor {}", significant(e.eigenvalue, 5)),
                        ResultKind::Buckling { index, factor: e.eigenvalue },
                    ),
                    Some(e) => {
                        let hz = e.cycles_hz.unwrap_or_else(|| e.eigenvalue.max(0.0).sqrt() / std::f64::consts::TAU);
                        (
                            format!("Mode {index}, {} Hz", significant(hz, 4)),
                            ResultKind::Mode { index, frequency_hz: hz, eigenvalue: e.eigenvalue },
                        )
                    }
                    None => {
                        self.warn(format!("No eigenvalue table entry for eigenvector {index}"));
                        (format!("Mode {index}"), ResultKind::Mode { index, frequency_hz: 0.0, eigenvalue: 0.0 })
                    }
                }
            };
            out.push(set.finish(title, subcase, kind));
        }
        (Results { sets: out }, self.warnings)
    }
}

/// A line of numbers, as opposed to a repeated column heading or page number.
fn is_row(t: &[&str]) -> bool {
    t.len() > 1 && t.first().and_then(|s| number(s)).is_some()
}

fn is_margin_word(word: &str, layout: Layout) -> bool {
    // Only rod and bar tables carry margins; shell rows use a similar short format elsewhere.
    matches!(layout, Layout::Packed(_) | Layout::BarStress) && is_margin(word)
}

/// `value` rounded to `digits` significant figures, without trailing zeros.
fn significant(value: f64, digits: i32) -> String {
    if value == 0.0 || !value.is_finite() {
        return value.to_string();
    }
    let decimals = (digits - 1 - value.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}
