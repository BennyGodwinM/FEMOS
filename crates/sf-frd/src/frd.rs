//! Parser for the fixed-width ASCII `.frd` layout. Knows nothing about the
//! model; values are read by column, never by splitting on blanks.

use crate::{Error, Skips};
use sf_model::Id;
use std::collections::{BTreeMap, BTreeSet};
use std::iter::Enumerate;
use std::str::Lines;

pub(crate) struct FrdElement {
    pub id: Id,
    /// FRD type code: 1..=6 solids, 7..=10 shells, 11..=12 lines.
    pub kind: u32,
    pub nodes: Vec<Id>,
}

/// Most components a result block may name (CalculiX writes at most a dozen).
const MAX_COMPONENTS: usize = 64;
/// Most nodes an element may list (the largest FRD element has 20).
const MAX_ELEMENT_NODES: usize = 64;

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
    Error::Parse {
        line: line + 1,
        message: message.into(),
    }
}

fn column(line: &str, from: usize, to: usize) -> &str {
    let to = to.min(line.len());
    line.get(from.min(to)..to).unwrap_or("").trim()
}

fn number<T: std::str::FromStr>(n: usize, text: &str, what: &str) -> Result<T, Error> {
    text.parse()
        .map_err(|_| bad(n, format!("cannot read {what} from '{text}'")))
}

/// `None` for text that is not a finite number (`NaN`, `1.0E+999`, `****`).
fn finite(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The record format flag (0 short, 1 long, 2 binary) that ends a block header.
fn id_width(n: usize, header: &str) -> Result<usize, Error> {
    match header.trim_end().chars().last() {
        Some('0') => Ok(5),
        Some('1') => Ok(10),
        Some('2') => Err(bad(
            n,
            "binary .frd blocks are not supported; write ASCII output",
        )),
        _ => Err(bad(n, "block header has no format flag")),
    }
}

/// Block headers are fixed width; another length means shifted columns.
fn check_header(n: usize, header: &str, width: usize, warnings: &mut Vec<String>) {
    if header.trim_end().len() != width {
        warnings.push(format!(
            "line {}: block header is not {width} columns wide; it may be misread",
            n + 1
        ));
    }
}

/// Appends the E12.5 fields of `line` starting at byte `from`. False if one of
/// them is not a finite number.
fn values(line: &str, from: usize, out: &mut Vec<f64>) -> bool {
    let end = line.trim_end().len();
    let mut at = from;
    while at < end {
        let Some(value) = finite(column(line, at, at + 12)) else {
            return false;
        };
        out.push(value);
        at += 12;
    }
    true
}

pub(crate) fn parse(text: &str, warnings: &mut Vec<String>) -> Result<Frd, Error> {
    let mut frd = Frd::default();
    let mut skips = Skips::default();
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
            let readable = match key {
                "STEP" => {
                    // Counter, increment, step: fewer fields would pass an
                    // increment off as the step.
                    params.step = rest.get(2).and_then(|t| t.parse().ok());
                    params.step.is_some()
                }
                "MODE" => {
                    params.mode = rest.first().and_then(|t| t.parse().ok());
                    params.mode.is_some()
                }
                "GK" => {
                    params.gk = rest.first().and_then(|t| finite(t));
                    params.gk.is_some()
                }
                "GM" => {
                    params.gm = rest.first().and_then(|t| finite(t));
                    params.gm.is_some()
                }
                _ => true,
            };
            if !readable {
                skips.add("unreadable 1P parameters", n);
            }
        } else if line.starts_with("    1") {
            recognised = true;
        } else if line.starts_with("    2C") {
            recognised = true;
            check_header(n, line, 74, warnings);
            node_block(&mut lines, id_width(n, line)?, &mut frd, &mut skips)?;
        } else if line.starts_with("    3C") {
            recognised = true;
            check_header(n, line, 74, warnings);
            element_block(&mut lines, id_width(n, line)?, &mut frd, &mut skips)?;
        } else if line.starts_with("  100C") {
            recognised = true;
            check_header(n, line, 75, warnings);
            let block = result_block(
                &mut lines,
                n,
                line,
                &std::mem::take(&mut params),
                &mut skips,
                warnings,
            )?;
            frd.blocks.extend(block);
        } else if line.starts_with(" 9999") {
            finished = true;
            if let Some((m, _)) = lines.by_ref().find(|(_, l)| !l.trim().is_empty()) {
                warnings.push(format!(
                    "line {}: content after the end marker (9999) was ignored",
                    m + 1
                ));
            }
            break;
        } else if line.starts_with(" -") {
            stray += 1;
        } else if !line.trim().is_empty() {
            let start: String = line.trim().chars().take(80).collect();
            warnings.push(format!("line {}: unknown block skipped: '{start}'", n + 1));
            for (_, l) in lines.by_ref() {
                if l.starts_with(" -3") {
                    break;
                }
            }
        }
    }
    if !recognised {
        return Err(bad(
            0,
            "not a CalculiX .frd file (no header or data blocks)",
        ));
    }
    skips.report(warnings);
    if stray > 0 {
        warnings.push(format!("{stray} data lines outside any block were ignored"));
    }
    if !finished {
        warnings.push("the .frd file has no end marker (9999); it may be incomplete".into());
    }
    Ok(frd)
}

