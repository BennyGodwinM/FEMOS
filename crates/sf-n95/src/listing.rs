//! The printed listing of NASTRAN-95 to results. Layouts are those of the
//! demonstration listings NASA ships (`demoout/*.out`).
//!
//! Every page repeats its headings, so a table's state ends at the page break.
//! Lines may start with a Fortran carriage control character (`0`, `1`, `+`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use sf_model::coords::Frames;
use sf_model::results::names::{self, self as n};
use sf_model::{Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet, Results, V3};

use crate::Error;

/// Most distinct warnings reported.
const MAX_WARNINGS: usize = 60;
/// How closely the six-digit eigenvalue of a page header matches the table.
const SAME_ROOT: f64 = 2e-5;

/// One row of the real eigenvalue table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eigenvalue {
    pub mode: u32,
    pub order: u32,
    pub eigenvalue: f64,
    pub radians: f64,
    pub cycles_hz: f64,
    pub generalized_mass: f64,
    pub generalized_stiffness: f64,
}

/// The rows of the eigenvalue table(s) of a listing.
pub fn eigenvalues(text: &str) -> Vec<Eigenvalue> {
    let mut reader = Reader::new(None);
    reader.read(text);
    reader.roots
}

/// Reads the displacements, loads, constraint forces, eigenvalues and element
/// stresses and forces of a listing. With a model, nodal results in output
/// coordinate systems are turned to the basic system.
pub fn read_listing(text: &str, model: Option<&Model>) -> Result<(Results, Vec<String>), Error> {
    read_listing_of(text, model, None)
}

/// [`read_listing`] for a listing of the deck `deck`: the `$FEMOS` comments of
/// a heat transfer deck say which points and surface elements were added to the
/// model and by how much its temperature scale was shifted.
pub fn read_listing_of(
    text: &str,
    model: Option<&Model>,
    deck: Option<&str>,
) -> Result<(Results, Vec<String>), Error> {
    let mut reader = Reader::new(model);
    if let Some(deck) = deck {
        reader.notes = DeckNotes::read(deck);
    }
    reader.read(text);
    if !reader.recognised && !text.contains("NASTRAN") {
        return Err(Error::NotListing);
    }
    Ok(reader.finish())
}

/// A finite Fortran number: `1.5E+02`, `-0.5`, or `1.5-105` without the E.
fn number(word: &str) -> Option<f64> {
    let parsed = word.parse::<f64>().ok().or_else(|| {
        let (at, _) = word
            .char_indices()
            .skip(1)
            .find(|(_, c)| matches!(c, '+' | '-'))?;
        let (mantissa, exponent) = word.split_at(at);
        if !mantissa.contains('.') || mantissa.ends_with(['E', 'D', 'e']) {
            return None;
        }
        format!("{mantissa}e{exponent}").parse().ok()
    });
    parsed.filter(|v| v.is_finite())
}

fn integer(word: &str) -> Option<Id> {
    word.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| word.parse().ok())
        .flatten()
}

fn all_digits(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())
}

/// A margin of safety, printed with one decimal: `-1.7E-02`.
fn is_margin(word: &str) -> bool {
    let w = word.strip_prefix('-').unwrap_or(word).as_bytes();
    matches!(w, [a, b'.', b, b'E', b'+' | b'-', c, d]
        if [a, b, c, d].iter().all(|x| x.is_ascii_digit()))
}

/// What a deck's `$FEMOS` comments record.
#[derive(Default)]
struct DeckNotes {
    /// Added to every temperature.
    shift: f64,
    /// Points that are not in the model.
    added: BTreeSet<Id>,
    /// Boundary surface element to the element it lies on.
    surfaces: BTreeMap<Id, Id>,
}

impl DeckNotes {
    fn read(deck: &str) -> DeckNotes {
        let mut out = DeckNotes::default();
        for line in deck.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["$FEMOS", "HEAT", "SHIFT", v] => out.shift = number(v).unwrap_or(0.0),
                ["$FEMOS", "AUX", id] => out.added.extend(integer(id)),
                ["$FEMOS", "SURFACE", surface, element] => {
                    out.surfaces.extend(integer(surface).zip(integer(element)));
                }
                _ => {}
            }
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Nodal {
    Displacement,
    Load,
    Constraint,
}

/// Name of the heat applied at a point.
const APPLIED_HEAT: &str = "Applied Heat Flow";

type NodalNames = ([&'static str; 6], [&'static str; 2], [Quantity; 2]);

/// Component, total and quantity names of a grid point table.
fn nodal_names(kind: Nodal) -> NodalNames {
    match kind {
        Nodal::Displacement => (
            [n::T1, n::T2, n::T3, n::R1, n::R2, n::R3],
            [n::T_TOTAL, n::R_TOTAL],
            [Quantity::Displacement, Quantity::Rotation],
        ),
        Nodal::Load => (
            [
                "T1 Applied Force",
                "T2 Applied Force",
                "T3 Applied Force",
                "R1 Applied Moment",
                "R2 Applied Moment",
                "R3 Applied Moment",
            ],
            ["Total Applied Force", "Total Applied Moment"],
            [Quantity::AppliedForce, Quantity::AppliedMoment],
        ),
        Nodal::Constraint => (
            [n::CF1, n::CF2, n::CF3, n::CM1, n::CM2, n::CM3],
            [n::CF_TOTAL, n::CM_TOTAL],
            [Quantity::ConstraintForce, Quantity::ConstraintMoment],
        ),
    }
}

/// Columns of an element table that prints `id v1 .. vn` groups.
type Columns = &'static [(&'static str, Quantity)];

