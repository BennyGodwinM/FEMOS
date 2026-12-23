//! Parser for the fixed-width ASCII `.frd` layout. Knows nothing about the
//! model; values are read by column, never by splitting on blanks.

use crate::Error;
use sf_model::Id;
use std::collections::BTreeMap;
use std::iter::Enumerate;
use std::str::Lines;

pub(crate) struct FrdElement {
    pub id: Id,
    /// FRD type code: 1..=6 solids, 7..=10 shells, 11..=12 lines.
    pub kind: u32,
    pub nodes: Vec<Id>,
}

/// One `100C` result block.
pub(crate) struct Block {
    pub step: u32,
    pub ictype: u32,
    pub numstp: u32,
    /// Time, frequency in Hz or buckling factor, depending on `ictype`.
    pub value: f64,
    pub mode: Option<u32>,
    /// Generalized stiffness / mass, i.e. the eigenvalue of a mode.
    pub eigenvalue: Option<f64>,
    pub name: String,
    /// Names of the components stored in the records.
    pub comps: Vec<String>,
    pub rows: Vec<(Id, Vec<f64>)>,
}

#[derive(Default)]
pub(crate) struct Frd {
    pub nodes: BTreeMap<Id, [f64; 3]>,
    pub elements: Vec<FrdElement>,
    pub blocks: Vec<Block>,
}

/// `1P` parameters that precede a result block.
#[derive(Default)]
struct Params {
    step: Option<u32>,
    mode: Option<u32>,
    gk: Option<f64>,
    gm: Option<f64>,
}

type Iter<'a> = Enumerate<Lines<'a>>;

fn bad(line: usize, message: impl Into<String>) -> Error {
    Error::Parse { line: line + 1, message: message.into() }
}

fn column(line: &str, from: usize, to: usize) -> &str {
    let to = to.min(line.len());
    line.get(from.min(to)..to).unwrap_or("").trim()
}

fn number<T: std::str::FromStr>(n: usize, text: &str, what: &str) -> Result<T, Error> {
    text.parse().map_err(|_| bad(n, format!("cannot read {what} from '{text}'")))
}

/// The record format flag (0 short, 1 long, 2 binary) that ends a block header.
fn id_width(n: usize, header: &str) -> Result<usize, Error> {
    match header.trim_end().chars().last() {
        Some('0') => Ok(5),
        Some('1') => Ok(10),
        Some('2') => Err(bad(n, "binary .frd blocks are not supported; write ASCII output")),
        _ => Err(bad(n, "block header has no format flag")),
    }
}

/// Appends the E12.5 fields of `line` starting at byte `from`.
fn values(n: usize, line: &str, from: usize, out: &mut Vec<f64>) -> Result<(), Error> {
    let end = line.trim_end().len();
    let mut at = from;
    while at < end {
        out.push(number(n, column(line, at, at + 12), "a value")?);
        at += 12;
    }
    Ok(())
}

pub(crate) fn parse(text: &str, warnings: &mut Vec<String>) -> Result<Frd, Error> {
    let mut frd = Frd::default();
    let mut lines = text.lines().enumerate();
    let mut params = Params::default();
    let mut finished = false;
    let mut recognised = false;
    let mut stray = 0usize;
    while let Some((n, line)) = lines.next() {
        if line.starts_with("    1P") {
            let mut tokens = line.get(6..).unwrap_or("").split_whitespace();
            let key = tokens.next().unwrap_or("");
            let rest: Vec<&str> = tokens.collect();
            match key {
                "STEP" => params.step = rest.last().and_then(|t| t.parse().ok()),
                "MODE" => params.mode = rest.first().and_then(|t| t.parse().ok()),
                "GK" => params.gk = rest.first().and_then(|t| t.parse().ok()),
                "GM" => params.gm = rest.first().and_then(|t| t.parse().ok()),
                _ => {}
            }
        } else if line.starts_with("    1") {
            recognised = true;
        } else if line.starts_with("    2C") {
            recognised = true;
            node_block(&mut lines, id_width(n, line)?, &mut frd)?;
        } else if line.starts_with("    3C") {
            recognised = true;
            element_block(&mut lines, id_width(n, line)?, &mut frd)?;
        } else if line.starts_with("  100C") {
            recognised = true;
            let block = result_block(&mut lines, n, line, &std::mem::take(&mut params), warnings)?;
            frd.blocks.extend(block);
        } else if line.starts_with(" 9999") {
            finished = true;
            break;
        } else if line.starts_with(" -") {
            stray += 1;
        } else if !line.trim().is_empty() {
            warnings.push(format!("line {}: unknown block skipped: '{}'", n + 1, line.trim()));
            for (_, l) in lines.by_ref() {
                if l.starts_with(" -3") {
                    break;
                }
            }
        }
    }
    if !recognised {
        return Err(bad(0, "not a CalculiX .frd file (no header or data blocks)"));
    }
    if stray > 0 {
        warnings.push(format!("{stray} data lines outside any block were ignored"));
    }
    if !finished {
        warnings.push("the .frd file has no end marker (9999); it may be incomplete".into());
    }
    Ok(frd)
}