fn node_block(
    lines: &mut Iter,
    width: usize,
    frd: &mut Frd,
    skips: &mut Skips,
) -> Result<(), Error> {
    let mut xyz = Vec::with_capacity(3);
    for (n, line) in lines {
        if line.starts_with(" -3") {
            break;
        }
        if !line.starts_with(" -1") {
            return Err(bad(n, "unexpected line in the node block"));
        }
        let id = column(line, 3, 3 + width).parse::<Id>();
        xyz.clear();
        let readable = values(line, 3 + width, &mut xyz);
        match (id, readable, xyz.as_slice()) {
            (Ok(id), true, &[x, y, z]) => {
                frd.nodes.insert(id, [x, y, z]);
            }
            _ => skips.add("unreadable node records", n),
        }
    }
    Ok(())
}

fn element_block(
    lines: &mut Iter,
    width: usize,
    frd: &mut Frd,
    skips: &mut Skips,
) -> Result<(), Error> {
    // The element the `-2` lines belong to is damaged: ignore them.
    let mut skipping = false;
    for (n, line) in lines {
        if line.starts_with(" -3") {
            break;
        }
        if line.starts_with(" -1") {
            let id = column(line, 3, 3 + width).parse::<Id>();
            let kind = column(line, 3 + width, 8 + width).parse::<u32>();
            skipping = true;
            // Number, then type, group and material in five columns each.
            let fits = line.trim_end().len() == 3 + width + 15;
            match (id, kind) {
                (Ok(id), Ok(kind @ 1..=12)) if fits => {
                    frd.elements.push(FrdElement {
                        id,
                        kind,
                        nodes: Vec::new(),
                    });
                    skipping = false;
                }
                _ => skips.add("unreadable element records", n),
            }
        } else if line.starts_with(" -2") {
            if skipping {
                continue;
            }
            let element = frd
                .elements
                .last_mut()
                .ok_or_else(|| bad(n, "element nodes before an element"))?;
            let end = line.trim_end().len();
            if end.saturating_sub(3) % width != 0 {
                skips.add("elements with unreadable or too many nodes", n);
                frd.elements.pop();
                skipping = true;
                continue;
            }
            let mut at = 3;
            while at < end {
                match column(line, at, at + width).parse() {
                    Ok(node) if element.nodes.len() < MAX_ELEMENT_NODES => element.nodes.push(node),
                    _ => {
                        skips.add("elements with unreadable or too many nodes", n);
                        frd.elements.pop();
                        skipping = true;
                        break;
                    }
                }
                at += width;
            }
        } else {
            return Err(bad(n, "unexpected line in the element block"));
        }
    }
    Ok(())
}

/// A component record being assembled from a `-1` line and its `-2` lines.
struct Record {
    line: usize,
    id: Id,
    values: Vec<f64>,
}

/// Keeps a finished record if it matches the component list. True if it does
/// not because of its length.
fn keep(
    record: &mut Option<Record>,
    block: &mut Block,
    seen: &mut BTreeSet<Id>,
    skips: &mut Skips,
) -> bool {
    let Some(record) = record.take() else {
        return false;
    };
    let want = block.comps.len();
    let misaligned = record.values.len() != want;
    // A record of the wrong length would misalign the vectors.
    if record.values.len() < want {
        skips.add("incomplete result records", record.line);
    } else if record.values.len() > want {
        skips.add(
            "result records with more values than components",
            record.line,
        );
    } else if !seen.insert(record.id) {
        skips.add("repeated result records for one node", record.line);
    } else {
        block.rows.push((record.id, record.values));
    }
    misaligned
}

