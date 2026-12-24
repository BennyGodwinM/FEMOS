//! The text listing of `IMPR_RESU(FORMAT='RESULTAT')` into FEMOS's results.
//!
//! The layout read is the one shown in U1.05.00 (section 4) and U4.91.01: a
//! heading `CHAMP AUX NOEUDS DE NOM SYMBOLIQUE <field>`, a line with
//! `NUMERO D'ORDRE` and the access parameters (`INST`, `NUME_MODE`, `FREQ`),
//! a column line `NOEUD <components>` and one row per node. U4.91.01 says the
//! layout of this format is not fixed: the wrapping of wide rows, the parameter
//! name `CHAR_CRIT` of a buckling mode and the sign taken for the buckling
//! factor are unverified without the executable.

use std::collections::BTreeMap;

use sf_model::results::names;
use sf_model::{
    Analysis, AnalysisKind, Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet,
    Results,
};

const HEADING: &str = "CHAMP AUX NOEUDS DE NOM SYMBOLIQUE";
const COMPONENTS: &[&str] = &["DX", "DY", "DZ", "DRX", "DRY", "DRZ", "TEMP"];

/// One nodal field of one order number.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Block {
    pub field: String,
    pub order: u32,
    pub frequency: Option<f64>,
    pub critical: Option<f64>,
    /// Values by node id and component name.
    pub values: BTreeMap<Id, BTreeMap<String, f64>>,
}

