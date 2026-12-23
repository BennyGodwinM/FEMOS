//! Reader for the text `.dat` file written by `*NODE PRINT`, `*EL PRINT`,
//! `*FREQUENCY` and `*BUCKLE`. Node and element numbers are those of the deck.

use crate::Error;
use sf_model::Id;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dat {
    pub eigenfrequencies: Vec<Eigenfrequency>,
    pub buckling_factors: Vec<BucklingFactor>,
    pub displacements: Vec<NodeTable>,
    /// Reaction forces (`*NODE PRINT` with `RF`).
    pub forces: Vec<NodeTable>,
    /// Sum of the reaction forces over a set (`TOTALS=YES` / `ONLY`).
    pub total_forces: Vec<TotalForce>,
    /// Stresses at integration points.
    pub stresses: Vec<StressTable>,
}

/// Where a table sits in the run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stamp {
    /// Node or element set name.
    pub set: String,
    pub step: u32,
    pub time: f64,
    /// Mode or buckling shape number, `None` outside an eigenvalue shape.
    pub mode: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeTable {
    pub stamp: Stamp,
    pub rows: Vec<(Id, [f64; 3])>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TotalForce {
    pub stamp: Stamp,
    pub force: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct StressRow {
    pub element: Id,
    pub point: u32,
    /// In the order the file prints them: xx, yy, zz, xy, xz, yz.
    pub values: [f64; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub struct StressTable {
    pub stamp: Stamp,
    pub rows: Vec<StressRow>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eigenfrequency {
    pub step: u32,
    pub index: u32,
    pub eigenvalue: f64,
    /// Cycles per time unit (Hz for seconds).
    pub frequency_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BucklingFactor {
    pub step: u32,
    pub index: u32,
    pub factor: f64,
}

/// Fortran drops the `E` of three-digit exponents (`1.000000-100`).
fn real(text: &str) -> Option<f64> {
    if let Ok(v) = text.parse() {
        return Some(v);
    }
    let at = text.rfind(['+', '-']).filter(|&i| i > 0)?;
    format!("{}e{}", text.get(..at)?, text.get(at..)?).parse().ok()
}

#[derive(Clone, Copy, PartialEq)]
enum Table {
    None,
    Displacements,
    Forces,
    Total,
    Stresses,
    Frequencies,
    Buckling,
}

/// Parses a `.dat` file. Tables of other quantities are skipped.
pub fn read_dat(text: &str) -> Result<Dat, Error> {
    let mut dat = Dat::default();
    let (mut step, mut mode) = (1u32, None);
    let mut table = Table::None;
    let mut rows = 0usize;
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            // The eigenvalue tables have blank lines inside their headings.
            if rows > 0 {
                table = Table::None;
            }
            continue;
        }
        // Headings are letter-spaced ("S T E P"), so compare without blanks.
        let squeezed: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        let last_number = || trimmed.split_whitespace().last().and_then(|t| t.parse::<u32>().ok());
        if let Some(set_at) = trimmed.find(" for set ") {
            let head = &trimmed[..set_at];
            let rest = &trimmed[set_at + " for set ".len()..];
            let (set, time) = rest.split_once(" and time ").unwrap_or((rest, "0"));
            let stamp = Stamp { set: set.trim().to_string(), step, time: real(time.trim()).unwrap_or(0.0), mode };
            rows = 0;
            table = if head.starts_with("displacements") {
                dat.displacements.push(NodeTable { stamp, rows: Vec::new() });
                Table::Displacements
            } else if head.starts_with("forces") {
                dat.forces.push(NodeTable { stamp, rows: Vec::new() });
                Table::Forces
            } else if head.starts_with("total force") {
                dat.total_forces.push(TotalForce { stamp, force: [0.0; 3] });
                Table::Total
            } else if head.starts_with("stresses (elem, integ.pnt.") {
                dat.stresses.push(StressTable { stamp, rows: Vec::new() });
                Table::Stresses
            } else {
                Table::None
            };
            continue;
        }
        if squeezed.starts_with("STEP") {
            step = last_number().unwrap_or(step);
            mode = None;
            table = Table::None;
        } else if squeezed.starts_with("EIGENVALUENUMBER") {
            mode = last_number();
            table = Table::None;
        } else if squeezed == "EIGENVALUEOUTPUT" {
            (table, rows) = (Table::Frequencies, 0);
        } else if squeezed == "BUCKLINGFACTOROUTPUT" {
            (table, rows) = (Table::Buckling, 0);
        } else if squeezed.starts_with("PARTICIPATIONFACTORS") {
            table = Table::None;
        } else if table != Table::None {
            let fields: Vec<&str> = trimmed.split_whitespace().collect();
            if !fields.first().is_some_and(|f| f.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')) {
                continue; // column headings
            }
            let bad = || Error::Parse { line: n + 1, message: format!("unreadable .dat row '{trimmed}'") };
            let value = |i: usize| fields.get(i).and_then(|f| real(f)).ok_or_else(bad);
            let id = |i: usize| fields.get(i).and_then(|f| f.parse::<u32>().ok()).ok_or_else(bad);
            let triple = |from: usize| -> Result<[f64; 3], Error> { Ok([value(from)?, value(from + 1)?, value(from + 2)?]) };
            match table {
                Table::Displacements | Table::Forces => {
                    let tables = if table == Table::Displacements { &mut dat.displacements } else { &mut dat.forces };
                    if let Some(t) = tables.last_mut() {
                        t.rows.push((id(0)?, triple(1)?));
                    }
                }
                Table::Total => {
                    if let Some(t) = dat.total_forces.last_mut() {
                        t.force = triple(0)?;
                    }
                }
                Table::Stresses => {
                    let mut values = [0.0; 6];
                    for (k, v) in values.iter_mut().enumerate() {
                        *v = value(2 + k)?;
                    }
                    if let Some(t) = dat.stresses.last_mut() {
                        t.rows.push(StressRow { element: id(0)?, point: id(1)?, values });
                    }
                }
                Table::Frequencies => dat.eigenfrequencies.push(Eigenfrequency {
                    step,
                    index: id(0)?,
                    eigenvalue: value(1)?,
                    frequency_hz: value(3)?,
                }),
                Table::Buckling => dat.buckling_factors.push(BucklingFactor { step, index: id(0)?, factor: value(1)? }),
                Table::None => {}
            }
            rows += 1;
        }
    }
    Ok(dat)
}
