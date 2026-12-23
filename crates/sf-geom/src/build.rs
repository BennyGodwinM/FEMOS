//! Constructing points, curves and surfaces. Every function either succeeds or
//! leaves the geometry unchanged.

use crate::curve::{Curve, CurveKind, Shape, Sizing};
use crate::nurbs::Nurbs;
use crate::surface::{CurveUse, Surface, SurfaceKind};
use crate::vec::*;
use crate::{degenerate, invalid, next_id, GeomError, Geometry, Id, Point, Result, V3};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

/// What the new surface is made of.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Made {
    pub points: Vec<Id>,
    pub curves: Vec<Id>,
    pub surfaces: Vec<Id>,
}

impl Geometry {
    pub fn add_point(&mut self, xyz: V3) -> Result<Id> {
        if !finite(xyz) {
            return invalid("a point needs finite coordinates");
        }
        let id = next_id(&self.points);
        self.points.insert(id, Point { id, xyz });
        Ok(id)
    }

    /// An existing point within `tolerance` of `xyz`, or a new one.
    pub fn point_at(&mut self, xyz: V3, tolerance: f64) -> Result<Id> {
        let found = self
            .points
            .values()
            .find(|p| dist(p.xyz, xyz) <= tolerance.max(0.0));
        match found {
            Some(p) => Ok(p.id),
            None => self.add_point(xyz),
        }
    }

    /// A curve of any kind between two existing points, as importers need.
    pub fn add_curve(&mut self, kind: CurveKind, start: Id, end: Id) -> Result<Id> {
        self.point(start)?;
        self.point(end)?;
        let id = next_id(&self.curves);
        self.curves.insert(
            id,
            Curve {
                id,
                kind,
                start,
                end,
                sizing: Sizing::default(),
            },
        );
        if let Err(e) = self.shape(id) {
            self.curves.remove(&id);
            return Err(e);
        }
        Ok(id)
    }

    /// A surface of any kind bounded by loops of existing curves (outer loop
    /// first), each walked counter-clockwise about `du x dv`, holes clockwise.
    pub fn add_surface(&mut self, kind: SurfaceKind, loops: Vec<Vec<CurveUse>>) -> Result<Id> {
        if loops.iter().any(Vec::is_empty) {
            return invalid("a surface loop needs at least one curve");
        }
        for u in loops.iter().flatten() {
            self.curve(u.curve)?;
        }
        if let SurfaceKind::Spline(n) = &kind {
            n.check()?;
        }
        let id = next_id(&self.surfaces);
        self.surfaces.insert(
            id,
            Surface {
                id,
                kind,
                loops,
                mesh_size: None,
            },
        );
        if let Err(e) = crate::param::Face::new(self, id) {
            self.surfaces.remove(&id);
            return Err(e);
        }
        Ok(id)
    }

    pub fn add_line(&mut self, a: Id, b: Id) -> Result<Id> {
        let (pa, pb) = (self.point(a)?, self.point(b)?);
        if a == b || !(dist(pa, pb) > 0.0) {
            return degenerate("the two ends of the line coincide");
        }
        self.add_curve(CurveKind::Line, a, b)
    }

    /// A line between two existing points, reusing one already there.
    pub fn line_between(&mut self, a: Id, b: Id) -> Result<Id> {
        let found = self.curves.values().find(|c| {
            c.kind == CurveKind::Line && ((c.start, c.end) == (a, b) || (c.start, c.end) == (b, a))
        });
        match found {
            Some(c) => Ok(c.id),
            None => self.add_line(a, b),
        }
    }

    /// The arc from point `a` through `mid` to point `b`.
    pub fn add_arc_3(&mut self, a: Id, mid: V3, b: Id) -> Result<Id> {
        let (pa, pb) = (self.point(a)?, self.point(b)?);
        let (u, v) = (sub(mid, pa), sub(pb, pa));
        let n = cross(u, v);
        let size = norm(u) * norm(v);
        if !(size > 0.0) || norm(n) <= 1e-9 * size {
            return degenerate("the three arc points are in a straight line or coincide");
        }
        // Circumcentre of the triangle pa, mid, pb.
        let n2 = dot(n, n);
        let center = add(
            pa,
            scale(
                add(scale(cross(n, u), dot(v, v)), scale(cross(v, n), dot(u, u))),
                1.0 / (2.0 * n2),
            ),
        );
        let normal = unit(n).ok_or_else(|| GeomError::Degenerate("no arc plane".into()))?;
        let sweep = angle_about(sub(pa, center), sub(pb, center), normal);
        self.add_curve(
            CurveKind::Arc {
                center,
                normal,
                sweep,
            },
            a,
            b,
        )
    }

