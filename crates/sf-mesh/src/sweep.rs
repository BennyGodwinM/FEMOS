//! Extrude and revolve: nodes to lines, lines to shells, shells to solids.

use crate::create::{default_extra, property_fits, NewElement};
use crate::quality::element_quality;
use crate::transform::{Mapper, Transform};
use crate::vec::*;
use crate::{elements_in, invalid, stations, Alloc, Geo, IdRules, MeshError, Report, Result};
use sf_model::topology::Shape;
use sf_model::*;
use std::collections::{BTreeMap, HashMap};

/// What is swept.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Source {
    /// Each node becomes a chain of line elements.
    Nodes(Vec<Id>),
    /// Line elements become shells, shells become solids.
    Elements(Vec<Id>),
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Path {
    /// The whole sweep length, along or (in a curved system) added to coordinates.
    Vector { cs: Id, vector: V3 },
    /// Turn about an axis; `angle` in degrees, at most 360 either way.
    Revolve {
        cs: Id,
        origin: V3,
        axis: V3,
        angle: f64,
    },
    /// Along a curve of nodes: one layer per further node. With `follow`, the
    /// section turns with the curve.
    Curve { nodes: Vec<Id>, follow: bool },
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct SweepOptions {
    /// Layers, ignored along a curve.
    pub divisions: u32,
    /// Last layer length over the first.
    pub bias: f64,
    /// Property of the new elements, 0 for none.
    pub pid: Id,
    /// Kind made from nodes: Rod, Bar or Beam.
    pub line_kind: ElementKind,
    /// Orientation vector of new bars and beams.
    pub orient: V3,
    pub delete_source: bool,
    /// Points that move less than this stay one node (on a revolve axis).
    pub weld_tolerance: f64,
    pub rules: IdRules,
    pub max_new: u64,
}

impl Default for SweepOptions {
    fn default() -> Self {
        SweepOptions {
            divisions: 1,
            bias: 1.0,
            pid: 0,
            line_kind: ElementKind::Bar,
            orient: [0.0, 0.0, 1.0],
            delete_source: false,
            weld_tolerance: 1e-6,
            rules: IdRules::default(),
            max_new: 5_000_000,
        }
    }
}

/// Position of a source point at each layer.
enum Layers<'a> {
    Mapped(Mapper<'a>, Vec<f64>),
    Curve { points: Vec<V3>, follow: bool },
}

impl Layers<'_> {
    fn count(&self) -> usize {
        match self {
            Layers::Mapped(_, t) => t.len() - 1,
            Layers::Curve { points, .. } => points.len() - 1,
        }
    }

    fn point(&self, p: V3, layer: usize) -> Result<V3> {
        match self {
            Layers::Mapped(map, t) => map.point(p, t.get(layer).copied().unwrap_or(1.0)),
            Layers::Curve { points, follow } => {
                let (Some(&start), Some(&here)) = (points.first(), points.get(layer)) else {
                    return invalid("the curve is too short");
                };
                let mut d = sub(p, start);
                if *follow {
                    let tangent = |i: usize| -> Option<V3> {
                        let a = points.get(i.saturating_sub(1))?;
                        let b = points.get(i + 1).or_else(|| points.get(i))?;
                        unit(sub(*b, *a))
                    };
                    if let (Some(a), Some(b)) = (tangent(0), tangent(layer)) {
                        if let Some(axis) = unit(cross(a, b)) {
                            d = rotate(d, axis, angle(a, b));
                        } else if dot(a, b) < 0.0 {
                            return Err(MeshError::Degenerate(
                                "the curve doubles back on itself".into(),
                            ));
                        }
                    }
                }
                Ok(add(here, d))
            }
        }
    }
}

