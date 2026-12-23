//! What an elemental vector shows when it is contoured: the values at element
//! corners where the solver gives them and the user asks for them, and shell
//! components turned into one direction before elements are averaged.
//!
//! MYSTRAN reports shell stresses and resultants in each element's own system.
//! Averaging an X stress with a neighbour whose x axis points elsewhere mixes
//! different directions, so for averaging they are turned to a common one: the
//! basic X axis projected on each element (basic Y where the element is normal
//! to X). Invariants (von Mises, principal values) need no turning.

use crate::checks::geometry::{cross, dot, unit, Geometry};
use sf_model::results::names;
use sf_model::{Id, Location, Model, OutputVector, ResultSet};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// The most corners an element reports.
const CORNERS: usize = 8;

/// The vector and corner values a contour draws.
pub struct Shown<'a> {
    pub vector: Cow<'a, OutputVector>,
    /// Entry `i` holds the values at node `i`; empty for centre values.
    pub corners: Vec<Cow<'a, OutputVector>>,
    /// Words for the legend.
    pub notes: Vec<&'static str>,
}

impl Shown<'_> {
    pub fn corner_refs(&self) -> Vec<&OutputVector> {
        self.corners.iter().map(AsRef::as_ref).collect()
    }
}

/// The corner values of `name` the set holds.
pub fn corners_of<'a>(set: &'a ResultSet, name: &str) -> Vec<&'a OutputVector> {
    (1..=CORNERS)
        .map_while(|k| set.vector(&names::corner(name, k)))
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    X,
    Y,
    Xy,
}

/// For a shell component in element axes: the names of its X, Y and XY
/// components, which of them it is, and whether the shear is an engineering
/// strain.
fn components(name: &str) -> Option<([String; 3], Part, bool)> {
    let mut triples: Vec<([String; 3], bool)> = vec![
        (
            [
                "Plate X Membrane Force",
                "Plate Y Membrane Force",
                "Plate XY Membrane Force",
            ]
            .map(String::from),
            false,
        ),
        (
            ["Plate X Moment", "Plate Y Moment", "Plate XY Moment"].map(String::from),
            false,
        ),
    ];
    for face in ["Top", "Bot", "Mid"] {
        triples.push((
            [
                names::X_NORMAL_STRESS,
                names::Y_NORMAL_STRESS,
                names::XY_SHEAR_STRESS,
            ]
            .map(|what| names::plate(face, what)),
            false,
        ));
    }
    triples.into_iter().find_map(|(triple, engineering)| {
        let at = triple.iter().position(|n| n == name)?;
        let part = [Part::X, Part::Y, Part::Xy].into_iter().nth(at)?;
        Some((triple, part, engineering))
    })
}

/// (cos, sin) of the angle from each shell element's x axis to the common
/// direction.
fn turns(model: &Model, ids: &[Id]) -> BTreeMap<Id, (f64, f64)> {
    let geometry = Geometry::new(model);
    ids.iter()
        .filter_map(|&id| {
            let frame = geometry.shell(model.elements.get(&id)?).ok()?;
            let along = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
                .into_iter()
                .find_map(|a| {
                    let h = dot(a, frame.z);
                    let p = [
                        a[0] - h * frame.z[0],
                        a[1] - h * frame.z[1],
                        a[2] - h * frame.z[2],
                    ];
                    (dot(p, p) > 0.01).then_some(p)
                })?;
            let along = unit(along)?;
            let s = dot(cross(frame.x, along), frame.z);
            Some((id, (dot(frame.x, along), s)))
        })
        .collect()
}

/// The part of the tensor `[x, y, xy]` in axes turned by (c, s).
fn turned([x, y, t]: [f64; 3], (c, s): (f64, f64), part: Part, engineering: bool) -> f64 {
    let t = if engineering { 0.5 * t } else { t };
    match part {
        Part::X => x * c * c + y * s * s + 2.0 * t * s * c,
        Part::Y => x * s * s + y * c * c - 2.0 * t * s * c,
        Part::Xy => {
            let value = (y - x) * s * c + t * (c * c - s * s);
            if engineering {
                2.0 * value
            } else {
                value
            }
        }
    }
}