#[derive(Clone, Copy, PartialEq)]
enum Table {
    Nothing,
    Nodal(Nodal),
    Temperature,
    /// Temperature gradients and heat fluxes.
    Flux,
    /// Heat into boundary surface elements.
    Surface,
    Roots,
    Packed(Columns),
    BarStress,
    RodStress,
    /// Two fibre lines per element.
    ShellStress,
    /// Plate or triangle forces: 8 columns, or 5 without membrane forces.
    ShellForce,
    /// `id NX NY SXY angle major minor max-shear`.
    Membrane,
    /// `id max average margin`, two to a line.
    Shear,
    /// One row per element of CHEXAi, CTETRA, CWEDGE.
    Solid,
    /// Three rows per grid point of CIHEXi; point 0 is the centre.
    IsoSolid,
}

use Quantity::{Force, Moment, Stress};

const BAR_FORCES: Columns = &[
    (n::BAR_A_MOMENT_1, Moment),
    (n::BAR_A_MOMENT_2, Moment),
    (n::BAR_B_MOMENT_1, Moment),
    (n::BAR_B_MOMENT_2, Moment),
    (n::BAR_SHEAR_1, Force),
    (n::BAR_SHEAR_2, Force),
    (n::BAR_AXIAL_FORCE, Force),
    (n::BAR_TORQUE, Moment),
];
const ROD_FORCES: Columns = &[(n::ROD_AXIAL_FORCE, Force), (n::ROD_TORQUE, Moment)];
const SPRING_FORCES: Columns = &[(n::SPRING_FORCE, Force)];
const SPRING_STRESSES: Columns = &[("Spring Stress", Stress)];

const SHELL_FORCES: [(&str, Quantity); 8] = [
    ("Plate X Membrane Force", Force),
    ("Plate Y Membrane Force", Force),
    ("Plate XY Membrane Force", Force),
    ("Plate X Moment", Moment),
    ("Plate Y Moment", Moment),
    ("Plate XY Moment", Moment),
    ("Plate XZ Shear Force", Force),
    ("Plate YZ Shear Force", Force),
];

/// The table a spaced heading announces. `None` when it is not a heading.
fn heading(compact: &str) -> Option<Result<Table, ()>> {
    let nodal = |t| Some(Ok(Table::Nodal(t)));
    // Complex tables of a frequency response have the same columns.
    let compact = compact
        .strip_prefix("COMPLEX")
        .filter(|c| {
            ["DISPLACEMENTVECTOR", "LOADVECTOR", "FORCESOFSINGLE-POINT"]
                .iter()
                .any(|t| c.starts_with(t))
        })
        .unwrap_or(compact);
    if compact.starts_with("DISPLACEMENTVECTOR") || compact.starts_with("REALEIGENVECTORNO.") {
        return nodal(Nodal::Displacement);
    }
    if compact.starts_with("LOADVECTOR") {
        return nodal(Nodal::Load);
    }
    if compact.starts_with("FORCESOFSINGLE-POINTCONSTRAINT") {
        return nodal(Nodal::Constraint);
    }
    if compact.starts_with("REALEIGENVALUES") {
        return Some(Ok(Table::Roots));
    }
    if compact.starts_with("TEMPERATUREVECTOR") {
        return Some(Ok(Table::Temperature));
    }
    if compact.starts_with("FINITEELEMENTTEMPERATUREGRADIENTS") {
        return Some(Ok(Table::Flux));
    }
    if compact.starts_with("HEATFLOWINTOHBDYELEMENTS") {
        return Some(Ok(Table::Surface));
    }
    let stress = compact.starts_with("STRESSES");
    let force = compact.starts_with("FORCES") || compact.starts_with("FORCE");
    if !(stress || force) {
        return compact.starts_with("COMPLEX").then_some(Err(()));
    }
    let kind = compact
        .rsplit_once('(')
        .and_then(|(_, k)| k.split_once(')'))
        .map_or("", |(k, _)| k);
    let kind = if kind == "CONROD" {
        "ROD"
    } else {
        kind.strip_prefix('C').unwrap_or(kind)
    };
    // Ply stresses of laminates have their own layout and are not read.
    let layered = compact.contains("LAYERED");
    let table = match (kind, stress) {
        ("BAR", true) => Table::BarStress,
        ("BAR", false) => Table::Packed(BAR_FORCES),
        ("ROD", true) => Table::RodStress,
        ("ROD", false) => Table::Packed(ROD_FORCES),
        ("ELAS1" | "ELAS2" | "ELAS3" | "ELAS4", true) => Table::Packed(SPRING_STRESSES),
        ("ELAS1" | "ELAS2" | "ELAS3" | "ELAS4", false) => Table::Packed(SPRING_FORCES),
        ("QUAD1" | "QUAD2" | "QUAD4" | "TRIA1" | "TRIA2" | "TRIA3", true) if !layered => {
            Table::ShellStress
        }
        ("QUAD1" | "QUAD2" | "QUAD4" | "TRIA1" | "TRIA2" | "TRIA3", false) => Table::ShellForce,
        ("QDMEM" | "TRMEM", true) => Table::Membrane,
        ("SHEAR", true) => Table::Shear,
        ("HEXA1" | "HEXA2" | "TETRA" | "WEDGE", true) => Table::Solid,
        ("IHEX1" | "IHEX2" | "IHEX3", true) => Table::IsoSolid,
        _ => return Some(Err(())),
    };
    Some(Ok(table))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum SetKey {
    Static(Id),
    /// Subcase and mode number.
    Mode(Id, u32),
    /// Subcase and the bits of the frequency.
    Frequency(Id, u64),
    /// Subcase and the bits of the time.
    Step(Id, u64),
}

struct Column {
    name: String,
    quantity: Quantity,
    location: Location,
    values: BTreeMap<Id, f64>,
}

#[derive(Default)]
struct Set {
    columns: Vec<Column>,
    index: HashMap<String, usize>,
}

/// The page context.
#[derive(Default)]
struct Page {
    subcase: Option<Id>,
    /// Eigenvalue of an "EIGENVALUE =" header line.
    root: Option<f64>,
    /// "EIGENVECTOR NO. k".
    mode: Option<u32>,
    /// "POINT-ID =" or "ELEMENT-ID =": the table runs over frequency or time.
    series: Option<Id>,
    complex: bool,
    /// A header could not be read: nothing on the page can be placed.
    unplaced: bool,
}

struct Reader<'a> {
    notes: DeckNotes,
    /// "APP HEAT": loads are heat flows and grid points have one temperature.
    heat: bool,
    /// The set of the row being stored, in a table over frequency or time.
    at: Option<SetKey>,
    /// Set and point of the complex row whose imaginary parts come next.
    imaginary: Option<(SetKey, Id, bool)>,
    model: Option<&'a Model>,
    frames: Option<Frames>,
    positions: BTreeMap<Id, V3>,
    recognised: bool,
    buckling: bool,
    /// How many eigensolutions passed FEER's accuracy test (message 2399).
    accurate: Option<u32>,
    roots: Vec<Eigenvalue>,
    sets: Vec<(SetKey, Set)>,
    index: HashMap<SetKey, usize>,
    page: Page,
    table: Table,
    /// Element of a two or three line record, with the line it started on.
    pending: Option<(Id, usize)>,
    /// Grid point of the current CIHEX rows is the centre.
    centre: bool,
    /// Normal stresses of the centre point being collected.
    iso: Vec<f64>,
    line: usize,
    warnings: Vec<String>,
    seen: BTreeSet<String>,
}