/// Makes the new elements' connectivity for one layer of one source element.
/// `lo` and `hi` are the corner nodes of the two layers.
fn cell(lo: &[Id], hi: &[Id]) -> Option<(ElementKind, Vec<Id>)> {
    let welded: Vec<bool> = lo.iter().zip(hi).map(|(a, b)| a == b).collect();
    let n = welded.iter().filter(|w| **w).count();
    match (lo, hi) {
        ([a], [b]) => (a != b).then(|| (ElementKind::Bar, vec![*a, *b])),
        ([a, b], [a2, b2]) => match (a == a2, b == b2) {
            (false, false) => Some((ElementKind::Quad4, vec![*a, *b, *b2, *a2])),
            (true, false) => Some((ElementKind::Tria3, vec![*a, *b, *b2])),
            (false, true) => Some((ElementKind::Tria3, vec![*a, *b, *a2])),
            (true, true) => None,
        },
        ([_, _, _], [_, _, _]) => match n {
            0 => Some((ElementKind::Penta6, lo.iter().chain(hi).copied().collect())),
            2 => {
                let free = welded.iter().position(|w| !w)?;
                let mut nodes = lo.to_vec();
                nodes.push(*hi.get(free)?);
                Some((ElementKind::Tetra4, nodes))
            }
            _ => None,
        },
        ([_, _, _, _], [_, _, _, _]) => match n {
            0 => Some((ElementKind::Hexa8, lo.iter().chain(hi).copied().collect())),
            2 => {
                // Two neighbouring corners on the axis: a wedge.
                let first = (0..4).find(|&i| welded[i] && welded[(i + 1) % 4])?;
                let (a, b) = (first, (first + 1) % 4);
                let (c, d) = ((first + 2) % 4, (first + 3) % 4);
                let get = |v: &[Id], i: usize| v.get(i).copied();
                Some((
                    ElementKind::Penta6,
                    vec![
                        get(lo, a)?,
                        get(lo, d)?,
                        get(hi, d)?,
                        get(lo, b)?,
                        get(lo, c)?,
                        get(hi, c)?,
                    ],
                ))
            }
            _ => None,
        },
        _ => None,
    }
}

