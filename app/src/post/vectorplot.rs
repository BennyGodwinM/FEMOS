//! Arrows for vector results: displacements, reactions, applied loads and the
//! principal stresses of shells.

use crate::checks::geometry::{cross, Geometry};
use serde::{Deserialize, Serialize};
use sf_model::results::names;
use sf_model::{Id, Model, ResultSet, V3};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum VectorKind {
    #[default]
    Displacement,
    Reaction,
    Applied,
    Principal,
}

impl VectorKind {
    pub const ALL: [VectorKind; 4] = [
        VectorKind::Displacement,
        VectorKind::Reaction,
        VectorKind::Applied,
        VectorKind::Principal,
    ];

    pub fn from_key(key: &str) -> Option<VectorKind> {
        Some(match key {
            "displacement" => VectorKind::Displacement,
            "reaction" => VectorKind::Reaction,
            "applied" => VectorKind::Applied,
            "principal" => VectorKind::Principal,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            VectorKind::Displacement => "Displacement",
            VectorKind::Reaction => "Reaction forces",
            VectorKind::Applied => "Applied loads",
            VectorKind::Principal => "Principal stresses (shells)",
        }
    }
}

/// The shell face principal stresses are taken from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ShellFace {
    #[default]
    Top,
    Bottom,
    Middle,
}

impl ShellFace {
    pub const ALL: [ShellFace; 3] = [ShellFace::Top, ShellFace::Bottom, ShellFace::Middle];

