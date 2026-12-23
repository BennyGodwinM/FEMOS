//! Model checks (FEMAP Tools > Check).

use crate::{merge, Alloc, Geo, IdRule, Report, Result};
use sf_model::topology::{self, Shape};
use sf_model::*;
use std::collections::{BTreeSet, HashMap, HashSet};

pub use sf_model::mass::{mass_summary, MassSummary};

/// Coincident node pairs within `tolerance`, with no restrictions.
pub fn coincident_nodes(model: &Model, tolerance: f64) -> Result<Vec<merge::MergePair>> {
    let opts = merge::MergeOptions {
        tolerance,
        same_output_cs: false,
        keep_element_pairs: false,
        keep_equation_pairs: false,
        ..merge::MergeOptions::default()
    };
    Ok(merge::plan(model, &opts)?.pairs)
}

/// Sets of elements of the same shape class on the same corners, or (with a
/// tolerance) on coincident corners. Each set is in id order.
pub fn duplicate_elements(model: &Model, tolerance: f64) -> Result<Vec<Vec<Id>>> {
    let same: HashMap<Id, Id> = coincident_nodes(model, tolerance)?
        .into_iter()
        .map(|p| (p.remove, p.keep))
        .collect();
    let mut by_key: HashMap<(u8, Vec<Id>), Vec<Id>> = HashMap::with_capacity(model.elements.len());
    for (&id, e) in &model.elements {
        let class = match e.kind.shape() {
            Shape::Point => 0,
            Shape::Line => 1,
            Shape::Surface => 2,
            Shape::Solid => 3,
            Shape::Constraint => continue,
        };
        // Springs and bushes may be doubled on purpose with other directions.
        if matches!(e.kind, ElementKind::Spring | ElementKind::Bush) {
            continue;
        }
        let n = match e.kind.corner_count() {
            0 => e.nodes.len(),
            n => n.min(e.nodes.len()),
        };
        let mut key: Vec<Id> = e
            .nodes
            .iter()
            .take(n)
            .map(|n| same.get(n).copied().unwrap_or(*n))
            .collect();
        key.sort_unstable();
        by_key.entry((class, key)).or_default().push(id);
    }
    let mut out: Vec<Vec<Id>> = by_key.into_values().filter(|v| v.len() > 1).collect();
    out.sort_unstable();
    Ok(out)
}

/// A free edge or face: its element and its corner nodes in order.
#[derive(Clone, PartialEq, Debug)]
pub struct Boundary {
    pub element: Id,
    pub nodes: Vec<Id>,
}

/// Shell edges used by one shell only.
pub fn free_edges(model: &Model) -> Vec<Boundary> {
    topology::shell_free_edges(model)
        .into_iter()
        .filter_map(|(id, i)| {
            let e = model.elements.get(&id)?;
            let edge = e.kind.edges().get(i)?;
            let nodes = edge
                .iter()
                .filter_map(|&k| e.nodes.get(k).copied())
                .collect();
            Some(Boundary { element: id, nodes })
        })
        .collect()
}

/// Solid faces used by one solid only.
pub fn free_faces(model: &Model) -> Vec<Boundary> {
    topology::free_faces(model)
        .into_iter()
        .filter_map(|(id, i)| {
            let e = model.elements.get(&id)?;
            let face = e.kind.faces().get(i)?;
            let nodes = face
                .iter()
                .filter_map(|&k| e.nodes.get(k).copied())
                .collect();
            Some(Boundary { element: id, nodes })
        })
        .collect()
}