pub fn sweep(
    model: &mut Model,
    source: &Source,
    path: &Path,
    opts: &SweepOptions,
) -> Result<Report> {
    let geo = Geo::new(model);
    let mut report = Report::default();
    let mut closed = false;
    let layers = match path {
        Path::Vector { cs, vector } => {
            if norm(*vector) == 0.0 {
                return Err(MeshError::Degenerate(
                    "the extrusion vector has no length".into(),
                ));
            }
            let t = Transform::Translate {
                cs: *cs,
                vector: *vector,
            };
            Layers::Mapped(
                Mapper::new(&t, &geo, model)?,
                stations(opts.divisions, opts.bias)?,
            )
        }
        Path::Revolve {
            cs,
            origin,
            axis,
            angle,
        } => {
            if !(angle.is_finite() && *angle != 0.0 && angle.abs() <= 360.0 + 1e-9) {
                return invalid(
                    "the angle must be above 0 and at most 360 degrees; more would overlap itself",
                );
            }
            closed = (angle.abs() - 360.0).abs() <= 1e-9;
            if closed && opts.divisions < 3 {
                return invalid("a full turn needs at least 3 divisions");
            }
            let t = Transform::Rotate {
                cs: *cs,
                origin: *origin,
                axis: *axis,
                angle: *angle,
            };
            Layers::Mapped(
                Mapper::new(&t, &geo, model)?,
                stations(opts.divisions, opts.bias)?,
            )
        }
        Path::Curve { nodes, follow } => {
            if nodes.len() < 2 {
                return invalid("the curve needs at least two nodes");
            }
            let points = geo.points(model, nodes)?;
            if points
                .windows(2)
                .any(|w| matches!(w, [a, b] if dist(*a, *b) == 0.0))
            {
                return Err(MeshError::Degenerate(
                    "two neighbouring curve nodes are at the same place".into(),
                ));
            }
            Layers::Curve {
                points,
                follow: *follow,
            }
        }
    };
    let count = layers.count();
    let tol = opts.weld_tolerance.max(0.0);

    // The corner nodes of every source item.
    let mut items: Vec<(Option<Id>, Vec<Id>)> = Vec::new();
    match source {
        Source::Nodes(ids) => {
            if !matches!(
                opts.line_kind,
                ElementKind::Rod | ElementKind::Bar | ElementKind::Beam
            ) {
                return invalid("nodes can be swept into rods, bars or beams");
            }
            let mut seen = std::collections::HashSet::new();
            for &n in ids {
                if !model.nodes.contains_key(&n) {
                    return Err(MeshError::Missing("node", n));
                }
                if seen.insert(n) {
                    items.push((None, vec![n]));
                }
            }
        }
        Source::Elements(ids) => {
            let mut skipped = 0usize;
            for id in elements_in(model, Some(ids))? {
                let Some(e) = model.elements.get(&id) else {
                    continue;
                };
                use ElementKind as K;
                match e.kind {
                    K::Rod | K::Bar | K::Beam | K::Tria3 | K::Quad4
                        if e.kind.node_count() == Some(e.nodes.len()) =>
                    {
                        items.push((Some(id), e.nodes.clone()));
                    }
                    _ => skipped += 1,
                }
            }
            if skipped > 0 {
                report.warn(format!(
                    "{skipped} element(s) were skipped: only linear line elements, triangles and quadrilaterals can be swept (convert quadratic elements to linear first)."
                ));
            }
        }
    }
    if items.is_empty() {
        return invalid("there is nothing to sweep");
    }
    let wanted = (items.len() as u64)
        .saturating_mul(count as u64)
        .saturating_mul(5);
    if wanted > opts.max_new {
        return Err(MeshError::TooLarge {
            wanted,
            limit: opts.max_new,
        });
    }

    // One column of layer nodes per source node.
    let mut node_ids = Alloc::new(&model.nodes, opts.rules.node, "node");
    let mut element_ids = Alloc::new(&model.elements, opts.rules.element, "element");
    let mut columns: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for (_, nodes) in &items {
        for &n in nodes {
            columns.entry(n).or_default();
        }
    }
    node_ids.room(&model.nodes, columns.len() as u64 * count as u64)?;
    let mut new_nodes = Vec::new();
    let mut new_positions: HashMap<Id, V3> = HashMap::new();
    for (&n, column) in &mut columns {
        let p = geo.pos(model, n)?;
        let template = model.nodes.get(&n).ok_or(MeshError::Missing("node", n))?;
        // Along a curve the source need not sit at the first curve node.
        let mut welded = !matches!(layers, Layers::Curve { .. });
        if welded {
            for l in 1..=count {
                if dist(layers.point(p, l)?, p) > tol {
                    welded = false;
                    break;
                }
            }
        }
        column.push(n);
        new_positions.insert(n, p);
        for l in 1..=count {
            if welded || (closed && l == count) {
                column.push(n);
            } else {
                let q = layers.point(p, l)?;
                let id = node_ids.take(&model.nodes)?;
                new_nodes.push(Node {
                    id,
                    xyz: geo.local_of(template.cs, q)?,
                    permanent_spc: Dofs::NONE,
                    ..template.clone()
                });
                new_positions.insert(id, q);
                column.push(id);
            }
        }
    }

    let mut elements = Vec::new();
    let (mut flat, mut crossing, mut unsupported) = (0usize, 0usize, 0usize);
    let mut bad_orient = false;
    let mut warned_property = false;
    for (_, nodes) in &items {
        for l in 0..count {
            let layer = |i: usize| -> Vec<Id> {
                nodes
                    .iter()
                    .filter_map(|n| columns.get(n).and_then(|c| c.get(i)))
                    .copied()
                    .collect()
            };
            let Some((mut kind, connectivity)) = cell(&layer(l), &layer(l + 1)) else {
                unsupported += 1;
                continue;
            };
            if kind == ElementKind::Bar {
                kind = opts.line_kind;
            }
            let points: Vec<V3> = connectivity
                .iter()
                .filter_map(|i| new_positions.get(i))
                .copied()
                .collect();
            let mut e = Element {
                id: 0,
                kind,
                pid: 0,
                nodes: connectivity,
                extra: default_extra(
                    kind,
                    &NewElement {
                        orient: opts.orient,
                        ..NewElement::default()
                    },
                ),
            };
            match kind.shape() {
                Shape::Line => {
                    let (Some(&a), Some(&b)) = (points.first(), points.get(1)) else {
                        continue;
                    };
                    let Some(axis) = unit(sub(b, a)) else {
                        flat += 1;
                        continue;
                    };
                    if kind != ElementKind::Rod
                        && unit(opts.orient).is_none_or(|v| norm(cross(v, axis)) < 1e-6)
                    {
                        bad_orient = true;
                        let other = if axis[0].abs() < 0.9 {
                            [1.0, 0.0, 0.0]
                        } else {
                            [0.0, 1.0, 0.0]
                        };
                        if let ElementExtra::Line { orient, .. } = &mut e.extra {
                            *orient = Orient::Vector(other);
                        }
                    }
                }
                Shape::Surface | Shape::Solid => {
                    let mut jacobian = element_quality(kind, &points)
                        .and_then(|q| q.jacobian)
                        .unwrap_or(0.0);
                    if kind.shape() == Shape::Solid && jacobian < -1e-9 {
                        // The source faces away from the sweep: turn inside out.
                        crate::topo::reorder(&mut e, crate::topo::mirrored_corners(kind));
                        let turned: Vec<V3> = e
                            .nodes
                            .iter()
                            .filter_map(|i| new_positions.get(i))
                            .copied()
                            .collect();
                        jacobian = element_quality(kind, &turned)
                            .and_then(|q| q.jacobian)
                            .unwrap_or(0.0);
                    }
                    if jacobian.abs() <= 1e-9 {
                        flat += 1;
                        continue;
                    }
                    if jacobian < 0.0 {
                        crossing += 1;
                        continue;
                    }
                }
                _ => {}
            }
            if opts.pid != 0 {
                let p = model
                    .properties
                    .get(&opts.pid)
                    .ok_or(MeshError::Missing("property", opts.pid))?;
                if property_fits(kind, &p.data) {
                    e.pid = opts.pid;
                } else if !warned_property {
                    warned_property = true;
                    report.warn(format!(
                        "Property {} does not suit {} elements; they have no property.",
                        opts.pid,
                        kind.name()
                    ));
                }
            }
            e.id = element_ids.take(&model.elements)?;
            elements.push(e);
        }
    }
    if flat > 0 {
        report.warn(format!("{flat} element(s) with no area or volume were left out (is the sweep in the plane of the section?)."));
    }
    if crossing > 0 {
        report.warn(format!("{crossing} element(s) that would fold through themselves were left out (does the section cross the axis?)."));
    }
    if unsupported > 0 {
        report.warn(format!(
            "{unsupported} element(s) could not be made where the section touches the axis."
        ));
    }
    if bad_orient {
        report.warn("The orientation vector lies along some new elements; another direction was used for them.");
    }
    if elements.is_empty() {
        return Err(MeshError::Degenerate(
            "the sweep would make no valid element".into(),
        ));
    }
    if opts.pid == 0 {
        report.warn("The new elements have no property yet.");
    }

    // Keep only the nodes something uses.
    let used: std::collections::HashSet<Id> = elements
        .iter()
        .flat_map(|e| e.nodes.iter().copied())
        .collect();
    for n in new_nodes.into_iter().filter(|n| used.contains(&n.id)) {
        report.created_nodes.push(n.id);
        model.nodes.insert(n.id, n);
    }
    for e in elements {
        report.created_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    if opts.delete_source {
        let gone: Vec<Id> = items.iter().filter_map(|(id, _)| *id).collect();
        if sf_model::edit::delete_elements(model, &gone, true).is_ok() {
            report.deleted_elements = gone;
        }
    }
    Ok(report)
}