    pub fn label(self) -> &'static str {
        match self {
            ShellFace::Top => "Top",
            ShellFace::Bottom => "Bottom",
            ShellFace::Middle => "Middle",
        }
    }

    fn name(self) -> &'static str {
        match self {
            ShellFace::Top => "Top",
            ShellFace::Bottom => "Bot",
            ShellFace::Middle => "Mid",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum At {
    Node(Id),
    Element(Id),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sense {
    /// A vector with a direction.
    Along,
    /// A principal stress pulling both ways along its axis.
    Tension,
    /// A principal stress pushing in from both ends.
    Compression,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Arrow {
    pub at: At,
    /// Unit vector in basic coordinates.
    pub direction: V3,
    /// Never negative.
    pub size: f64,
    pub sense: Sense,
}

/// The arrows of `kind` for a result set, or why there are none.
pub fn arrows(
    model: &Model,
    set: &ResultSet,
    kind: VectorKind,
    face: ShellFace,
) -> Result<Vec<Arrow>, String> {
    let found = match kind {
        VectorKind::Displacement => nodal(set, [names::T1, names::T2, names::T3]),
        VectorKind::Reaction => nodal(set, [names::CF1, names::CF2, names::CF3]),
        VectorKind::Applied => nodal(set, APPLIED),
        VectorKind::Principal => principal(model, set, face),
    };
    if found.is_empty() {
        return Err(match kind {
            VectorKind::Displacement => "this output set has no displacements",
            VectorKind::Reaction => {
                "this output set has no reaction forces: request them in the Analysis Manager"
            }
            VectorKind::Applied => {
                "this output set has no applied loads: request Applied loads (OLOAD, MYSTRAN) in the Analysis Manager"
            }
            VectorKind::Principal => "this output set has no shell stresses at this face",
        }
        .to_string());
    }
    Ok(found)
}

const APPLIED: [&str; 3] = ["T1 Applied Force", "T2 Applied Force", "T3 Applied Force"];

/// Nodal vectors that are not zero.
fn nodal(set: &ResultSet, parts: [&str; 3]) -> Vec<Arrow> {
    let parts = parts.map(|n| set.vector(n));
    let mut ids: Vec<Id> = parts
        .iter()
        .flatten()
        .flat_map(|v| v.ids.iter().copied())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .filter_map(|id| {
            let v = parts.map(|p| p.and_then(|p| p.get(id)).unwrap_or(0.0));
            let size = v[0].hypot(v[1]).hypot(v[2]);
            (size.is_finite() && size > 0.0).then(|| Arrow {
                at: At::Node(id),
                direction: v.map(|x| x / size),
                size,
                sense: Sense::Along,
            })
        })
        .collect()
}

/// Two axes per shell element from its X, Y and XY stresses, which are in the
/// element's own system.
fn principal(model: &Model, set: &ResultSet, face: ShellFace) -> Vec<Arrow> {
    let parts = [
        names::X_NORMAL_STRESS,
        names::Y_NORMAL_STRESS,
        names::XY_SHEAR_STRESS,
    ]
    .map(|what| set.vector(&names::plate(face.name(), what)));
    let [Some(x), Some(y), Some(xy)] = parts else {
        return Vec::new();
    };
    let geometry = Geometry::new(model);
    let mut out = Vec::new();
    for &id in &x.ids {
        let (Some(sx), Some(sy), Some(t)) = (x.get(id), y.get(id), xy.get(id)) else {
            continue;
        };
        let Some(frame) = model.elements.get(&id).and_then(|e| geometry.shell(e).ok()) else {
            continue;
        };
        let angle = 0.5 * (2.0 * t).atan2(sx - sy);
        let centre = 0.5 * (sx + sy);
        let radius = (0.5 * (sx - sy)).hypot(t);
        let second = cross(frame.z, frame.x);
        let axis = |a: f64| -> V3 {
            let (s, c) = a.sin_cos();
            [0, 1, 2].map(|i| c * frame.x[i] + s * second[i])
        };
        for (value, direction) in [
            (centre + radius, axis(angle)),
            (centre - radius, axis(angle + std::f64::consts::FRAC_PI_2)),
        ] {
            if value.is_finite() && value != 0.0 {
                out.push(Arrow {
                    at: At::Element(id),
                    direction,
                    size: value.abs(),
                    sense: if value > 0.0 {
                        Sense::Tension
                    } else {
                        Sense::Compression
                    },
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{
        Element, ElementExtra, ElementKind, Location, Node, OutputVector, Quantity, ResultKind,
    };

    fn set(values: [(&str, f64); 3]) -> ResultSet {
        ResultSet {
            title: String::new(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors: values
                .into_iter()
                .map(|(name, v)| OutputVector {
                    name: name.into(),
                    quantity: Quantity::Stress,
                    location: Location::Element,
                    ids: vec![1],
                    values: vec![v],
                })
                .collect(),
            provenance: None,
            grid_forces: Vec::new(),
        }
    }

    /// Pure shear has its principal axes at 45 degrees, one in tension and one
    /// in compression, both of the shear's size.
    #[test]
    fn pure_shear_points_along_the_diagonals() {
        let mut m = Model::default();
        for (id, x, y) in [(1, 0.0, 0.0), (2, 1.0, 0.0), (3, 1.0, 1.0), (4, 0.0, 1.0)] {
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz: [x, y, 0.0],
                    ..Node::default()
                },
            );
        }
        m.elements.insert(
            1,
            Element {
                id: 1,
                kind: ElementKind::Quad4,
                pid: 1,
                nodes: vec![1, 2, 3, 4],
                extra: ElementExtra::None,
            },
        );
        let s = set([
            ("Plate Top X Normal Stress", 0.0),
            ("Plate Top Y Normal Stress", 0.0),
            ("Plate Top XY Shear Stress", 7.0),
        ]);
        let a = arrows(&m, &s, VectorKind::Principal, ShellFace::Top).unwrap_or_default();
        assert_eq!(a.len(), 2);
        let h = 0.5_f64.sqrt();
        assert_eq!(a[0].sense, Sense::Tension);
        assert!((a[0].direction[0] - h).abs() < 1e-12 && (a[0].direction[1] - h).abs() < 1e-12);
        assert_eq!(a[1].sense, Sense::Compression);
        assert!((a[1].direction[0] + h).abs() < 1e-12 && (a[1].direction[1] - h).abs() < 1e-12);
        assert!(a.iter().all(|a| (a.size - 7.0).abs() < 1e-12));
        assert!(arrows(&m, &s, VectorKind::Reaction, ShellFace::Top).is_err());
    }
}
