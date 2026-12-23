//! Triangulating a trimmed surface in its parameter space.
//!
//! The boundary of a face is given as 3D points with the caller's ids (shared
//! with the neighbouring faces). Each is mapped to `(u, v)`; periodic
//! directions are unwrapped, seams and poles are inserted, and the region is
//! triangulated in the parameters scaled to lengths. Curved faces are then
//! improved in 3D. Because every boundary id is kept and nothing is added on a
//! boundary curve, faces sharing a curve share its nodes and a shell comes out
//! watertight. Method: `docs/GEOMETRY.md`.

use crate::mesh2d::{self, FreeOptions, P2};
use crate::surface::{SurfaceKind, Used};
use crate::vec::*;
use crate::{degenerate, invalid, GeomError, Geometry, Id, Result, V3};
use std::collections::{HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, TAU};

/// How finely the inside of a face is divided.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fill {
    /// Just fine enough to stay within this distance of the surface.
    Chord { tolerance: f64 },
    /// Triangles of about this edge length.
    Size {
        size: f64,
        growth: f64,
        smoothing: u32,
        max_points: usize,
    },
}

enum Map {
    Plane { o: V3, u: V3, v: V3 },
    Cylinder { f: Frame, r: f64 },
    Cone { f: Frame, r: f64, t: f64 },
    Sphere { f: Frame, r: f64 },
    Torus { f: Frame, major: f64, minor: f64 },
    Ruled(Used, Used),
    Extruded(Used, V3),
    Revolved(Used, V3, V3, f64),
    Spline(crate::surface::NurbsPatch),
}

/// An orthonormal frame about an axis `z`.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
}

impl Frame {
    pub(crate) fn new(o: V3, axis: V3, x: V3) -> Option<Frame> {
        let z = unit(axis)?;
        let x = unit(sub(x, scale(z, dot(x, z)))).unwrap_or_else(|| perpendicular(z));
        Some(Frame {
            o,
            x,
            y: cross(z, x),
            z,
        })
    }
    fn at(&self, radius: f64, angle: f64, height: f64) -> V3 {
        let (s, c) = angle.sin_cos();
        add(
            add(
                self.o,
                add(scale(self.x, radius * c), scale(self.y, radius * s)),
            ),
            scale(self.z, height),
        )
    }
    /// Radius, angle and height of a point.
    fn split(&self, p: V3) -> (f64, f64, f64) {
        let d = sub(p, self.o);
        let (a, b) = (dot(d, self.x), dot(d, self.y));
        (a.hypot(b), b.atan2(a), dot(d, self.z))
    }
}

/// A surface ready to evaluate and invert.
pub struct Face {
    id: Id,
    map: Map,
    /// The period of each parameter, when the surface closes on itself.
    pub period: [Option<f64>; 2],
    /// Size of the surface, for tolerances.
    size: f64,
}

fn wrap(v: f64, period: Option<f64>) -> f64 {
    match period {
        Some(t) => v - (v / t).floor() * t,
        None => v.clamp(0.0, 1.0),
    }
}

