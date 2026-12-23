//! Line scanner over the F06 text.

use crate::output::Set;
use crate::tables::{
    ElementTable, Kind, Layout, Nodal, BAR_POINTS, ELEMENT, NODAL, SHEAR_COLUMNS, SHEAR_VON_MISES,
};
use crate::{plane_von_mises, solid_von_mises, Error};
use sf_model::coords::Frames;
use sf_model::results::names as n;
use sf_model::{
    ForceSource, GridForce, Id, Location, Model, Quantity, ResultKind, ResultSet, Results, V3,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

/// How many line numbers a warning about unreadable rows lists.
const LINES_LISTED: usize = 10;

/// Turns bare carriage returns (classic Mac line endings) into line feeds.
fn normalize(text: &str) -> Cow<'_, str> {
    let lone = text
        .as_bytes()
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n'));
    if lone {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// At most `max` characters of a name taken from the file.
fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// A token that stands where a result value would, readable or not.
fn is_value_like(token: &str) -> bool {
    let t = token.trim_start_matches(['+', '-']);
    let lower = t.to_ascii_lowercase();
    token == "0.0"
        || matches!(lower.as_str(), "nan" | "inf" | "infinity")
        || (t.len() >= 4 && t.bytes().all(|b| b == b'*'))
        || (t.starts_with(|c: char| c.is_ascii_digit())
            && t.contains('.')
            && (t.contains("E+") || t.contains("E-")))
}

fn value_like(line: &str) -> usize {
    line.split_whitespace().filter(|t| is_value_like(t)).count()
}

/// Rows of one table that could not be read.
#[derive(Default)]
struct BadRows {
    count: usize,
    lines: Vec<usize>,
}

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
    let text = normalize(text);
    for line in text.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("Total mass =") {
            mass = number(v.trim());
        } else if let Some(v) = line.strip_prefix("C.G. location :") {
            let c: Vec<f64> = v.split_whitespace().filter_map(number).collect();
            if let (Some(mass), [x, y, z]) = (mass, c.as_slice()) {
                return Some(Weight {
                    mass,
                    cg: [*x, *y, *z],
                });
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
    if text.contains("MYSTRAN BEGIN") && !text.contains("MYSTRAN END") {
        reader.warn("The F06 file has no MYSTRAN END line; it may be incomplete".to_string());
    }
    if reader.tables == 0 {
        if !text.contains("MYSTRAN") {
            return Err(Error::NotF06);
        }
        reader.warn("No result tables were found in the F06 file".to_string());
    }
    Ok(reader.finish())
}

/// A finite number as Fortran prints it, including `1.0D+00` and `2.225074-308`.
/// `NaN`, `Infinity`, overflowing exponents and overflow stars are not numbers.
fn number(token: &str) -> Option<f64> {
    any_number(token).filter(|v| v.is_finite())
}

fn any_number(token: &str) -> Option<f64> {
    if let Ok(v) = token.parse() {
        return Some(v);
    }
    let t = token.replace(['D', 'd'], "E");
    if let Ok(v) = t.parse() {
        return Some(v);
    }
    let sign = t
        .char_indices()
        .skip(1)
        .find(|&(_, c)| c == '+' || c == '-')?
        .0;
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
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return None;
        };
        if !(c.is_ascii_uppercase() || (i > 0 && c.is_ascii_digit())) {
            return None;
        }
        letters += usize::from(c.is_ascii_uppercase());
        count += 1;
    }
    if count < 5 || letters < 4 {
        return None;
    }
    let words: Vec<String> = line
        .trim()
        .split("  ")
        .map(|w| w.split_whitespace().collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    Some((words.concat(), words.join(" ")))
}

#[derive(Clone, Copy)]
enum Table {
    None,
    Eigen {
        buckling: bool,
        subcase: Option<Id>,
    },
    Nodal(&'static Nodal),
    /// A table that is not read; its rows are expected and ignored.
    Skipped,
    /// The grid point force balance, one block per grid.
    Balance,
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
    set_index: HashMap<Key, usize>,
    labels: BTreeMap<Id, String>,
    eigen: Vec<Eigenvalue>,
    warnings: Vec<String>,
    warned: HashSet<String>,
    /// Number of the line being read, from 1.
    line_number: usize,
    /// An "OUTPUT FOR" line has been seen, so rows of numbers are results.
    seen_output: bool,
    /// The previous line was a corner row, whose second fibre line follows.
    after_corner: bool,
    /// Node order of the model's elements, to number corner values.
    element_nodes: HashMap<Id, Vec<Id>>,
    /// Element of the last centre row of a shell stress table and the corner
    /// rows read for it.
    centre: Option<(Id, usize)>,
    /// Corner whose second fibre line is expected.
    corner: Option<(Id, usize)>,
    /// Most columns of a centre row in the current shell or solid table, and
    /// the line of its first row.
    width: Option<(usize, usize)>,
    tables: usize,
    subcase: Id,
    vector: u32,
    /// Lines after "OUTPUT FOR ..." are titles until a heading appears.
    in_titles: bool,
    table: Table,
    /// Element id whose second line is expected.
    second_line: Option<Id>,
    /// Element of the last row of a ply table.
    ply_element: Option<Id>,
    has_von_mises: bool,
    corner_rows: usize,
    bad_rows: BTreeMap<String, BadRows>,
    table_name: String,
    /// Grid and coordinate system of the force balance block being read.
    balance_grid: Option<(Id, Id)>,
}

impl Reader {
    fn new(model: Option<&Model>) -> Reader {
        let mut warnings = Vec::new();
        let frames = model.map(|m| {
            let (frames, errors) = Frames::new(m);
            if !errors.is_empty() {
                warnings.push(format!(
                    "{} coordinate system(s) of the model cannot be resolved",
                    errors.len()
                ));
            }
            frames
        });
        Reader {
            frames,
            positions: model.map(Model::node_positions).unwrap_or_default(),
            have_model: model.is_some(),
            sets: Vec::new(),
            set_index: HashMap::new(),
            warned: HashSet::new(),
            line_number: 0,
            seen_output: false,
            after_corner: false,
            element_nodes: model
                .map(|m| {
                    m.elements
                        .values()
                        .map(|e| (e.id, e.nodes.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            centre: None,
            corner: None,
            width: None,
            labels: BTreeMap::new(),
            eigen: Vec::new(),
            warnings,
            tables: 0,
            subcase: 1,
            vector: 0,
            in_titles: false,
            table: Table::None,
            second_line: None,
            ply_element: None,
            has_von_mises: true,
            corner_rows: 0,
            bad_rows: BTreeMap::new(),
            table_name: String::new(),
            balance_grid: None,
        }
    }

    fn warn(&mut self, message: String) {
        if self.warned.insert(message.clone()) {
            self.warnings.push(message);
        }
    }

    fn end_table(&mut self) {
        self.table = Table::None;
        self.second_line = None;
    }

    fn run(&mut self, text: &str) {
        for (i, line) in normalize(text).lines().enumerate() {
            self.line_number = i + 1;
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
            match integer(rest.trim()) {
                Some(subcase) => self.subcase = subcase,
                None => self.warn(format!(
                    "line {}: unreadable subcase number; its results are filed under subcase {}",
                    self.line_number, self.subcase
                )),
            }
            self.vector = 0;
            self.in_titles = true;
            self.seen_output = true;
            return;
        }
        if let Some(rest) = trimmed.strip_prefix("OUTPUT FOR EIGENVECTOR") {
            match integer(rest.trim()) {
                Some(vector) => {
                    self.vector = vector;
                    self.in_titles = true;
                }
                None => {
                    self.warn(format!(
                        "line {}: unreadable eigenvector number; the tables that follow were not read",
                        self.line_number
                    ));
                    self.end_table();
                    self.table = Table::Skipped;
                    self.in_titles = false;
                }
            }
            self.seen_output = true;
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
        if matches!(self.table, Table::Pending(_)) && trimmed.starts_with("F O R   E L E M E N T") {
            self.warn(format!(
                "line {}: unreadable element type heading; its table was not read",
                self.line_number
            ));
            self.table = Table::Skipped;
            return;
        }
        if trimmed.contains("E I G E N V A L U E   A N A L Y S I S") {
            self.in_titles = false;
            return;
        }
        if self.in_titles {
            // A row of results here means the table heading was not recognised.
            if value_like(trimmed) >= 3 {
                self.orphan_row();
                return;
            }
            // The last title line is the LABEL, else SUBTITLE, else TITLE.
            self.labels.insert(self.subcase, trimmed.to_string());
            return;
        }
        let consumed = match self.table {
            Table::Skipped => true,
            Table::Balance => self.balance_line(trimmed),
            Table::None | Table::Pending(_) => {
                if self.seen_output && value_like(trimmed) >= 3 && !is_summary(trimmed) {
                    self.orphan_row();
                }
                true
            }
            // A ply table rules off its column headings and a note before the first row.
            _ if trimmed.starts_with("---")
                && matches!(self.table, Table::Element(t) if matches!(t.layout, Layout::Ply))
                && self.ply_element.is_none() =>
            {
                true
            }
            _ if trimmed.starts_with("---") => {
                self.end_table();
                true
            }
            Table::Eigen { buckling, subcase } => self.eigen_line(trimmed, buckling, subcase),
            Table::Nodal(spec) => self.nodal_line(trimmed, spec),
            Table::Element(spec) => self.element_line(trimmed, spec),
        };
        if !consumed && value_like(trimmed) > 0 && !is_summary(trimmed) {
            self.second_line = None;
            self.bad_row();
        }
    }

    fn orphan_row(&mut self) {
        self.table_name = "(rows outside any recognised table)".to_string();
        self.bad_row();
    }

    fn heading(&mut self, joined: &str, spaced: &str) {
        if let Some(kind) = joined.strip_prefix("FORELEMENTTYPE") {
            let Table::Pending(k) = self.table else {
                return;
            };
            match ELEMENT
                .iter()
                .find(|t| t.kind == k && t.types.contains(&kind))
            {
                Some(spec) => {
                    self.table = Table::Element(spec);
                    self.second_line = None;
                    self.width = None;
                    self.has_von_mises = false;
                    self.ply_element = None;
                    self.centre = None;
                    self.corner = None;
                    self.tables += 1;
                }
                None => {
                    let what = match k {
                        Kind::Force => "forces",
                        Kind::Stress => "stresses",
                        Kind::PlyStress => "ply stresses",
                        Kind::PlyStrain => "ply strains",
                    };
                    let message = format!(
                        "Unparsed table: element {what} for element type {}",
                        clip(kind, 80)
                    );
                    if self.warned.insert(message.clone()) {
                        self.warnings
                            .push(format!("{message} (first at line {})", self.line_number));
                    }
                    self.end_table();
                    self.table = Table::Skipped;
                }
            }
            return;
        }
        self.end_table();
        self.table_name = clip(spaced, 80);
        if let Some(spec) = NODAL.iter().find(|t| t.title == joined) {
            self.table = Table::Nodal(spec);
            self.tables += 1;
        } else if joined == "REALEIGENVALUES" {
            self.table = Table::Eigen {
                buckling: false,
                subcase: None,
            };
            self.tables += 1;
        } else if joined == "STRESSESINLAYEREDCOMPOSITEELEMENTS" {
            self.table = Table::Pending(Kind::PlyStress);
        } else if joined == "STRAINSINLAYEREDCOMPOSITEELEMENTS" {
            self.table = Table::Pending(Kind::PlyStrain);
        } else if joined == "ELEMENTENGINEERINGFORCES" {
            self.table = Table::Pending(Kind::Force);
        } else if joined.starts_with("ELEMENTSTRESSESIN") && joined.ends_with("COORDINATESYSTEM") {
            self.table = Table::Pending(Kind::Stress);
        } else if joined == "GRIDPOINTFORCEBALANCE" {
            self.tables += 1;
            self.table = Table::Balance;
            self.balance_grid = None;
        } else if !joined.starts_with("OUTPUTFROM") {
            self.tables += 1;
            self.table = Table::Skipped;
            self.warn(format!("Unparsed table: {}", clip(spaced, 80)));
        }
    }

    fn bad_row(&mut self) {
        let rows = self.bad_rows.entry(self.table_name.clone()).or_default();
        rows.count += 1;
        if rows.lines.len() < LINES_LISTED {
            rows.lines.push(self.line_number);
        }
    }

    /// The `*_line` methods return false for a line they made nothing of.
    fn eigen_line(&mut self, line: &str, buckling: bool, subcase: Option<Id>) -> bool {
        if let Some(rest) = line.strip_prefix("(subcase") {
            if rest.contains("buckling") {
                let subcase = rest.split_whitespace().next().and_then(integer);
                if subcase.is_none() {
                    self.warn(format!(
                        "line {}: unreadable subcase number of a buckling table",
                        self.line_number
                    ));
                }
                self.table = Table::Eigen {
                    buckling: true,
                    subcase,
                };
            }
            return true;
        }
        let t: Vec<&str> = line.split_whitespace().collect();
        let (Some(mode), Some(_order)) = (
            t.first().and_then(|s| integer(s)),
            t.get(1).and_then(|s| integer(s)),
        ) else {
            return false;
        };
        let Some(v) = t.get(2..).and_then(numbers) else {
            self.bad_row();
            return true;
        };
        let at = |i: usize| v.get(i).copied();
        let Some(eigenvalue) = at(0) else {
            self.bad_row();
            return true;
        };
        // A mode row has five values; fewer means the row is cut or damaged.
        if !buckling && v.len() < 5 {
            self.bad_row();
        }
        self.eigen.push(Eigenvalue {
            mode,
            eigenvalue,
            radians: at(1),
            cycles_hz: at(2),
            generalized_mass: at(3),
            generalized_stiffness: at(4),
            buckling,
            subcase,
        });
        true
    }

    /// Adds a value to the current set, refusing one that overflowed.
    fn put(&mut self, name: &str, quantity: Quantity, location: Location, id: Id, value: f64) {
        if !value.is_finite() {
            return self.bad_row();
        }
        self.set().put(name, quantity, location, id, value);
    }

    /// The set the current subcase and mode are filed under.
    fn set(&mut self) -> &mut Set {
        let key = (self.subcase, self.vector);
        let sets = &mut self.sets;
        let i = *self.set_index.entry(key).or_insert_with(|| {
            sets.push((key, Set::default()));
            sets.len() - 1
        });
        // The index points into the list just pushed to or already holding it.
        &mut self.sets[i].1
    }

    fn element(&mut self, name: &str, quantity: Quantity, id: Id, value: f64) {
        self.put(name, quantity, Location::Element, id, value);
    }

    fn nodal_line(&mut self, line: &str, spec: &'static Nodal) -> bool {
        let t: Vec<&str> = line.split_whitespace().collect();
        let (Some(node), Some(cs)) = (
            t.first().and_then(|s| integer(s)),
            t.get(1).and_then(|s| integer(s)),
        ) else {
            return false;
        };
        let Some(&[a, b, c, d, e, f]) = t.get(2..).and_then(numbers).as_deref() else {
            self.bad_row();
            return true;
        };
        let mut parts = [[a, b, c], [d, e, f]];
        if cs != 0 {
            let at = self.positions.get(&node).copied();
            for part in &mut parts {
                let turned = self
                    .frames
                    .as_ref()
                    .zip(at)
                    .and_then(|(f, at)| f.vector_to_basic(cs, at, *part));
                match turned {
                    Some(basic) => *part = basic,
                    None => {
                        let why = if self.have_model {
                            "the model cannot rotate them"
                        } else {
                            "no model was given"
                        };
                        self.warn(format!(
                            "Nodal results of some grids are in their own output coordinate system, not basic: {why}"
                        ));
                    }
                }
            }
        }
        for (i, part) in parts.iter().enumerate() {
            let q = spec.quantities[i];
            for (name, value) in spec.names.iter().skip(3 * i).zip(part) {
                self.put(name, q, Location::Node, node, *value);
            }
            let total = part.iter().map(|x| x * x).sum::<f64>().sqrt();
            self.put(spec.totals[i], q, Location::Node, node, total);
        }
        true
    }

    /// One line of the grid point force balance: a block heading, a row or one
    /// of the ruled lines and totals between them.
    fn balance_line(&mut self, line: &str) -> bool {
        let t: Vec<&str> = line.split_whitespace().collect();
        if line.starts_with("FORCE BALANCE FOR GRID POINT") {
            let grid = t.get(5).and_then(|s| integer(s));
            let cs = t.last().and_then(|s| integer(s)).unwrap_or(0);
            self.balance_grid = grid.map(|g| (g, cs));
            if grid.is_none() {
                self.bad_row();
            }
            return true;
        }
        if ["---", "TOTALS", "(", "T1", "AUTOSPC"]
            .iter()
            .any(|p| line.starts_with(p))
        {
            return true;
        }
        let Some(start) = t.len().checked_sub(6).filter(|&n| n > 0) else {
            return false;
        };
        let Some(&[a, b, c, d, e, f]) = t.get(start..).and_then(numbers).as_deref() else {
            return false;
        };
        let Some((node, cs)) = self.balance_grid else {
            return false;
        };
        let label = t.get(..start).unwrap_or_default();
        // Only the labels MYSTRAN prints: a damaged one is a bad row, not a
        // force from somewhere unknown.
        let source = match label {
            ["APPLIED", "FORCE"] => ForceSource::Applied,
            ["SPC", "FORCE"] => ForceSource::Constraint,
            ["MPC", "FORCE"] => ForceSource::Multipoint,
            [_, "ELEM", id] => match integer(id) {
                Some(id) => ForceSource::Element(id),
                None => return false,
            },
            _ => return false,
        };
        let mut parts = [[a, b, c], [d, e, f]];
        if cs != 0 {
            let at = self.positions.get(&node).copied();
            for part in &mut parts {
                let turned = self
                    .frames
                    .as_ref()
                    .zip(at)
                    .and_then(|(f, at)| f.vector_to_basic(cs, at, *part));
                match turned {
                    Some(basic) => *part = basic,
                    None => self.warn(
                        "Grid point forces of some grids are in their own output coordinate system, not basic"
                            .to_string(),
                    ),
                }
            }
        }
        if parts.iter().flatten().any(|v| !v.is_finite()) {
            self.bad_row();
            return true;
        }
        let row = GridForce {
            node,
            source,
            force: parts[0],
            moment: parts[1],
        };
        self.set().put_force(row);
        true
    }

    fn element_line(&mut self, line: &str, spec: &'static ElementTable) -> bool {
        // Column headings.
        if line.contains("von Mises") {
            self.has_von_mises = true;
        }
        if line.starts_with("GRD") {
            self.second_line = None;
            self.after_corner = true;
            self.corner = None;
            let t: Vec<&str> = line.split_whitespace().collect();
            if !matches!(spec.layout, Layout::ShellStress) || !self.shell_corner(&t) {
                self.corner_rows += 1;
            }
            return true;
        }
        let after_corner = std::mem::take(&mut self.after_corner);
        let t: Vec<&str> = line
            .split_whitespace()
            .filter(|w| {
                !matches!(*w, "CENTER" | "Anywhere" | "in" | "elem")
                    && !is_margin_word(w, spec.layout)
            })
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
                    r.element(
                        SHEAR_VON_MISES,
                        Quantity::Stress,
                        id,
                        plane_von_mises(x, y, xy),
                    );
                }
            }),
            Layout::BarStress => self.bar_stress(&t),
            Layout::ShellStress => {
                let consumed = self.shell_stress(line, &t);
                if let (false, true, Some((id, k))) =
                    (consumed, after_corner && is_row(&t), self.corner)
                {
                    self.corner = None;
                    self.corner_values("Top", id, k, &t);
                }
                consumed || (after_corner && is_row(&t))
            }
            Layout::SolidStress => self.solid_stress(line, &t),
            Layout::Ply => self.ply_row(&t, spec.kind),
        }
    }

    /// Lines of `id v1..vn` groups. Lines not starting with an integer are headings.
    fn packed(
        &mut self,
        t: &[&str],
        n: usize,
        mut emit: impl FnMut(&mut Reader, Id, &[f64]),
    ) -> bool {
        if t.first().and_then(|s| integer(s)).is_none() {
            return false;
        }
        if !t.len().is_multiple_of(n + 1) {
            self.bad_row();
            return true;
        }
        for group in t.chunks(n + 1) {
            let id = group.first().and_then(|s| integer(s));
            match (id, group.get(1..).and_then(numbers)) {
                (Some(id), Some(v)) => emit(self, id, &v),
                _ => self.bad_row(),
            }
        }
        true
    }

    fn bar_stress(&mut self, t: &[&str]) -> bool {
        if let (8, Some(id)) = (t.len(), t.first().and_then(|s| integer(s))) {
            let Some(v) = t.get(1..).and_then(numbers) else {
                self.second_line = None;
                self.bad_row();
                return true;
            };
            let &[_, _, _, _, axial, max, min] = v.as_slice() else {
                return false;
            };
            for (name, value) in BAR_POINTS[0].iter().zip(&v) {
                self.element(name, Quantity::Stress, id, *value);
            }
            self.element(n::BAR_AXIAL_STRESS, Quantity::Stress, id, axial);
            self.element(n::BAR_A_MAX_STRESS, Quantity::Stress, id, max);
            self.element(n::BAR_A_MIN_STRESS, Quantity::Stress, id, min);
            self.second_line = Some(id);
        } else if let (true, Some(id)) = (is_row(t), self.second_line) {
            self.second_line = None;
            let v = numbers(t);
            let Some(&[c, d, e, f, max, min]) = v.as_deref() else {
                self.bad_row();
                return true;
            };
            for (name, value) in BAR_POINTS[1].iter().zip([c, d, e, f]) {
                self.element(name, Quantity::Stress, id, value);
            }
            self.element(n::BAR_B_MAX_STRESS, Quantity::Stress, id, max);
            self.element(n::BAR_B_MIN_STRESS, Quantity::Stress, id, min);
        } else {
            return false;
        }
        true
    }

    /// `[element] ply n1 n2 s12 s13 s23 angle major minor von-Mises [...]`: the
    /// element number is printed on its first ply only. The angle and the
    /// principal values are not kept.
    fn ply_row(&mut self, t: &[&str], kind: Kind) -> bool {
        let first = t.first().and_then(|s| integer(s));
        let second = t.get(1).and_then(|s| integer(s));
        let (id, ply, rest) = match (first, second) {
            (Some(id), Some(ply)) => (Some(id), ply, t.get(2..)),
            (Some(ply), None) => (self.ply_element, ply, t.get(1..)),
            _ => return false,
        };
        let rest = rest.unwrap_or_default();
        // A row of the page heading is text; a damaged data row is not.
        if rest.first().is_none_or(|s| number(s).is_none()) {
            return false;
        }
        let Some(id) = id else {
            self.bad_row();
            return true;
        };
        self.ply_element = Some(id);
        let values = rest.get(..9).and_then(numbers);
        let Some(&[a, b, c, d, e, _, _, _, vm]) = values.as_deref() else {
            self.bad_row();
            return true;
        };
        let (what, quantity) = if kind == Kind::PlyStrain {
            (&n::PLY_STRAINS, Quantity::Strain)
        } else {
            (&n::PLY_STRESSES, Quantity::Stress)
        };
        for (name, value) in what.iter().zip([a, b, c, d, e, vm]) {
            self.element(&n::ply(ply, name), quantity, id, value);
        }
        true
    }

    /// True if a row has fewer columns than the first row of its table.
    fn short_row(&mut self, columns: usize) -> bool {
        let (most, first) = *self.width.get_or_insert((columns, self.line_number));
        if columns > most {
            // The first row was the short one, and has been read already.
            self.warn(format!(
                "line {first}: fewer columns than the other rows of the table; check its values"
            ));
            self.width = Some((columns, first));
        }
        columns < most
    }

    /// Columns after the fibre distance: X, Y, XY, angle, major, minor, von Mises.
    /// `GRD gid fibre x y xy angle major minor von-Mises ...`: the -Z fibre of a
    /// corner. Returns false when the row cannot be placed.
    fn shell_corner(&mut self, t: &[&str]) -> bool {
        let Some((element, seen)) = self.centre else {
            return false;
        };
        let Some(node) = t.get(1).and_then(|s| integer(s)) else {
            return false;
        };
        let corner = match self.element_nodes.get(&element) {
            Some(nodes) => match nodes.iter().position(|&n| n == node) {
                Some(i) => i + 1,
                None => return false,
            },
            None => seen + 1,
        };
        self.centre = Some((element, seen + 1));
        if !self.corner_values("Bot", element, corner, t.get(2..).unwrap_or_default()) {
            return false;
        }
        self.corner = Some((element, corner));
        true
    }

    /// One fibre of one corner: `fibre x y xy angle major minor last ...`.
    fn corner_values(&mut self, face: &str, id: Id, corner: usize, t: &[&str]) -> bool {
        let v = t.get(..8).and_then(numbers);
        let Some(&[_, x, y, xy, _, major, minor, eighth]) = v.as_deref() else {
            return false;
        };
        let last = if self.has_von_mises {
            eighth
        } else {
            plane_von_mises(x, y, xy)
        };
        for (what, value) in [
            (n::X_NORMAL_STRESS, x),
            (n::Y_NORMAL_STRESS, y),
            (n::XY_SHEAR_STRESS, xy),
            (n::MAJOR_PRINCIPAL_STRESS, major),
            (n::MINOR_PRINCIPAL_STRESS, minor),
            (n::VON_MISES_STRESS, last),
        ] {
            let name = n::corner(&n::plate(face, what), corner);
            self.element(&name, Quantity::Stress, id, value);
        }
        true
    }

    fn shell_stress(&mut self, line: &str, t: &[&str]) -> bool {
        let centre = line.contains("CENTER") || line.contains("Anywhere");
        let (id, values, face) = if centre {
            let Some((id, rest)) = t
                .split_first()
                .and_then(|(s, rest)| Some((integer(s)?, rest)))
            else {
                return false;
            };
            (id, rest, "Bot")
        } else if let (true, Some(id)) = (is_row(t), self.second_line) {
            (id, t, "Top")
        } else {
            return false;
        };
        self.second_line = None;
        let has_vm = self.has_von_mises;
        // The angle is printed without an exponent and the other seven with one,
        // so a lost column shows up even though more columns follow.
        let shifted = values.iter().take(8).enumerate().any(|(i, t)| {
            if i == 4 {
                t.contains('E')
            } else {
                *t != "0.0"
                    && number(t).is_some()
                    && !t.contains(['E', 'D', '+'])
                    && !t.get(1..).is_some_and(|r| r.contains('-'))
            }
        });
        if shifted || (centre && self.short_row(values.len())) {
            self.bad_row();
            return true;
        }
        let v = values.get(..8).and_then(numbers);
        let Some(&[_, x, y, xy, _, major, minor, eighth]) = v.as_deref() else {
            self.bad_row();
            return true;
        };
        let last = if has_vm {
            eighth
        } else {
            plane_von_mises(x, y, xy)
        };
        let mut put = |what: &str, value: f64| {
            self.element(&n::plate(face, what), Quantity::Stress, id, value)
        };
        put(n::X_NORMAL_STRESS, x);
        put(n::Y_NORMAL_STRESS, y);
        put(n::XY_SHEAR_STRESS, xy);
        put(n::MAJOR_PRINCIPAL_STRESS, major);
        put(n::MINOR_PRINCIPAL_STRESS, minor);
        put(n::VON_MISES_STRESS, last);
        if !has_vm {
            put("MaxShear Stress", eighth);
        }
        if centre {
            self.centre = Some((id, 0));
            self.second_line = Some(id);
        }
        true
    }

    fn solid_stress(&mut self, line: &str, t: &[&str]) -> bool {
        if !line.contains("CENTER") {
            return false;
        }
        let Some(id) = t.first().and_then(|s| integer(s)) else {
            return false;
        };
        let v = t.get(1..).and_then(numbers).unwrap_or_default();
        if self.has_von_mises && v.len() < 7 || self.short_row(v.len()) {
            self.bad_row();
            return true;
        }
        let Some(&s) = v.first_chunk::<6>() else {
            self.bad_row();
            return true;
        };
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
        true
    }

    fn finish(mut self) -> (Results, Vec<String>) {
        if self.corner_rows > 0 {
            self.warn(format!(
                "{} corner / grid-point rows of element force and solid stress tables were not kept; those values are at the centre (shell stress corners are kept)",
                self.corner_rows
            ));
        }
        for (table, rows) in std::mem::take(&mut self.bad_rows) {
            let lines: Vec<String> = rows.lines.iter().map(usize::to_string).collect();
            let more = if rows.count > rows.lines.len() {
                ", ..."
            } else {
                ""
            };
            self.warn(format!(
                "{} row(s) of table {table} could not be read (line {}{more})",
                rows.count,
                lines.join(", ")
            ));
        }

        // Modes with an eigenvalue but no printed output still get a set.
        let mut first_shape = self.sets.iter().find(|(k, _)| k.1 > 0).map(|(k, _)| k.0);
        let mut keys: HashSet<Key> = self.sets.iter().map(|(k, _)| *k).collect();
        let mut modes: HashSet<u32> = keys.iter().map(|k| k.1).collect();
        for e in &self.eigen {
            let subcase = e.subcase.or(first_shape).unwrap_or(1);
            let present = match e.subcase {
                Some(s) => keys.contains(&(s, e.mode)),
                None => modes.contains(&e.mode),
            };
            if !present {
                self.sets.push(((subcase, e.mode), Set::default()));
                keys.insert((subcase, e.mode));
                modes.insert(e.mode);
                if e.mode > 0 {
                    first_shape.get_or_insert(subcase);
                }
            }
        }
        // The first row of each mode and subcase.
        let mut rows: HashMap<(u32, Option<Id>), usize> = HashMap::new();
        for (i, e) in self.eigen.iter().enumerate() {
            rows.entry((e.mode, e.subcase)).or_insert(i);
        }
        let mut sets = std::mem::take(&mut self.sets);
        sets.sort_by_key(|(k, _)| {
            if k.1 == 0 {
                (false, 0, 0)
            } else {
                (true, k.0, k.1)
            }
        });

        let mut out: Vec<ResultSet> = Vec::with_capacity(sets.len());
        for ((subcase, index), set) in sets {
            let (title, kind) = if index == 0 {
                let title = match self.labels.get(&subcase) {
                    Some(label) => format!("Subcase {subcase}: {label}"),
                    None => format!("Subcase {subcase}"),
                };
                (title, ResultKind::Static)
            } else {
                let row = rows
                    .get(&(index, Some(subcase)))
                    .or_else(|| rows.get(&(index, None)))
                    .and_then(|&i| self.eigen.get(i));
                match row {
                    Some(e) if e.buckling => (
                        format!("Buckling {index}, factor {}", significant(e.eigenvalue, 5)),
                        ResultKind::Buckling {
                            index,
                            factor: e.eigenvalue,
                        },
                    ),
                    Some(e) => {
                        let hz = e.cycles_hz.unwrap_or_else(|| {
                            e.eigenvalue.max(0.0).sqrt() / std::f64::consts::TAU
                        });
                        (
                            format!("Mode {index}, {} Hz", significant(hz, 4)),
                            ResultKind::Mode {
                                index,
                                frequency_hz: hz,
                                eigenvalue: e.eigenvalue,
                            },
                        )
                    }
                    None => {
                        self.warn(format!("No eigenvalue table entry for eigenvector {index}"));
                        (
                            format!("Mode {index}"),
                            ResultKind::Mode {
                                index,
                                frequency_hz: 0.0,
                                eigenvalue: 0.0,
                            },
                        )
                    }
                }
            };
            out.push(set.finish(title, subcase, kind));
        }
        (Results { sets: out }, self.warnings)
    }
}

/// The extreme-value lines MYSTRAN prints under a table.
fn is_summary(line: &str) -> bool {
    ["MAX", "MIN", "ABS", "*"]
        .iter()
        .any(|p| line.starts_with(p) && !line.starts_with("****"))
        || line.contains("TOTALS:")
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