    /// The arc about `center` from point `a`, counter-clockwise about `normal`,
    /// to point `b`. With no normal the shorter arc is taken.
    pub fn add_arc_center(&mut self, center: V3, a: Id, b: Id, normal: Option<V3>) -> Result<Id> {
        let (pa, pb) = (self.point(a)?, self.point(b)?);
        let (x, y) = (sub(pa, center), sub(pb, center));
        let (r, r2) = (norm(x), norm(y));
        if !(r > 0.0) {
            return degenerate("the start point is at the centre");
        }
        if (r - r2).abs() > 1e-6 * r {
            return degenerate(format!(
                "the end point is {r2} from the centre but the start point is {r}"
            ));
        }
        let normal = match normal.and_then(unit) {
            Some(n) => {
                if dot(n, x).abs() > 1e-6 * r || dot(n, y).abs() > 1e-6 * r {
                    return degenerate("the arc points are not in the plane given");
                }
                n
            }
            None => match unit(cross(x, y)) {
                Some(n) if norm(cross(x, y)) > 1e-9 * r * r => n,
                _ => {
                    return degenerate(
                        "start, centre and end are in a straight line; give the arc plane",
                    )
                }
            },
        };
        let sweep = angle_about(x, y, normal);
        self.add_curve(
            CurveKind::Arc {
                center,
                normal,
                sweep,
            },
            a,
            b,
        )
    }

    /// A full circle. Its start point is new, along `start` from the centre.
    pub fn add_circle(&mut self, center: V3, normal: V3, radius: f64) -> Result<Id> {
        if !(radius > 0.0 && radius.is_finite()) || !finite(center) {
            return degenerate("a circle needs a radius above zero");
        }
        let Some(n) = unit(normal) else {
            return degenerate("a circle needs a plane normal");
        };
        // Start on +X where the plane allows it.
        let x = unit(sub([1.0, 0.0, 0.0], scale(n, n[0])))
            .filter(|_| n[0].abs() < 0.999)
            .unwrap_or_else(|| perpendicular(n));
        let p = self.add_point(add(center, scale(x, radius)))?;
        self.add_curve(
            CurveKind::Arc {
                center,
                normal: n,
                sweep: TAU,
            },
            p,
            p,
        )
    }

    pub fn add_spline(&mut self, through: &[Id]) -> Result<Id> {
        let points: Vec<V3> = through
            .iter()
            .map(|&p| self.point(p))
            .collect::<Result<_>>()?;
        let n = Nurbs::interpolate(&points)?;
        let (Some(&a), Some(&b)) = (through.first(), through.last()) else {
            return invalid("a spline needs at least two points");
        };
        self.add_curve(CurveKind::Spline(n), a, b)
    }

