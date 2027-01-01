//! The animation states of a run, converted to VTK, into FEMOS's results:
//! one result set for each state, at the time the file carries.

use std::collections::BTreeMap;

use sf_model::results::names;
use sf_model::{
    Analysis, ElementKind, Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet,
    Results, V3,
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

const PLATE_STRESSES: [&str; 6] = [
    names::X_NORMAL_STRESS,
    names::Y_NORMAL_STRESS,
    names::XY_SHEAR_STRESS,
    names::MAJOR_PRINCIPAL_STRESS,
    names::MINOR_PRINCIPAL_STRESS,
    names::VON_MISES_STRESS,
];

/// Strain names as the CalculiX reader gives them.
const PLATE_STRAINS: [&str; 5] = [
    "X Normal Strain",
    "Y Normal Strain",
    "XY Tensor Shear Strain",
    "MajorPrn Strain",
    "MinorPrn Strain",
];

const SOLID_STRAINS: [&str; 6] = [
    "X Normal Strain",
    "Y Normal Strain",
    "Z Normal Strain",
    "XY Tensor Shear Strain",
    "YZ Tensor Shear Strain",
    "ZX Tensor Shear Strain",
];

/// The axes OpenRadioss gives the stresses of a shell in, `[x, y]` in basic.
/// Two directions in the element (the first two sides of a triangle from its
/// first node; the lines joining the middles of opposite sides of a
/// quadrilateral) are made perpendicular evenly: x and y lie 45 degrees on
/// either side of the line that halves the angle between them. Found on a
/// turned strip and confirmed on a skewed mesh in even tension
/// (`docs/BENCHMARKS.md`).
fn solver_axes(corners: &[V3]) -> Option<[V3; 2]> {
    let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let add = |a: V3, b: V3| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let (e1, e2) = match *corners {
        [a, b, c] => (sub(b, a), sub(c, a)),
        [a, b, c, d] => (sub(add(b, c), add(a, d)), sub(add(c, d), add(a, b))),
        _ => return None,
    };
    let (e1, e2) = (unit(e1)?, unit(e2)?);
    let z = unit(cross(e1, e2))?;
    let halving = unit(add(e1, e2))?;
    let x = unit(sub(halving, cross(z, halving)))?;
    Some([x, cross(z, x)])
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> Option<V3> {
    let n = dot(a, a).sqrt();
    (n > 0.0 && n.is_finite()).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

/// For each 3- and 4-node shell: cosine and sine of the angle from the
/// solver's x axis to the x axis of the element coordinate system.
fn shell_turns(model: &Model) -> BTreeMap<Id, (f64, f64)> {
    let positions = model.node_positions();
    model
        .elements
        .values()
        .filter(|e| matches!(e.kind, ElementKind::Quad4 | ElementKind::Tria3))
        .filter_map(|e| {
            let corners: Option<Vec<V3>> =
                e.nodes.iter().map(|n| positions.get(n).copied()).collect();
            let [x, y] = solver_axes(&corners?)?;
            let own = sf_model::topology::shell_frame(e, &positions)?;
            Some((e.id, (dot(own[0], x), dot(own[0], y))))
        })
        .collect()
}

/// `[xx, yy, xy]` turned by the angle of cosine and sine `turn`, then the
/// principal values and von Mises: x, y, xy, major, minor, von Mises.
fn plate_stress([xx, yy, xy]: [f64; 3], (c, s): (f64, f64)) -> [f64; 6] {
    let x = c * c * xx + s * s * yy + 2.0 * c * s * xy;
    let y = s * s * xx + c * c * yy - 2.0 * c * s * xy;
    let shear = c * s * (yy - xx) + (c * c - s * s) * xy;
    let (mean, radius) = (
        0.5 * (x + y),
        (0.25 * (x - y) * (x - y) + shear * shear).sqrt(),
    );
    let von_mises = (x * x - x * y + y * y + 3.0 * shear * shear).sqrt();
    [x, y, shear, mean + radius, mean - radius, von_mises]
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
    let turns = shell_turns(model);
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
            "Rotational_DOF",
            [names::R1, names::R2, names::R3, names::R_TOTAL],
            Quantity::Rotation,
            1.0,
        );
        nodal(
            "Reaction_Moments",
            [names::CM1, names::CM2, names::CM3, names::CM_TOTAL],
            Quantity::ConstraintMoment,
            REACTION_SIGN,
        );
        nodal(
            "Reaction_Forces",
            [names::CF1, names::CF2, names::CF3, names::CF_TOTAL],
            Quantity::ConstraintForce,
            REACTION_SIGN,
        );
        for array in &grid.cell_data {
            let name = array.name.to_ascii_lowercase();
            // Shells: the stress or strain (with tensor shear) of a surface,
            // in the solver's own element axes.
            let surface = match name.as_str() {
                "2delem_stress_(upper)" => Some(("Top", false)),
                "2delem_stress_(lower)" => Some(("Bot", false)),
                "2delem_strain_(upper)" => Some(("Top", true)),
                "2delem_strain_(lower)" => Some(("Bot", true)),
                _ => None,
            };
            if let (9, Some((face, strain))) = (array.components, surface) {
                let rows: BTreeMap<Id, [f64; 6]> = elements
                    .iter()
                    .filter_map(|(&id, &i)| {
                        let turn = *turns.get(&id)?;
                        let t = array.values.get(i * 9..i * 9 + 9)?;
                        Some((id, plate_stress([t[0], t[4], t[1]], turn)))
                    })
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                let index: BTreeMap<Id, usize> = rows.keys().map(|&id| (id, id as usize)).collect();
                // Von Mises is a measure of stress: strains go without it.
                let (labels, quantity): (&[&str], _) = if strain {
                    (&PLATE_STRAINS, Quantity::Strain)
                } else {
                    (&PLATE_STRESSES, Quantity::Stress)
                };
                for (k, what) in labels.iter().enumerate() {
                    vectors.push(vector(
                        names::plate(face, what),
                        quantity,
                        Location::Element,
                        &index,
                        |id| rows.get(&(id as Id)).map(|r| r[k]),
                    ));
                }
            }
            for (given, face) in [
                ("2delem_plastic_strain_upper", "Top"),
                ("2delem_plastic_strain_lower", "Bot"),
            ] {
                if array.components == 1 && name == given {
                    let shells: BTreeMap<Id, usize> = elements
                        .iter()
                        .filter(|e| turns.contains_key(e.0))
                        .map(|(&id, &i)| (id, i))
                        .collect();
                    vectors.push(vector(
                        names::plate(face, names::PLASTIC_STRAIN),
                        Quantity::Strain,
                        Location::Element,
                        &shells,
                        |i| array.values.get(i).copied(),
                    ));
                }
            }
            if array.components == 1 && name == "3delem_plastic_strain" {
                vectors.push(vector(
                    names::solid(names::PLASTIC_STRAIN),
                    Quantity::Strain,
                    Location::Element,
                    &elements,
                    |i| array.values.get(i).copied(),
                ));
            }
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
            // The same for strains, whose shear is the tensor one (half the
            // engineering shear), as the turned bar of the benchmarks shows.
            if array.components == 9 && name == "3delem_strain" {
                for (what, at) in SOLID_STRAINS.into_iter().zip([0, 4, 8, 1, 5, 2]) {
                    vectors.push(vector(
                        names::solid(what),
                        Quantity::Strain,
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_solver_axes_halve_the_angle_between_two_sides() {
        // Sides at 0 and 26.565 degrees: x is 45 degrees before their middle.
        let [x, y] = solver_axes(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 5.0, 0.0]]).unwrap();
        let angle = 0.5 * 0.5f64.atan() - std::f64::consts::FRAC_PI_4;
        assert!((x[0] - angle.cos()).abs() < 1e-12 && (x[1] - angle.sin()).abs() < 1e-12);
        assert!((dot(x, y)).abs() < 1e-12 && (y[0] + angle.sin()).abs() < 1e-12);
        // A rectangle: along its sides.
        let r = [[0.0; 3], [4.0, 0.0, 0.0], [4.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let [x, y] = solver_axes(&r).unwrap();
        assert!((x[0] - 1.0).abs() < 1e-12 && (y[1] - 1.0).abs() < 1e-12);
        assert!(solver_axes(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).is_none());
        assert!(solver_axes(&[[0.0; 3]]).is_none());
    }

    #[test]
    fn a_stress_turns_with_its_axes() {
        // Tension of 8 along a line 30 degrees from the first axes, seen from
        // axes along that line.
        let (s, c) = (std::f64::consts::PI / 6.0).sin_cos();
        let given = [8.0 * c * c, 8.0 * s * s, 8.0 * s * c];
        let got = plate_stress(given, (c, s));
        for (value, reference) in got.into_iter().zip([8.0, 0.0, 0.0, 8.0, 0.0, 8.0]) {
            assert!((value - reference).abs() < 1e-12, "{got:?}");
        }
        // Pure shear: principal values of either sign.
        let got = plate_stress([0.0, 0.0, 3.0], (1.0, 0.0));
        assert_eq!(&got[2..5], &[3.0, 3.0, -3.0]);
        assert!((got[5] - 3.0 * 3f64.sqrt()).abs() < 1e-12);
    }
}
