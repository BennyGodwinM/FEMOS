//! Reader for the text `.dat` file written by `*NODE PRINT`, `*EL PRINT`,
//! `*FREQUENCY` and `*BUCKLE`. Node and element numbers are those of the deck.

use crate::{Error, Skips};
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
    /// Rows and tables that could not be read, with their line numbers.
    pub warnings: Vec<String>,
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
    any_real(text).filter(|v| v.is_finite())
}

fn any_real(text: &str) -> Option<f64> {
    if let Ok(v) = text.parse() {
        return Some(v);
    }
    let at = text.rfind(['+', '-']).filter(|&i| i > 0)?;
    format!("{}e{}", text.get(..at)?, text.get(at..)?)
        .parse()
        .ok()
}

/// A token that stands where a result value would, readable or not.
fn is_value_like(token: &str) -> bool {
    let t = token.trim_start_matches(['+', '-']);
    let lower = t.to_ascii_lowercase();
    matches!(lower.as_str(), "nan" | "inf" | "infinity")
        || (t.len() >= 4 && t.bytes().all(|b| b == b'*'))
        || (t.starts_with(|c: char| c.is_ascii_digit())
            && t.contains('.')
            && (t.contains("E+") || t.contains("E-")))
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
    /// A table of a quantity that is not read.
    Skipped,
}

/// Parses a `.dat` file. Tables of other quantities are skipped; rows that
/// cannot be read are left out and listed in [`Dat::warnings`].
pub fn read_dat(text: &str) -> Result<Dat, Error> {
    let mut dat = Dat::default();
    let mut skips = Skips::default();
    let mut headings = 0usize;
    let (mut step, mut mode) = (1u32, None);
    let mut table = Table::None;
    let mut rows = 0usize;
    for (n, line) in crate::normalize(text).lines().enumerate() {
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
        let last_number = || {
            trimmed
                .split_whitespace()
                .last()
                .and_then(|t| t.parse::<u32>().ok())
        };
        let letter_spaced = trimmed.split_whitespace().count() >= 5
            && trimmed
                .split_whitespace()
                .all(|w| w.len() == 1 && w.bytes().all(|b| b.is_ascii_alphanumeric()));
        if let Some(set_at) = trimmed.find(" for set ") {
            let head = &trimmed[..set_at];
            let rest = &trimmed[set_at + " for set ".len()..];
            let (set, time) = rest.split_once(" and time ").unwrap_or((rest, ""));
            rows = 0;
            headings += 1;
            let Some(time) = real(time.trim()) else {
                skips.add("tables with an unreadable time", n);
                table = Table::Skipped;
                continue;
            };
            let stamp = Stamp {
                set: set.trim().to_string(),
                step,
                time,
                mode,
            };
            table = if head.starts_with("displacements") {
                dat.displacements.push(NodeTable {
                    stamp,
                    rows: Vec::new(),
                });
                Table::Displacements
            } else if head.starts_with("forces") {
                dat.forces.push(NodeTable {
                    stamp,
                    rows: Vec::new(),
                });
                Table::Forces
            } else if head.starts_with("total force") {
                dat.total_forces.push(TotalForce {
                    stamp,
                    force: [0.0; 3],
                });
                Table::Total
            } else if head.starts_with("stresses (elem, integ.pnt.") {
                dat.stresses.push(StressTable {
                    stamp,
                    rows: Vec::new(),
                });
                Table::Stresses
            } else {
                Table::Skipped
            };
            continue;
        }
        if squeezed.starts_with("STEP") {
            match last_number() {
                Some(number) => step = number,
                None => skips.add("unreadable step numbers", n),
            }
            mode = None;
            table = Table::None;
        } else if squeezed.starts_with("EIGENVALUENUMBER") {
            mode = last_number();
            table = Table::None;
            if mode.is_none() {
                // No shape has number 0, so the tables that follow match no set.
                skips.add("unreadable eigenvalue numbers", n);
                mode = Some(0);
            }
        } else if squeezed == "EIGENVALUEOUTPUT" {
            headings += 1;
            (table, rows) = (Table::Frequencies, 0);
        } else if squeezed == "BUCKLINGFACTOROUTPUT" {
            headings += 1;
            (table, rows) = (Table::Buckling, 0);
        } else if squeezed.starts_with("PARTICIPATIONFACTORS")
            || (letter_spaced && table == Table::None)
        {
            (table, rows) = (Table::Skipped, 0);
        } else {
            let fields: Vec<&str> = trimmed.split_whitespace().collect();
            let starts_a_row = fields.first().is_some_and(|f| {
                f.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
            });
            let values = fields.iter().filter(|f| is_value_like(f)).count();
            if table == Table::Skipped {
                rows += usize::from(starts_a_row);
                continue;
            }
            if table == Table::None {
                if values >= 2 {
                    skips.add("rows outside any recognised table", n);
                }
                continue;
            }
            if !starts_a_row {
                // Column headings, or a row whose first field is damaged.
                if values > 0 {
                    skips.add("unreadable .dat rows", n);
                }
                continue;
            }
            rows += 1;
            let value = |i: usize| fields.get(i).and_then(|f| real(f));
            let id = |i: usize| fields.get(i).and_then(|f| f.parse::<u32>().ok());
            let triple = |from: usize| Some([value(from)?, value(from + 1)?, value(from + 2)?]);
            // `None` when a field of the row cannot be read.
            let mut row = || -> Option<()> {
                match table {
                    Table::Displacements | Table::Forces => {
                        let tables = if table == Table::Displacements {
                            &mut dat.displacements
                        } else {
                            &mut dat.forces
                        };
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
                        let values = [
                            value(2)?,
                            value(3)?,
                            value(4)?,
                            value(5)?,
                            value(6)?,
                            value(7)?,
                        ];
                        if let Some(t) = dat.stresses.last_mut() {
                            t.rows.push(StressRow {
                                element: id(0)?,
                                point: id(1)?,
                                values,
                            });
                        }
                    }
                    // Mode, eigenvalue, rad/time, cycles/time, imaginary part.
                    Table::Frequencies if fields.len() < 5 => return None,
                    Table::Frequencies => dat.eigenfrequencies.push(Eigenfrequency {
                        step,
                        index: id(0)?,
                        eigenvalue: value(1)?,
                        frequency_hz: value(3)?,
                    }),
                    Table::Buckling => dat.buckling_factors.push(BucklingFactor {
                        step,
                        index: id(0)?,
                        factor: value(1)?,
                    }),
                    Table::None | Table::Skipped => {}
                }
                Some(())
            };
            if row().is_none() {
                skips.add("unreadable .dat rows", n);
            }
        }
    }
    skips.report(&mut dat.warnings);
    if headings == 0 {
        dat.warnings
            .push("no result tables were found in the .dat file".into());
    }
    Ok(dat)
}