    /// Replaces the shared corner of two lines by a tangent arc of `radius`.
    pub fn fillet(&mut self, first: Id, second: Id, radius: f64, tolerance: f64) -> Result<Id> {
        if !(radius > 0.0 && radius.is_finite()) {
            return invalid("the fillet radius must be above zero");
        }
        if first == second {
            return invalid("pick two different lines");
        }
        for id in [first, second] {
            if self.curve(id)?.kind != CurveKind::Line {
                return invalid(format!(
                    "curve {id} is not a line; only lines can be filleted"
                ));
            }
        }
        let mut g = self.clone();
        let ends = |g: &Geometry, id: Id| -> Result<[(Id, V3); 2]> {
            let c = g.curve(id)?;
            Ok([(c.start, g.point(c.start)?), (c.end, g.point(c.end)?)])
        };
        let (e1, e2) = (ends(&g, first)?, ends(&g, second)?);
        let mut corner = None;
        for (i, a) in e1.iter().enumerate() {
            for (j, b) in e2.iter().enumerate() {
                if a.0 == b.0 || dist(a.1, b.1) <= tolerance.max(0.0) {
                    corner = Some((i, j));
                }
            }
        }
        let Some((i, j)) = corner else {
            return invalid("the two lines do not share an end point");
        };
        let c = e1[i].1;
        let (d1, d2) = (sub(e1[1 - i].1, c), sub(e2[1 - j].1, c));
        let (Some(u1), Some(u2)) = (unit(d1), unit(d2)) else {
            return degenerate("a line has zero length");
        };
        let angle = dot(u1, u2).clamp(-1.0, 1.0).acos();
        if angle < 1e-6 || angle > PI - 1e-6 {
            return degenerate("the lines are parallel; there is no corner to round");
        }
        let back = radius / (angle * 0.5).tan();
        if back >= norm(d1) - tolerance || back >= norm(d2) - tolerance {
            return degenerate(format!(
                "radius {radius} is too large: it needs {back:.6} of each line"
            ));
        }
        let (t1, t2) = (add(c, scale(u1, back)), add(c, scale(u2, back)));
        let bisector = unit(add(u1, u2)).ok_or(GeomError::Degenerate("no bisector".into()))?;
        let center = add(c, scale(bisector, radius / (angle * 0.5).sin()));
        let (p1, p2) = (g.add_point(t1)?, g.add_point(t2)?);
        let old = [e1[i].0, e2[j].0];
        for (line, end, p) in [(first, i, p1), (second, j, p2)] {
            if let Some(c) = g.curves.get_mut(&line) {
                if end == 0 {
                    c.start = p;
                } else {
                    c.end = p;
                }
            }
        }
        let arc = g.add_arc_center(center, p1, p2, None)?;
        // Surfaces that walked the corner now walk the arc between the lines.
        for s in g.surfaces.values_mut() {
            for l in &mut s.loops {
                let n = l.len();
                let at = (0..n).find(|&k| {
                    let (a, b) = (l[k].curve, l[(k + 1) % n].curve);
                    (a, b) == (first, second) || (a, b) == (second, first)
                });
                let Some(k) = at else { continue };
                // The arc runs from the first line to the second.
                let reversed = l[k].curve == second;
                l.insert(
                    k + 1,
                    CurveUse {
                        curve: arc,
                        reversed,
                    },
                );
            }
        }
        for p in old {
            if g.curves_of_point(p).is_empty() {
                g.points.remove(&p);
                g.mesh.points.remove(&p);
            }
        }
        for id in [first, second] {
            g.forget_mesh_of_curve(id);
        }
        *self = g;
        Ok(arc)
    }

    /// Removes the mesh links of a curve and of the surfaces on it.
    pub fn forget_mesh_of_curve(&mut self, curve: Id) {
        self.mesh.curves.remove(&curve);
        for s in self.surfaces_of_curve(curve) {
            self.mesh.surfaces.remove(&s);
        }
    }

