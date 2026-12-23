//! Meshes geometry into the finite element model: curves into nodes (and line
//! elements), surfaces into quadrilaterals or triangles. Nodes on shared
//! points and curves are shared, and the model remembers which geometry every
//! node and element came from (`Model::geometry.mesh`).
//!
//! An operation that returns `Err` leaves the model as it was.

#![allow(clippy::neg_cmp_op_on_partial_ord)] // `!(a > b)` also refuses NaN.

pub mod delaunay;
pub mod solid;
pub mod tet;

pub use solid::{clear_solid, estimate, mesh_solids, SolidReport};
pub use tet::{TetOptions, TetQuality};

#[cfg(test)]
mod solid_tests;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use sf_geom::curve::Shape;
use sf_geom::mesh2d::{self, FreeOptions, P2};
use sf_geom::vec::*;
use sf_geom::{CurveKind, CurveMesh, CurveUse, SurfaceKind, SurfaceMesh, Target};
use sf_mesh::quality::{self, Metric, Thresholds};
use sf_model::{Element, ElementExtra, ElementKind, Id, Load, Model, Node, Orient, V3};
use std::collections::{BTreeMap, BTreeSet};

pub use sf_geom::GeomError as Error;
type Result<T> = std::result::Result<T, Error>;

fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(text.into()))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Method {
    /// Mapped when the region has three or four sides with matching divisions,
    /// otherwise free.
    #[default]
    Auto,
    Mapped,
    Free,
}

impl Method {
    pub const ALL: [Method; 3] = [Method::Auto, Method::Mapped, Method::Free];
    pub fn label(self) -> &'static str {
        match self {
            Method::Auto => "Automatic",
            Method::Mapped => "Mapped",
            Method::Free => "Free",
        }
    }
}

/// Every choice of the mesher.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Element size where neither the surface nor the curve gives one.
    pub size: f64,
    pub method: Method,
    /// Quadrilaterals (dominant, when free) rather than triangles.
    pub quads: bool,
    /// Property of the new elements; 0 is none.
    pub pid: Id,
    /// Lowest quality at which the free mesher pairs triangles into a quad.
    pub quad_quality: f64,
    pub growth: f64,
    pub smoothing: u32,
    /// Fewest divisions of a full circle when divisions come from a size.
    pub min_circle_divisions: u32,
    /// Turns sharper than this (degrees) are corners of a mapped region.
    pub corner_angle: f64,
    /// Most nodes one surface may get.
    pub max_nodes: u32,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            size: 1.0,
            method: Method::Auto,
            quads: true,
            pid: 0,
            quad_quality: 0.35,
            growth: 1.25,
            smoothing: 4,
            min_circle_divisions: 16,
            corner_angle: 35.0,
            max_nodes: 2_000_000,
        }
    }
}

