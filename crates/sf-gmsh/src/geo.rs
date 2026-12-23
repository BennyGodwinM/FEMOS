//! Stressfield geometry as a `.geo` script for Gmsh's built-in kernel.
//!
//! * Points, lines, arcs and planar surfaces are written as they are (arcs in
//!   pieces of at most 120 degrees). B-spline curves are written as splines
//!   through samples of the curve; nodes are put back on the curve afterwards.
//! * Ruled, extruded and revolved surfaces are written as a grid of four-sided
//!   patches cut where their arcs are cut, so that full circles and seams work.
//! * Every Stressfield point, curve, surface and solid gets a Physical group
//!   with its own id.
//! * A curve with its own divisions, size or bias keeps exactly the node
//!   spacing the built-in mesher would give it; a curve that already carries a
//!   mesh keeps its nodes.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;
use std::fmt::Write;

use sf_geom::curve::Shape;
use sf_geom::{CurveUse, SurfaceKind};
use sf_model::{Id, Model, V3};

use crate::{invalid, Error, Options};

/// What to mesh.
#[derive(Clone, Debug)]
pub struct GeoJob {
    /// Surfaces meshed with shell elements.
    pub surfaces: Vec<Id>,
    /// Solids as (id, closed shell of surfaces): meshed with solid elements.
    pub volumes: Vec<(Id, Vec<Id>)>,
    /// Element size where neither a surface nor a curve gives one.
    pub size: f64,
    pub quads: bool,
    /// Transfinite (mapped) meshing of three- and four-sided regions.
    pub mapped: bool,
    /// Property of the new elements; 0 is none.
    pub pid: Id,
    /// Divisions of curves that have their own sizing are worked out as the
    /// built-in mesher does it, with these.
    pub seeding: sf_automesh::Options,
}

impl Default for GeoJob {
    fn default() -> Self {
        GeoJob {
            surfaces: Vec::new(),
            volumes: Vec::new(),
            size: 1.0,
            quads: true,
            mapped: false,
            pid: 0,
            seeding: sf_automesh::Options::default(),
        }
    }
}

/// The script and what is in it.
#[derive(Clone, Debug, Default)]
pub struct Geo {
    pub text: String,
    /// 2 or 3.
    pub dimension: u8,
    pub curves: BTreeSet<Id>,
    pub surfaces: BTreeSet<Id>,
    pub points: BTreeSet<Id>,
    pub volumes: BTreeSet<Id>,
    pub warnings: Vec<String>,
}

/// One curve cut into the pieces that are written.
struct Cut {
    shape: Shape,
    start: Id,
    end: Id,
    size: f64,
    /// Parameters of the piece ends, from 0 to 1.
    cuts: Vec<f64>,
    /// Parameters of the nodes, when the divisions are prescribed.
    nodes: Option<Vec<f64>>,
    /// The curve already has a mesh, which is kept.
    fixed: bool,
    point_tags: Vec<i64>,
    tags: Vec<i64>,
}

const SAME: f64 = 1e-9;

fn insert_cut(cuts: &mut Vec<f64>, t: f64) -> bool {
    if cuts.iter().any(|c| (c - t).abs() < 1e-7) {
        return false;
    }
    cuts.push(t);
    cuts.sort_by(f64::total_cmp);
    true
}

fn uniform(k: usize) -> Vec<f64> {
    (0..=k).map(|i| i as f64 / k as f64).collect()
}

fn base_pieces(shape: &Shape, closed: bool) -> usize {
    match shape {
        Shape::Line(..) => 1,
        Shape::Arc { sweep, .. } => (sweep / (TAU / 3.0) - 1e-9).ceil().max(1.0) as usize,
        Shape::Spline(_) => {
            if closed {
                3
            } else {
                1
            }
        }
    }
}

struct Writer<'a> {
    model: &'a Model,
    job: &'a GeoJob,
    text: String,
    curves: BTreeMap<Id, Cut>,
    /// Surface id to the size it asks for.
    sizes: BTreeMap<Id, f64>,
    next_point: i64,
    next_curve: i64,
    next_surface: i64,
    next_loop: i64,
    patches: BTreeMap<Id, Vec<i64>>,
    warnings: Vec<String>,
}

fn braces(values: &[i64]) -> String {
    let v: Vec<String> = values.iter().map(i64::to_string).collect();
    format!("{{{}}}", v.join(", "))
}