    /// Splits a curve at the point on it closest to `at`. The first part keeps
    /// the id. Returns the new curve and the point between.
    pub fn split_curve(&mut self, id: Id, at: V3, tolerance: f64) -> Result<(Id, Id)> {
        let shape = self.shape(id)?;
        let (t, p) = shape.closest(at);
        if dist(p, at) > tolerance.max(1e-9 * shape.length()) {
            return invalid(format!("the point is not on curve {id}"));
        }
        let c = self.curve(id)?.clone();
        let (a, b) = (self.point(c.start)?, self.point(c.end)?);
        let near = tolerance.max(1e-9 * shape.length());
        if dist(p, a) <= near || dist(p, b) <= near {
            return invalid("the split point is at an end of the curve");
        }
        if self.surfaces.values().any(|s| match &s.kind {
            SurfaceKind::Ruled { a, b } => a.curve == id || b.curve == id,
            SurfaceKind::Extruded { profile, .. } | SurfaceKind::Revolved { profile, .. } => {
                profile.curve == id
            }
            _ => false,
        }) {
            return Err(GeomError::InUse(format!(
                "curve {id} generates a surface and cannot be split"
            )));
        }
        let mut g = self.clone();
        g.forget_mesh_of_curve(id);
        let mid = g.add_point(p)?;
        let (first, second) = match &c.kind {
            CurveKind::Line => (CurveKind::Line, CurveKind::Line),
            CurveKind::Arc {
                center,
                normal,
                sweep,
            } => (
                CurveKind::Arc {
                    center: *center,
                    normal: *normal,
                    sweep: sweep * t,
                },
                CurveKind::Arc {
                    center: *center,
                    normal: *normal,
                    sweep: sweep * (1.0 - t),
                },
            ),
            CurveKind::Spline(n) => {
                let (l, r) = n.split(t)?;
                (CurveKind::Spline(l), CurveKind::Spline(r))
            }
        };
        if let Some(k) = g.curves.get_mut(&id) {
            k.kind = first;
            k.end = mid;
            k.sizing.divisions = None;
        }
        let new = g.add_curve(second, mid, c.end)?;
        for s in g.surfaces.values_mut() {
            for l in &mut s.loops {
                let mut k = 0;
                while k < l.len() {
                    if l[k].curve == id {
                        let reversed = l[k].reversed;
                        let part = CurveUse {
                            curve: new,
                            reversed,
                        };
                        l.insert(if reversed { k } else { k + 1 }, part);
                        k += 1;
                    }
                    k += 1;
                }
            }
        }
        *self = g;
        Ok((new, mid))
    }

    /// Four lines around the rectangle with corner `corner` and sides `u`, `v`,
    /// with a planar surface when `surface`. Points and lines already there
    /// are reused.
    pub fn add_rectangle(
        &mut self,
        corner: V3,
        u: V3,
        v: V3,
        surface: bool,
        tolerance: f64,
    ) -> Result<Made> {
        let (Some(a), Some(b)) = (unit(u), unit(v)) else {
            return degenerate("a rectangle needs a width and a height above zero");
        };
        if norm(cross(a, b)) < 1e-9 {
            return degenerate("the rectangle sides are parallel");
        }
        if norm(u).min(norm(v)) <= tolerance {
            return degenerate("the rectangle is smaller than the merge tolerance");
        }
        let mut g = self.clone();
        let c = [
            corner,
            add(corner, u),
            add(corner, add(u, v)),
            add(corner, v),
        ];
        let mut made = Made::default();
        for p in c {
            made.points.push(g.point_at(p, tolerance)?);
        }
        for i in 0..4 {
            made.curves
                .push(g.line_between(made.points[i], made.points[(i + 1) % 4])?);
        }
        if surface {
            made.surfaces
                .push(g.add_planar_surface(&made.curves.clone(), tolerance)?);
        }
        *self = g;
        Ok(made)
    }

    /// Joins curves end to end into closed loops.
    pub fn loops_of(&self, curves: &[Id], tolerance: f64) -> Result<Vec<Vec<CurveUse>>> {
        let mut left: Vec<Id> = Vec::new();
        let mut seen = BTreeSet::new();
        for &c in curves {
            self.curve(c)?;
            if seen.insert(c) {
                left.push(c);
            }
        }
        if left.is_empty() {
            return invalid("pick the curves of the boundary");
        }
        let ends = |id: Id| -> Result<(V3, V3)> {
            let c = self.curve(id)?;
            Ok((self.point(c.start)?, self.point(c.end)?))
        };
        let mut loops = Vec::new();
        while let Some(first) = left.first().copied() {
            left.remove(0);
            let (start, mut at) = ends(first)?;
            let mut l = vec![CurveUse::new(first)];
            while dist(at, start) > tolerance {
                let mut next = None;
                for (k, &c) in left.iter().enumerate() {
                    let (a, b) = ends(c)?;
                    let hit = if dist(a, at) <= tolerance {
                        Some((k, CurveUse::new(c), b))
                    } else if dist(b, at) <= tolerance {
                        Some((k, CurveUse::back(c), a))
                    } else {
                        None
                    };
                    if let Some(h) = hit {
                        if next.is_some() {
                            return invalid(format!(
                                "the boundary branches at ({}, {}, {})",
                                at[0], at[1], at[2]
                            ));
                        }
                        next = Some(h);
                    }
                }
                let Some((k, u, to)) = next else {
                    return invalid(format!(
                        "the loop is open: nothing continues from ({}, {}, {}) after curve {}",
                        at[0],
                        at[1],
                        at[2],
                        l.last().map_or(first, |u| u.curve)
                    ));
                };
                left.remove(k);
                l.push(u);
                at = to;
            }
            loops.push(l);
        }
        Ok(loops)
    }