fn result_block(
    lines: &mut Iter,
    at: usize,
    header: &str,
    params: &Params,
    skips: &mut Skips,
    warnings: &mut Vec<String>,
) -> Result<Option<Block>, Error> {
    let width = id_width(at, header)?;
    let eigenvalue = match (params.gk, params.gm) {
        (Some(k), Some(m)) => {
            let ratio = k / m;
            if !ratio.is_finite() {
                warnings.push(format!(
                    "line {}: generalized stiffness / mass is not a finite number",
                    at + 1
                ));
            }
            ratio.is_finite().then_some(ratio)
        }
        _ => None,
    };
    let value: f64 = number(at, column(header, 12, 24), "the block value")?;
    // Its square times 4 pi^2 is the eigenvalue of a mode, so bound it.
    if !value.is_finite() || value.abs() > 1e150 {
        return Err(bad(at, "the block value is not a usable number"));
    }
    let mut block = Block {
        step: params.step.unwrap_or(1),
        value,
        ictype: number(at, column(header, 56, 58), "the analysis type")?,
        numstp: number(at, column(header, 58, 63), "the step number")?,
        mode: params.mode,
        eigenvalue,
        name: String::new(),
        comps: Vec::new(),
        rows: Vec::new(),
    };
    let mut record: Option<Record> = None;
    let mut seen = BTreeSet::new();
    // The `-5` lines, to point at when records disagree with them.
    let mut definitions = Vec::new();
    let mut misaligned = false;
    for (n, line) in lines {
        if line.starts_with(" -3") {
            misaligned |= keep(&mut record, &mut block, &mut seen, skips);
            if misaligned {
                let lines: Vec<String> = definitions
                    .iter()
                    .take(MAX_COMPONENTS)
                    .map(usize::to_string)
                    .collect();
                warnings.push(format!(
                    "{}: records do not match the components defined at line {}",
                    block.name,
                    lines.join(", ")
                ));
            }
            if block.name.is_empty() {
                warnings.push(format!(
                    "line {}: result block without a -4 line skipped",
                    at + 1
                ));
                return Ok(None);
            }
            return Ok(Some(block));
        }
        if line.starts_with(" -4") {
            block.name = column(line, 5, 13).to_string();
        } else if line.starts_with(" -5") {
            definitions.push(n + 1);
            // Five integer fields of width 5 follow the name.
            let damaged = (13..38).step_by(5).any(|from| {
                let field = column(line, from, from + 5);
                !field.is_empty() && field.parse::<u32>().is_err()
            });
            if damaged {
                skips.add(
                    "unreadable component definitions (read as far as possible)",
                    n,
                );
            }
            // IEXIST = 1 marks a component that viewers compute and the file does not store.
            if column(line, 33, 38) != "1" {
                if block.comps.len() >= MAX_COMPONENTS {
                    return Err(bad(n, "a result block names too many components"));
                }
                block.comps.push(column(line, 5, 13).to_string());
            }
        } else if line.starts_with(" -1") {
            misaligned |= keep(&mut record, &mut block, &mut seen, skips);
            let mut row = Vec::with_capacity(block.comps.len());
            match (
                column(line, 3, 3 + width).parse(),
                values(line, 3 + width, &mut row),
            ) {
                (Ok(id), true) => {
                    record = Some(Record {
                        line: n,
                        id,
                        values: row,
                    })
                }
                _ => skips.add("unreadable result records", n),
            }
        } else if line.starts_with(" -2") {
            match &mut record {
                // A record can never need more lines than it has components.
                Some(r) if r.values.len() <= MAX_COMPONENTS => {
                    if !values(line, 3 + width, &mut r.values) {
                        skips.add("unreadable result records", n);
                        record = None;
                    }
                }
                Some(_) => {}
                None => skips.add("continuation lines without a record", n),
            }
        } else {
            return Err(bad(n, "unexpected line in a result block"));
        }
    }
    warnings.push(format!(
        "result block {} is not terminated; it was dropped as incomplete",
        block.name
    ));
    Ok(None)
}
