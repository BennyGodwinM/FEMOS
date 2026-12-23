//! Loads and constraints on a group of mesh nodes: the faces, edges and points
//! Gmsh's tags were turned into.

use std::collections::{BTreeMap, BTreeSet};

use sf_geom::{GeoLoad, GeoLoadKind, SurfaceMesh, Target};
use sf_model::topology::Shape;
use sf_model::{Dofs, Element, ElementExtra, ElementKind, Id, Load, Model, Spc, V3};

use crate::{invalid, Error};

/// One element face (a shell is its own face 0) lying on a group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GroupFace {
    pub element: Id,
    pub face: usize,
}

/// A load on a group.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FaceLoad {
    /// Shared consistently over the group's faces, or its edges.
    TotalForce(V3),
    ForcePerNode(V3),
    /// Positive into the surface, as PLOAD4.
    Pressure(f64),
}

/// The element faces whose nodes all belong to the group.
pub fn group_faces(model: &Model, group: Id) -> Vec<GroupFace> {
    let Some(g) = model.groups.get(&group) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &id in &g.elements {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        if !matches!(e.kind.shape(), Shape::Surface | Shape::Solid) {
            continue;
        }
        for (face, ring) in e.kind.face_rings().iter().enumerate() {
            if ring
                .iter()
                .all(|&i| e.nodes.get(i).is_some_and(|n| g.nodes.contains(n)))
            {
                out.push(GroupFace { element: id, face });
            }
        }
    }
    out
}

