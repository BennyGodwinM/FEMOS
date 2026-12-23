//! Tools > Measure and Tools > Mass Properties.
//!
//! Length, area and volume use the corner nodes of each element (midside nodes
//! are ignored). Mass, centre of gravity and inertia are
//! [`sf_model::mass::mass_summary`] of the chosen elements, which lumps each
//! element at its centroid.

use crate::near::face_normal;
use crate::vec::{add, angle, cross, dist, dot, norm, scale, sub, unit};
use crate::{invalid, Geo, MeshError, Result};
use sf_model::topology::Shape;
use sf_model::{Id, Model, V3};
use std::collections::BTreeSet;

/// Distance from `p` to the infinite line through `a` and `b`, and the foot.
pub fn point_line(p: V3, a: V3, b: V3) -> Result<(f64, V3)> {
    let d = unit(sub(b, a))
        .ok_or_else(|| MeshError::Degenerate("the line's two points coincide".into()))?;
    let foot = add(a, scale(d, dot(sub(p, a), d)));
    Ok((dist(p, foot), foot))
}

/// The unit normal of the plane through three points.
pub fn plane_normal(a: V3, b: V3, c: V3) -> Result<V3> {
    unit(cross(sub(b, a), sub(c, a)))
        .ok_or_else(|| MeshError::Degenerate("the three points lie on one line".into()))
}

/// Signed distance from `p` to the plane through `a` with unit normal `n`, and
/// the foot.
pub fn point_plane(p: V3, a: V3, n: V3) -> (f64, V3) {
    let d = dot(sub(p, a), n);
    (d, sub(p, scale(n, d)))
}

/// The angle in degrees at `vertex` between the directions to `a` and `c`.
pub fn angle_at(a: V3, vertex: V3, c: V3) -> Result<f64> {
    let (u, v) = (sub(a, vertex), sub(c, vertex));
    if norm(u) <= 0.0 || norm(v) <= 0.0 {
        return Err(MeshError::Degenerate(
            "a point of the angle coincides with its vertex".into(),
        ));
    }
    Ok(angle(u, v))
}

/// The basic position of a node.
pub fn position(model: &Model, node: Id) -> Result<V3> {
    Geo::new(model).pos(model, node)
}

/// The unit normal of a shell element.
pub fn element_normal(model: &Model, element: Id) -> Result<V3> {
    let e = model
        .elements
        .get(&element)
        .ok_or(MeshError::Missing("element", element))?;
    if e.kind.shape() != Shape::Surface {
        return invalid(format!("element {element} is not a shell"));
    }
    let corners: Vec<Id> = e
        .nodes
        .iter()
        .copied()
        .take(e.kind.corner_count())
        .collect();
    let points = Geo::new(model).points(model, &corners)?;
    face_normal(&points)
        .ok_or_else(|| MeshError::Degenerate(format!("element {element} has no area")))
}

/// Angle in degrees between the normals of two shell elements.
pub fn angle_between_normals(model: &Model, a: Id, b: Id) -> Result<f64> {
    Ok(angle(element_normal(model, a)?, element_normal(model, b)?))
}

/// Length, area and volume of a set of elements.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Extent {
    pub length: f64,
    pub area: f64,
    pub volume: f64,
    /// Elements that could not be measured.
    pub unreadable: usize,
}

/// Volume enclosed by the faces of one solid, positive for outward faces.
/// A quadrilateral face is split about its centre.
fn solid_volume(faces: &[Vec<V3>]) -> f64 {
    let Some(&o) = faces.first().and_then(|f| f.first()) else {
        return 0.0;
    };
    let tet = |a: V3, b: V3, c: V3| dot(sub(a, o), cross(sub(b, o), sub(c, o))) / 6.0;
    faces
        .iter()
        .map(|f| match f[..] {
            [a, b, c] => tet(a, b, c),
            [a, b, c, d] => {
                let m = scale(add(add(a, b), add(c, d)), 0.25);
                tet(a, b, m) + tet(b, c, m) + tet(c, d, m) + tet(d, a, m)
            }
            _ => 0.0,
        })
        .sum()
}