fn node_block(lines: &mut Iter, width: usize, frd: &mut Frd) -> Result<(), Error> {
    let mut xyz = Vec::with_capacity(3);
    for (n, line) in lines {
        if line.starts_with(" -3") {
            break;
        }
        if !line.starts_with(" -1") {
            return Err(bad(n, "unexpected line in the node block"));
        }
        let id = number(n, column(line, 3, 3 + width), "a node number")?;
        xyz.clear();
        values(n, line, 3 + width, &mut xyz)?;
        let &[x, y, z] = xyz.as_slice() else { return Err(bad(n, "a node needs three coordinates")) };
        frd.nodes.insert(id, [x, y, z]);
    }
    Ok(())
}

fn element_block(lines: &mut Iter, width: usize, frd: &mut Frd) -> Result<(), Error> {
    for (n, line) in lines {
        if line.starts_with(" -3") {
            break;
        }
        if line.starts_with(" -1") {
            let id = number(n, column(line, 3, 3 + width), "an element number")?;
            let kind = number(n, column(line, 3 + width, 8 + width), "an element type")?;
            frd.elements.push(FrdElement { id, kind, nodes: Vec::new() });
        } else if line.starts_with(" -2") {
            let element = frd.elements.last_mut().ok_or_else(|| bad(n, "element nodes before an element"))?;
            let end = line.trim_end().len();
            let mut at = 3;
            while at < end {
                element.nodes.push(number(n, column(line, at, at + width), "a node number")?);
                at += width;
            }
        } else {
            return Err(bad(n, "unexpected line in the element block"));
        }
    }
    Ok(())
}

fn result_block(lines: &mut Iter, at: usize, header: &str, params: &Params, warnings: &mut Vec<String>) -> Result<Option<Block>, Error> {
    let width = id_width(at, header)?;
    let eigenvalue = match (params.gk, params.gm) {
        (Some(k), Some(m)) if m != 0.0 => Some(k / m),
        _ => None,
    };
    let mut block = Block {
        step: params.step.unwrap_or(1),
        value: number(at, column(header, 12, 24), "the block value")?,
        ictype: number(at, column(header, 56, 58), "the analysis type")?,
        numstp: number(at, column(header, 58, 63), "the step number")?,
        mode: params.mode,
        eigenvalue,
        name: String::new(),
        comps: Vec::new(),
        rows: Vec::new(),
    };
    let mut short = 0usize;
    let finish = |block: &mut Block, short: &mut usize| {
        // A record shorter than the component list would misalign the vectors.
        let want = block.comps.len();
        let before = block.rows.len();
        block.rows.retain(|r| r.1.len() >= want);
        *short += before - block.rows.len();
    };
    for (n, line) in lines {
        if line.starts_with(" -3") {
            finish(&mut block, &mut short);
            if short > 0 {
                warnings.push(format!("{}: {short} incomplete records ignored", block.name));
            }
            if block.name.is_empty() {
                warnings.push(format!("line {}: result block without a -4 line skipped", at + 1));
                return Ok(None);
            }
            return Ok(Some(block));
        }
        if line.starts_with(" -4") {
            block.name = column(line, 5, 13).to_string();
        } else if line.starts_with(" -5") {
            // IEXIST = 1 marks a component that viewers compute and the file does not store.
            if column(line, 33, 38) != "1" {
                block.comps.push(column(line, 5, 13).to_string());
            }
        } else if line.starts_with(" -1") {
            let id = number(n, column(line, 3, 3 + width), "a node number")?;
            let mut row = Vec::with_capacity(block.comps.len());
            values(n, line, 3 + width, &mut row)?;
            block.rows.push((id, row));
        } else if line.starts_with(" -2") {
            let row = block.rows.last_mut().ok_or_else(|| bad(n, "continuation before a record"))?;
            values(n, line, 3 + width, &mut row.1)?;
        } else {
            return Err(bad(n, "unexpected line in a result block"));
        }
    }
    warnings.push(format!("result block {} is not terminated; it was dropped as incomplete", block.name));
    Ok(None)
}