impl Face {
    pub fn new(g: &Geometry, id: Id) -> Result<Face> {
        let s = g.surface(id)?;
        let bad = || GeomError::Degenerate(format!("surface {id} has no axis"));
        let radius = |r: f64| {
            if r > 0.0 && r.is_finite() {
                Ok(r)
            } else {
                Err(GeomError::Degenerate(format!(
                    "surface {id} has a radius that is not above zero"
                )))
            }
        };
        let mut period = [None, None];
        let map = match &s.kind {
            SurfaceKind::Plane { origin, u, v } => Map::Plane {
                o: *origin,
                u: *u,
                v: *v,
            },
            SurfaceKind::Cylinder {
                origin,
                axis,
                x,
                radius: r,
            } => {
                period[0] = Some(TAU);
                Map::Cylinder {
                    f: Frame::new(*origin, *axis, *x).ok_or_else(bad)?,
                    r: radius(*r)?,
                }
            }
            SurfaceKind::Cone {
                origin,
                axis,
                x,
                radius: r,
                half_angle,
            } => {
                period[0] = Some(TAU);
                if !(half_angle.abs() > 1e-9 && half_angle.abs() < FRAC_PI_2 - 1e-6) {
                    return degenerate(format!("surface {id} has an unusable cone angle"));
                }
                Map::Cone {
                    f: Frame::new(*origin, *axis, *x).ok_or_else(bad)?,
                    r: r.max(0.0),
                    t: half_angle.tan(),
                }
            }
            SurfaceKind::Sphere {
                origin,
                axis,
                x,
                radius: r,
            } => {
                period[0] = Some(TAU);
                Map::Sphere {
                    f: Frame::new(*origin, *axis, *x).ok_or_else(bad)?,
                    r: radius(*r)?,
                }
            }
            SurfaceKind::Torus {
                origin,
                axis,
                x,
                major,
                minor,
            } => {
                period = [Some(TAU), Some(TAU)];
                Map::Torus {
                    f: Frame::new(*origin, *axis, *x).ok_or_else(bad)?,
                    major: radius(*major)?,
                    minor: radius(*minor)?,
                }
            }
            SurfaceKind::Ruled { a, b } => Map::Ruled(g.used(*a)?, g.used(*b)?),
            SurfaceKind::Extruded { profile, vector } => Map::Extruded(g.used(*profile)?, *vector),
            SurfaceKind::Revolved {
                profile,
                origin,
                axis,
                angle,
            } => Map::Revolved(
                g.used(*profile)?,
                *origin,
                unit(*axis).ok_or_else(bad)?,
                *angle,
            ),
            SurfaceKind::Spline(n) => {
                n.check()?;
                Map::Spline(n.clone())
            }
        };
        let mut face = Face {
            id,
            map,
            period,
            size: g.extent(),
        };
        // Surfaces on 0..1 close on themselves when their opposite edges meet.
        if matches!(
            face.map,
            Map::Ruled(..) | Map::Extruded(..) | Map::Revolved(..) | Map::Spline(_)
        ) {
            let tol = face.size * 1e-7;
            let samples = [0.0, 0.17, 0.41, 0.63, 0.89];
            for axis in 0..2 {
                let closed = samples.iter().all(|&s| {
                    let (mut a, mut b) = ([s, s], [s, s]);
                    a[axis] = 0.0;
                    b[axis] = 1.0;
                    dist(face.point(a), face.point(b)) <= tol
                });
                face.period[axis] = closed.then_some(1.0);
            }
        }
        Ok(face)
    }

    /// The point at `(u, v)`.
    pub fn point(&self, uv: P2) -> V3 {
        let [u, v] = uv;
        match &self.map {
            Map::Plane { o, u: du, v: dv } => add(*o, add(scale(*du, u), scale(*dv, v))),
            Map::Cylinder { f, r } => f.at(*r, u, v),
            Map::Cone { f, r, t } => f.at(r + v * t, u, v),
            Map::Sphere { f, r } => f.at(r * v.cos(), u, r * v.sin()),
            Map::Torus { f, major, minor } => f.at(major + minor * v.cos(), u, minor * v.sin()),
            Map::Ruled(a, b) => {
                let u = wrap(u, self.period[0]);
                lerp(a.point(u), b.point(u), v.clamp(0.0, 1.0))
            }
            Map::Extruded(p, vector) => add(
                p.point(wrap(u, self.period[0])),
                scale(*vector, v.clamp(0.0, 1.0)),
            ),
            Map::Revolved(p, origin, axis, angle) => {
                let q = sub(p.point(wrap(u, self.period[0])), *origin);
                add(
                    *origin,
                    rotate(q, *axis, angle * wrap(v, self.period[1]).clamp(0.0, 1.0)),
                )
            }
            Map::Spline(n) => n.point(wrap(u, self.period[0]), wrap(v, self.period[1])),
        }
    }

    /// The `(u, v)` of a point on the surface; `hint` is a near one.
    pub fn invert(&self, p: V3, hint: Option<P2>) -> P2 {
        match &self.map {
            Map::Plane { o, u, v } => {
                let d = sub(p, *o);
                [dot(d, *u), dot(d, *v)]
            }
            Map::Cylinder { f, .. } | Map::Cone { f, .. } => {
                let (_, a, h) = f.split(p);
                [a, h]
            }
            Map::Sphere { f, .. } => {
                let (r, a, h) = f.split(p);
                [a, h.atan2(r)]
            }
            Map::Torus { f, major, .. } => {
                let (r, a, h) = f.split(p);
                [a, h.atan2(r - major)]
            }
            _ => self.search(p, hint),
        }
    }

