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
        // Three components and their length, for each kind of nodal vector.
        let mut nodal = |array: &str, names: [&str; 4], quantity: Quantity, factor: f64| {
            let Some(a) = Grid::find(&grid.point_data, array).filter(|a| a.components == 3) else {
                return false;
            };
            let get = |i: usize, k: usize| a.values.get(i * 3 + k).map(|v| factor * v);
            for (k, name) in names[..3].iter().enumerate() {
                vectors.push(vector(
                    (*name).into(),
                    quantity,
                    Location::Node,
                    &nodes,
                    |i| get(i, k),
                ));
            }
            vectors.push(vector(
                names[3].into(),
                quantity,
                Location::Node,
                &nodes,
                |i| Some(get(i, 0)?.hypot(get(i, 1)?).hypot(get(i, 2)?)),
            ));
            true
        };
        let moved = nodal(
            "Displacement",
            [names::T1, names::T2, names::T3, names::T_TOTAL],
            Quantity::Displacement,
            1.0,
        );
        if !moved {
            return Err(format!("state {number} holds no displacement"));
        }
        nodal("Velocity", names::VELOCITY, Quantity::Other, 1.0);
        nodal(
            "Reaction_Forces",
            [names::CF1, names::CF2, names::CF3, names::CF_TOTAL],
            Quantity::ConstraintForce,
            REACTION_SIGN,
        );
        for array in &grid.cell_data {
            let name = array.name.to_ascii_lowercase();
            // Solid elements only: what the shell arrays (2DELEM_...) hold has
            // not been established.
            if array.components == 1 && name == "3delem_von_mises" {
                vectors.push(vector(
                    names::solid(names::VON_MISES_STRESS),
                    Quantity::Stress,
                    Location::Element,
                    &elements,
                    |i| array.values.get(i).copied(),
                ));
            }
            // A symmetric tensor, row by row, in the basic system.
            if array.components == 9 && name == "3delem_stress" {
                for (what, at) in [
                    (names::X_NORMAL_STRESS, 0),
                    (names::Y_NORMAL_STRESS, 4),
                    (names::Z_NORMAL_STRESS, 8),
                    (names::XY_SHEAR_STRESS, 1),
                    (names::YZ_SHEAR_STRESS, 5),
                    (names::ZX_SHEAR_STRESS, 2),
                ] {
                    vectors.push(vector(
                        names::solid(what),
                        Quantity::Stress,
                        Location::Element,
                        &elements,
                        |i| array.values.get(i * 9 + at).copied(),
                    ));
                }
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
    if let sf_model::AnalysisKind::Transient {
        time_step, steps, ..
    } = analysis.kind
    {
        // The Engine may add a state where the run ends, half an interval past
        // the last one asked for (see the writer): it is not one of them.
        let past = (f64::from(steps) + 0.5) * time_step * (1.0 - 1e-6);
        while sets.len() as u64 > u64::from(steps) + 1
            && matches!(sets.last().map(|s| &s.kind), Some(ResultKind::Step { time }) if *time >= past)
        {
            sets.pop();
        }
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

/// The solver's reaction is taken as it is written; the settled bar of the
/// benchmarks shows its sense.
const REACTION_SIGN: f64 = 1.0;