/// The number that follows `key` on a line, with or without a colon.
fn after(line: &str, key: &str) -> Option<f64> {
    let rest = line.split_once(key)?.1;
    rest.trim_start_matches([' ', ':', '='])
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// The nodal fields of a listing. Blocks of one field and order are joined.
pub fn parse_listing(text: &str) -> Result<Vec<Block>, String> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut current: Option<Block> = None;
    let mut columns: Vec<String> = Vec::new();
    // A row that does not yet have a value for every column.
    let mut row: Option<(Id, Vec<f64>)> = None;

    fn close(blocks: &mut Vec<Block>, current: &mut Option<Block>) {
        let Some(block) = current.take() else {
            return;
        };
        match blocks
            .iter_mut()
            .find(|b| b.field == block.field && b.order == block.order)
        {
            Some(b) => {
                for (node, values) in block.values {
                    b.values.entry(node).or_default().extend(values);
                }
            }
            None => blocks.push(block),
        }
    }
    let unfinished = |row: &Option<(Id, Vec<f64>)>| match row {
        Some((node, _)) => Err(format!(
            "the listing ends the row of node {node} before its last value"
        )),
        None => Ok(()),
    };

    for line in text.lines().map(str::trim) {
        if let Some((_, field)) = line.split_once(HEADING) {
            unfinished(&row)?;
            close(&mut blocks, &mut current);
            current = Some(Block {
                field: field.split_whitespace().next().unwrap_or("").to_string(),
                ..Block::default()
            });
            columns.clear();
            continue;
        }
        let Some(block) = current.as_mut() else {
            continue;
        };
        if line.is_empty() {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if words[0] == "NOEUD" {
            unfinished(&row)?;
            columns = words[1..].iter().map(|w| w.to_string()).collect();
            continue;
        }
        // A column line that runs on.
        if row.is_none() && !columns.is_empty() && words.iter().all(|w| COMPONENTS.contains(w)) {
            columns.extend(words.iter().map(|w| w.to_string()));
            continue;
        }
        if columns.is_empty() {
            if let Some(order) = after(line, "NUMERO D'ORDRE") {
                block.order = order as u32;
            }
            block.frequency = after(line, "FREQ").or(block.frequency);
            block.critical = after(line, "CHAR_CRIT").or(block.critical);
            continue;
        }
        let node = words[0]
            .strip_prefix('N')
            .and_then(|d| d.parse::<Id>().ok());
        let first = usize::from(node.is_some());
        let numbers: Option<Vec<f64>> = words[first..].iter().map(|w| w.parse().ok()).collect();
        match (node, numbers, row.is_some()) {
            (Some(node), Some(numbers), false) => row = Some((node, numbers)),
            (None, Some(numbers), true) => {
                if let Some(r) = row.as_mut() {
                    r.1.extend(numbers);
                }
            }
            _ => {
                // Anything else ends the table.
                unfinished(&row)?;
                close(&mut blocks, &mut current);
                columns.clear();
                continue;
            }
        }
        if row.as_ref().is_some_and(|r| r.1.len() >= columns.len()) {
            if let Some((node, numbers)) = row.take() {
                if numbers.len() != columns.len() {
                    return Err(format!("the row of node {node} has too many values"));
                }
                block
                    .values
                    .entry(node)
                    .or_default()
                    .extend(columns.iter().cloned().zip(numbers));
            }
        }
    }
    unfinished(&row)?;
    close(&mut blocks, &mut current);
    blocks.retain(|b| !b.values.is_empty());
    Ok(blocks)
}

/// One vector per component found, and the magnitude of the three.
fn triple(
    out: &mut Vec<OutputVector>,
    block: &Block,
    components: [&str; 3],
    vector_names: [&str; 4],
    quantity: Quantity,
) {
    let mut ids = Vec::new();
    let mut values: [Vec<f64>; 4] = Default::default();
    for (&id, row) in &block.values {
        if components.iter().all(|c| !row.contains_key(*c)) {
            continue;
        }
        let v = components.map(|c| row.get(c).copied().unwrap_or(0.0));
        ids.push(id);
        for k in 0..3 {
            values[k].push(v[k]);
        }
        values[3].push(v.iter().map(|x| x * x).sum::<f64>().sqrt());
    }
    if ids.is_empty() {
        return;
    }
    for (name, values) in vector_names.into_iter().zip(values) {
        out.push(OutputVector {
            name: name.to_string(),
            quantity,
            location: Location::Node,
            ids: ids.clone(),
            values,
        });
    }
}

fn motion(out: &mut Vec<OutputVector>, block: &Block) {
    triple(
        out,
        block,
        ["DX", "DY", "DZ"],
        [names::T1, names::T2, names::T3, names::T_TOTAL],
        Quantity::Displacement,
    );
    triple(
        out,
        block,
        ["DRX", "DRY", "DRZ"],
        [names::R1, names::R2, names::R3, names::R_TOTAL],
        Quantity::Rotation,
    );
}

/// Results on the model's ids from the listing of one run.
pub fn read_results(
    listing: &str,
    model: &Model,
    analysis: &Analysis,
) -> Result<(Results, Vec<String>), String> {
    let mut warnings = Vec::new();
    let mut blocks = parse_listing(listing)?;
    let mut unknown = false;
    for b in &mut blocks {
        let before = b.values.len();
        b.values.retain(|id, _| model.nodes.contains_key(id));
        unknown |= b.values.len() != before;
    }
    if unknown {
        warnings.push("the listing names nodes the model does not have".to_string());
    }
    let subcase = analysis.subcases.first().map_or(1, |s| s.id);
    let mut sets = Vec::new();
    let mut set = |title: String, kind: ResultKind, vectors: Vec<OutputVector>| {
        if !vectors.is_empty() {
            sets.push(ResultSet {
                title,
                subcase,
                kind,
                vectors,
                provenance: None,
                grid_forces: Vec::new(),
            });
        }
    };
    let displacements = blocks.iter().filter(|b| b.field == "DEPL");
    match analysis.kind {
        AnalysisKind::Modes { count, .. } => {
            for (index, b) in (1..=count).zip(displacements) {
                let frequency_hz = b
                    .frequency
                    .ok_or_else(|| format!("mode {index} has no frequency in the listing"))?;
                let mut vectors = Vec::new();
                motion(&mut vectors, b);
                let eigenvalue = (std::f64::consts::TAU * frequency_hz).powi(2);
                set(
                    format!("Mode {index}, {frequency_hz} Hz"),
                    ResultKind::Mode {
                        index,
                        frequency_hz,
                        eigenvalue,
                    },
                    vectors,
                );
            }
        }
        AnalysisKind::Buckling { count } => {
            for (index, b) in (1..=count).zip(displacements) {
                // Code_Aster's critical value is taken as minus the load factor.
                let factor = -b
                    .critical
                    .ok_or_else(|| format!("buckling mode {index} has no CHAR_CRIT"))?;
                let mut vectors = Vec::new();
                motion(&mut vectors, b);
                set(
                    format!("Buckling mode {index}, factor {factor}"),
                    ResultKind::Buckling { index, factor },
                    vectors,
                );
            }
        }
        AnalysisKind::SteadyHeat => {
            if let Some(b) = blocks.iter().find(|b| b.field == "TEMP") {
                let (ids, values): (Vec<Id>, Vec<f64>) = b
                    .values
                    .iter()
                    .filter_map(|(&id, row)| Some((id, *row.get("TEMP")?)))
                    .unzip();
                let vectors = if ids.is_empty() {
                    Vec::new()
                } else {
                    vec![OutputVector {
                        name: names::TEMPERATURE.to_string(),
                        quantity: Quantity::Temperature,
                        location: Location::Node,
                        ids,
                        values,
                    }]
                };
                set("Steady heat".to_string(), ResultKind::Static, vectors);
            }
        }
        _ => {
            let mut vectors = Vec::new();
            for b in blocks.iter() {
                match b.field.as_str() {
                    "DEPL" => motion(&mut vectors, b),
                    "REAC_NODA" => {
                        triple(
                            &mut vectors,
                            b,
                            ["DX", "DY", "DZ"],
                            [names::CF1, names::CF2, names::CF3, names::CF_TOTAL],
                            Quantity::ConstraintForce,
                        );
                        triple(
                            &mut vectors,
                            b,
                            ["DRX", "DRY", "DRZ"],
                            [names::CM1, names::CM2, names::CM3, names::CM_TOTAL],
                            Quantity::ConstraintMoment,
                        );
                    }
                    _ => {}
                }
            }
            set(format!("Subcase {subcase}"), ResultKind::Static, vectors);
        }
    }
    if sets.is_empty() {
        return Err("the listing holds no nodal results".to_string());
    }
    Ok((Results { sets }, warnings))
}
