//! VTU files and the log into FEMOS's results.
//!
//! The array names are those ElmerSolver 26.1 writes: `displacement`,
//! `temperature`, `vonmises` and `stress_xx` to `stress_xz`, with
//! `EigenMode<n>` appended for modes. Names are matched without regard to case.

use std::collections::BTreeMap;

use sf_model::results::names;
use sf_model::{
    Analysis, AnalysisKind, Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet,
    Results, V3,
};

use crate::{eigenvalues, vtu};

/// The content of one VTU file.
pub struct Step<'a> {
    pub file: &'a [u8],
}

/// Nodes sorted by x, to find the node at a point.
struct Finder {
    sorted: Vec<(f64, Id, V3)>,
    ids: Vec<(Id, V3)>,
    tolerance: f64,
}

impl Finder {
    fn new(model: &Model) -> Finder {
        let positions = model.node_positions();
        // The nodes of solid elements, in the order the writer numbers them.
        let used: std::collections::BTreeSet<Id> = model
            .elements
            .values()
            .filter(|e| e.kind.shape() == sf_model::topology::Shape::Solid)
            .flat_map(|e| e.nodes.iter().copied())
            .collect();
        let ids: Vec<(Id, V3)> = used
            .iter()
            .filter_map(|&id| positions.get(&id).map(|&p| (id, p)))
            .collect();
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for (_, p) in &ids {
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        let size = (0..3).map(|k| (high[k] - low[k]).max(0.0)).sum::<f64>();
        let tolerance = if size.is_finite() && size > 0.0 {
            size * 1e-6
        } else {
            1e-9
        };
        let mut sorted: Vec<(f64, Id, V3)> = ids.iter().map(|&(id, p)| (p[0], id, p)).collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        Finder {
            sorted,
            ids,
            tolerance,
        }
    }

    fn at(&self, index: usize, p: V3) -> Option<Id> {
        let distance = |q: V3| (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f64::max);
        if let Some(&(id, q)) = self.ids.get(index) {
            if distance(q) <= self.tolerance {
                return Some(id);
            }
        }
        let first = self.sorted.partition_point(|e| e.0 < p[0] - self.tolerance);
        self.sorted[first..]
            .iter()
            .take_while(|e| e.0 <= p[0] + self.tolerance)
            .find(|e| distance(e.2) <= self.tolerance)
            .map(|e| e.1)
    }
}

/// "displacement EigenMode3" -> ("displacement", Some(3)).
fn split_name(name: &str) -> (String, Option<u32>) {
    let lower = name.to_ascii_lowercase();
    match lower.split_once(" eigenmode") {
        Some((base, n)) => (base.trim().to_string(), n.trim().parse().ok()),
        None => (lower.trim().to_string(), None),
    }
}

/// `columns` of a nodal array as output vectors over the nodes found.
fn vector(
    out: &mut Vec<OutputVector>,
    name: String,
    quantity: Quantity,
    nodes: &BTreeMap<Id, usize>,
    value: impl Fn(usize) -> Option<f64>,
) {
    let pairs: Vec<(Id, f64)> = nodes
        .iter()
        .filter_map(|(&id, &point)| Some((id, value(point)?)))
        .collect();
    out.push(OutputVector {
        name,
        quantity,
        location: Location::Node,
        ids: pairs.iter().map(|p| p.0).collect(),
        values: pairs.iter().map(|p| p.1).collect(),
    });
}

fn vectors_of(array: &vtu::Array, base: &str, nodes: &BTreeMap<Id, usize>) -> Vec<OutputVector> {
    let c = array.components;
    let get = |point: usize, k: usize| array.values.get(point * c + k).copied();
    let mut out = Vec::new();
    match base {
        "displacement" if c == 3 => {
            for (k, name) in [names::T1, names::T2, names::T3].into_iter().enumerate() {
                vector(&mut out, name.into(), Quantity::Displacement, nodes, |p| {
                    get(p, k)
                });
            }
            vector(
                &mut out,
                names::T_TOTAL.into(),
                Quantity::Displacement,
                nodes,
                |p| Some(get(p, 0)?.hypot(get(p, 1)?).hypot(get(p, 2)?)),
            );
        }
        "temperature" if c == 1 => vector(
            &mut out,
            names::TEMPERATURE.into(),
            Quantity::Temperature,
            nodes,
            |p| get(p, 0),
        ),
        "vonmises" if c == 1 => vector(
            &mut out,
            names::solid(names::VON_MISES_STRESS),
            Quantity::Stress,
            nodes,
            |p| get(p, 0),
        ),
        // What ElmerSolver 26.1 writes: one array per component.
        "stress_xx" | "stress_yy" | "stress_zz" | "stress_xy" | "stress_yz" | "stress_xz"
            if c == 1 =>
        {
            let what = match base {
                "stress_xx" => names::X_NORMAL_STRESS,
                "stress_yy" => names::Y_NORMAL_STRESS,
                "stress_zz" => names::Z_NORMAL_STRESS,
                "stress_xy" => names::XY_SHEAR_STRESS,
                "stress_yz" => names::YZ_SHEAR_STRESS,
                _ => names::ZX_SHEAR_STRESS,
            };
            vector(&mut out, names::solid(what), Quantity::Stress, nodes, |p| {
                get(p, 0)
            });
        }
        // One array of six, should a build write it so: xx, yy, zz, xy, yz, xz
        // (StressSolve.F90, IND).
        "stress" if c == 6 => {
            let what = [
                names::X_NORMAL_STRESS,
                names::Y_NORMAL_STRESS,
                names::Z_NORMAL_STRESS,
                names::XY_SHEAR_STRESS,
                names::YZ_SHEAR_STRESS,
                names::ZX_SHEAR_STRESS,
            ];
            for (k, w) in what.into_iter().enumerate() {
                vector(&mut out, names::solid(w), Quantity::Stress, nodes, |p| {
                    get(p, k)
                });
            }
        }
        _ => {}
    }
    out
}

/// Results from the VTU files of a run, in the order of their file numbers,
/// and the console log (eigenvalues).
pub fn read_results(
    steps: &[Step<'_>],
    stdout: &str,
    model: &Model,
    analysis: &Analysis,
) -> Result<(Results, Vec<String>), String> {
    if steps.is_empty() {
        return Err("no VTU file was written".to_string());
    }
    let finder = Finder::new(model);
    let subcase = analysis.subcases.first().map_or(1, |s| s.id);
    let values = eigenvalues(stdout);
    let mut sets = Vec::new();
    let mut warnings = Vec::new();
    for (step, s) in (1u32..).zip(steps) {
        let grid = vtu::parse(s.file)?;
        let mut nodes = BTreeMap::new();
        for (i, &p) in grid.points.iter().enumerate() {
            if let Some(id) = finder.at(i, p) {
                nodes.entry(id).or_insert(i);
            }
        }
        if nodes.len() < finder.ids.len() {
            return Err(format!(
                "only {} of {} nodes were found among the points of the VTU file",
                nodes.len(),
                finder.ids.len()
            ));
        }
        let mut by_mode: BTreeMap<u32, Vec<OutputVector>> = BTreeMap::new();
        for array in &grid.point_data {
            let (base, mode) = split_name(&array.name);
            let found = vectors_of(array, &base, &nodes);
            if found.is_empty() {
                continue;
            }
            by_mode.entry(mode.unwrap_or(0)).or_default().extend(found);
        }
        if let AnalysisKind::Modes { .. } = analysis.kind {
            // Fields without a mode number belong to no mode.
            by_mode.remove(&0);
            for (index, vectors) in by_mode {
                let eigenvalue = values.iter().find(|v| v.0 == index).map(|v| v.1);
                if eigenvalue.is_none() {
                    warnings.push(format!(
                        "the log has no eigenvalue for mode {index}: its frequency is shown as 0"
                    ));
                }
                let eigenvalue = eigenvalue.unwrap_or(0.0);
                let frequency_hz = eigenvalue.max(0.0).sqrt() / std::f64::consts::TAU;
                sets.push(ResultSet {
                    title: format!("Mode {index}, {frequency_hz:.4} Hz"),
                    subcase,
                    kind: ResultKind::Mode {
                        index,
                        frequency_hz,
                        eigenvalue,
                    },
                    vectors,
                    provenance: None,
                    grid_forces: Vec::new(),
                });
            }
        } else {
            let (title, kind) = match analysis.kind {
                AnalysisKind::TransientHeat { time_step, .. } => {
                    let time = f64::from(step) * time_step;
                    (format!("Time {time}"), ResultKind::Step { time })
                }
                AnalysisKind::SteadyHeat => ("Steady heat".to_string(), ResultKind::Static),
                _ => (format!("Subcase {subcase}"), ResultKind::Static),
            };
            let vectors: Vec<OutputVector> = by_mode.into_values().flatten().collect();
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
        }
    }
    if sets.is_empty() {
        return Err("the VTU files hold no result FEMOS knows".to_string());
    }
    Ok((Results { sets }, warnings))
}