const MOST_TAG: u32 = 1 << 30;

impl Writer<'_> {
    fn point(&mut self, p: V3, size: Option<f64>) -> i64 {
        let tag = self.next_point;
        self.next_point += 1;
        self.write_point(tag, p, size);
        tag
    }

    fn write_point(&mut self, tag: i64, p: V3, size: Option<f64>) {
        let [x, y, z] = p;
        let _ = match size {
            Some(s) => writeln!(self.text, "Point({tag}) = {{{x}, {y}, {z}, {s}}};"),
            None => writeln!(self.text, "Point({tag}) = {{{x}, {y}, {z}}};"),
        };
    }

    /// Cuts every curve of the surfaces.
    fn cut_curves(&mut self, surfaces: &[Id]) -> Result<(), Error> {
        let g = &self.model.geometry;
        for &s in surfaces {
            let size = self.sizes.get(&s).copied().unwrap_or(self.job.size);
            for id in g.curves_of_surface(s) {
                let c = g.curve(id)?;
                let size = c.sizing.size.unwrap_or(size);
                if let Some(cut) = self.curves.get_mut(&id) {
                    cut.size = cut.size.min(size);
                    continue;
                }
                let shape = g.shape(id)?;
                let cut = Cut {
                    start: c.start,
                    end: c.end,
                    size,
                    cuts: uniform(base_pieces(&shape, c.start == c.end)),
                    nodes: None,
                    fixed: false,
                    point_tags: Vec::new(),
                    tags: Vec::new(),
                    shape,
                };
                self.curves.insert(id, cut);
            }
        }
        let ids: Vec<Id> = self.curves.keys().copied().collect();
        for id in ids {
            self.prescribe(id)?;
        }
        Ok(())
    }

    /// Takes the node spacing of a curve's sizing, or of its existing mesh.
    fn prescribe(&mut self, id: Id) -> Result<(), Error> {
        let g = &self.model.geometry;
        let c = g.curve(id)?;
        let Some(cut) = self.curves.get_mut(&id) else {
            return Ok(());
        };
        let closed = c.start == c.end;
        if let Some(mesh) = g.mesh.curves.get(&id) {
            let mut t: Vec<f64> = mesh
                .nodes
                .iter()
                .filter_map(|n| self.model.nodes.get(n))
                .map(|n| cut.shape.closest(n.xyz).0)
                .collect();
            if closed {
                t.retain(|t| *t > 1e-6 && *t < 1.0 - 1e-6);
            }
            t.extend([0.0, 1.0]);
            t.sort_by(f64::total_cmp);
            t.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
            cut.cuts = t.clone();
            cut.nodes = Some(t);
            cut.fixed = true;
            return Ok(());
        }
        let s = c.sizing;
        if s.divisions.is_none() && s.size.is_none() && s.bias == 1.0 {
            return Ok(());
        }
        let fractions = sf_automesh::fractions(self.model, id, cut.size, &self.job.seeding)?;
        let t = cut.shape.parameters(&fractions);
        let n = t.len().saturating_sub(1);
        if n == 0 {
            return Ok(());
        }
        let k = base_pieces(&cut.shape, closed).min(n).max(1);
        let mut at: BTreeSet<usize> = (0..=k).map(|i| (i * n + k / 2) / k).collect();
        // A spacing that turns round in the middle is cut there.
        if s.symmetric && n >= 2 {
            at.extend([n / 2, n - n / 2]);
        }
        cut.cuts = at.iter().filter_map(|&i| t.get(i).copied()).collect();
        cut.nodes = Some(t);
        Ok(())
    }

    /// The sides of a swept surface as (curve use, whether its parameter runs
    /// against the surface's).
    fn sides(&self, surface: Id) -> Result<Option<[(Id, bool); 4]>, Error> {
        let s = self.model.geometry.surface(surface)?;
        if !matches!(
            s.kind,
            SurfaceKind::Ruled { .. } | SurfaceKind::Extruded { .. } | SurfaceKind::Revolved { .. }
        ) {
            return Ok(None);
        }
        let [l] = s.loops.as_slice() else {
            return Ok(None);
        };
        let &[a, right, b, left] = l.as_slice() else {
            return Ok(None);
        };
        // u runs along the profile (sides 0 and 2), v across it (1 and 3).
        let side = |u: CurveUse, backwards: bool| (u.curve, u.reversed != backwards);
        Ok(Some([
            side(a, false),
            side(right, false),
            side(b, true),
            side(left, true),
        ]))
    }

    /// Cuts opposite sides of swept surfaces at the same places.
    fn pair_sides(&mut self, surfaces: &[Id]) -> Result<(), Error> {
        for _ in 0..20 {
            let mut changed = false;
            for &s in surfaces {
                let Some(sides) = self.sides(s)? else {
                    continue;
                };
                for (p, q) in [(0usize, 2usize), (1, 3)] {
                    let pair = [sides[p], sides[q]];
                    let flip = |t: f64, back: bool| if back { 1.0 - t } else { t };
                    let mut all: Vec<f64> = Vec::new();
                    for (c, back) in pair {
                        for &t in self.curves.get(&c).map_or(&[][..], |c| &c.cuts) {
                            insert_cut(&mut all, flip(t, back));
                        }
                    }
                    for (c, back) in pair {
                        let Some(cut) = self.curves.get_mut(&c) else {
                            continue;
                        };
                        for &u in &all {
                            if !cut.cuts.iter().any(|t| (flip(*t, back) - u).abs() < 1e-7) {
                                if cut.fixed {
                                    return invalid(format!(
                                        "surface {s}: curve {c} already has a mesh whose nodes do \
                                         not match the opposite side; delete that mesh first"
                                    ));
                                }
                                changed |= insert_cut(&mut cut.cuts, flip(u, back).clamp(0.0, 1.0));
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Ok(())
    }

    /// Makes opposite sides of mapped regions carry equal divisions.
    fn balance_mapped(&mut self, surfaces: &[Id]) -> Result<(), Error> {
        for &s in surfaces {
            let surface = self.model.geometry.surface(s)?;
            let sides: Vec<Id> = surface.loops.iter().flatten().map(|u| u.curve).collect();
            let whole = |c: &Id| self.curves.get(c).is_some_and(|c| c.cuts.len() == 2);
            if surface.loops.len() != 1
                || !(3..=4).contains(&sides.len())
                || !sides.iter().all(whole)
            {
                self.warnings.push(format!(
                    "Surface {s}: not three or four single sides without holes; meshed free."
                ));
                continue;
            }
            let groups: &[&[usize]] = if sides.len() == 4 {
                &[&[0, 2], &[1, 3]]
            } else {
                &[&[0, 1, 2]]
            };
            for group in groups {
                let curves: Vec<Id> = group
                    .iter()
                    .filter_map(|&i| sides.get(i).copied())
                    .collect();
                let count = |c: &Cut| match &c.nodes {
                    Some(t) => t.len().saturating_sub(1).max(1),
                    None => (c.shape.length() / c.size - 1e-6).ceil().clamp(1.0, 1e5) as usize,
                };
                let cut = |c: &Id| self.curves.get(c);
                let fixed = curves.iter().filter_map(cut).find(|c| c.fixed).map(count);
                let n = fixed
                    .unwrap_or_else(|| curves.iter().filter_map(cut).map(count).max().unwrap_or(1));
                for c in curves {
                    if let Some(cut) = self.curves.get_mut(&c) {
                        if !cut.fixed && count(cut) != n {
                            cut.nodes = Some(cut.shape.parameters(&uniform(n)));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn write_curves(&mut self) -> Result<(), Error> {
        // The size asked for at each point is the smallest of its curves'.
        let mut at: BTreeMap<Id, f64> = BTreeMap::new();
        for c in self.curves.values() {
            for p in [c.start, c.end] {
                let s = at.entry(p).or_insert(c.size);
                *s = s.min(c.size);
            }
        }
        for (&p, &size) in &at {
            let xyz = self.model.geometry.point(p)?;
            self.write_point(i64::from(p), xyz, Some(size));
        }
        let ids: Vec<Id> = self.curves.keys().copied().collect();
        for id in ids {
            let Some(mut cut) = self.curves.remove(&id) else {
                continue;
            };
            let pieces = cut.cuts.len().saturating_sub(1);
            let last = cut.cuts.len().saturating_sub(1);
            cut.point_tags = cut
                .cuts
                .clone()
                .iter()
                .enumerate()
                .map(|(i, &t)| {
                    if i == 0 {
                        i64::from(cut.start)
                    } else if i == last {
                        i64::from(cut.end)
                    } else {
                        self.point(cut.shape.point(t), Some(cut.size))
                    }
                })
                .collect();
            let center = match &cut.shape {
                Shape::Arc { center, .. } => Some(self.point(*center, None)),
                _ => None,
            };
            for i in 0..pieces {
                let tag = if i == 0 {
                    i64::from(id)
                } else {
                    let t = self.next_curve;
                    self.next_curve += 1;
                    t
                };
                cut.tags.push(tag);
                let (Some(&a), Some(&b), Some(&t0), Some(&t1)) = (
                    cut.point_tags.get(i),
                    cut.point_tags.get(i + 1),
                    cut.cuts.get(i),
                    cut.cuts.get(i + 1),
                ) else {
                    continue;
                };
                match (&cut.shape, center) {
                    (Shape::Arc { .. }, Some(c)) => {
                        let _ = writeln!(self.text, "Circle({tag}) = {{{a}, {c}, {b}}};");
                    }
                    (Shape::Spline(n), _) => {
                        let samples = (n.points.len() * 8).clamp(16, 200) / pieces.max(1);
                        let samples = samples.max(4);
                        let mut list = vec![a];
                        for k in 1..samples {
                            let t = t0 + (t1 - t0) * k as f64 / samples as f64;
                            list.push(self.point(cut.shape.point(t), None));
                        }
                        list.push(b);
                        let _ = writeln!(self.text, "Spline({tag}) = {};", braces(&list));
                    }
                    _ => {
                        let _ = writeln!(self.text, "Line({tag}) = {{{a}, {b}}};");
                    }
                }
                self.transfinite(&cut, tag, t0, t1);
            }
            self.curves.insert(id, cut);
        }
        Ok(())
    }

    fn transfinite(&mut self, cut: &Cut, tag: i64, t0: f64, t1: f64) {
        let Some(nodes) = &cut.nodes else {
            return;
        };
        let mut t = vec![t0];
        t.extend(
            nodes
                .iter()
                .copied()
                .filter(|&t| t > t0 + 1e-7 && t < t1 - 1e-7),
        );
        t.push(t1);
        let n = t.len() - 1;
        let length = |i: usize| {
            let at = |k: usize| cut.shape.point(t.get(k).copied().unwrap_or(1.0));
            sf_geom::vec::dist(at(i), at(i + 1))
        };
        let mut ratio = 1.0;
        if n > 1 {
            let (first, last) = (length(0), length(n - 1));
            if first > SAME && last > SAME {
                ratio = (last / first).powf(1.0 / (n - 1) as f64);
            }
        }
        let _ = write!(self.text, "Transfinite Curve{{{tag}}} = {}", n + 1);
        if (ratio - 1.0).abs() > 1e-6 {
            let _ = write!(self.text, " Using Progression {ratio}");
        }
        self.text.push_str(";\n");
    }

    fn curve_loop(&mut self, signed: &[i64]) -> i64 {
        let tag = self.next_loop;
        self.next_loop += 1;
        let _ = writeln!(self.text, "Curve Loop({tag}) = {};", braces(signed));
        tag
    }

    /// The signed pieces of one curve use, in walking order.
    fn walk(&self, u: CurveUse) -> Vec<i64> {
        let Some(cut) = self.curves.get(&u.curve) else {
            return Vec::new();
        };
        if u.reversed {
            cut.tags.iter().rev().map(|t| -t).collect()
        } else {
            cut.tags.clone()
        }
    }

    fn surface_tag(&mut self, surface: Id) -> i64 {
        let list = self.patches.entry(surface).or_default();
        let tag = if list.is_empty() {
            i64::from(surface)
        } else {
            self.next_surface += 1;
            self.next_surface - 1
        };
        list.push(tag);
        tag
    }

    fn planar(&mut self, surface: Id) -> Result<(), Error> {
        let s = self.model.geometry.surface(surface)?;
        let mut loops = Vec::new();
        for l in &s.loops {
            let signed: Vec<i64> = l.iter().flat_map(|&u| self.walk(u)).collect();
            loops.push(self.curve_loop(&signed));
        }
        let tag = self.surface_tag(surface);
        let _ = writeln!(self.text, "Plane Surface({tag}) = {};", braces(&loops));
        if self.job.mapped {
            let single = s.loops.len() == 1
                && s.loops.iter().flatten().count()
                    == s.loops
                        .iter()
                        .flat_map(|l| l.iter())
                        .flat_map(|&u| self.walk(u))
                        .count();
            if single && (3..=4).contains(&s.loops.iter().flatten().count()) {
                let _ = writeln!(self.text, "Transfinite Surface{{{tag}}};");
            }
        }
        Ok(())
    }

    /// A surface that is not flat and not a sweep: only one patch of three or
    /// four curves can be written.
    fn filled(&mut self, surface: Id) -> Result<(), Error> {
        let s = self.model.geometry.surface(surface)?;
        let signed: Vec<i64> = s
            .loops
            .iter()
            .flatten()
            .flat_map(|&u| self.walk(u))
            .collect();
        if s.loops.len() != 1 || !(3..=4).contains(&signed.len()) {
            return invalid(format!(
                "surface {surface}: this {} surface cannot be given to Gmsh (it needs one loop of \
                 three or four curve pieces); use the built-in mesher",
                s.type_name()
            ));
        }
        let l = self.curve_loop(&signed);
        let tag = self.surface_tag(surface);
        let _ = writeln!(self.text, "Surface({tag}) = {{{l}}};");
        Ok(())
    }

    /// An interior line of a swept surface from `(u0, v0)` to `(u1, v1)`.
    fn connector(
        &mut self,
        surface: Id,
        a: i64,
        b: i64,
        from: [f64; 2],
        to: [f64; 2],
    ) -> Result<i64, Error> {
        let g = &self.model.geometry;
        let at = |k: usize| {
            let f = k as f64 / 16.0;
            g.surface_point(
                surface,
                from[0] + (to[0] - from[0]) * f,
                from[1] + (to[1] - from[1]) * f,
            )
        };
        let points: Vec<V3> = (0..=16).map(at).collect::<Result<_, _>>()?;
        let tag = self.next_curve;
        self.next_curve += 1;
        let (p, q) = (at(0)?, at(16)?);
        let chord = sf_geom::vec::dist(p, q);
        let straight = points.iter().enumerate().all(|(k, x)| {
            sf_geom::vec::dist(*x, sf_geom::vec::lerp(p, q, k as f64 / 16.0)) <= 1e-7 * chord
        });
        if straight {
            let _ = writeln!(self.text, "Line({tag}) = {{{a}, {b}}};");
        } else {
            let mut list = vec![a];
            for &x in points.iter().take(16).skip(1) {
                list.push(self.point(x, None));
            }
            list.push(b);
            let _ = writeln!(self.text, "Spline({tag}) = {};", braces(&list));
        }
        Ok(tag)
    }

    /// Whether the patch between two corners in surface coordinates is flat.
    fn flat(&self, surface: Id, low: [f64; 2], high: [f64; 2]) -> Result<bool, Error> {
        let g = &self.model.geometry;
        let mut points = [[0.0; 3]; 25];
        for (k, p) in points.iter_mut().enumerate() {
            let (i, j) = ((k % 5) as f64 / 4.0, (k / 5) as f64 / 4.0);
            *p = g.surface_point(
                surface,
                low[0] + (high[0] - low[0]) * i,
                low[1] + (high[1] - low[1]) * j,
            )?;
        }
        // The two diagonals give the normal.
        let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let (d, e) = (sub(points[24], points[0]), sub(points[20], points[4]));
        let n = [
            d[1] * e[2] - d[2] * e[1],
            d[2] * e[0] - d[0] * e[2],
            d[0] * e[1] - d[1] * e[0],
        ];
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let scale = sf_geom::vec::dist(points[0], points[24]);
        Ok(length > 0.0
            && points.iter().all(|p| {
                let q = sub(*p, points[0]);
                ((q[0] * n[0] + q[1] * n[1] + q[2] * n[2]) / length).abs() <= 1e-7 * scale
            }))
    }

    fn swept(&mut self, surface: Id, sides: [(Id, bool); 4]) -> Result<(), Error> {
        let size = self.sizes.get(&surface).copied().unwrap_or(self.job.size);
        // Per side: the cut positions in surface coordinates, ascending, with
        // the point tags there and the signed piece towards increasing values.
        let mut side_data = Vec::new();
        for (c, back) in sides {
            let Some(cut) = self.curves.get(&c) else {
                return invalid(format!("surface {surface}: curve {c} is missing"));
            };
            let mut at: Vec<f64> = cut
                .cuts
                .iter()
                .map(|&t| if back { 1.0 - t } else { t })
                .collect();
            let mut points = cut.point_tags.clone();
            let mut pieces = cut.tags.clone();
            if back {
                at.reverse();
                points.reverse();
                pieces.reverse();
                pieces.iter_mut().for_each(|p| *p = -*p);
            }
            side_data.push((at, points, pieces));
        }
        let [a, right, b, left] = side_data.as_slice() else {
            return invalid(format!("surface {surface}: it needs four sides"));
        };
        let (u, v) = (a.0.clone(), right.0.clone());
        let matches = |x: &[f64], y: &[f64]| {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| (a - b).abs() < 1e-6)
        };
        if !matches(&u, &b.0) || !matches(&v, &left.0) || u.len() < 2 || v.len() < 2 {
            return invalid(format!(
                "surface {surface}: the opposite sides cannot be cut alike; use the built-in mesher"
            ));
        }
        let (nu, nv) = (u.len() - 1, v.len() - 1);
        let mut grid: BTreeMap<(usize, usize), i64> = BTreeMap::new();
        for (i, (&p, &q)) in a.1.iter().zip(&b.1).enumerate() {
            grid.insert((i, 0), p);
            grid.insert((i, nv), q);
        }
        for (j, (&p, &q)) in left.1.iter().zip(&right.1).enumerate() {
            grid.insert((0, j), p);
            grid.insert((nu, j), q);
        }
        for j in 1..nv {
            for i in 1..nu {
                let (Some(&ui), Some(&vj)) = (u.get(i), v.get(j)) else {
                    continue;
                };
                let p = self.model.geometry.surface_point(surface, ui, vj)?;
                let tag = self.point(p, Some(size));
                grid.insert((i, j), tag);
            }
        }
        let at = |i: usize, j: usize| grid.get(&(i, j)).copied().unwrap_or(0);
        let param = |i: usize, j: usize| {
            [
                u.get(i).copied().unwrap_or(1.0),
                v.get(j).copied().unwrap_or(1.0),
            ]
        };
        // Pieces towards increasing u (h) and v (w).
        let mut h: BTreeMap<(usize, usize), i64> = BTreeMap::new();
        let mut w: BTreeMap<(usize, usize), i64> = BTreeMap::new();
        for (i, (&p, &q)) in a.2.iter().zip(&b.2).enumerate() {
            h.insert((i, 0), p);
            h.insert((i, nv), q);
        }
        for (j, (&p, &q)) in left.2.iter().zip(&right.2).enumerate() {
            w.insert((0, j), p);
            w.insert((nu, j), q);
        }
        for j in 1..nv {
            for i in 0..nu {
                let tag = self.connector(
                    surface,
                    at(i, j),
                    at(i + 1, j),
                    param(i, j),
                    param(i + 1, j),
                )?;
                h.insert((i, j), tag);
            }
        }
        for i in 1..nu {
            for j in 0..nv {
                let tag = self.connector(
                    surface,
                    at(i, j),
                    at(i, j + 1),
                    param(i, j),
                    param(i, j + 1),
                )?;
                w.insert((i, j), tag);
            }
        }
        for j in 0..nv {
            for i in 0..nu {
                let get = |m: &BTreeMap<(usize, usize), i64>, k| m.get(&k).copied().unwrap_or(0);
                let l = self.curve_loop(&[
                    get(&h, (i, j)),
                    get(&w, (i + 1, j)),
                    -get(&h, (i, j + 1)),
                    -get(&w, (i, j)),
                ]);
                let tag = self.surface_tag(surface);
                // Gmsh 5.0.0 never finishes sizing from curvature beside a
                // flat patch written as a filled surface.
                let kind = if self.flat(surface, param(i, j), param(i + 1, j + 1))? {
                    "Plane Surface"
                } else {
                    "Surface"
                };
                let _ = writeln!(self.text, "{kind}({tag}) = {{{l}}};");
            }
        }
        Ok(())
    }
}

fn check_ids<'a>(ids: impl Iterator<Item = &'a Id>, what: &str) -> Result<(), Error> {
    for &id in ids {
        if id == 0 || id >= MOST_TAG {
            return invalid(format!("{what} id {id} is too large for Gmsh"));
        }
    }
    Ok(())
}

/// Writes the meshing script of `job`.
pub fn write_geo(model: &Model, job: &GeoJob, options: &Options) -> Result<Geo, Error> {
    let g = &model.geometry;
    let mut surfaces: BTreeSet<Id> = job.surfaces.iter().copied().collect();
    for (_, shell) in &job.volumes {
        if shell.len() < 2 {
            return invalid("a solid needs a closed shell of surfaces");
        }
        surfaces.extend(shell);
    }
    if surfaces.is_empty() {
        return invalid("pick at least one surface");
    }
    if !(job.size > 0.0 && job.size.is_finite()) {
        return invalid("the element size must be above zero");
    }
    let surfaces: Vec<Id> = surfaces.into_iter().collect();
    let mut sizes = BTreeMap::new();
    for &s in &surfaces {
        let solid_size = job
            .volumes
            .iter()
            .filter(|v| v.1.contains(&s))
            .find_map(|v| g.solids.get(&v.0)?.mesh_size);
        let size = g.surface(s)?.mesh_size.or(solid_size).unwrap_or(job.size);
        if !(size > 0.0 && size.is_finite()) {
            return invalid(format!("surface {s}: the element size must be above zero"));
        }
        sizes.insert(s, size);
    }
    check_ids(surfaces.iter(), "surface")?;
    check_ids(g.points.keys(), "point")?;
    check_ids(g.curves.keys(), "curve")?;
    check_ids(job.volumes.iter().map(|v| &v.0), "solid")?;
    let top = |id: Option<&Id>| i64::from(id.copied().unwrap_or(0)) + 1;
    let mut w = Writer {
        model,
        job,
        text: String::from("// Written by Stressfield for Gmsh.\n"),
        curves: BTreeMap::new(),
        sizes,
        next_point: top(g.points.keys().next_back()),
        next_curve: top(g.curves.keys().next_back()),
        next_surface: top(g.surfaces.keys().next_back()),
        next_loop: 1,
        patches: BTreeMap::new(),
        warnings: Vec::new(),
    };
    w.cut_curves(&surfaces)?;
    if job.mapped {
        w.balance_mapped(&surfaces)?;
    }
    w.pair_sides(&surfaces)?;
    w.write_curves()?;
    for &s in &surfaces {
        match (w.sides(s)?, &g.surface(s)?.kind) {
            (_, SurfaceKind::Plane { .. }) => w.planar(s)?,
            (Some(sides), _) => w.swept(s, sides)?,
            (None, _) => w.filled(s)?,
        }
    }
    for (i, (_, shell)) in job.volumes.iter().enumerate() {
        let tags: Vec<i64> = shell
            .iter()
            .filter_map(|s| w.patches.get(s))
            .flatten()
            .copied()
            .collect();
        let volume = job.volumes.get(i).map_or(0, |v| i64::from(v.0));
        let _ = writeln!(w.text, "Surface Loop({}) = {};", i + 1, braces(&tags));
        let _ = writeln!(w.text, "Volume({volume}) = {{{}}};", i + 1);
    }
    let mut points = BTreeSet::new();
    for c in w.curves.values() {
        points.extend([c.start, c.end]);
    }
    for &p in &points {
        let _ = writeln!(w.text, "Physical Point({p}) = {{{p}}};");
    }
    for (&id, c) in &w.curves {
        let _ = writeln!(w.text, "Physical Curve({id}) = {};", braces(&c.tags));
    }
    for (&id, tags) in &w.patches {
        let _ = writeln!(w.text, "Physical Surface({id}) = {};", braces(tags));
    }
    for (v, _) in &job.volumes {
        let _ = writeln!(w.text, "Physical Volume({v}) = {{{v}}};");
    }
    let dimension = if job.volumes.is_empty() { 2 } else { 3 };
    // Solids are filled with tetrahedra; recombination is for shell meshes.
    options.script(&mut w.text, job.quads && dimension == 2);
    let grown: Vec<i64> = if dimension == 2 {
        w.patches.values().flatten().copied().collect()
    } else {
        job.volumes.iter().map(|v| i64::from(v.0)).collect()
    };
    options.growth_field(&mut w.text, dimension, &grown, job.size);
    options.extra(&mut w.text);
    Ok(Geo {
        dimension,
        curves: w.curves.keys().copied().collect(),
        surfaces: surfaces.into_iter().collect(),
        points,
        volumes: job.volumes.iter().map(|v| v.0).collect(),
        warnings: w.warnings,
        text: w.text,
    })
}
