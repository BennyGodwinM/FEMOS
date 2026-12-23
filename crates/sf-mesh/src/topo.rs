//! Node ordering rules: midside positions, linear/quadratic pairs, mirrored
//! order, and the shell material direction.

use crate::vec::*;
use sf_model::{Element, ElementExtra, ElementKind, Id, MaterialAngle, V3};

use ElementKind as K;

/// Corner pairs of the midside nodes, in the order the midside nodes follow the
/// corners (see `sf_model::topology`). Given for linear and quadratic kinds.
pub fn mid_edges(kind: ElementKind) -> &'static [[usize; 2]] {
    match kind {
        K::Tria3 | K::Tria6 => &[[0, 1], [1, 2], [2, 0]],
        K::Quad4 | K::Quad8 => &[[0, 1], [1, 2], [2, 3], [3, 0]],
        K::Tetra4 | K::Tetra10 => &[[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]],
        K::Penta6 | K::Penta15 => &[
            [0, 1],
            [1, 2],
            [2, 0],
            [0, 3],
            [1, 4],
            [2, 5],
            [3, 4],
            [4, 5],
            [5, 3],
        ],
        K::Hexa8 | K::Hexa20 => &[
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 0],
            [0, 4],
            [1, 5],
            [2, 6],
            [3, 7],
            [4, 5],
            [5, 6],
            [6, 7],
            [7, 4],
        ],
        _ => &[],
    }
}

pub fn quadratic_of(kind: ElementKind) -> Option<ElementKind> {
    match kind {
        K::Tria3 => Some(K::Tria6),
        K::Quad4 => Some(K::Quad8),
        K::Tetra4 => Some(K::Tetra10),
        K::Penta6 => Some(K::Penta15),
        K::Hexa8 => Some(K::Hexa20),
        _ => None,
    }
}

pub fn linear_of(kind: ElementKind) -> Option<ElementKind> {
    match kind {
        K::Tria6 => Some(K::Tria3),
        K::Quad8 => Some(K::Quad4),
        K::Tetra10 => Some(K::Tetra4),
        K::Penta15 => Some(K::Penta6),
        K::Hexa20 => Some(K::Hexa8),
        _ => None,
    }
}

/// Corner order of the mirrored element: the same nodes, turned inside out.
pub fn mirrored_corners(kind: ElementKind) -> &'static [usize] {
    match kind {
        K::Tria3 | K::Tria6 => &[0, 2, 1],
        K::Quad4 | K::Quad8 | K::Shear => &[0, 3, 2, 1],
        K::Tetra4 | K::Tetra10 => &[0, 2, 1, 3],
        K::Penta6 | K::Penta15 => &[0, 2, 1, 3, 5, 4],
        K::Hexa8 | K::Hexa20 => &[0, 3, 2, 1, 4, 7, 6, 5],
        _ => &[],
    }
}

/// Reorders the corners (`new[i] = old[perm[i]]`), moving midside nodes and
/// corner thicknesses with their edges. Does nothing if the node list does not
/// fit the kind.
pub fn reorder(e: &mut Element, perm: &[usize]) {
    let nc = e.kind.corner_count();
    if perm.len() != nc || e.kind.node_count() != Some(e.nodes.len()) {
        return;
    }
    let old = e.nodes.clone();
    let mut new: Vec<Id> = perm.iter().filter_map(|&i| old.get(i).copied()).collect();
    if e.nodes.len() > nc {
        let edges = mid_edges(e.kind);
        for &[a, b] in edges {
            let (Some(&pa), Some(&pb)) = (perm.get(a), perm.get(b)) else {
                return;
            };
            let found = edges
                .iter()
                .position(|&[x, y]| (x, y) == (pa, pb) || (x, y) == (pb, pa));
            let Some(node) = found.and_then(|i| old.get(nc + i)) else {
                return;
            };
            new.push(*node);
        }
    }
    if new.len() != old.len() {
        return;
    }
    e.nodes = new;
    if let ElementExtra::Shell {
        corner_thickness: Some(t),
        ..
    } = &mut e.extra
    {
        let before = *t;
        for (slot, &i) in t.iter_mut().zip(perm) {
            if let Some(&v) = before.get(i) {
                *slot = v;
            }
        }
    }
}

/// Unit material x direction of a shell with a `Theta` angle, from its corners.
pub fn material_direction(corners: &[V3], theta: f64) -> Option<V3> {
    let n = unit(area_vector(corners))?;
    let edge = sub(*corners.get(1)?, *corners.first()?);
    let in_plane = unit(sub(edge, scale(n, dot(edge, n))))?;
    Some(rotate(in_plane, n, theta))
}

/// The `Theta` that gives the material direction `dir` on a shell with these corners.
pub fn theta_for(corners: &[V3], dir: V3) -> Option<f64> {
    let n = unit(area_vector(corners))?;
    let edge = sub(*corners.get(1)?, *corners.first()?);
    let e = unit(sub(edge, scale(n, dot(edge, n))))?;
    let d = unit(sub(dir, scale(n, dot(dir, n))))?;
    let t = dot(cross(e, d), n).atan2(dot(e, d)).to_degrees();
    // Keep round-off out of exact angles.
    Some(if (t - t.round()).abs() < 1e-9 {
        t.round()
    } else {
        t
    })
}

/// The material angle of a shell element, if it is one.
pub fn theta_of(e: &Element) -> Option<f64> {
    match &e.extra {
        ElementExtra::Shell {
            material_angle: MaterialAngle::Theta(t),
            ..
        } => Some(*t),
        _ => None,
    }
}

pub fn set_theta(e: &mut Element, theta: f64) {
    if let ElementExtra::Shell { material_angle, .. } = &mut e.extra {
        *material_angle = MaterialAngle::Theta(theta);
    }
}