/// Turns one component vector; `triple` are its X, Y and XY vectors.
fn turn(
    triple: [&OutputVector; 3],
    part: Part,
    engineering: bool,
    name: &OutputVector,
    turns: &BTreeMap<Id, (f64, f64)>,
) -> OutputVector {
    let mut out = name.clone();
    for (id, value) in out.ids.iter().zip(out.values.iter_mut()) {
        let [Some(x), Some(y), Some(xy)] = triple.map(|v| v.get(*id)) else {
            continue;
        };
        if let Some(&by) = turns.get(id) {
            *value = turned([x, y, xy], by, part, engineering);
        }
    }
    out
}

/// What to draw for `vector`. `corners` asks for corner values, `common` for
/// components in a common direction.
pub fn shown<'a>(
    model: &Model,
    set: &'a ResultSet,
    vector: &'a OutputVector,
    corners: bool,
    common: bool,
) -> Shown<'a> {
    let mut out = Shown {
        vector: Cow::Borrowed(vector),
        corners: Vec::new(),
        notes: Vec::new(),
    };
    if vector.location != Location::Element {
        return out;
    }
    if corners {
        out.corners = corners_of(set, &vector.name)
            .into_iter()
            .map(Cow::Borrowed)
            .collect();
        if !out.corners.is_empty() {
            out.notes.push("corner values");
        }
    }
    let Some((triple, part, engineering)) = components(&vector.name).filter(|_| common) else {
        return out;
    };
    let turns = turns(model, &vector.ids);
    let [Some(x), Some(y), Some(xy)] = [0, 1, 2].map(|i| set.vector(&triple[i])) else {
        return out;
    };
    out.vector = Cow::Owned(turn([x, y, xy], part, engineering, vector, &turns));
    let mut turned_corners = Vec::with_capacity(out.corners.len());
    for (k, corner) in out.corners.iter().enumerate() {
        let at = |i: usize| set.vector(&names::corner(&triple[i], k + 1));
        turned_corners.push(match (at(0), at(1), at(2)) {
            (Some(x), Some(y), Some(xy)) => {
                Cow::Owned(turn([x, y, xy], part, engineering, corner, &turns))
            }
            _ => corner.clone(),
        });
    }
    out.corners = turned_corners;
    out.notes.push("components along basic X");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{Element, ElementExtra, ElementKind, Node, Quantity, ResultKind};

    #[test]
    fn components_are_turned_into_the_common_direction() {
        // Two triangles of one square, with different element x axes.
        let mut model = Model::default();
        for (id, xyz) in [
            (1, [0.0, 0.0, 0.0]),
            (2, [1.0, 0.0, 0.0]),
            (3, [1.0, 1.0, 0.0]),
            (4, [0.0, 1.0, 0.0]),
        ] {
            model.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Node::default()
                },
            );
        }
        for (id, nodes) in [(1, vec![1, 2, 3]), (2, vec![3, 4, 1])] {
            model.elements.insert(
                id,
                Element {
                    id,
                    kind: ElementKind::Tria3,
                    pid: 1,
                    nodes,
                    extra: ElementExtra::None,
                },
            );
        }
        // Uniform tension of 100 along basic Y, printed in element axes: the
        // second element's x axis points to -X, the first's to +X.
        let column = |name: String, values: [f64; 2]| OutputVector {
            name,
            quantity: Quantity::Stress,
            location: Location::Element,
            ids: vec![1, 2],
            values: values.to_vec(),
        };
        let name = |what| names::plate("Top", what);
        let set = ResultSet {
            title: String::new(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors: vec![
                column(name(names::X_NORMAL_STRESS), [0.0, 0.0]),
                column(name(names::Y_NORMAL_STRESS), [100.0, 100.0]),
                column(name(names::XY_SHEAR_STRESS), [0.0, 0.0]),
            ],
            provenance: None,
            grid_forces: Vec::new(),
        };
        let y = set.vector(&name(names::Y_NORMAL_STRESS)).expect("y");
        let out = shown(&model, &set, y, false, true);
        for v in &out.vector.values {
            assert!((v - 100.0).abs() < 1e-9);
        }
        assert_eq!(out.notes, ["components along basic X"]);
        // A 30 degree turn of a uniaxial state, by hand.
        let (s, c) = 30f64.to_radians().sin_cos();
        assert!((turned([100.0, 0.0, 0.0], (c, s), Part::X, false) - 75.0).abs() < 1e-9);
        assert!((turned([100.0, 0.0, 0.0], (c, s), Part::Y, false) - 25.0).abs() < 1e-9);
        assert!(turned([100.0, 0.0, 0.0], (c, s), Part::Xy, false) < 0.0);
    }
}