    /// Nearest parameters by damped Gauss-Newton from the hint or a grid.
    fn search(&self, p: V3, hint: Option<P2>) -> P2 {
        let apart = |q: P2| dist(self.point(q), p);
        let refine = |mut q: P2| {
            let mut best = apart(q);
            let h = 1e-6;
            let mut damping = 1e-3;
            for _ in 0..60 {
                if best <= self.size * 1e-11 {
                    break;
                }
                let at = self.point(q);
                let d = |axis: usize| {
                    let (mut a, mut b) = (q, q);
                    a[axis] -= h;
                    b[axis] += h;
                    if self.period[axis].is_none() {
                        a[axis] = a[axis].max(0.0);
                        b[axis] = b[axis].min(1.0);
                    }
                    scale(sub(self.point(b), self.point(a)), 1.0 / (b[axis] - a[axis]))
                };
                let (du, dv) = (d(0), d(1));
                let r = sub(p, at);
                let (a, b, c) = (dot(du, du), dot(du, dv), dot(dv, dv));
                let (x, y) = (dot(du, r), dot(dv, r));
                let (aa, cc) = (a * (1.0 + damping), c * (1.0 + damping));
                let det = aa * cc - b * b;
                if !(det.abs() > 0.0) {
                    break;
                }
                let mut next = [q[0] + (cc * x - b * y) / det, q[1] + (aa * y - b * x) / det];
                for axis in 0..2 {
                    if self.period[axis].is_none() {
                        next[axis] = next[axis].clamp(0.0, 1.0);
                    }
                }
                let d = apart(next);
                if d < best {
                    best = d;
                    q = next;
                    damping *= 0.3;
                } else {
                    damping = (damping * 10.0).max(1e-3);
                    if damping > 1e9 {
                        break;
                    }
                }
            }
            (q, best)
        };
        let mut first = hint.map(refine);
        if first.is_none_or(|f| f.1 > self.size * 1e-6) {
            let n = 24;
            let mut seed = ([0.0, 0.0], f64::INFINITY);
            for i in 0..=n {
                for j in 0..=n {
                    let q = [f64::from(i) / f64::from(n), f64::from(j) / f64::from(n)];
                    let d = apart(q);
                    if d < seed.1 {
                        seed = (q, d);
                    }
                }
            }
            let found = refine(seed.0);
            if first.is_none_or(|f| found.1 < f.1 - self.size * 1e-9) {
                first = Some(found);
            }
        }
        first.map_or([0.0, 0.0], |f| f.0)
    }

    /// The unit normal `du x dv` at `(u, v)`.
    pub fn normal(&self, uv: P2) -> V3 {
        match &self.map {
            Map::Plane { u, v, .. } => unit(cross(*u, *v)).unwrap_or([0.0, 0.0, 1.0]),
            Map::Sphere { f, .. } => unit(sub(self.point(uv), f.o)).unwrap_or(f.z),
            _ => {
                let h = match &self.map {
                    Map::Cylinder { .. } | Map::Cone { .. } | Map::Torus { .. } => 1e-6,
                    _ => 1e-5,
                };
                let mut q = uv;
                for axis in 0..2 {
                    let bounded = self.period[axis].is_none()
                        && matches!(
                            self.map,
                            Map::Ruled(..) | Map::Extruded(..) | Map::Revolved(..) | Map::Spline(_)
                        );
                    if bounded {
                        q[axis] = q[axis].clamp(h, 1.0 - h);
                    }
                }
                let d = |axis: usize| {
                    let (mut a, mut b) = (q, q);
                    a[axis] -= h;
                    b[axis] += h;
                    sub(self.point(b), self.point(a))
                };
                unit(cross(d(0), d(1))).unwrap_or([0.0, 0.0, 1.0])
            }
        }
    }

    /// Where a whole line of `u` is one point: the sphere's poles and the apex
    /// of a cone. Returns `true` for the pole at the low end of `v`.
    fn pole(&self, uv: P2) -> Option<bool> {
        match &self.map {
            Map::Sphere { .. } => (uv[1].abs() > FRAC_PI_2 - 1e-5).then_some(uv[1] < 0.0),
            Map::Cone { r, t, .. } => {
                ((r + uv[1] * t).abs() < self.size * 1e-6).then_some(*t > 0.0)
            }
            _ => None,
        }
    }

    /// Whether lines of constant other parameter are straight along `axis`.
    fn straight(&self, axis: usize) -> bool {
        match &self.map {
            Map::Plane { .. } => true,
            Map::Cylinder { .. } | Map::Cone { .. } | Map::Ruled(..) | Map::Extruded(..) => {
                axis == 1
            }
            Map::Revolved(p, ..) => axis == 0 && matches!(p.shape, crate::curve::Shape::Line(..)),
            _ => false,
        }
    }

    /// The `v` of the pole at the high or low end of a winding boundary.
    fn pole_v(&self, low: bool) -> Option<f64> {
        match &self.map {
            Map::Sphere { .. } => Some(if low { -FRAC_PI_2 } else { FRAC_PI_2 }),
            Map::Cone { r, t, .. } => ((*t > 0.0) == low).then(|| -r / t),
            _ => None,
        }
    }