    /// A planar surface bounded by the loops the curves make; loops inside the
    /// outer one are holes.
    pub fn add_planar_surface(&mut self, curves: &[Id], tolerance: f64) -> Result<Id> {
        let loops = self.loops_of(curves, tolerance)?;
        let fine = self.extent() * 1e-4;
        let mut pts = Vec::new();
        for l in &loops {
            let p = self.loop_points(l, fine)?;
            if p.len() < 3 {
                return degenerate("a boundary loop encloses no area");
            }
            pts.push(p);
        }
        // The plane from the loop areas (Newell).
        let area_vector = |p: &[V3]| {
            (0..p.len()).fold([0.0; 3], |a, i| {
                add(a, cross(sub(p[i], p[0]), sub(p[(i + 1) % p.len()], p[0])))
            })
        };
        let big = (0..pts.len())
            .max_by(|&a, &b| norm(area_vector(&pts[a])).total_cmp(&norm(area_vector(&pts[b]))))
            .unwrap_or(0);
        let Some(n) = unit(area_vector(&pts[big])) else {
            return degenerate("the boundary encloses no area (its curves are collinear)");
        };
        let size = self.extent();
        if norm(area_vector(&pts[big])) <= 1e-12 * size * size {
            return degenerate("the boundary encloses no area");
        }
        let n = canonical(n);
        let origin = pts[big][0];
        let off = pts
            .iter()
            .flatten()
            .map(|p| dot(sub(*p, origin), n).abs())
            .fold(0.0, f64::max);
        if off > tolerance.max(1e-7 * size) {
            return invalid(format!("the curves are not in one plane (out by {off:.6})"));
        }
        let u = unit(sub([1.0, 0.0, 0.0], scale(n, n[0])))
            .filter(|_| n[0].abs() < 0.999)
            .unwrap_or_else(|| perpendicular(n));
        let v = cross(n, u);
        let flat: Vec<Vec<[f64; 2]>> = pts
            .iter()
            .map(|l| {
                l.iter()
                    .map(|p| {
                        let d = sub(*p, origin);
                        [dot(d, u), dot(d, v)]
                    })
                    .collect()
            })
            .collect();
        crate::mesh2d::check_loops(&flat, big)?;
        let mut ordered = vec![loops[big].clone()];
        ordered.extend(
            loops
                .into_iter()
                .enumerate()
                .filter(|(i, _)| *i != big)
                .map(|x| x.1),
        );
        let id = next_id(&self.surfaces);
        self.surfaces.insert(
            id,
            Surface {
                id,
                kind: SurfaceKind::Plane { origin, u, v },
                loops: ordered,
                mesh_size: None,
            },
        );
        Ok(id)
    }

    fn add_swept(&mut self, kind: SurfaceKind, loops: Vec<CurveUse>) -> Id {
        let id = next_id(&self.surfaces);
        self.surfaces.insert(
            id,
            Surface {
                id,
                kind,
                loops: vec![loops],
                mesh_size: None,
            },
        );
        id
    }