impl<'a> Reader<'a> {
    fn new(model: Option<&'a Model>) -> Reader<'a> {
        let frames = model.map(|m| Frames::new(m).0);
        let positions = model.map(Model::node_positions).unwrap_or_default();
        Reader {
            notes: DeckNotes::default(),
            heat: false,
            at: None,
            imaginary: None,
            model,
            frames,
            positions,
            recognised: false,
            buckling: false,
            accurate: None,
            roots: Vec::new(),
            sets: Vec::new(),
            index: HashMap::new(),
            page: Page::default(),
            table: Table::Nothing,
            pending: None,
            centre: false,
            iso: Vec::new(),
            line: 0,
            warnings: Vec::new(),
            seen: BTreeSet::new(),
        }
    }

    fn warn(&mut self, what: &str) {
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(format!("line {}: {what}", self.line));
        }
    }

    fn warn_once(&mut self, what: String) {
        if self.seen.insert(what.clone()) {
            self.warn(&what);
        }
    }

    fn read(&mut self, text: &str) {
        // A lone CR ends a line too.
        let lines = text
            .split('\n')
            .flat_map(|l| l.trim_end_matches('\r').split('\r'));
        for (at, line) in lines.enumerate() {
            self.line = at + 1;
            self.one(line);
        }
    }

    fn new_page(&mut self) {
        self.page = Page::default();
        self.table = Table::Nothing;
        self.pending = None;
        self.centre = false;
    }