/// Pairs of neighbouring shells that face opposite ways.
pub fn inconsistent_normals(model: &Model) -> Vec<(Id, Id)> {
    let mut edges: HashMap<(Id, Id), Vec<(Id, bool)>> = HashMap::new();
    for (&id, e) in &model.elements {
        if e.kind.shape() != Shape::Surface {
            continue;
        }
        for &[a, b] in e.kind.edges() {
            let (Some(&a), Some(&b)) = (e.nodes.get(a), e.nodes.get(b)) else {
                continue;
            };
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((id, a < b));
        }
    }
    let mut out: Vec<(Id, Id)> = edges
        .values()
        .filter_map(|v| match v[..] {
            [(x, dx), (y, dy)] if dx == dy => Some((x.min(y), x.max(y))),
            _ => None,
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Unreferenced {
    pub nodes: Vec<Id>,
    pub properties: Vec<Id>,
    pub materials: Vec<Id>,
}

/// Nodes no element, load, constraint or group uses; properties no element
/// uses; materials no property uses.
pub fn unreferenced(model: &Model) -> Unreferenced {
    let mut nodes: HashSet<Id> = HashSet::with_capacity(model.nodes.len());
    for e in model.elements.values() {
        nodes.extend(e.nodes.iter().copied());
        match &e.extra {
            ElementExtra::Line {
                orient: Orient::Node(n),
                ..
            } => {
                nodes.insert(*n);
            }
            ElementExtra::Interp { terms, .. } => {
                nodes.extend(terms.iter().flat_map(|t| t.nodes.iter().copied()))
            }
            _ => {}
        }
    }
    for l in model.load_sets.values().flat_map(|s| &s.loads) {
        match l {
            Load::Force { node, .. }
            | Load::Moment { node, .. }
            | Load::NodalTemperature { node, .. }
            | Load::EnforcedDisplacement { node, .. }
            | Load::RotationalVelocity { node, .. } => {
                nodes.insert(*node);
            }
            _ => {}
        }
    }
    for s in model.constraint_sets.values() {
        nodes.extend(s.spcs.iter().map(|c| c.node));
        nodes.extend(s.equations.iter().flat_map(|e| e.terms.iter().map(|t| t.0)));
    }
    for g in model.groups.values() {
        nodes.extend(g.nodes.iter().copied());
    }
    let pids: HashSet<Id> = model.elements.values().map(|e| e.pid).collect();
    let mut mids: BTreeSet<Id> = BTreeSet::new();
    for p in model.properties.values() {
        match &p.data {
            PropertyData::Rod { mid, .. }
            | PropertyData::Bar { mid, .. }
            | PropertyData::Beam { mid, .. }
            | PropertyData::Solid { mid, .. }
            | PropertyData::Shear { mid, .. } => {
                mids.insert(*mid);
            }
            PropertyData::Shell {
                mid,
                mid_bend,
                mid_shear,
                mid_coupling,
                ..
            } => {
                mids.insert(*mid);
                mids.extend(
                    [mid_bend, mid_shear, mid_coupling]
                        .into_iter()
                        .flatten()
                        .copied(),
                );
            }
            PropertyData::Laminate { plies, .. } => mids.extend(plies.iter().map(|p| p.mid)),
            PropertyData::Spring { .. } | PropertyData::Bush { .. } => {}
        }
    }
    Unreferenced {
        nodes: model
            .nodes
            .keys()
            .copied()
            .filter(|n| !nodes.contains(n))
            .collect(),
        properties: model
            .properties
            .keys()
            .copied()
            .filter(|p| !pids.contains(p))
            .collect(),
        materials: model
            .materials
            .keys()
            .copied()
            .filter(|m| !mids.contains(m))
            .collect(),
    }
}

/// Makes a group of the given entities and returns its id.
pub fn group_of(
    model: &mut Model,
    title: &str,
    nodes: &[Id],
    elements: &[Id],
    rule: IdRule,
) -> Result<(Report, Id)> {
    let id = Alloc::new(&model.groups, rule, "group").take(&model.groups)?;
    let group = Group {
        id,
        title: title.to_string(),
        nodes: nodes
            .iter()
            .copied()
            .filter(|n| model.nodes.contains_key(n))
            .collect(),
        elements: elements
            .iter()
            .copied()
            .filter(|e| model.elements.contains_key(e))
            .collect(),
    };
    model.groups.insert(id, group);
    Ok((Report::default(), id))
}

/// Basic positions of a boundary's corners, for callers that draw them.
pub fn boundary_points(model: &Model, b: &Boundary) -> Result<Vec<V3>> {
    Geo::new(model).points(model, &b.nodes)
}
