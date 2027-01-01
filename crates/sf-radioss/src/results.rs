//! The animation states of a run, converted to VTK, into FEMOS's results:
//! one result set for each state, at the time the file carries.

use std::collections::BTreeMap;

use sf_model::results::names;
use sf_model::{
    Analysis, Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet, Results,
};

use crate::vtk::{self, Array, Grid};

/// `value(index)` for each entity of `index_of`, as an output vector.
fn vector(
    name: String,
    quantity: Quantity,
    location: Location,
    index_of: &BTreeMap<Id, usize>,
    value: impl Fn(usize) -> Option<f64>,
) -> OutputVector {
    let pairs: Vec<(Id, f64)> = index_of
        .iter()
        .filter_map(|(&id, &i)| Some((id, value(i)?)))
        .collect();
    OutputVector {
        name,
        quantity,
        location,
        ids: pairs.iter().map(|p| p.0).collect(),
        values: pairs.iter().map(|p| p.1).collect(),
    }
}

/// The ids an id array gives, kept where the model has them.
fn ids(array: Option<&Array>, known: impl Fn(Id) -> bool) -> BTreeMap<Id, usize> {
    let mut out = BTreeMap::new();
    for (i, &v) in array.into_iter().flat_map(|a| &a.values).enumerate() {
        if v >= 1.0 && v <= f64::from(u32::MAX) && v.fract() == 0.0 {
            let id = v as Id;
            if known(id) {
                out.entry(id).or_insert(i);
            }
        }
    }
    out
}

/// Results from the converted animation files of a run, in the order of their
/// numbers.
pub fn read_results(
    states: &[&str],
    model: &Model,
    analysis: &Analysis,
) -> Result<(Results, Vec<String>), String> {
    if states.is_empty() {
        return Err("the Engine wrote no animation state".to_string());
    }
    let subcase = analysis.subcases.first().map_or(1, |s| s.id);
    let mut sets = Vec::new();
    let mut warnings = Vec::new();
    for (number, text) in (1..).zip(states) {
        let grid = vtk::parse(text).map_err(|e| format!("state {number}: {e}"))?;
        let Some(time) = grid.time else {
            return Err(format!("state {number} carries no time"));
        };
        let nodes = ids(Grid::find(&grid.point_data, "NODE_ID"), |id| {
            model.nodes.contains_key(&id)
        });
        let elements = ids(Grid::find(&grid.cell_data, "ELEMENT_ID"), |id| {
            model.elements.contains_key(&id)
        });
        if nodes.is_empty() {
            return Err(format!("state {number} names no node of the model"));
        }
        let mut vectors = Vec::new();
        if let Some(d) = Grid::find(&grid.point_data, "Displacement").filter(|a| a.components == 3)
        {
            let get = |i: usize, k: usize| d.values.get(i * 3 + k).copied();
            for (k, name) in [names::T1, names::T2, names::T3].into_iter().enumerate() {
                vectors.push(vector(
                    name.into(),
                    Quantity::Displacement,
                    Location::Node,
                    &nodes,
                    |i| get(i, k),
                ));
            }
            vectors.push(vector(
                names::T_TOTAL.into(),
                Quantity::Displacement,
                Location::Node,
                &nodes,
                |i| Some(get(i, 0)?.hypot(get(i, 1)?).hypot(get(i, 2)?)),
            ));
        } else {
            return Err(format!("state {number} holds no displacement"));
        }
        for array in &grid.cell_data {
            let name = array.name.to_ascii_lowercase();
            if array.components == 1 && name.contains("von") && name.contains("mises") {
                vectors.push(vector(
                    names::solid(names::VON_MISES_STRESS),
                    Quantity::Stress,
                    Location::Element,
                    &elements,
                    |i| array.values.get(i).copied(),
                ));
            }
        }
        sets.push(ResultSet {
            title: format!("Time {time}"),
            subcase,
            kind: ResultKind::Step { time },
            vectors,
            provenance: None,
            grid_forces: Vec::new(),
        });
    }
    if let sf_model::AnalysisKind::Transient { steps, .. } = analysis.kind {
        if sets.len() as u64 != u64::from(steps) + 1 {
            warnings.push(format!(
                "{} states were written where {} were asked for (time zero included)",
                sets.len(),
                u64::from(steps) + 1
            ));
        }
    }
    Ok((Results { sets }, warnings))
}