    /// The surface of straight lines joining two curves.
    pub fn add_ruled(&mut self, a: Id, b: Id, tolerance: f64) -> Result<Made> {
        if a == b {
            return invalid("pick two different curves");
        }
        let mut g = self.clone();
        let (ca, cb) = (g.curve(a)?.clone(), g.curve(b)?.clone());
        let (sa, sb) = (g.shape(a)?, g.shape(b)?);
        // Run b the way that keeps the rulings from crossing.
        let apart = |r: bool| {
            [0.0, 0.25, 0.5, 0.75, 1.0]
                .iter()
                .map(|&t| dist(sa.point(t), sb.point(if r { 1.0 - t } else { t })))
                .sum::<f64>()
        };
        let closed_a = ca.start == ca.end;
        if closed_a != (cb.start == cb.end) {
            return invalid("one curve is closed and the other is not");
        }
        let reversed = apart(true) < apart(false) - tolerance;
        let ub = CurveUse { curve: b, reversed };
        let (b0, b1) = if reversed {
            (cb.end, cb.start)
        } else {
            (cb.start, cb.end)
        };
        let mut made = Made::default();
        for (p, q) in [(ca.start, b0), (ca.end, b1)] {
            if dist(g.point(p)?, g.point(q)?) <= tolerance {
                return degenerate("the curves touch at an end; the surface would be three-sided");
            }
        }
        let right = g.line_between(ca.end, b1)?;
        let left = if closed_a {
            right
        } else {
            g.line_between(ca.start, b0)?
        };
        let use_from = |g: &Geometry, c: Id, from: Id| -> Result<CurveUse> {
            Ok(CurveUse {
                curve: c,
                reversed: g.curve(c)?.start != from,
            })
        };
        let loops = vec![
            CurveUse::new(a),
            use_from(&g, right, ca.end)?,
            CurveUse {
                curve: b,
                reversed: !ub.reversed,
            },
            use_from(&g, left, b0)?,
        ];
        made.curves.extend([left, right]);
        made.curves.dedup();
        made.surfaces.push(g.add_swept(
            SurfaceKind::Ruled {
                a: CurveUse::new(a),
                b: ub,
            },
            loops,
        ));
        *self = g;
        Ok(made)
    }

    /// Sweeps a curve along `vector`.
    pub fn extrude_curve(&mut self, id: Id, vector: V3, tolerance: f64) -> Result<Made> {
        if !finite(vector) || !(norm(vector) > tolerance) {
            return degenerate("the extrusion vector has no length");
        }
        let mut g = self.clone();
        let c = g.curve(id)?.clone();
        let shape = g.shape(id)?;
        let flat = [0.0, 0.3, 0.5, 0.8, 1.0].iter().all(|&t| {
            shape
                .tangent(t)
                .is_some_and(|d| norm(cross(d, vector)) < 1e-9 * norm(vector))
        });
        if flat {
            return degenerate("the curve runs along the extrusion vector: no area");
        }
        let moved = |g: &mut Geometry, p: Id| -> Result<Id> {
            let q = add(g.point(p)?, vector);
            g.point_at(q, tolerance)
        };
        let a = moved(&mut g, c.start)?;
        let b = if c.start == c.end {
            a
        } else {
            moved(&mut g, c.end)?
        };
        let kind = match &c.kind {
            CurveKind::Line => CurveKind::Line,
            CurveKind::Arc {
                center,
                normal,
                sweep,
            } => CurveKind::Arc {
                center: add(*center, vector),
                normal: *normal,
                sweep: *sweep,
            },
            CurveKind::Spline(n) => {
                let mut n = n.clone();
                n.points.iter_mut().for_each(|p| *p = add(*p, vector));
                CurveKind::Spline(n)
            }
        };
        let top = if kind == CurveKind::Line {
            g.line_between(a, b)?
        } else {
            g.add_curve(kind, a, b)?
        };
        let right = g.line_between(c.end, b)?;
        let left = if c.start == c.end {
            right
        } else {
            g.line_between(c.start, a)?
        };
        let loops = vec![
            CurveUse::new(id),
            CurveUse {
                curve: right,
                reversed: g.curve(right)?.start != c.end,
            },
            CurveUse {
                curve: top,
                reversed: g.curve(top)?.start == a,
            },
            CurveUse {
                curve: left,
                reversed: g.curve(left)?.start != a,
            },
        ];
        let mut made = Made {
            points: vec![a, b],
            curves: vec![top, left, right],
            surfaces: Vec::new(),
        };
        made.points.dedup();
        made.curves.dedup();
        made.surfaces.push(g.add_swept(
            SurfaceKind::Extruded {
                profile: CurveUse::new(id),
                vector,
            },
            loops,
        ));
        *self = g;
        Ok(made)
    }