    /// Lengths per unit of each parameter, averaged over a box.
    fn scales(&self, lo: P2, hi: P2) -> P2 {
        let mut out = [1.0; 2];
        if matches!(self.map, Map::Plane { .. }) {
            return out;
        }
        for (axis, slot) in out.iter_mut().enumerate() {
            let span = (hi[axis] - lo[axis]).max(1e-9);
            let step = span * 1e-4;
            let mut sum = 0.0;
            let mut n = 0.0;
            for i in 0..5 {
                for j in 0..5 {
                    let q = [
                        lo[0] + (hi[0] - lo[0]) * (0.1 + 0.2 * f64::from(i)),
                        lo[1] + (hi[1] - lo[1]) * (0.1 + 0.2 * f64::from(j)),
                    ];
                    let mut r = q;
                    r[axis] += step;
                    let l = dist(self.point(q), self.point(r)) / step;
                    if l.is_finite() && l > 0.0 {
                        sum += l;
                        n += 1.0;
                    }
                }
            }
            if n > 0.0 {
                *slot = sum / n;
            }
        }
        out
    }

    /// Parameter steps that keep a chord within `tolerance` of the surface;
    /// infinite where the surface is straight.
    fn steps(&self, tolerance: f64, lo: P2, hi: P2) -> P2 {
        let arc = |r: f64| (2.0 * (1.0 - (tolerance / r).min(0.5)).acos()).max(TAU / 2048.0);
        match &self.map {
            Map::Plane { .. } | Map::Cylinder { .. } | Map::Cone { .. } => {
                [f64::INFINITY, f64::INFINITY]
            }
            Map::Sphere { r, .. } => [arc(*r), arc(*r)],
            Map::Torus { major, minor, .. } => [arc(major + minor), arc(*minor)],
            _ => {
                // Sample the departure from the chord and halve until within.
                let step = |axis: usize| {
                    let mut n = 1usize;
                    while n < 256 {
                        let worst = (0..5)
                            .map(|k| {
                                let other = 1 - axis;
                                let mut q = [0.0; 2];
                                q[other] = lo[other] + (hi[other] - lo[other]) * k as f64 / 4.0;
                                (0..n)
                                    .map(|i| {
                                        let at = |t: f64| {
                                            let mut q = q;
                                            q[axis] =
                                                lo[axis] + (hi[axis] - lo[axis]) * t / n as f64;
                                            self.point(q)
                                        };
                                        let (a, m, b) =
                                            (at(i as f64), at(i as f64 + 0.5), at(i as f64 + 1.0));
                                        dist(m, lerp(a, b, 0.5))
                                    })
                                    .fold(0.0, f64::max)
                            })
                            .fold(0.0, f64::max);
                        if worst <= tolerance {
                            break;
                        }
                        n *= 2;
                    }
                    if n == 1 {
                        f64::INFINITY
                    } else {
                        (hi[axis] - lo[axis]) / n as f64
                    }
                };
                [step(0), step(1)]
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Vert {
    uv: P2,
    id: u32,
}

struct Walk {
    verts: Vec<Vert>,
    /// Periods gone round in each direction.
    wind: [i32; 2],
}

/// Maps one boundary loop into parameters, continuous along the loop.
fn walk(face: &Face, ids: &[u32], points: &[V3]) -> Result<Walk> {
    let at = |i: u32| {
        points
            .get(i as usize)
            .copied()
            .ok_or_else(|| GeomError::Invalid("a boundary point is missing".into()))
    };
    let mut raw: Vec<(Vert, Option<bool>)> = Vec::with_capacity(ids.len());
    let mut hint = None;
    for &id in ids {
        let uv = face.invert(at(id)?, hint);
        hint = Some(uv);
        raw.push((Vert { uv, id }, face.pole(uv)));
    }
    // Start at a point that is not a pole.
    let Some(start) = raw.iter().position(|r| r.1.is_none()) else {
        return degenerate(format!("surface {}: a loop is a single point", face.id));
    };
    raw.rotate_left(start);
    // `u` of a point after `from`, having passed a pole or not.
    let follow = |mut uv: P2, from: P2, passed: Option<bool>| {
        for axis in 0..2 {
            let Some(t) = face.period[axis] else { continue };
            match passed {
                Some(low) if axis == 0 => {
                    // Along a pole the boundary turns towards +u at the low end.
                    let mut d = (uv[0] - from[0]).rem_euclid(t);
                    if d < 1e-9 * t || d > t * (1.0 - 1e-9) {
                        d = t;
                    }
                    uv[0] = from[0] + if low { d } else { d - t };
                }
                _ => uv[axis] += ((from[axis] - uv[axis]) / t).round() * t,
            }
        }
        uv
    };
    let mut verts: Vec<Vert> = vec![raw[0].0];
    let mut pole: Option<(u32, bool, f64)> = None;
    for &(mut v, is_pole) in raw.iter().skip(1) {
        let last = verts[verts.len() - 1].uv;
        if let Some(low) = is_pole {
            pole = Some((v.id, low, v.uv[1]));
            continue;
        }
        let passed = pole.take();
        v.uv = follow(v.uv, last, passed.map(|p| p.1));
        if let Some((id, _, at_v)) = passed {
            verts.push(Vert {
                uv: [last[0], at_v],
                id,
            });
            verts.push(Vert {
                uv: [v.uv[0], at_v],
                id,
            });
        }
        verts.push(v);
    }
    let first = verts[0].uv;
    let last = verts[verts.len() - 1].uv;
    let passed = pole.take();
    let closing = follow(first, last, passed.map(|p| p.1));
    if let Some((id, _, at_v)) = passed {
        verts.push(Vert {
            uv: [last[0], at_v],
            id,
        });
        verts.push(Vert {
            uv: [closing[0], at_v],
            id,
        });
    }
    let mut wind = [0; 2];
    for axis in 0..2 {
        if let Some(t) = face.period[axis] {
            wind[axis] = ((closing[axis] - first[axis]) / t).round() as i32;
        }
    }
    Ok(Walk { verts, wind })
}

fn area_of(v: &[Vert]) -> f64 {
    let flat: Vec<P2> = v.iter().map(|v| v.uv).collect();
    mesh2d::area(&flat)
}

fn centre(v: &[Vert]) -> P2 {
    let n = v.len().max(1) as f64;
    let s = v
        .iter()
        .fold([0.0; 2], |a, v| [a[0] + v.uv[0], a[1] + v.uv[1]]);
    [s[0] / n, s[1] / n]
}

/// Turns the walked loops into simple closed polygons in parameters, adding
/// seam and pole points. `spacing` is the length between added points.
fn domain(
    face: &Face,
    mut walks: Vec<Walk>,
    points: &mut Vec<V3>,
    spacing: f64,
    sized: bool,
) -> Result<Vec<Vec<Vert>>> {
    let id = face.id;
    // A straight seam needs no points when only the shape matters.
    let coarse = |axis: usize| !sized && face.straight(axis);
    let winding: Vec<usize> = (0..walks.len())
        .filter(|&i| walks[i].wind != [0, 0])
        .collect();
    let mut out: Vec<Vec<Vert>> = Vec::new();
    if !winding.is_empty() {
        let axis = usize::from(walks[winding[0]].wind[0] == 0);
        let other = 1 - axis;
        let Some(t) = face.period[axis] else {
            return invalid(format!("surface {id}: a loop does not close"));
        };
        if winding
            .iter()
            .any(|&i| walks[i].wind[axis].abs() != 1 || walks[i].wind[other] != 0)
            || winding.len() > 2
            || (winding.len() == 2 && walks[winding[0]].wind[axis] != -walks[winding[1]].wind[axis])
        {
            return invalid(format!(
                "surface {id}: its boundary winds round the surface in a way that is not supported"
            ));
        }
        // Where to cut: the loop point farthest from every hole.
        let holes: Vec<(f64, f64)> = walks
            .iter()
            .filter(|w| w.wind == [0, 0])
            .map(|w| {
                w.verts
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| {
                        (a.0.min(v.uv[axis]), a.1.max(v.uv[axis]))
                    })
            })
            .collect();
        let clear = |u: f64| {
            holes
                .iter()
                .map(|&(lo, hi)| {
                    let (mid, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
                    let d = (u - mid).rem_euclid(t);
                    d.min(t - d) - half
                })
                .fold(f64::INFINITY, f64::min)
        };
        let up = winding
            .iter()
            .copied()
            .find(|&i| walks[i].wind[axis] == 1)
            .unwrap_or(winding[0]);
        let mut a = std::mem::take(&mut walks[up].verts);
        let w = walks[up].wind[axis];
        let turn = f64::from(w) * t;
        let ia = (0..a.len())
            .max_by(|&i, &j| clear(a[i].uv[axis]).total_cmp(&clear(a[j].uv[axis])))
            .unwrap_or(0);
        // Rotate so the cut is first; what was before it moves one period on.
        let mut head: Vec<Vert> = a.drain(..ia).collect();
        head.iter_mut().for_each(|v| v.uv[axis] += turn);
        a.extend(head);
        let mut poly = a.clone();
        let mut end = a[0];
        end.uv[axis] += turn;
        poly.push(end);
        // Seam points from `from` to `to`, shared with their copy one period back.
        let spacing = if coarse(other) {
            f64::INFINITY
        } else {
            spacing
        };
        let seam = |points: &mut Vec<V3>, from: P2, to: P2| -> Vec<Vert> {
            let samples = 16;
            let length: f64 = (0..samples)
                .map(|i| {
                    let p = |k: usize| {
                        let s = k as f64 / samples as f64;
                        face.point([
                            from[0] + (to[0] - from[0]) * s,
                            from[1] + (to[1] - from[1]) * s,
                        ])
                    };
                    dist(p(i), p(i + 1))
                })
                .sum();
            let n = if spacing.is_finite() && spacing > 0.0 {
                ((length / spacing).ceil() as usize).clamp(1, 4096)
            } else {
                1
            };
            (1..n)
                .map(|k| {
                    let s = k as f64 / n as f64;
                    let uv = [
                        from[0] + (to[0] - from[0]) * s,
                        from[1] + (to[1] - from[1]) * s,
                    ];
                    let new = points.len() as u32;
                    points.push(face.point(uv));
                    Vert { uv, id: new }
                })
                .collect()
        };
        let back = |v: &[Vert]| -> Vec<Vert> {
            v.iter()
                .rev()
                .map(|v| {
                    let mut v = *v;
                    v.uv[axis] -= turn;
                    v
                })
                .collect()
        };
        if winding.len() == 2 {
            let down = winding.iter().copied().find(|&i| i != up).unwrap_or(up);
            let mut b = std::mem::take(&mut walks[down].verts);
            let ib = (0..b.len())
                .min_by(|&i, &j| {
                    let d = |k: usize| {
                        let d = (b[k].uv[axis] - a[0].uv[axis]).rem_euclid(t);
                        d.min(t - d)
                    };
                    d(i).total_cmp(&d(j))
                })
                .unwrap_or(0);
            let mut head: Vec<Vert> = b.drain(..ib).collect();
            head.iter_mut().for_each(|v| v.uv[axis] -= turn);
            b.extend(head);
            let shift = ((end.uv[axis] - b[0].uv[axis]) / t).round() * t;
            b.iter_mut().for_each(|v| v.uv[axis] += shift);
            let mut last = b[0];
            last.uv[axis] -= turn;
            let out_seam = seam(points, end.uv, b[0].uv);
            poly.extend(out_seam.iter().copied());
            poly.extend(b.iter().copied());
            poly.push(last);
            poly.extend(back(&out_seam));
        } else {
            // One winding loop: the region runs to a pole.
            let low = w < 0;
            let Some(pole) = face.pole_v(low).filter(|_| axis == 0) else {
                return invalid(format!(
                    "surface {id}: one boundary loop winds round it and there is no pole to close it"
                ));
            };
            let pole_point = points.len() as u32;
            points.push(face.point([0.0, pole]));
            let down = seam(points, end.uv, [end.uv[0], pole]);
            poly.extend(down.iter().copied());
            let parts = 8;
            poly.extend((0..=parts).map(|k| Vert {
                uv: [end.uv[0] - turn * f64::from(k) / f64::from(parts), pole],
                id: pole_point,
            }));
            poly.extend(back(&down));
        }
        out.push(poly);
    }
    for w in walks {
        if w.wind == [0, 0] && !w.verts.is_empty() {
            out.push(w.verts);
        }
    }
    if out.is_empty() {
        return invalid(format!("surface {id} has no boundary"));
    }
    // The outline first, and the holes moved into the same period.
    let outer = if winding.is_empty() {
        (0..out.len())
            .max_by(|&a, &b| area_of(&out[a]).abs().total_cmp(&area_of(&out[b]).abs()))
            .unwrap_or(0)
    } else {
        0
    };
    out.swap(0, outer);
    let middle = centre(&out[0]);
    for hole in out.iter_mut().skip(1) {
        let c = centre(hole);
        for axis in 0..2 {
            if let Some(t) = face.period[axis] {
                let shift = ((middle[axis] - c[axis]) / t).round() * t;
                hole.iter_mut().for_each(|v| v.uv[axis] += shift);
            }
        }
    }
    Ok(out)
}

/// Triangulates a face. `loops` holds the boundary as indices into `points`,
/// each loop closed without repeating its first. Points added (inside, on seams
/// and poles) are appended to `points`. Triangles turn counter-clockwise about
/// the surface normal `du x dv`.
pub fn mesh_face(
    g: &Geometry,
    surface: Id,
    loops: &[Vec<u32>],
    points: &mut Vec<V3>,
    fill: Fill,
) -> Result<Vec<[u32; 3]>> {
    let face = Face::new(g, surface)?;
    let named = |e: GeomError| match e {
        GeomError::Invalid(t) => GeomError::Invalid(format!("surface {surface}: {t}")),
        GeomError::Degenerate(t) => GeomError::Degenerate(format!("surface {surface}: {t}")),
        e => e,
    };
    let mut walks = Vec::with_capacity(loops.len());
    for l in loops {
        if l.len() < 2 {
            return degenerate(format!(
                "surface {surface}: a boundary loop has too few points"
            ));
        }
        walks.push(walk(&face, l, points)?);
    }
    let spacing = match fill {
        Fill::Size { size, .. } => size,
        Fill::Chord { tolerance } => (8.0 * tolerance * face.size).sqrt(),
    };
    let first_new = points.len();
    let sized = matches!(fill, Fill::Size { .. });
    let polygons = domain(&face, walks, points, spacing, sized)?;
    let seam_end = points.len();

    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for v in polygons.iter().flatten() {
        for a in 0..2 {
            lo[a] = lo[a].min(v.uv[a]);
            hi[a] = hi[a].max(v.uv[a]);
        }
    }
    let s = face.scales(lo, hi);
    let flat: Vec<Vec<P2>> = polygons
        .iter()
        .map(|p| {
            p.iter()
                .map(|v| {
                    [
                        grid(v.uv[0] * s[0], face.size),
                        grid(v.uv[1] * s[1], face.size),
                    ]
                })
                .collect()
        })
        .collect();
    let verts: Vec<Vert> = polygons.iter().flatten().copied().collect();
    let boundary = verts.len();

    let (flat_points, triangles) = match fill {
        Fill::Size {
            size,
            growth,
            smoothing,
            max_points,
        } => {
            let o = FreeOptions {
                size,
                growth,
                quads: false,
                quad_quality: 0.0,
                smoothing,
                max_points,
            };
            let m = mesh2d::free(&flat, &o).map_err(named)?;
            if m.capped {
                return invalid(format!(
                    "surface {surface}: the node limit of {max_points} was reached"
                ));
            }
            (m.points, m.triangles)
        }
        Fill::Chord { tolerance } => {
            let step = face.steps(tolerance, lo, hi);
            let inner = lattice(&flat, [step[0] * s[0], step[1] * s[1]], lo, hi, s);
            mesh2d::triangulate_with(&flat, &inner).map_err(named)?
        }
    };

    // Parameter points to ids.
    let mut ids: Vec<u32> = verts.iter().map(|v| v.id).collect();
    for p in flat_points.iter().skip(boundary) {
        ids.push(points.len() as u32);
        points.push(face.point([p[0] / s[0], p[1] / s[1]]));
    }
    let mut out: Vec<[u32; 3]> = triangles
        .iter()
        .map(|t| t.map(|i| ids.get(i as usize).copied().unwrap_or(0)))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0])
        .collect();
    if out.is_empty() {
        return degenerate(format!("surface {surface}: no triangle could be made"));
    }
    if let Fill::Size { smoothing, .. } = fill {
        if !matches!(face.map, Map::Plane { .. }) {
            let mut fixed: HashSet<(u32, u32)> = HashSet::new();
            for p in &polygons {
                for i in 0..p.len() {
                    fixed.insert(key(p[i].id, p[(i + 1) % p.len()].id));
                }
            }
            improve(
                &face,
                points,
                &mut out,
                &fixed,
                seam_end.max(first_new),
                smoothing,
            );
        }
    }
    Ok(out)
}

/// Rounds to a fine binary grid, so that points meant to be on one parameter
/// line are exactly on it and no sliver is made along a boundary.
fn grid(v: f64, size: f64) -> f64 {
    let step = 2.0_f64.powi(size.max(1e-30).log2().floor() as i32 - 34);
    (v / step).round() * step
}

/// Interior points on a grid for display triangles.
fn lattice(loops: &[Vec<P2>], step: P2, lo: P2, hi: P2, s: P2) -> Vec<P2> {
    // Where one direction is straight the boundary already follows the curve.
    if !step[0].is_finite() || !step[1].is_finite() {
        return Vec::new();
    }
    let segments: Vec<(P2, P2)> = loops
        .iter()
        .flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
        .collect();
    let count = |a: usize| {
        let span = (hi[a] - lo[a]) * s[a];
        if step[a].is_finite() {
            ((span / step[a]).ceil() as usize).clamp(2, 400)
        } else {
            2
        }
    };
    let (nu, nv) = (count(0), count(1));
    let cell = [
        (hi[0] - lo[0]) * s[0] / nu as f64,
        (hi[1] - lo[1]) * s[1] / nv as f64,
    ];
    let clear = 0.25 * cell[0].min(cell[1]);
    let near = |q: P2| {
        segments.iter().any(|&(a, b)| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0] * d[0] + d[1] * d[1];
            let t = if l > 0.0 {
                (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (q[0] - a[0] - t * d[0]).hypot(q[1] - a[1] - t * d[1]) < clear
        })
    };
    let mut out = Vec::new();
    for i in 1..nu {
        for j in 1..nv {
            let q = [
                lo[0] * s[0] + cell[0] * i as f64,
                lo[1] * s[1] + cell[1] * j as f64,
            ];
            if mesh2d::inside(q, &segments) && !near(q) {
                out.push(q);
            }
        }
    }
    out
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// The smallest angle of a triangle, radians.
pub(crate) fn min_angle(a: V3, b: V3, c: V3) -> f64 {
    let angle = |o: V3, p: V3, q: V3| {
        let (u, v) = (sub(p, o), sub(q, o));
        norm(cross(u, v)).atan2(dot(u, v))
    };
    angle(a, b, c).min(angle(b, c, a)).min(angle(c, a, b))
}

/// Edge flips and smoothing measured in 3D, so that the distortion of the
/// parameters does not show in the triangles.
fn improve(
    face: &Face,
    points: &mut [V3],
    triangles: &mut [[u32; 3]],
    fixed_edges: &HashSet<(u32, u32)>,
    first_free: usize,
    passes: u32,
) {
    let normal = |p: &[V3], t: [u32; 3]| {
        let [a, b, c] = t.map(|i| p[i as usize]);
        unit(cross(sub(b, a), sub(c, a)))
    };
    let angle = |p: &[V3], t: [u32; 3]| {
        let [a, b, c] = t.map(|i| p[i as usize]);
        min_angle(a, b, c)
    };
    for _ in 0..(passes.max(1) + 2) {
        let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, t) in triangles.iter().enumerate() {
            for k in 0..3 {
                edges.entry(key(t[k], t[(k + 1) % 3])).or_default().push(i);
            }
        }
        let mut dirty = vec![false; triangles.len()];
        let mut order: Vec<_> = edges.iter().filter(|(_, t)| t.len() == 2).collect();
        order.sort_unstable_by_key(|(k, _)| **k);
        let mut flips = 0;
        for (e, pair) in order {
            let (i, j) = (pair[0], pair[1]);
            if fixed_edges.contains(e) || dirty[i] || dirty[j] {
                continue;
            }
            let t = triangles[i];
            let Some(k) = (0..3).find(|&k| key(t[k], t[(k + 1) % 3]) == *e) else {
                continue;
            };
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let Some(&d) = triangles[j].iter().find(|&&v| v != a && v != b) else {
                continue;
            };
            if c == d || edges.contains_key(&key(c, d)) {
                continue;
            }
            let (x, y) = ([a, d, c], [d, b, c]);
            let before = angle(points, t).min(angle(points, triangles[j]));
            let after = angle(points, x).min(angle(points, y));
            if after <= before + 1e-9 {
                continue;
            }
            let (Some(n0), Some(n1), Some(n2), Some(n3)) = (
                normal(points, t),
                normal(points, triangles[j]),
                normal(points, x),
                normal(points, y),
            ) else {
                continue;
            };
            let old = unit(add(n0, n1)).unwrap_or(n0);
            if dot(n2, old) < 0.7 || dot(n3, old) < 0.7 {
                continue;
            }
            triangles[i] = x;
            triangles[j] = y;
            dirty[i] = true;
            dirty[j] = true;
            flips += 1;
        }
        let mut around: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, t) in triangles.iter().enumerate() {
            for &v in t {
                if v as usize >= first_free {
                    around.entry(v).or_default().push(i);
                }
            }
        }
        let mut moved: Vec<_> = around.into_iter().collect();
        moved.sort_unstable_by_key(|m| m.0);
        for (v, star) in moved {
            let v = v as usize;
            let mut sum = [0.0; 3];
            let mut n = 0.0;
            for &i in &star {
                for &w in &triangles[i] {
                    if w as usize != v {
                        sum = add(sum, points[w as usize]);
                        n += 1.0;
                    }
                }
            }
            if n == 0.0 {
                continue;
            }
            let worst = |p: &[V3]| {
                star.iter()
                    .map(|&i| angle(p, triangles[i]))
                    .fold(f64::INFINITY, f64::min)
            };
            let before = worst(points);
            let old = points[v];
            let hint = face.invert(old, None);
            points[v] = face.point(face.invert(scale(sum, 1.0 / n), Some(hint)));
            if !(worst(points) > before) {
                points[v] = old;
            }
        }
        if flips == 0 {
            break;
        }
    }
}