/// Length of element edges between group nodes, shared over their nodes.
fn edge_weights(model: &Model, nodes: &BTreeSet<Id>) -> BTreeMap<Id, f64> {
    let mut edges: BTreeMap<(Id, Id), Option<Id>> = BTreeMap::new();
    let positions = model.node_positions();
    for e in model.elements.values() {
        let rings = e.kind.face_rings();
        for (ring, face) in rings.iter().zip(e.kind.faces()) {
            let quadratic = ring.len() > face.len();
            let step = if quadratic { 2 } else { 1 };
            for k in (0..ring.len()).step_by(step) {
                let at = |i: usize| {
                    ring.get(i % ring.len())
                        .and_then(|&j| e.nodes.get(j))
                        .copied()
                };
                let (Some(a), Some(b)) = (at(k), at(k + step)) else {
                    continue;
                };
                let mid = if quadratic { at(k + 1) } else { None };
                if [Some(a), Some(b), mid]
                    .iter()
                    .flatten()
                    .all(|n| nodes.contains(n))
                {
                    edges.insert((a.min(b), a.max(b)), mid);
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    for ((a, b), mid) in edges {
        let (Some(&p), Some(&q)) = (positions.get(&a), positions.get(&b)) else {
            continue;
        };
        let l = sf_geom::vec::dist(p, q);
        let shares = match mid {
            Some(m) => vec![(a, l / 6.0), (m, l * 4.0 / 6.0), (b, l / 6.0)],
            None => vec![(a, l / 2.0), (b, l / 2.0)],
        };
        for (n, w) in shares {
            *out.entry(n).or_insert(0.0) += w;
        }
    }
    out
}

/// A total force spread over faces as the model spreads it over a surface.
fn over_faces(model: &Model, faces: &[GroupFace], force: V3) -> Result<Vec<Load>, Error> {
    let mut shells = Model::default();
    shells.load_sets.insert(
        1,
        sf_model::LoadSet {
            id: 1,
            ..Default::default()
        },
    );
    let mut ids = Vec::new();
    for (k, f) in (1u32..).zip(faces) {
        let Some(e) = model.elements.get(&f.element) else {
            continue;
        };
        let Some(ring) = e.kind.face_rings().get(f.face) else {
            continue;
        };
        let nodes: Vec<Id> = ring
            .iter()
            .filter_map(|&i| e.nodes.get(i).copied())
            .collect();
        let corners = e.kind.faces().get(f.face).map_or(0, |f| f.len());
        let (kind, nodes) = if nodes.len() == corners * 2 {
            let order: Vec<Id> = nodes
                .iter()
                .step_by(2)
                .chain(nodes.iter().skip(1).step_by(2))
                .copied()
                .collect();
            let kind = if corners == 3 {
                ElementKind::Tria6
            } else {
                ElementKind::Quad8
            };
            (kind, order)
        } else {
            let kind = if corners == 3 {
                ElementKind::Tria3
            } else {
                ElementKind::Quad4
            };
            (kind, nodes)
        };
        for n in &nodes {
            if let Some(node) = model.nodes.get(n) {
                shells.nodes.insert(*n, node.clone());
            }
        }
        shells.elements.insert(
            k,
            Element {
                id: k,
                kind,
                pid: 0,
                nodes,
                extra: ElementExtra::None,
            },
        );
        ids.push(k);
    }
    shells.geometry.mesh.surfaces.insert(
        1,
        SurfaceMesh {
            nodes: Vec::new(),
            elements: ids,
            faces: Vec::new(),
        },
    );
    shells.geometry.loads.push(GeoLoad {
        id: 1,
        set: 1,
        target: Target::Surface(1),
        kind: GeoLoadKind::ForceTotal(force),
    });
    let (expanded, notes) = shells.expand_geometry();
    match expanded.load_sets.get(&1) {
        Some(set) if !set.loads.is_empty() => Ok(set.loads.clone()),
        _ => invalid(format!(
            "the force could not be applied: {}",
            notes.join(" ")
        )),
    }
}

fn ensure_load_set(model: &mut Model, set: Id) -> &mut sf_model::LoadSet {
    model
        .load_sets
        .entry(set)
        .or_insert_with(|| sf_model::LoadSet {
            id: set,
            title: format!("Load Set {set}"),
            loads: Vec::new(),
        })
}

/// Applies a load on a group into load set `set`; returns how many loads.
pub fn load_group(model: &mut Model, group: Id, set: Id, load: FaceLoad) -> Result<usize, Error> {
    let Some(g) = model.groups.get(&group) else {
        return invalid(format!("group {group} does not exist"));
    };
    let nodes: Vec<Id> = g.nodes.iter().copied().collect();
    if nodes.is_empty() {
        return invalid(format!("group {group} has no nodes"));
    }
    let faces = group_faces(model, group);
    let force = |node: Id, vector: V3| Load::Force {
        node,
        cs: 0,
        vector,
    };
    let loads: Vec<Load> = match load {
        FaceLoad::ForcePerNode(v) => nodes.iter().map(|&n| force(n, v)).collect(),
        FaceLoad::TotalForce(v) if !faces.is_empty() => over_faces(model, &faces, v)?,
        FaceLoad::TotalForce(v) => {
            let mut w = edge_weights(model, &g.nodes);
            if w.is_empty() {
                w = nodes.iter().map(|&n| (n, 1.0)).collect();
            }
            let total: f64 = w.values().sum();
            if !(total > 0.0) {
                return invalid(format!("group {group} has no length to share a force over"));
            }
            w.iter()
                .map(|(&n, &w)| force(n, v.map(|x| x * w / total)))
                .collect()
        }
        FaceLoad::Pressure(pressure) => {
            if faces.is_empty() {
                return invalid("a pressure needs a group of faces");
            }
            faces
                .iter()
                .filter_map(|f| {
                    let e = model.elements.get(&f.element)?;
                    let face = if e.kind.shape() == Shape::Solid {
                        let ring = e.kind.faces().get(f.face)?;
                        let a = *e.nodes.get(*ring.first()?)?;
                        let b = match ring.len() {
                            4 => *e.nodes.get(*ring.get(2)?)?,
                            _ if e.kind.corner_count() == 4 => {
                                *e.nodes.get((0..4).find(|i| !ring.contains(i))?)?
                            }
                            _ => 0,
                        };
                        Some((a, b))
                    } else {
                        None
                    };
                    Some(Load::Pressure {
                        element: f.element,
                        pressure,
                        face,
                        direction: None,
                    })
                })
                .collect()
        }
    };
    let n = loads.len();
    ensure_load_set(model, set).loads.extend(loads);
    Ok(n)
}

/// Constrains every node of a group; dofs already held are not held twice.
pub fn constrain_group(
    model: &mut Model,
    group: Id,
    set: Id,
    dofs: u8,
    value: f64,
) -> Result<usize, Error> {
    let Some(g) = model.groups.get(&group) else {
        return invalid(format!("group {group} does not exist"));
    };
    let nodes: Vec<Id> = g.nodes.iter().copied().collect();
    let set = model
        .constraint_sets
        .entry(set)
        .or_insert_with(|| sf_model::ConstraintSet {
            id: set,
            title: format!("Constraint Set {set}"),
            ..Default::default()
        });
    let mut held: BTreeMap<Id, u8> = BTreeMap::new();
    for s in &set.spcs {
        *held.entry(s.node).or_default() |= s.dofs.0;
    }
    let mut n = 0;
    for node in nodes {
        let free = dofs & 0b11_1111 & !held.get(&node).copied().unwrap_or(0);
        if free != 0 {
            set.spcs.push(Spc {
                node,
                dofs: Dofs(free),
                value,
            });
            n += 1;
        }
    }
    Ok(n)
}