    fn one(&mut self, raw: &str) {
        // Carriage control in column 1.
        let control = raw.chars().next();
        let line = match control {
            Some('0' | '1' | '+') if raw[1..].is_empty() || raw[1..].starts_with(' ') => &raw[1..],
            _ => raw,
        };
        if control == Some('1') && (raw.len() == 1 || raw[1..].starts_with(' ')) {
            self.new_page();
            return;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some((_, rest)) = trimmed.split_once("ONLY THE FIRST ") {
            if rest.contains("EIGENSOLUTIONS") {
                self.accurate = rest.split_whitespace().next().and_then(integer);
            }
        }
        if let Some(rest) = trimmed.strip_prefix("APP ") {
            if rest.trim() == "HEAT" {
                self.heat = true;
            }
        }
        if let Some((head, rest)) = trimmed.split_once('=') {
            if matches!(head.trim(), "POINT-ID" | "ELEMENT-ID") {
                self.page.series = rest.split_whitespace().next().and_then(integer);
                self.page.unplaced |= self.page.series.is_none();
                return;
            }
        }
        // The executive control echo tells buckling from normal modes.
        if let Some(rest) = trimmed.strip_prefix("SOL ") {
            if rest.trim_start().starts_with('5') {
                self.buckling = true;
            }
        }
        if control == Some('0') {
            if let Some((_, after)) = line.rsplit_once("SUBCASE") {
                match after.split_whitespace().next().and_then(integer) {
                    Some(id) => self.page.subcase = Some(id),
                    None => {
                        self.page.unplaced = true;
                        self.warn("SUBCASE without a number");
                    }
                }
                return;
            }
        }
        if let Some(rest) = trimmed.strip_prefix("EIGENVALUE =") {
            match rest.split_whitespace().next().and_then(number) {
                Some(v) => self.page.root = Some(v),
                None => {
                    self.page.unplaced = true;
                    self.warn("unreadable eigenvalue heading");
                }
            }
            return;
        }
        // Headings are printed with spaced letters.
        let single = trimmed
            .split_whitespace()
            .filter(|w| w.len() == 1 && w.chars().all(|c| c.is_ascii_alphabetic()))
            .count();
        // Column headings such as "X Y X Y" hold fewer than six single letters.
        if single >= 6 {
            let compact: String = trimmed.split_whitespace().collect();
            self.pending = None;
            self.centre = false;
            self.table = Table::Nothing;
            self.page.complex = compact.starts_with("COMPLEX");
            self.imaginary = None;
            match heading(&compact) {
                Some(Ok(table)) => {
                    self.recognised = true;
                    self.table = table;
                    if let Some((_, k)) = compact.split_once("EIGENVECTORNO.") {
                        match integer(k).filter(|&k| k > 0) {
                            Some(k) => self.page.mode = Some(k),
                            None => {
                                self.table = Table::Nothing;
                                self.warn("unreadable eigenvector number");
                            }
                        }
                    }
                }
                Some(Err(())) => self.warn_once(format!("table {compact} is not read")),
                None => {}
            }
            return;
        }
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if self.page.series.is_some() {
            self.series_row(&words);
            return;
        }
        self.row(&words);
    }

    fn row(&mut self, words: &[&str]) {
        let Some(&first) = words.first() else {
            return;
        };
        // Column headings and messages are words; data rows hold numbers.
        let numbers = words.iter().filter(|w| number(w).is_some()).count();
        // A data row that lost its first field. Column headings hold no decimals.
        let decimals = words
            .iter()
            .filter(|w| w.contains('.') && number(w).is_some())
            .count();
        let continuation = self.table == Table::IsoSolid && matches!(first, "Y" | "Z");
        if !matches!(
            self.table,
            Table::Nothing | Table::Nodal(_) | Table::Temperature | Table::Flux
        ) && number(first).is_none()
            && decimals >= 2
            && !continuation
        {
            self.pending = None;
            self.centre = false;
            self.warn("unreadable table row");
            return;
        }
        match self.table {
            Table::Nothing => {}
            Table::Nodal(kind) => self.nodal(kind, words, numbers),
            Table::Temperature => self.temperatures(words),
            Table::Flux => self.flux_row(words),
            Table::Surface => self.surface_row(words),
            Table::Roots => {
                if number(first).is_some() && numbers >= 2 {
                    self.root_row(words);
                }
            }
            Table::Packed(columns) => {
                if number(first).is_some() {
                    self.packed(words, columns);
                }
            }
            Table::BarStress => {
                if number(first).is_some() {
                    self.bar_stress(words);
                }
            }
            Table::RodStress => {
                if number(first).is_some() {
                    let kept: Vec<&str> = words.iter().copied().filter(|w| !is_margin(w)).collect();
                    self.packed(
                        &kept,
                        &[
                            (n::ROD_AXIAL_STRESS, Stress),
                            ("Rod Torsional Stress", Stress),
                        ],
                    );
                }
            }
            Table::ShellStress => {
                if number(first).is_some() {
                    self.shell_stress(words);
                }
            }
            Table::ShellForce => {
                if number(first).is_some() {
                    self.shell_force(words);
                }
            }
            Table::Membrane => {
                if number(first).is_some() {
                    self.membrane(words);
                }
            }
            Table::Shear => {
                if number(first).is_some() {
                    self.shear(words);
                }
            }
            Table::Solid => {
                if number(first).is_some() {
                    self.solid(words);
                }
            }
            Table::IsoSolid => self.iso_solid(words),
        }
    }

    /// The set the current page belongs to, or `None` for an eigenvalue page
    /// whose root is not in the table. `probe` is a value about to be stored:
    /// among equal roots the first without it is taken.
    fn key(&mut self, column: &str, id: Id) -> Option<SetKey> {
        if self.page.unplaced {
            return None;
        }
        if self.at.is_some() {
            return self.at;
        }
        let subcase = self.page.subcase.unwrap_or(1);
        if let Some(k) = self.page.mode {
            return Some(SetKey::Mode(subcase, k));
        }
        let Some(root) = self.page.root else {
            return Some(SetKey::Static(subcase));
        };
        let matches: Vec<u32> = self
            .roots
            .iter()
            .filter(|r| {
                (r.eigenvalue - root).abs() <= SAME_ROOT * r.eigenvalue.abs().max(root.abs())
            })
            .map(|r| r.mode)
            .collect();
        let free = matches.iter().find(|&&k| {
            self.index
                .get(&SetKey::Mode(subcase, k))
                .and_then(|&i| self.sets.get(i))
                .is_none_or(|(_, s)| {
                    s.index
                        .get(column)
                        .and_then(|&c| s.columns.get(c))
                        .is_none_or(|c| !c.values.contains_key(&id))
                })
        });
        match free.or(matches.first()) {
            Some(&k) => Some(SetKey::Mode(subcase, k)),
            None => {
                self.warn_once(format!("eigenvalue {root} is not in the eigenvalue table"));
                None
            }
        }
    }

    fn put(&mut self, name: &str, quantity: Quantity, location: Location, id: Id, value: f64) {
        let Some(key) = self.key(name, id) else {
            return;
        };
        let at = match self.index.get(&key) {
            Some(&i) => i,
            None => {
                self.sets.push((key, Set::default()));
                self.index.insert(key, self.sets.len() - 1);
                self.sets.len() - 1
            }
        };
        let Some((_, set)) = self.sets.get_mut(at) else {
            return;
        };
        let column = match set.index.get(name) {
            Some(&i) => i,
            None => {
                set.columns.push(Column {
                    name: name.to_string(),
                    quantity,
                    location,
                    values: BTreeMap::new(),
                });
                set.index.insert(name.to_string(), set.columns.len() - 1);
                set.columns.len() - 1
            }
        };
        if let Some(c) = set.columns.get_mut(column) {
            c.values.insert(id, value);
        }
    }

    /// `id G v1..v6`, or `id S v..` for consecutive scalar points.
    fn nodal(&mut self, kind: Nodal, words: &[&str], numbers: usize) {
        let marked = |k: usize| matches!(words.get(k), Some(&("G" | "S" | "E")));
        if !marked(1) {
            // A row that lost its id or its type letter.
            let rest = if marked(0) { 1 } else { 0 };
            if numbers >= 3 && (rest == 1 || all_digits(words[0])) {
                self.warn("unreadable row of a grid point table");
            }
            return;
        }
        let id = words.first().copied().and_then(integer).filter(|&i| i > 0);
        let values: Option<Vec<f64>> = words.iter().skip(2).map(|w| number(w)).collect();
        let grid = words.get(1) == Some(&"G");
        let count = values.as_ref().map_or(0, Vec::len);
        let (Some(id), Some(values), true) = (
            id,
            values,
            if grid {
                count == 6
            } else {
                (1..=6).contains(&count)
            },
        ) else {
            self.warn("unreadable row of a grid point table");
            return;
        };
        let (names, totals, quantities): ([&str; 6], [&str; 2], [Quantity; 2]) = match kind {
            Nodal::Displacement => (
                [n::T1, n::T2, n::T3, n::R1, n::R2, n::R3],
                [n::T_TOTAL, n::R_TOTAL],
                [Quantity::Displacement, Quantity::Rotation],
            ),
            Nodal::Load => (
                [
                    "T1 Applied Force",
                    "T2 Applied Force",
                    "T3 Applied Force",
                    "R1 Applied Moment",
                    "R2 Applied Moment",
                    "R3 Applied Moment",
                ],
                ["Total Applied Force", "Total Applied Moment"],
                [Quantity::AppliedForce, Quantity::AppliedMoment],
            ),
            Nodal::Constraint => (
                [n::CF1, n::CF2, n::CF3, n::CM1, n::CM2, n::CM3],
                [n::CF_TOTAL, n::CM_TOTAL],
                [Quantity::ConstraintForce, Quantity::ConstraintMoment],
            ),
        };
        if self.heat {
            let (name, quantity) = match kind {
                Nodal::Displacement => (n::TEMPERATURE, Quantity::Temperature),
                Nodal::Load => (APPLIED_HEAT, Quantity::Other),
                Nodal::Constraint => (n::REACTION_HEAT, Quantity::Other),
            };
            // One value a point; consecutive ids along a row.
            for (k, &v) in values.iter().enumerate() {
                if let Some(point) = u32::try_from(k).ok().and_then(|k| id.checked_add(k)) {
                    self.scalar(name, quantity, Location::Node, point, v);
                }
            }
            return;
        }
        if !grid {
            // Scalar points have one component each.
            for (k, &v) in values.iter().enumerate() {
                if let Some(point) = u32::try_from(k).ok().and_then(|k| id.checked_add(k)) {
                    self.put(names[0], quantities[0], Location::Node, point, v);
                    self.put(totals[0], quantities[0], Location::Node, point, v.abs());
                }
            }
            return;
        }
        let mut parts: [V3; 2] = [[0.0; 3]; 2];
        for (k, v) in values.iter().enumerate() {
            parts[k / 3][k % 3] = *v;
        }
        self.rotate(id, &mut parts);
        for (i, part) in parts.iter().enumerate() {
            for (name, value) in names.iter().skip(3 * i).zip(part) {
                self.put(name, quantities[i], Location::Node, id, *value);
            }
            let total = part.iter().map(|x| x * x).sum::<f64>().sqrt();
            self.put(totals[i], quantities[i], Location::Node, id, total);
        }
    }

    /// A value at a point: points the deck added are dropped and the
    /// temperature shift is taken off.
    fn scalar(&mut self, name: &str, quantity: Quantity, location: Location, id: Id, v: f64) {
        if location == Location::Node && self.notes.added.contains(&id) {
            return;
        }
        let v = if quantity == Quantity::Temperature {
            v + self.notes.shift
        } else {
            v
        };
        self.put(name, quantity, location, id, v);
    }

    /// `id S v..`: the temperatures of consecutive points.
    fn temperatures(&mut self, words: &[&str]) {
        if words.get(1) != Some(&"S") {
            return;
        }
        let id = words.first().copied().and_then(integer).filter(|&i| i > 0);
        let values: Option<Vec<f64>> = words.iter().skip(2).map(|w| number(w)).collect();
        let (Some(id), Some(values)) = (id, values) else {
            return self.warn("unreadable temperature row");
        };
        for (k, v) in values.into_iter().enumerate() {
            if let Some(point) = u32::try_from(k).ok().and_then(|k| id.checked_add(k)) {
                self.scalar(
                    n::TEMPERATURE,
                    Quantity::Temperature,
                    Location::Node,
                    point,
                    v,
                );
            }
        }
    }

    /// `id type gradients.. fluxes..`; a blank column has no number.
    fn flux_row(&mut self, words: &[&str]) {
        let Some(id) = words.first().copied().and_then(integer).filter(|&i| i > 0) else {
            return;
        };
        self.flux(id, words.get(1..).unwrap_or_default());
    }

    /// The flux of an element from `type gradients.. fluxes..`.
    fn flux(&mut self, element: Id, words: &[&str]) {
        let Some((&kind, rest)) = words.split_first() else {
            return;
        };
        // The boundary surfaces repeat the flux of their element.
        if kind == "HBDY" {
            return;
        }
        let Some(values) = rest.iter().map(|w| number(w)).collect::<Option<Vec<f64>>>() else {
            return self.warn("unreadable heat flux row");
        };
        if values.is_empty() || values.len() % 2 != 0 {
            return self.warn("unreadable heat flux row");
        }
        let flux = values.get(values.len() / 2..).unwrap_or_default();
        // Solids print basic components; lines and plates their own axes,
        // of which only the magnitude is kept.
        let solid =
            kind.starts_with("IHEX") || matches!(kind, "TETRA" | "WEDGE" | "HEXA1" | "HEXA2");
        if solid && flux.len() == 3 {
            for (name, &v) in [n::HEAT_FLUX_X, n::HEAT_FLUX_Y, n::HEAT_FLUX_Z]
                .iter()
                .zip(flux)
            {
                self.put(name, Quantity::Other, Location::Element, element, v);
            }
        }
        let total = flux.iter().map(|x| x * x).sum::<f64>().sqrt();
        self.put(
            n::HEAT_FLUX_TOTAL,
            Quantity::Other,
            Location::Element,
            element,
            total,
        );
    }

    /// `surface applied convection radiation total`, added up by element.
    fn surface_row(&mut self, words: &[&str]) {
        let Some(surface) = words.first().copied().and_then(integer) else {
            return;
        };
        self.surface_flow(surface, words.get(1..).unwrap_or_default());
    }

    fn surface_flow(&mut self, surface: Id, words: &[&str]) {
        let Some(&element) = self.notes.surfaces.get(&surface) else {
            return;
        };
        let values: Option<Vec<f64>> = words.iter().map(|w| number(w)).collect();
        let Some([applied, convection, radiation, _]) =
            values.and_then(|v| <[f64; 4]>::try_from(v).ok())
        else {
            return self.warn("unreadable surface heat flow row");
        };
        for (name, v) in [
            ("Applied Heat Flow", applied),
            ("Convection Heat Flow", convection),
            ("Radiation Heat Flow", radiation),
        ] {
            let so_far = self.stored(name, element).unwrap_or(0.0);
            self.put(
                name,
                Quantity::Other,
                Location::Element,
                element,
                so_far + v,
            );
        }
    }

    fn stored(&mut self, column: &str, id: Id) -> Option<f64> {
        let key = self.key(column, id)?;
        let (_, set) = self.sets.get(*self.index.get(&key)?)?;
        let column = set.columns.get(*set.index.get(column)?)?;
        column.values.get(&id).copied()
    }

    /// A row of a table over frequency or time, for the point or element of
    /// the page heading.
    fn series_row(&mut self, words: &[&str]) {
        let Some(id) = self.page.series else {
            return;
        };
        if self.table == Table::Nothing || self.page.unplaced {
            return;
        }
        // Column headings start with a word.
        let Some(first) = words.first().copied().and_then(number) else {
            return;
        };
        let subcase = self.page.subcase.unwrap_or(1);
        let marked = matches!(words.get(1), Some(&("G" | "S" | "E")));
        // The imaginary parts: numbers only, under their real parts.
        if let Some((key, point, grid)) = self.imaginary.take() {
            if !marked {
                let values: Option<Vec<f64>> = words.iter().map(|w| number(w)).collect();
                match values {
                    Some(v) => {
                        self.at = Some(key);
                        self.point_values(point, grid, &v, names::IMAGINARY);
                        self.at = None;
                    }
                    None => self.warn("unreadable imaginary parts"),
                }
                return;
            }
            self.warn("a complex row without its imaginary parts");
        }
        let key = if self.page.complex {
            SetKey::Frequency(subcase, first.to_bits())
        } else {
            SetKey::Step(subcase, first.to_bits())
        };
        self.at = Some(key);
        let rest = words.get(1..).unwrap_or_default();
        match self.table {
            Table::Flux => self.flux(id, rest),
            Table::Surface => self.surface_flow(id, rest),
            Table::Nodal(_) | Table::Temperature if marked => {
                let values: Option<Vec<f64>> = words.iter().skip(2).map(|w| number(w)).collect();
                let grid = words.get(1) == Some(&"G");
                match values {
                    Some(v) if v.len() == if grid { 6 } else { 1 } => {
                        self.point_values(id, grid, &v, "");
                        if self.page.complex {
                            self.imaginary = Some((key, id, grid));
                        }
                    }
                    _ => self.warn("unreadable row of a table over frequency or time"),
                }
            }
            _ => {}
        }
        self.at = None;
    }

    /// The components of one point of a table over frequency or time; a
    /// scalar point has one. Totals are left to real results.
    fn point_values(&mut self, id: Id, grid: bool, values: &[f64], suffix: &str) {
        let (names, totals, quantities) = match self.table {
            Table::Nodal(kind) => nodal_names(kind),
            _ => nodal_names(Nodal::Displacement),
        };
        if self.heat {
            let (name, quantity) = match self.table {
                Table::Nodal(Nodal::Load) => (APPLIED_HEAT, Quantity::Other),
                Table::Nodal(Nodal::Constraint) => (n::REACTION_HEAT, Quantity::Other),
                _ => (n::TEMPERATURE, Quantity::Temperature),
            };
            if let Some(&v) = values.first() {
                self.scalar(name, quantity, Location::Node, id, v);
            }
            return;
        }
        if !grid {
            if let Some(&v) = values.first() {
                let name = format!("{}{suffix}", names[0]);
                self.put(&name, quantities[0], Location::Node, id, v);
            }
            return;
        }
        if values.len() != 6 {
            return self.warn("unreadable row of a grid point table");
        }
        let mut parts: [V3; 2] = [[0.0; 3]; 2];
        for (k, v) in values.iter().enumerate() {
            parts[k / 3][k % 3] = *v;
        }
        self.rotate(id, &mut parts);
        for (i, part) in parts.iter().enumerate() {
            for (name, value) in names.iter().skip(3 * i).zip(part) {
                let name = format!("{name}{suffix}");
                self.put(&name, quantities[i], Location::Node, id, *value);
            }
            if !self.page.complex {
                let total = part.iter().map(|x| x * x).sum::<f64>().sqrt();
                self.put(totals[i], quantities[i], Location::Node, id, total);
            }
        }
    }

    fn rotate(&mut self, node: Id, parts: &mut [V3; 2]) {
        let Some(cs) = self
            .model
            .and_then(|m| m.nodes.get(&node))
            .map(|n| n.out_cs)
            .filter(|&c| c != 0)
        else {
            return;
        };
        let at = self.positions.get(&node).copied();
        for part in parts.iter_mut() {
            let turned = self
                .frames
                .as_ref()
                .zip(at)
                .and_then(|(f, at)| f.vector_to_basic(cs, at, *part));
            match turned {
                Some(basic) => *part = basic,
                None => self.warn_once(
                    "results of a grid stay in its output coordinate system".to_string(),
                ),
            }
        }
    }

    /// `mode order eigenvalue radians cycles mass stiffness`.
    fn root_row(&mut self, words: &[&str]) {
        let row = || {
            let [mode, order, rest @ ..] = words else {
                return None;
            };
            let v: Vec<f64> = rest.iter().map(|w| number(w)).collect::<Option<_>>()?;
            let [eigenvalue, radians, cycles_hz, generalized_mass, generalized_stiffness] =
                <[f64; 5]>::try_from(v).ok()?;
            Some(Eigenvalue {
                mode: integer(mode).filter(|&m| m > 0)?,
                order: integer(order)?,
                eigenvalue,
                radians,
                cycles_hz,
                generalized_mass,
                generalized_stiffness,
            })
        };
        match row() {
            Some(r) => {
                if !self.roots.iter().any(|x| x.mode == r.mode) {
                    self.roots.push(r);
                }
            }
            None => self.warn("unreadable eigenvalue row"),
        }
    }

    /// `id v1..vn`, one or more groups on a line.
    fn packed(&mut self, words: &[&str], columns: &[(&'static str, Quantity)]) {
        let width = columns.len() + 1;
        if words.is_empty() || !words.len().is_multiple_of(width) {
            self.warn("unreadable element row");
            return;
        }
        for group in words.chunks(width) {
            let id = group.first().copied().and_then(integer).filter(|&i| i > 0);
            let values: Option<Vec<f64>> = group.iter().skip(1).map(|w| number(w)).collect();
            let (Some(id), Some(values)) = (id, values) else {
                self.warn("unreadable element row");
                return;
            };
            for (&(name, quantity), value) in columns.iter().zip(values) {
                self.put(name, quantity, Location::Element, id, value);
            }
        }
    }

    /// Splits a leading element id from the numbers after it.
    fn id_and_values(words: &[&str]) -> Option<(Option<Id>, Vec<f64>)> {
        let id = match words.first() {
            Some(w) if all_digits(w) => Some(integer(w).filter(|&i| i > 0)?),
            _ => None,
        };
        let values = words
            .iter()
            .skip(usize::from(id.is_some()))
            .map(|w| number(w))
            .collect::<Option<Vec<f64>>>()?;
        Some((id, values))
    }

    /// End A: `id SA1..SA4 axial max min`; end B: `SB1..SB4 max min`.
    fn bar_stress(&mut self, words: &[&str]) {
        let kept: Vec<&str> = words.iter().copied().filter(|w| !is_margin(w)).collect();
        let pending = self.pending.take();
        match Self::id_and_values(&kept) {
            Some((Some(id), v)) if v.len() == 7 => {
                self.pending = Some((id, self.line));
                self.put(n::BAR_AXIAL_STRESS, Stress, Location::Element, id, v[4]);
                self.put(n::BAR_A_MAX_STRESS, Stress, Location::Element, id, v[5]);
                self.put(n::BAR_A_MIN_STRESS, Stress, Location::Element, id, v[6]);
            }
            Some((None, v)) if v.len() == 6 => match pending {
                Some((id, _)) => {
                    self.put(n::BAR_B_MAX_STRESS, Stress, Location::Element, id, v[4]);
                    self.put(n::BAR_B_MIN_STRESS, Stress, Location::Element, id, v[5]);
                }
                None => self.warn("bar stress line without its element"),
            },
            _ => self.warn("unreadable bar stress row"),
        }
    }

    fn plate_stress(&mut self, face: &str, id: Id, x: f64, y: f64, xy: f64) {
        let von_mises = (x * x - x * y + y * y + 3.0 * xy * xy).sqrt();
        for (what, v) in [
            (n::X_NORMAL_STRESS, x),
            (n::Y_NORMAL_STRESS, y),
            (n::XY_SHEAR_STRESS, xy),
            (n::VON_MISES_STRESS, von_mises),
        ] {
            if v.is_finite() {
                self.put(&n::plate(face, what), Stress, Location::Element, id, v);
            }
        }
    }

    /// `id z sx sy sxy angle major minor max-shear`, then the same without the
    /// id for the other fibre. The first is Z1 (bottom), the second Z2.
    fn shell_stress(&mut self, words: &[&str]) {
        let pending = self.pending.take();
        let (id, face, v) = match Self::id_and_values(words) {
            Some((Some(id), v)) if v.len() == 8 => {
                self.pending = Some((id, self.line));
                (id, "Bot", v)
            }
            Some((None, v)) if v.len() == 8 => match pending {
                Some((id, _)) => (id, "Top", v),
                None => return self.warn("plate stress line without its element"),
            },
            _ => return self.warn("unreadable plate stress row"),
        };
        self.plate_stress(face, id, v[1], v[2], v[3]);
        for (what, value) in [
            (n::MAJOR_PRINCIPAL_STRESS, v[5]),
            (n::MINOR_PRINCIPAL_STRESS, v[6]),
        ] {
            self.put(&n::plate(face, what), Stress, Location::Element, id, value);
        }
    }

    fn shell_force(&mut self, words: &[&str]) {
        let columns: &[(&str, Quantity)] = match words.len() {
            9 => &SHELL_FORCES,
            // Triangles without membrane action print moments and shears.
            6 => &SHELL_FORCES[3..],
            _ => return self.warn("unreadable plate force row"),
        };
        self.packed(words, columns);
    }

    fn membrane(&mut self, words: &[&str]) {
        match Self::id_and_values(words) {
            Some((Some(id), v)) if v.len() == 7 => {
                for (what, value) in [
                    ("Plate X Membrane Stress", v[0]),
                    ("Plate Y Membrane Stress", v[1]),
                    ("Plate XY Membrane Stress", v[2]),
                ] {
                    self.put(what, Stress, Location::Element, id, value);
                }
            }
            _ => self.warn("unreadable membrane stress row"),
        }
    }

    fn shear(&mut self, words: &[&str]) {
        let kept: Vec<&str> = words.iter().copied().filter(|w| !is_margin(w)).collect();
        self.packed(
            &kept,
            &[
                ("Shear Panel Max Shear Stress", Stress),
                ("Shear Panel Average Shear Stress", Stress),
            ],
        );
    }

    fn solid_stress(&mut self, id: Id, s: [f64; 6]) {
        let [x, y, z, xy, yz, zx] = s;
        let von_mises = (((x - y).powi(2) + (y - z).powi(2) + (z - x).powi(2)) / 2.0
            + 3.0 * (xy * xy + yz * yz + zx * zx))
            .sqrt();
        for (what, v) in [
            (n::X_NORMAL_STRESS, x),
            (n::Y_NORMAL_STRESS, y),
            (n::Z_NORMAL_STRESS, z),
            (n::XY_SHEAR_STRESS, xy),
            (n::YZ_SHEAR_STRESS, yz),
            (n::ZX_SHEAR_STRESS, zx),
            (n::VON_MISES_STRESS, von_mises),
        ] {
            if v.is_finite() {
                self.put(&n::solid(what), Stress, Location::Element, id, v);
            }
        }
    }

    /// `id sxx syy szz tyz txz txy tau0 p`.
    fn solid(&mut self, words: &[&str]) {
        match Self::id_and_values(words) {
            Some((Some(id), v)) if v.len() == 8 => {
                self.solid_stress(id, [v[0], v[1], v[2], v[5], v[3], v[4]]);
            }
            _ => self.warn("unreadable solid stress row"),
        }
    }

    /// Per grid point: `el gid X sx XY sxy A ..`, `Y sy YZ syz B ..`,
    /// `Z sz ZX szx C ..`. Only the centre (grid 0) is kept.
    fn iso_solid(&mut self, words: &[&str]) {
        let value = |k: usize| words.get(k).copied().and_then(number);
        match words.first() {
            Some(&"Y") if self.centre => match (value(1), words.get(2), value(3)) {
                (Some(y), Some(&"YZ"), Some(yz)) if self.iso.len() == 2 => {
                    self.iso.extend([y, yz]);
                }
                _ => self.broken_iso(),
            },
            Some(&"Z") if self.centre => match (value(1), words.get(2), value(3)) {
                (Some(z), Some(&"ZX"), Some(zx)) if self.iso.len() == 4 => {
                    if let (Some((id, _)), &[x, xy, y, yz]) = (self.pending, self.iso.as_slice()) {
                        self.solid_stress(id, [x, y, z, xy, yz, zx]);
                    }
                    self.centre = false;
                }
                _ => self.broken_iso(),
            },
            Some(w) if number(w).is_some() => {
                if self.centre {
                    self.broken_iso();
                }
                let id = words.first().copied().and_then(integer);
                let grid = words.get(1).copied().and_then(integer);
                let shaped = words.get(2) == Some(&"X") && words.get(4) == Some(&"XY");
                match (id, grid, value(3), value(5)) {
                    (Some(id), Some(grid), Some(x), Some(xy)) if id > 0 && shaped => {
                        self.centre = grid == 0;
                        if self.centre {
                            self.pending = Some((id, self.line));
                            self.iso = vec![x, xy];
                        }
                    }
                    _ => self.warn("unreadable isoparametric stress row"),
                }
            }
            _ => {}
        }
    }

    fn broken_iso(&mut self) {
        self.centre = false;
        self.warn("unreadable isoparametric stress rows");
    }

    fn finish(mut self) -> (Results, Vec<String>) {
        let buckling = self.buckling
            || (!self.roots.is_empty()
                && self.sets.iter().any(|s| matches!(s.0, SetKey::Static(_))));
        let mut sets = Vec::new();
        let mut inaccurate = 0;
        for (key, set) in std::mem::take(&mut self.sets) {
            if let (SetKey::Mode(_, mode), Some(accurate)) = (key, self.accurate) {
                if mode > accurate {
                    inaccurate += 1;
                    continue;
                }
            }
            let (subcase, kind, title) = match key {
                SetKey::Frequency(subcase, bits) => {
                    let frequency_hz = f64::from_bits(bits);
                    let kind = ResultKind::Frequency { frequency_hz };
                    let title = format!("Subcase {subcase}, {frequency_hz} Hz");
                    (subcase, kind, title)
                }
                SetKey::Step(subcase, bits) => {
                    let time = f64::from_bits(bits);
                    let title = format!("Subcase {subcase}, time {time}");
                    (subcase, ResultKind::Step { time }, title)
                }
                SetKey::Static(subcase) => {
                    (subcase, ResultKind::Static, format!("Subcase {subcase}"))
                }
                SetKey::Mode(subcase, mode) => {
                    let root = self.roots.iter().find(|r| r.mode == mode).copied();
                    let Some(r) = root else {
                        self.warnings
                            .push(format!("mode {mode} is not in the eigenvalue table"));
                        continue;
                    };
                    if buckling {
                        let kind = ResultKind::Buckling {
                            index: mode,
                            factor: r.eigenvalue,
                        };
                        let title = format!("Buckling mode {mode}, factor {}", r.eigenvalue);
                        (subcase, kind, title)
                    } else {
                        let kind = ResultKind::Mode {
                            index: mode,
                            frequency_hz: r.cycles_hz,
                            eigenvalue: r.eigenvalue,
                        };
                        let title = format!("Mode {mode}, {} Hz", r.cycles_hz);
                        (subcase, kind, title)
                    }
                }
            };
            let vectors = set
                .columns
                .into_iter()
                .map(|c| {
                    let (ids, values) = c.values.into_iter().unzip();
                    OutputVector {
                        name: c.name,
                        quantity: c.quantity,
                        location: c.location,
                        ids,
                        values,
                    }
                })
                .collect();
            let complex = matches!(kind, ResultKind::Frequency { .. });
            let mut result = ResultSet {
                title,
                subcase,
                kind,
                vectors,
                provenance: None,
                grid_forces: Vec::new(),
            };
            if complex {
                result.add_magnitude_phase();
            }
            sets.push(result);
        }
        if inaccurate > 0 {
            self.warnings.push(format!(
                "{inaccurate} further mode(s) failed FEER's accuracy test (message 2399) and are not shown"
            ));
        }
        let results = Results { sets };
        (results, self.warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fortran_numbers() {
        assert_eq!(number("-1.5E+02"), Some(-150.0));
        assert_eq!(number("1.5-105"), Some(1.5e-105));
        assert_eq!(number("2.0"), Some(2.0));
        for bad in ["NaN", "Infinity", "********", "1.0E+999", "1-2", "A"] {
            assert_eq!(number(bad), None, "{bad}");
        }
        assert!(is_margin("-1.7E-02") && !is_margin("-1.700000E-02"));
    }
}