/// The line element made along a curve.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum LineElement {
    /// Nodes only.
    #[default]
    None,
    Rod,
    Bar,
    Beam,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Report {
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
    pub quads: usize,
    pub triangles: usize,
    /// "mapped" or "free" for a surface.
    pub method: &'static str,
    pub warnings: Vec<String>,
    /// Worst values of the `sf_mesh` metrics over the new elements.
    pub quality: Vec<(Metric, f64)>,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut s = format!("{} node(s)", self.nodes.len());
        if self.quads + self.triangles > 0 {
            s.push_str(&format!(
                ", {} quad(s), {} triangle(s), {} mesh",
                self.quads, self.triangles, self.method
            ));
        } else {
            s.push_str(&format!(", {} element(s)", self.elements.len()));
        }
        s
    }

    pub fn quality_text(&self) -> String {
        self.quality
            .iter()
            .map(|(m, v)| format!("{} {v:.3}", m.label()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn absorb(&mut self, other: Report) {
        self.nodes.extend(other.nodes);
        self.elements.extend(other.elements);
        self.quads += other.quads;
        self.triangles += other.triangles;
        if !other.method.is_empty() {
            self.method = other.method;
        }
        self.warnings.extend(other.warnings);
    }
}

fn next<T>(map: &BTreeMap<Id, T>) -> Result<u64> {
    Ok(map.keys().next_back().map_or(1, |&k| u64::from(k) + 1))
}

fn to_id(v: u64) -> Result<Id> {
    Id::try_from(v).map_or_else(|_| invalid("no ids are left"), Ok)
}

fn add_node(model: &mut Model, xyz: V3, report: &mut Report) -> Result<Id> {
    let id = to_id(next(&model.nodes)?)?;
    model.nodes.insert(
        id,
        Node {
            id,
            xyz,
            ..Node::default()
        },
    );
    report.nodes.push(id);
    Ok(id)
}

fn add_element(
    model: &mut Model,
    kind: ElementKind,
    pid: Id,
    nodes: Vec<Id>,
    extra: ElementExtra,
    report: &mut Report,
) -> Result<Id> {
    let id = to_id(next(&model.elements)?)?;
    model.elements.insert(
        id,
        Element {
            id,
            kind,
            pid,
            nodes,
            extra,
        },
    );
    report.elements.push(id);
    Ok(id)
}

/// The fractions of the curve's length at which its nodes go, from its sizing
/// and, failing that, `size`.
pub fn fractions(model: &Model, curve: Id, size: f64, opts: &Options) -> Result<Vec<f64>> {
    let g = &model.geometry;
    let c = g.curve(curve)?;
    let length = g.curve_length(curve)?;
    let sizing = c.sizing;
    let n = match sizing.divisions {
        Some(0) => return invalid(format!("curve {curve}: the divisions must be at least 1")),
        Some(n) => n,
        None => {
            let h = sizing.size.unwrap_or(size);
            if !(h > 0.0 && h.is_finite()) {
                return invalid(format!(
                    "curve {curve}: the element size must be above zero"
                ));
            }
            let mut n = (length / h - 1e-6).ceil().max(1.0);
            if let CurveKind::Arc { sweep, .. } = c.kind {
                let least = f64::from(opts.min_circle_divisions) * sweep / std::f64::consts::TAU;
                n = n.max(least.ceil());
            }
            if n > f64::from(opts.max_nodes) {
                return invalid(format!(
                    "curve {curve}: size {h} would make {n} divisions; the node limit is {}",
                    opts.max_nodes
                ));
            }
            n as u32
        }
    };
    if n > opts.max_nodes {
        return invalid(format!(
            "curve {curve}: {n} divisions is above the node limit"
        ));
    }
    let n = if c.start == c.end { n.max(3) } else { n };
    let bias = sizing.bias;
    if !(bias > 0.0 && bias.is_finite()) {
        return invalid(format!("curve {curve}: the bias must be above zero"));
    }
    let stations = |n: u32, bias: f64| {
        sf_mesh::stations(n, bias).map_err(|e| Error::Invalid(format!("curve {curve}: {e}")))
    };
    if !sizing.symmetric || n < 2 {
        return stations(n, bias);
    }
    // Half the divisions from each end, the middle `bias` times the ends.
    let half = n / 2;
    let first = stations(half, bias)?;
    let ratio = if half > 1 {
        bias.powf(1.0 / f64::from(half - 1))
    } else {
        1.0
    };
    let mut lengths: Vec<f64> = first.windows(2).map(|w| w[1] - w[0]).collect();
    if n % 2 == 1 {
        let last = lengths.last().copied().unwrap_or(1.0);
        lengths.push(if half > 1 { last * ratio } else { last * bias });
    }
    lengths.extend(first.windows(2).rev().map(|w| w[1] - w[0]));
    let total: f64 = lengths.iter().sum();
    let mut out = vec![0.0];
    for l in lengths {
        out.push(out[out.len() - 1] + l / total);
    }
    if let Some(last) = out.last_mut() {
        *last = 1.0;
    }
    Ok(out)
}

/// Nodes that loads, constraints, groups or elements hold on to.
fn held(model: &Model) -> BTreeSet<Id> {
    let mut out: BTreeSet<Id> = model
        .elements
        .values()
        .flat_map(|e| {
            let third = match &e.extra {
                ElementExtra::Line {
                    orient: Orient::Node(n),
                    ..
                } => Some(*n),
                _ => None,
            };
            e.nodes.iter().copied().chain(third)
        })
        .collect();
    for set in model.load_sets.values() {
        for l in &set.loads {
            match l {
                Load::Force { node, .. }
                | Load::Moment { node, .. }
                | Load::NodalTemperature { node, .. }
                | Load::EnforcedDisplacement { node, .. }
                | Load::RotationalVelocity { node, .. } => {
                    out.insert(*node);
                }
                _ => {}
            }
        }
    }
    for set in model.constraint_sets.values() {
        out.extend(set.spcs.iter().map(|s| s.node));
        out.extend(set.equations.iter().flat_map(|e| &e.terms).map(|t| t.0));
    }
    out.extend(model.groups.values().flat_map(|g| g.nodes.iter().copied()));
    out
}

fn remove_elements(model: &mut Model, ids: &[Id]) {
    let gone: BTreeSet<Id> = ids.iter().copied().collect();
    for id in &gone {
        model.elements.remove(id);
    }
    for set in model.load_sets.values_mut() {
        set.loads
            .retain(|l| !matches!(l, Load::Pressure { element, .. } if gone.contains(element)));
    }
    for g in model.groups.values_mut() {
        g.elements.retain(|e| !gone.contains(e));
    }
}

fn remove_unheld(model: &mut Model, nodes: &[Id]) {
    let held = held(model);
    let gone: BTreeSet<Id> = nodes
        .iter()
        .copied()
        .filter(|n| !held.contains(n))
        .collect();
    for n in &gone {
        model.nodes.remove(n);
    }
    model.geometry.mesh.points.retain(|_, n| !gone.contains(n));
}

/// Whether a meshed surface other than `except` uses the curve.
fn shared(model: &Model, curve: Id, except: Option<Id>) -> bool {
    model
        .geometry
        .surfaces_of_curve(curve)
        .into_iter()
        .any(|s| Some(s) != except && model.geometry.mesh.surfaces.contains_key(&s))
}

fn drop_curve_mesh(model: &mut Model, curve: Id) {
    if let Some(m) = model.geometry.mesh.curves.remove(&curve) {
        remove_elements(model, &m.elements);
        remove_unheld(model, &m.nodes);
    }
}

fn point_node(model: &mut Model, point: Id, report: &mut Report) -> Result<Id> {
    let at = model.geometry.point(point)?;
    let near = model.geometry.extent() * 1e-6;
    if let Some(&n) = model.geometry.mesh.points.get(&point) {
        if model
            .nodes
            .get(&n)
            .is_some_and(|node| node.cs != 0 || dist(node.xyz, at) <= near)
        {
            return Ok(n);
        }
    }
    let id = add_node(model, at, report)?;
    model.geometry.mesh.points.insert(point, id);
    Ok(id)
}

/// The curve's nodes in order, making them if it has none that will do.
/// `surface` is the surface being meshed.
fn curve_nodes(
    model: &mut Model,
    curve: Id,
    size: f64,
    surface: Option<Id>,
    opts: &Options,
    report: &mut Report,
) -> Result<Vec<Id>> {
    let want = fractions(model, curve, size, opts)?;
    if let Some(m) = model.geometry.mesh.curves.get(&curve) {
        let whole = m.nodes.len() > 1 && m.nodes.iter().all(|n| model.nodes.contains_key(n));
        let keep = shared(model, curve, surface) || !m.elements.is_empty();
        if whole && (keep || m.nodes.len() == want.len()) {
            if m.nodes.len() != want.len() {
                report.warnings.push(format!(
                    "Curve {curve} keeps its {} divisions: a neighbouring mesh uses them.",
                    m.nodes.len() - 1
                ));
            }
            return Ok(m.nodes.clone());
        }
        drop_curve_mesh(model, curve);
    }
    let shape = model.geometry.shape(curve)?;
    let (start, end) = {
        let c = model.geometry.curve(curve)?;
        (c.start, c.end)
    };
    let first = point_node(model, start, report)?;
    let last = point_node(model, end, report)?;
    let t = shape.parameters(&want);
    let mut nodes = Vec::with_capacity(t.len());
    nodes.push(first);
    for &t in &t[1..t.len() - 1] {
        nodes.push(add_node(model, shape.point(t), report)?);
    }
    nodes.push(last);
    model.geometry.mesh.curves.insert(
        curve,
        CurveMesh {
            nodes: nodes.clone(),
            elements: Vec::new(),
        },
    );
    Ok(nodes)
}

/// Meshes a curve: nodes along it and, if asked, line elements between them.
pub fn mesh_curve(
    model: &mut Model,
    curve: Id,
    element: LineElement,
    opts: &Options,
) -> Result<Report> {
    let mut m = model.clone();
    let mut report = Report::default();
    let surfaces = m.geometry.surfaces_of_curve(curve);
    let size = surfaces
        .iter()
        .filter_map(|&s| m.geometry.surfaces.get(&s)?.mesh_size)
        .fold(f64::INFINITY, f64::min);
    let size = if size.is_finite() { size } else { opts.size };
    if !shared(&m, curve, None) {
        drop_curve_mesh(&mut m, curve);
    } else if let Some(c) = m.geometry.mesh.curves.get_mut(&curve) {
        let old = std::mem::take(&mut c.elements);
        remove_elements(&mut m, &old);
    }
    let nodes = curve_nodes(&mut m, curve, size, None, opts, &mut report)?;
    if element != LineElement::None {
        let kind = match element {
            LineElement::Rod => ElementKind::Rod,
            LineElement::Beam => ElementKind::Beam,
            _ => ElementKind::Bar,
        };
        let shape = m.geometry.shape(curve)?;
        let tangent = shape.tangent(0.5).unwrap_or([1.0, 0.0, 0.0]);
        let up = if tangent[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let mut made = Vec::new();
        for pair in nodes.windows(2) {
            let extra = if kind == ElementKind::Rod {
                ElementExtra::None
            } else {
                ElementExtra::Line {
                    orient: Orient::Vector(up),
                    offset_a: [0.0; 3],
                    offset_b: [0.0; 3],
                    pins_a: sf_model::Dofs::NONE,
                    pins_b: sf_model::Dofs::NONE,
                }
            };
            made.push(add_element(
                &mut m,
                kind,
                opts.pid,
                pair.to_vec(),
                extra,
                &mut report,
            )?);
        }
        if let Some(c) = m.geometry.mesh.curves.get_mut(&curve) {
            c.elements = made;
        }
        if opts.pid == 0 {
            report
                .warnings
                .push("The line elements have no property yet.".into());
        }
    }
    *model = m;
    Ok(report)
}

/// Removes a surface's elements and interior nodes, and the curve nodes no
/// other mesh needs.
pub fn clear_surface(model: &mut Model, surface: Id) {
    // Faces of a solid mesh go with the whole solid mesh.
    if model
        .geometry
        .mesh
        .surfaces
        .get(&surface)
        .is_some_and(|m| !m.faces.is_empty())
    {
        for s in model.geometry.solids_of_surface(surface) {
            clear_solid(model, s);
        }
    }
    if let Some(m) = model.geometry.mesh.surfaces.remove(&surface) {
        remove_elements(model, &m.elements);
        remove_unheld(model, &m.nodes);
    }
    for c in model.geometry.curves_of_surface(surface) {
        let lines = model
            .geometry
            .mesh
            .curves
            .get(&c)
            .is_some_and(|m| !m.elements.is_empty());
        if !lines && !shared(model, c, Some(surface)) {
            drop_curve_mesh(model, c);
        }
    }
}

/// Removes a curve's line elements and nodes, unless a meshed surface is on it.
pub fn clear_curve(model: &mut Model, curve: Id) {
    if shared(model, curve, None) {
        if let Some(c) = model.geometry.mesh.curves.get_mut(&curve) {
            let old = std::mem::take(&mut c.elements);
            remove_elements(model, &old);
        }
    } else {
        drop_curve_mesh(model, curve);
    }
}

fn tangent_of(model: &Model, u: CurveUse, at_end: bool) -> Option<V3> {
    let shape = model.geometry.shape(u.curve).ok()?;
    let t = if at_end != u.reversed { 1.0 } else { 0.0 };
    let d = shape.tangent(t)?;
    Some(if u.reversed { scale(d, -1.0) } else { d })
}

/// The outer loop as three or four sides, each one or more curves.
fn sides(
    model: &Model,
    uses: &[CurveUse],
    generated: bool,
    opts: &Options,
) -> Option<Vec<Vec<CurveUse>>> {
    let n = uses.len();
    if generated {
        return (n == 4).then(|| uses.iter().map(|&u| vec![u]).collect());
    }
    let limit = opts.corner_angle.to_radians().cos();
    let corners: Vec<usize> = (0..n)
        .filter(|&i| {
            let before = tangent_of(model, uses[(i + n - 1) % n], true);
            let after = tangent_of(model, uses[i], false);
            match (before, after) {
                (Some(a), Some(b)) => dot(a, b) < limit,
                _ => true,
            }
        })
        .collect();
    if corners.len() == 3 || corners.len() == 4 {
        return Some(
            (0..corners.len())
                .map(|k| {
                    let (from, to) = (corners[k], corners[(k + 1) % corners.len()]);
                    (0..(to + n - from) % n)
                        .map(|i| uses[(from + i) % n])
                        .collect()
                })
                .collect(),
        );
    }
    (n == 3 || n == 4).then(|| uses.iter().map(|&u| vec![u]).collect())
}

/// The loops of a planar surface, the outer one counter-clockwise in the
/// surface's plane and holes clockwise.
fn oriented(model: &Model, surface: Id) -> Result<Vec<Vec<CurveUse>>> {
    let g = &model.geometry;
    let s = g.surface(surface)?;
    let mut loops = s.loops.clone();
    let SurfaceKind::Plane { origin, u, v } = &s.kind else {
        return Ok(loops);
    };
    let fine = g.extent() * 1e-4;
    for (k, l) in loops.iter_mut().enumerate() {
        let flat: Vec<P2> = g
            .loop_points(l, fine)?
            .into_iter()
            .map(|p| [dot(sub(p, *origin), *u), dot(sub(p, *origin), *v)])
            .collect();
        if (mesh2d::area(&flat) < 0.0) == (k == 0) {
            l.reverse();
            l.iter_mut().for_each(|c| c.reversed = !c.reversed);
        }
    }
    Ok(loops)
}

/// The nodes of a chain of curve uses, both ends included.
fn chain(
    model: &mut Model,
    uses: &[CurveUse],
    size: f64,
    surface: Id,
    opts: &Options,
    report: &mut Report,
) -> Result<Vec<Id>> {
    let mut out: Vec<Id> = Vec::new();
    for u in uses {
        let mut nodes = curve_nodes(model, u.curve, size, Some(surface), opts, report)?;
        if u.reversed {
            nodes.reverse();
        }
        out.pop();
        out.extend(nodes);
    }
    Ok(out)
}

fn divisions_of(model: &Model, side: &[CurveUse], size: f64, opts: &Options) -> Result<usize> {
    let mut n = 0;
    for u in side {
        n += match model.geometry.mesh.curves.get(&u.curve) {
            Some(m) if !m.elements.is_empty() || shared(model, u.curve, None) => m.nodes.len() - 1,
            _ => fractions(model, u.curve, size, opts)?.len() - 1,
        };
    }
    Ok(n)
}

/// Gives opposite (or, for three sides, all) sides equal divisions where the
/// curves leave the number open. Returns the curves given one.
fn balance(
    model: &mut Model,
    sides: &[Vec<CurveUse>],
    size: f64,
    opts: &Options,
) -> Result<Vec<Id>> {
    let free = |model: &Model, side: &[CurveUse]| {
        side.len() == 1
            && model
                .geometry
                .curves
                .get(&side[0].curve)
                .is_some_and(|c| c.sizing.divisions.is_none())
            && !shared(model, side[0].curve, None)
            && !model.geometry.mesh.curves.contains_key(&side[0].curve)
    };
    let groups: &[&[usize]] = if sides.len() == 4 {
        &[&[0, 2], &[1, 3]]
    } else {
        &[&[0, 1, 2]]
    };
    let mut set = Vec::new();
    for group in groups {
        let mut fixed = None;
        let mut most = 0;
        for &i in *group {
            let n = divisions_of(model, &sides[i], size, opts)?;
            if !free(model, &sides[i]) {
                fixed = Some(n);
            }
            most = most.max(n);
        }
        let target = fixed.unwrap_or(most);
        for &i in *group {
            if free(model, &sides[i]) && divisions_of(model, &sides[i], size, opts)? != target {
                if let Some(c) = model.geometry.curves.get_mut(&sides[i][0].curve) {
                    c.sizing.divisions = u32::try_from(target).ok();
                    set.push(c.id);
                }
            }
        }
    }
    Ok(set)
}

fn surface_elements(
    model: &mut Model,
    ids: &[Id],
    triangles: &[[u32; 3]],
    quads: &[[u32; 4]],
    opts: &Options,
    report: &mut Report,
) -> Result<Vec<Id>> {
    let mut made = Vec::with_capacity(triangles.len() + quads.len());
    let all = quads
        .iter()
        .map(|q| (ElementKind::Quad4, q.to_vec()))
        .chain(triangles.iter().map(|t| (ElementKind::Tria3, t.to_vec())));
    let first = next(&model.elements)?;
    for ((kind, e), id) in all.zip(first..) {
        let element = to_id(id)?;
        let nodes = e.iter().map(|&i| ids[i as usize]).collect();
        model.elements.insert(
            element,
            Element {
                id: element,
                kind,
                pid: opts.pid,
                nodes,
                extra: ElementExtra::None,
            },
        );
        made.push(element);
    }
    report.quads += quads.len();
    report.triangles += triangles.len();
    report.elements.extend(&made);
    Ok(made)
}

fn mesh_one(model: &mut Model, surface: Id, opts: &Options) -> Result<Report> {
    let mut report = Report::default();
    clear_surface(model, surface);
    let s = model.geometry.surface(surface)?.clone();
    let size = s.mesh_size.unwrap_or(opts.size);
    if !(size > 0.0 && size.is_finite()) {
        return invalid(format!(
            "surface {surface}: the element size must be above zero"
        ));
    }
    let planar = s.is_planar_region();
    let loops = oriented(model, surface)?;
    let generated = !planar;
    let mapped_sides = (opts.method != Method::Free && loops.len() == 1)
        .then(|| sides(model, &loops[0], generated, opts))
        .flatten();
    if opts.method == Method::Mapped && mapped_sides.is_none() {
        return invalid(format!(
            "surface {surface}: mapped meshing needs three or four sides and no holes"
        ));
    }
    let mut mapped = None;
    if let Some(sides) = &mapped_sides {
        let changed = balance(model, sides, size, opts)?;
        let n: Vec<usize> = sides
            .iter()
            .map(|s| divisions_of(model, s, size, opts))
            .collect::<Result<_>>()?;
        let matching = match n.as_slice() {
            [a, b, c, d] => a == c && b == d,
            [a, b, c] => a == b && b == c,
            _ => false,
        };
        if matching {
            mapped = Some(sides.clone());
        } else if opts.method == Method::Mapped {
            return invalid(format!(
                "surface {surface}: mapped meshing needs matching divisions; the sides have {n:?}"
            ));
        }
        // The balancing was only for this meshing.
        let keep: Vec<(Id, Option<u32>)> = changed
            .iter()
            .filter_map(|c| Some((*c, model.geometry.curves.get(c)?.sizing.divisions)))
            .collect();
        for c in &changed {
            if let Some(c) = model.geometry.curves.get_mut(c) {
                c.sizing.divisions = None;
            }
        }
        if mapped.is_some() {
            for (c, n) in keep {
                if let Some(c) = model.geometry.curves.get_mut(&c) {
                    c.sizing.divisions = n;
                }
            }
        }
        if let Some(sides) = &mapped {
            let mut nodes = Vec::new();
            for side in sides {
                nodes.push(chain(model, side, size, surface, opts, &mut report)?);
            }
            for c in &changed {
                if let Some(c) = model.geometry.curves.get_mut(c) {
                    c.sizing.divisions = None;
                }
            }
            return finish_mapped(model, surface, nodes, planar, opts, report);
        }
    }
    // Free.
    let SurfaceKind::Plane { origin, u, v } = s.kind else {
        return free_curved(model, surface, &loops, size, opts, report);
    };
    let mut ids: Vec<Id> = Vec::new();
    let mut flat: Vec<Vec<P2>> = Vec::new();
    for l in &loops {
        let mut nodes = chain(model, l, size, surface, opts, &mut report)?;
        nodes.pop();
        let p = nodes
            .iter()
            .map(|n| {
                let at = model
                    .node_position_of(*n)
                    .ok_or(Error::Missing("node", *n))?;
                let d = sub(at, origin);
                Ok([dot(d, u), dot(d, v)])
            })
            .collect::<Result<Vec<P2>>>()?;
        flat.push(p);
        ids.extend(nodes);
    }
    let free = FreeOptions {
        size,
        growth: opts.growth,
        quads: opts.quads,
        quad_quality: opts.quad_quality,
        smoothing: opts.smoothing,
        max_points: opts.max_nodes as usize,
    };
    let mesh = mesh2d::free(&flat, &free).map_err(|e| match e {
        Error::Invalid(t) => Error::Invalid(format!("surface {surface}: {t}")),
        Error::Degenerate(t) => Error::Degenerate(format!("surface {surface}: {t}")),
        e => e,
    })?;
    if mesh.capped {
        report.warnings.push(format!(
            "Surface {surface}: stopped adding nodes at the limit of {}; the interior is coarser than asked.",
            opts.max_nodes
        ));
    }
    let interior_from = ids.len();
    for p in mesh.points.iter().skip(interior_from) {
        let xyz = add(origin, add(scale(u, p[0]), scale(v, p[1])));
        ids.push(add_node(model, xyz, &mut report)?);
    }
    let interior = ids[interior_from..].to_vec();
    let elements = surface_elements(model, &ids, &mesh.triangles, &mesh.quads, opts, &mut report)?;
    model.geometry.mesh.surfaces.insert(
        surface,
        SurfaceMesh {
            faces: Vec::new(),
            nodes: interior,
            elements,
        },
    );
    report.method = "free";
    Ok(report)
}

/// Free triangles on a curved surface, made in its parameter space between the
/// nodes of its curves (see `sf_geom::param`).
fn free_curved(
    model: &mut Model,
    surface: Id,
    loops: &[Vec<CurveUse>],
    size: f64,
    opts: &Options,
    mut report: Report,
) -> Result<Report> {
    let mut ids: Vec<Id> = Vec::new();
    let mut points: Vec<V3> = Vec::new();
    let mut boundary: Vec<Vec<u32>> = Vec::new();
    for l in loops {
        let mut nodes = chain(model, l, size, surface, opts, &mut report)?;
        nodes.pop();
        let from = ids.len() as u32;
        boundary.push((from..from + nodes.len() as u32).collect());
        for &n in &nodes {
            points.push(model.node_position_of(n).ok_or(Error::Missing("node", n))?);
        }
        ids.extend(nodes);
    }
    let fill = sf_geom::param::Fill::Size {
        size,
        growth: opts.growth,
        smoothing: opts.smoothing,
        max_points: opts.max_nodes as usize,
    };
    let triangles =
        sf_geom::param::mesh_face(&model.geometry, surface, &boundary, &mut points, fill)?;
    let interior_from = ids.len();
    for &p in points.iter().skip(interior_from) {
        ids.push(add_node(model, p, &mut report)?);
    }
    let interior = ids[interior_from..].to_vec();
    let elements = surface_elements(model, &ids, &triangles, &[], opts, &mut report)?;
    if opts.quads {
        report.warnings.push(format!(
            "Surface {surface}: free meshing of a curved surface makes triangles only."
        ));
    }
    model.geometry.mesh.surfaces.insert(
        surface,
        SurfaceMesh {
            faces: Vec::new(),
            nodes: interior,
            elements,
        },
    );
    report.method = "free";
    Ok(report)
}

trait NodePosition {
    fn node_position_of(&self, node: Id) -> Option<V3>;
}

impl NodePosition for Model {
    /// The basic position of a node the mesher made or shares.
    fn node_position_of(&self, node: Id) -> Option<V3> {
        let n = self.nodes.get(&node)?;
        if n.cs == 0 {
            Some(n.xyz)
        } else {
            sf_model::coords::Frames::new(self)
                .0
                .point_to_basic(n.cs, n.xyz)
        }
    }
}

fn finish_mapped(
    model: &mut Model,
    surface: Id,
    side_nodes: Vec<Vec<Id>>,
    planar: bool,
    opts: &Options,
    mut report: Report,
) -> Result<Report> {
    let positions = |nodes: &[Id]| -> Result<Vec<V3>> {
        nodes
            .iter()
            .map(|&n| model.node_position_of(n).ok_or(Error::Missing("node", n)))
            .collect()
    };
    let p: Vec<Vec<V3>> = side_nodes
        .iter()
        .map(|s| positions(s))
        .collect::<Result<_>>()?;
    // Grid index -> the boundary node there.
    let mut boundary: BTreeMap<usize, Id> = BTreeMap::new();
    let mut mesh = match p.len() {
        4 => {
            let nx = side_nodes[0].len();
            let ny = side_nodes[1].len();
            for i in 0..nx {
                boundary.insert(i, side_nodes[0][i]);
                if let Some(&n) = side_nodes[2].get(nx - 1 - i) {
                    boundary.insert((ny - 1) * nx + i, n);
                }
            }
            for j in 0..ny {
                boundary.insert(j * nx + nx - 1, side_nodes[1][j]);
                if let Some(&n) = side_nodes[3].get(ny - 1 - j) {
                    boundary.insert(j * nx, n);
                }
            }
            let sides = [p[0].clone(), p[1].clone(), p[2].clone(), p[3].clone()];
            mesh2d::mapped4(&sides, opts.quads)?
        }
        _ => {
            let n = side_nodes[0].len() - 1;
            let mut index = 0;
            for j in 0..=n {
                for i in 0..=n - j {
                    let node = if j == 0 {
                        side_nodes[0].get(i)
                    } else if i == 0 {
                        side_nodes[2].get(n - j)
                    } else if i + j == n {
                        side_nodes[1].get(j)
                    } else {
                        None
                    };
                    if let Some(&node) = node {
                        boundary.insert(index, node);
                    }
                    index += 1;
                }
            }
            let sides = [p[0].clone(), p[1].clone(), p[2].clone()];
            mesh2d::mapped3(&sides, opts.quads)?
        }
    };
    if !planar {
        for (i, point) in mesh.points.iter_mut().enumerate() {
            if !boundary.contains_key(&i) {
                *point = model.geometry.closest_on_surface(surface, *point)?;
            }
        }
    }
    let mut ids = Vec::with_capacity(mesh.points.len());
    let mut interior = Vec::new();
    for (i, &point) in mesh.points.iter().enumerate() {
        match boundary.get(&i) {
            Some(&n) => ids.push(n),
            None => {
                let n = add_node(model, point, &mut report)?;
                interior.push(n);
                ids.push(n);
            }
        }
    }
    // A closed surface joins itself; no element may collapse.
    for e in mesh
        .quads
        .iter()
        .map(|q| &q[..])
        .chain(mesh.triangles.iter().map(|t| &t[..]))
    {
        let distinct: BTreeSet<Id> = e.iter().map(|&i| ids[i as usize]).collect();
        if distinct.len() != e.len() {
            return invalid(format!(
                "surface {surface}: the divisions are too coarse for this closed surface"
            ));
        }
    }
    let elements = surface_elements(model, &ids, &mesh.triangles, &mesh.quads, opts, &mut report)?;
    model.geometry.mesh.surfaces.insert(
        surface,
        SurfaceMesh {
            faces: Vec::new(),
            nodes: interior,
            elements,
        },
    );
    report.method = "mapped";
    Ok(report)
}

/// Meshes surfaces in turn, sharing the nodes of shared curves, and measures
/// the new elements. A surface already meshed is meshed again.
pub fn mesh_surfaces(model: &mut Model, surfaces: &[Id], opts: &Options) -> Result<Report> {
    if surfaces.is_empty() {
        return invalid("pick at least one surface");
    }
    let mut m = model.clone();
    for &s in surfaces {
        m.geometry.surface(s)?;
    }
    // Those being remeshed give up their curves first.
    for &s in surfaces {
        clear_surface(&mut m, s);
    }
    let mut report = Report::default();
    for &s in surfaces {
        report.absorb(mesh_one(&mut m, s, opts)?);
    }
    report.nodes.retain(|n| m.nodes.contains_key(n));
    if opts.pid == 0 {
        report
            .warnings
            .push("The new elements have no property yet.".into());
    }
    report.quality = worst_quality(&m, &report.elements);
    *model = m;
    Ok(report)
}

/// The worst value of each metric over the elements.
pub fn worst_quality(model: &Model, elements: &[Id]) -> Vec<(Metric, f64)> {
    let Ok(measured) = quality::check(model, Some(elements), &Thresholds::default()) else {
        return Vec::new();
    };
    Metric::ALL
        .iter()
        .filter_map(|&m| Some((m, measured.worst(m)?.1)))
        .collect()
}

/// Every geometry target that carries a load or constraint but has no mesh.
pub fn unmeshed_targets(model: &Model) -> Vec<Target> {
    let g = &model.geometry;
    // A surface is meshed by shells or by the faces of a solid mesh.
    let meshed = |t: &Target| match t {
        Target::Point(p) => g.mesh.points.contains_key(p),
        Target::Curve(c) => g.mesh.curves.contains_key(c),
        Target::Surface(s) => g.mesh.surfaces.contains_key(s),
    };
    g.loads
        .iter()
        .map(|l| l.target)
        .chain(g.constraints.iter().map(|c| c.target))
        .filter(|t| !meshed(t))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Whether a curve is a straight line, for callers choosing sizes.
pub fn is_straight(model: &Model, curve: Id) -> bool {
    matches!(model.geometry.shape(curve), Ok(Shape::Line(..)))
}