/// Measures the listed elements (all when `None`). O(elements).
pub fn extent(model: &Model, elements: Option<&[Id]>) -> Result<Extent> {
    let geo = Geo::new(model);
    let ids = crate::elements_in(model, elements)?;
    let mut out = Extent::default();
    for id in ids {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        let shape = e.kind.shape();
        if matches!(shape, Shape::Point | Shape::Constraint) {
            continue;
        }
        let points = match shape {
            Shape::Line => geo.points(model, &e.nodes),
            _ => {
                let corners: Vec<Id> = e
                    .nodes
                    .iter()
                    .copied()
                    .take(e.kind.corner_count())
                    .collect();
                geo.points(model, &corners)
            }
        };
        let Ok(points) = points else {
            out.unreadable += 1;
            continue;
        };
        match shape {
            Shape::Line => {
                if let [a, b, ..] = points[..] {
                    out.length += dist(a, b);
                }
            }
            Shape::Surface => match points[..] {
                [a, b, c] => out.area += 0.5 * norm(cross(sub(b, a), sub(c, a))),
                [a, b, c, d] => out.area += 0.5 * norm(cross(sub(c, a), sub(d, b))),
                _ => out.unreadable += 1,
            },
            Shape::Solid => {
                let faces: Option<Vec<Vec<V3>>> = e
                    .kind
                    .faces()
                    .iter()
                    .map(|f| f.iter().map(|&k| points.get(k).copied()).collect())
                    .collect();
                match faces {
                    Some(f) => out.volume += solid_volume(&f).abs(),
                    None => out.unreadable += 1,
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Mass properties in a chosen coordinate system.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MassProperties {
    pub extent: Extent,
    pub mass: f64,
    /// Centre of gravity in the coordinates of the system.
    pub cg: V3,
    /// Centre of gravity in basic.
    pub cg_basic: V3,
    /// Inertia tensor about the centre of gravity, system axes; off-diagonal
    /// terms are the negated products of inertia.
    pub inertia_cg: [[f64; 3]; 3],
    /// The same about the origin of the system.
    pub inertia_origin: [[f64; 3]; 3],
    /// Elements that carry mass but could not be evaluated.
    pub skipped: usize,
}

/// Mass properties of the listed elements (all when `None`) in system `cs`,
/// whose rectangular axes are used.
pub fn mass_properties(model: &Model, elements: Option<&[Id]>, cs: Id) -> Result<MassProperties> {
    let geo = Geo::new(model);
    let frame = geo
        .frames
        .get(cs)
        .ok_or(MeshError::Missing("coordinate system", cs))?;
    let extent = extent(model, elements)?;
    let subset;
    let chosen = match elements {
        None => model,
        Some(list) => {
            let keep: BTreeSet<Id> = list.iter().copied().collect();
            subset = Model {
                coord_systems: model.coord_systems.clone(),
                nodes: model.nodes.clone(),
                properties: model.properties.clone(),
                materials: model.materials.clone(),
                elements: model
                    .elements
                    .iter()
                    .filter(|(i, _)| keep.contains(i))
                    .map(|(i, e)| (*i, e.clone()))
                    .collect(),
                ..Model::default()
            };
            &subset
        }
    };
    let s = sf_model::mass::mass_summary(chosen);
    let axes = frame.axes;
    let turned: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let column: V3 =
                std::array::from_fn(|k| (0..3).map(|l| s.inertia_cg[k][l] * axes[j][l]).sum());
            dot(axes[i], column)
        })
    });
    let offset = sub(s.cg, frame.origin);
    let r: V3 = std::array::from_fn(|i| dot(axes[i], offset));
    let r2 = dot(r, r);
    let inertia_origin = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let diagonal = if i == j { r2 } else { 0.0 };
            turned[i][j] + s.mass * (diagonal - r[i] * r[j])
        })
    });
    Ok(MassProperties {
        extent,
        mass: s.mass,
        cg: geo.local_of(cs, s.cg)?,
        cg_basic: s.cg,
        inertia_cg: turned,
        inertia_origin,
        skipped: s.skipped.len(),
    })
}

/// The coordinates in system `cs` of a basic point.
pub fn local_of(model: &Model, cs: Id, p: V3) -> Result<V3> {
    Geo::new(model).local_of(cs, p)
}

/// The basic position of coordinates given in system `cs`.
pub fn basic_of(model: &Model, cs: Id, p: V3) -> Result<V3> {
    Geo::new(model).to_basic(cs, p)
}