    /// Turns a curve about an axis through `degrees` (up to 360).
    pub fn revolve_curve(
        &mut self,
        id: Id,
        origin: V3,
        axis: V3,
        degrees: f64,
        tolerance: f64,
    ) -> Result<Made> {
        let Some(k) = unit(axis) else {
            return degenerate("the revolve axis has no direction");
        };
        if !(degrees.abs() > 1e-6 && degrees.abs() <= 360.0 + 1e-9) {
            return invalid("the revolve angle must be above 0 and at most 360 degrees");
        }
        let full = degrees.abs() > 360.0 - 1e-6;
        let angle = if full {
            TAU.copysign(degrees)
        } else {
            degrees.to_radians()
        };
        let mut g = self.clone();
        let c = g.curve(id)?.clone();
        let off = |p: V3| {
            let d = sub(p, origin);
            norm(sub(d, scale(k, dot(d, k))))
        };
        let shape = g.shape(id)?;
        if (0..=8).any(|i| off(shape.point(i as f64 / 8.0)) <= tolerance) {
            return degenerate(
                "the profile touches the axis; keep it clear of the axis (not supported yet)",
            );
        }
        let turn = |p: V3| add(origin, rotate(sub(p, origin), k, angle));
        let end_point = |g: &mut Geometry, p: Id| -> Result<Id> {
            if full {
                Ok(p)
            } else {
                let q = turn(g.point(p)?);
                g.point_at(q, tolerance)
            }
        };
        let a = end_point(&mut g, c.start)?;
        let b = if c.start == c.end {
            a
        } else {
            end_point(&mut g, c.end)?
        };
        let end_curve = if full {
            id
        } else {
            let kind = match &c.kind {
                CurveKind::Line => CurveKind::Line,
                CurveKind::Arc {
                    center,
                    normal,
                    sweep,
                } => CurveKind::Arc {
                    center: turn(*center),
                    normal: rotate(*normal, k, angle),
                    sweep: *sweep,
                },
                CurveKind::Spline(n) => {
                    let mut n = n.clone();
                    n.points.iter_mut().for_each(|p| *p = turn(*p));
                    CurveKind::Spline(n)
                }
            };
            g.add_curve(kind, a, b)?
        };
        // The circle each profile end sweeps, from the profile to the turned one.
        let circle = |g: &mut Geometry, from: Id, to: Id| -> Result<Id> {
            let p = g.point(from)?;
            let center = add(origin, scale(k, dot(sub(p, origin), k)));
            let normal = if angle < 0.0 { scale(k, -1.0) } else { k };
            g.add_curve(
                CurveKind::Arc {
                    center,
                    normal,
                    sweep: angle.abs(),
                },
                from,
                to,
            )
        };
        let right = circle(&mut g, c.end, b)?;
        let left = if c.start == c.end {
            right
        } else {
            circle(&mut g, c.start, a)?
        };
        let loops = vec![
            CurveUse::new(id),
            CurveUse::new(right),
            CurveUse::back(end_curve),
            CurveUse::back(left),
        ];
        let mut made = Made {
            points: vec![a, b],
            curves: vec![end_curve, left, right],
            surfaces: Vec::new(),
        };
        made.points.dedup();
        made.curves.dedup();
        made.curves.retain(|&x| x != id);
        made.surfaces.push(g.add_swept(
            SurfaceKind::Revolved {
                profile: CurveUse::new(id),
                origin,
                axis: k,
                angle,
            },
            loops,
        ));
        *self = g;
        Ok(made)
    }

    /// Positions of all points a surface or curve is built from.
    pub(crate) fn points_of(&self, curves: &BTreeSet<Id>) -> BTreeMap<Id, V3> {
        curves
            .iter()
            .filter_map(|c| self.curves.get(c))
            .flat_map(|c| [c.start, c.end])
            .filter_map(|p| Some((p, self.points.get(&p)?.xyz)))
            .collect()
    }

    /// The arc or line shape of a curve, for callers that need the geometry only.
    pub fn is_straight(&self, id: Id) -> bool {
        matches!(self.shape(id), Ok(Shape::Line(..)))
    }
}

/// Counter-clockwise angle from `a` to `b` about `n`, in (0, 2 pi].
fn angle_about(a: V3, b: V3, n: V3) -> f64 {
    let t = dot(cross(a, b), n).atan2(dot(a, b));
    if t <= 1e-12 {
        t + TAU
    } else {
        t
    }
}
