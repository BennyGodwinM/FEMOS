//! Modify > Move To, Rotate To and Project: putting nodes where asked.

use crate::near::{self, FaceGrid};
use crate::vec::{add, angle, cross, dot, norm, rotate, sub, unit};
use crate::{invalid, Geo, MeshError, Report, Result};
use sf_model::{Id, Model, V3};
use std::collections::BTreeSet;

/// Writes a basic position back into a node's own coordinate system.
fn put(geo: &Geo, model: &mut Model, id: Id, p: V3) -> Result<()> {
    let n = model
        .nodes
        .get_mut(&id)
        .ok_or(MeshError::Missing("node", id))?;
    n.xyz = geo.local_of(n.cs, p)?;
    Ok(())
}

/// Applies `f` to the basic position of each node, all or nothing.
fn each(model: &mut Model, nodes: &[Id], mut f: impl FnMut(V3) -> Result<V3>) -> Result<Report> {
    if nodes.is_empty() {
        return invalid("no nodes were given");
    }
    let geo = Geo::new(model);
    let unique: BTreeSet<Id> = nodes.iter().copied().collect();
    let mut new = Vec::with_capacity(unique.len());
    for id in unique {
        let old = geo.pos(model, id)?;
        let p = f(old)?;
        if !p.iter().all(|v| v.is_finite()) {
            return Err(MeshError::Degenerate(format!(
                "node {id} would get a position that is not a number"
            )));
        }
        if p != old {
            new.push((id, p));
        }
    }
    let mut report = Report::default();
    for (id, p) in new {
        put(&geo, model, id, p)?;
        report.changed_nodes.push(id);
    }
    Ok(report)
}

/// Sets the chosen coordinates (in system `cs`) of each node; `None` leaves
/// that coordinate as it is.
pub fn move_to(model: &mut Model, nodes: &[Id], cs: Id, to: [Option<f64>; 3]) -> Result<Report> {
    let geo = Geo::new(model);
    geo.has_cs(cs)?;
    if to.iter().all(Option::is_none) {
        return invalid("choose at least one coordinate to set");
    }
    each(model, nodes, |p| {
        let mut local = geo.local_of(cs, p)?;
        for k in 0..3 {
            if let Some(v) = to[k] {
                local[k] = v;
            }
        }
        geo.to_basic(cs, local)
    })
}

/// The turn (unit axis, degrees) that takes direction `from` onto `to`.
pub fn alignment(from: V3, to: V3) -> Result<(V3, f64)> {
    let (Some(a), Some(b)) = (unit(from), unit(to)) else {
        return invalid("the two directions must not be of zero length");
    };
    let turn = angle(a, b);
    let axis = unit(cross(a, b)).unwrap_or_else(|| {
        // Parallel or opposite: any axis at right angles will do.
        let other = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        unit(cross(a, other)).unwrap_or([0.0, 0.0, 1.0])
    });
    Ok((axis, turn))
}

/// Turns the nodes about `origin` so that direction `from` comes to lie along
/// `to` (all basic).
pub fn rotate_to(model: &mut Model, nodes: &[Id], origin: V3, from: V3, to: V3) -> Result<Report> {
    let (axis, turn) = alignment(from, to)?;
    each(model, nodes, |p| {
        Ok(add(origin, rotate(sub(p, origin), axis, turn)))
    })
}

/// What nodes are projected onto (basic system).
#[derive(Clone, PartialEq, Debug)]
pub enum Onto {
    Plane {
        point: V3,
        normal: V3,
    },
    Line {
        a: V3,
        b: V3,
    },
    /// The closest point of the faces of these elements.
    Faces(Vec<Id>),
    /// The closest point of this geometry surface.
    Surface(Id),
    Curve(Id),
}

/// Moves each node to the closest point of the target.
pub fn project(model: &mut Model, nodes: &[Id], onto: &Onto) -> Result<Report> {
    match onto {
        Onto::Plane { point, normal } => {
            let n = unit(*normal)
                .ok_or_else(|| MeshError::Invalid("the plane normal has no length".into()))?;
            let origin = *point;
            each(model, nodes, |p| {
                Ok(crate::measure::point_plane(p, origin, n).1)
            })
        }
        Onto::Line { a, b } => {
            let (a, b) = (*a, *b);
            crate::measure::point_line(a, a, b)?;
            each(model, nodes, |p| Ok(crate::measure::point_line(p, a, b)?.1))
        }
        Onto::Faces(elements) => {
            let faces = near::outer_faces(model, elements.iter().copied());
            if faces.is_empty() {
                return invalid("the target elements have no faces");
            }
            let moved: BTreeSet<Id> = nodes.iter().copied().collect();
            if faces
                .iter()
                .any(|f| f.nodes.iter().any(|n| moved.contains(n)))
            {
                return invalid("a node to be projected belongs to a target element");
            }
            // Most points are near the faces: try a grid first, then all faces.
            let span = faces
                .iter()
                .filter_map(|f| Some(norm(sub(*f.points.get(1)?, *f.points.first()?))))
                .fold(0.0, f64::max);
            let grid = FaceGrid::new(&faces, span);
            each(model, nodes, |p| {
                grid.nearest(&faces, p, span, |_| true)
                    .or_else(|| near::nearest_of_all(&faces, p))
                    .map(|h| h.point)
                    .ok_or_else(|| MeshError::Degenerate("no closest point".into()))
            })
        }
        Onto::Surface(id) => {
            let geometry = model.geometry.clone();
            each(model, nodes, |p| {
                geometry
                    .closest_on_surface(*id, p)
                    .map_err(|e| MeshError::Invalid(e.to_string()))
            })
        }
        Onto::Curve(id) => {
            let shape = model
                .geometry
                .shape(*id)
                .map_err(|e| MeshError::Invalid(e.to_string()))?;
            each(model, nodes, |p| Ok(shape.closest(p).1))
        }
    }
}

/// Distance left between a node and the plane, for reports and tests.
pub fn off_plane(p: V3, point: V3, normal: V3) -> f64 {
    unit(normal).map_or(0.0, |n| dot(sub(p, point), n).abs())
}
