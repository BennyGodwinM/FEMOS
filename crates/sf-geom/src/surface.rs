//! Surfaces: bounded planar regions, ruled, extruded, revolved and B-spline
//! patches. Each is bounded by loops of curves (outer loop first, then holes).

use crate::curve::{Shape, GAUSS};
use crate::nurbs::{basis, span};
use crate::param::Face;
use crate::vec::*;
use crate::{degenerate, invalid, Geometry, Id, Result, V3};
use serde::{Deserialize, Serialize};

/// A curve as it is walked in a loop.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct CurveUse {
    pub curve: Id,
    #[serde(default)]
    pub reversed: bool,
}

impl CurveUse {
    pub fn new(curve: Id) -> Self {
        CurveUse {
            curve,
            reversed: false,
        }
    }
    pub fn back(curve: Id) -> Self {
        CurveUse {
            curve,
            reversed: true,
        }
    }
}

/// A tensor-product rational B-spline patch; `points[i * nv + j]` with `i`
/// along u.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct NurbsPatch {
    pub degree_u: usize,
    pub degree_v: usize,
    pub knots_u: Vec<f64>,
    pub knots_v: Vec<f64>,
    pub points: Vec<V3>,
    #[serde(default)]
    pub weights: Vec<f64>,
}

impl NurbsPatch {
    fn counts(&self) -> (usize, usize) {
        (
            self.knots_u.len().saturating_sub(self.degree_u + 1),
            self.knots_v.len().saturating_sub(self.degree_v + 1),
        )
    }

    pub fn check(&self) -> Result<()> {
        let (nu, nv) = self.counts();
        let n = nu.checked_mul(nv).unwrap_or(0);
        if self.degree_u == 0
            || self.degree_v == 0
            || self.degree_u > 9
            || self.degree_v > 9
            || nu <= self.degree_u
            || nv <= self.degree_v
            || self.points.len() != n
            || !(self.weights.is_empty() || self.weights.len() == n)
            || self.weights.iter().any(|w| !(*w > 0.0))
            || self.knots_u.windows(2).any(|w| w[1] < w[0])
            || self.knots_v.windows(2).any(|w| w[1] < w[0])
        {
            return invalid("the B-spline surface data are inconsistent");
        }
        Ok(())
    }

    pub(crate) fn point(&self, u: f64, v: f64) -> V3 {
        let (nu, nv) = self.counts();
        let at = |k: &[f64], d: usize, n: usize, s: f64| {
            let (a, b) = (k[d], k[n]);
            let t = a + (b - a) * s.clamp(0.0, 1.0);
            let i = span(k, d, n, t);
            (i - d, basis(k, d, i, t))
        };
        let (i0, bu) = at(&self.knots_u, self.degree_u, nu, u);
        let (j0, bv) = at(&self.knots_v, self.degree_v, nv, v);
        let (mut p, mut w) = ([0.0; 3], 0.0);
        for (i, a) in bu.iter().enumerate() {
            for (j, b) in bv.iter().enumerate() {
                let k = (i0 + i) * nv + j0 + j;
                let wk = a * b * self.weights.get(k).copied().unwrap_or(1.0);
                p = add(p, scale(self.points[k], wk));
                w += wk;
            }
        }
        scale(p, 1.0 / w)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum SurfaceKind {
    /// The region of the plane (`origin`, unit `u`, unit `v`) inside the loops.
    Plane {
        origin: V3,
        u: V3,
        v: V3,
    },
    /// Straight lines from curve `a` to curve `b` at equal parameters.
    Ruled {
        a: CurveUse,
        b: CurveUse,
    },
    /// `profile` swept along `vector`.
    Extruded {
        profile: CurveUse,
        vector: V3,
    },
    /// `profile` turned about the axis through `angle` radians.
    Revolved {
        profile: CurveUse,
        origin: V3,
        axis: V3,
        angle: f64,
    },
    Spline(NurbsPatch),
    /// The cylinder of `radius` about the axis through `origin`; `x` is where
    /// the angle starts. Trimmed by the loops.
    Cylinder {
        origin: V3,
        axis: V3,
        x: V3,
        radius: f64,
    },
    /// Radius `radius` at `origin`, growing by `tan(half_angle)` along `axis`.
    Cone {
        origin: V3,
        axis: V3,
        x: V3,
        radius: f64,
        half_angle: f64,
    },
    Sphere {
        origin: V3,
        axis: V3,
        x: V3,
        radius: f64,
    },
    /// The tube of radius `minor` about the circle of radius `major`.
    Torus {
        origin: V3,
        axis: V3,
        x: V3,
        major: f64,
        minor: f64,
    },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Surface {
    pub id: Id,
    pub kind: SurfaceKind,
    /// Outer boundary first, then holes.
    pub loops: Vec<Vec<CurveUse>>,
    /// Element size for this surface; `None` takes the global size.
    #[serde(default)]
    pub mesh_size: Option<f64>,
}

impl Surface {
    pub fn type_name(&self) -> &'static str {
        match self.kind {
            SurfaceKind::Plane { .. } => "Planar",
            SurfaceKind::Ruled { .. } => "Ruled",
            SurfaceKind::Extruded { .. } => "Extruded",
            SurfaceKind::Revolved { .. } => "Revolved",
            SurfaceKind::Spline(_) => "B-spline",
            SurfaceKind::Cylinder { .. } => "Cylindrical",
            SurfaceKind::Cone { .. } => "Conical",
            SurfaceKind::Sphere { .. } => "Spherical",
            SurfaceKind::Torus { .. } => "Toroidal",
        }
    }

    /// Renames the curves the surface refers to.
    pub fn remap_curves(&mut self, map: impl Fn(Id) -> Id) {
        self.loops
            .iter_mut()
            .flatten()
            .for_each(|u| u.curve = map(u.curve));
        match &mut self.kind {
            SurfaceKind::Ruled { a, b } => {
                a.curve = map(a.curve);
                b.curve = map(b.curve);
            }
            SurfaceKind::Extruded { profile, .. } | SurfaceKind::Revolved { profile, .. } => {
                profile.curve = map(profile.curve);
            }
            _ => {}
        }
    }

    pub fn uses(&self, curve: Id) -> bool {
        let generator = match &self.kind {
            SurfaceKind::Ruled { a, b } => a.curve == curve || b.curve == curve,
            SurfaceKind::Extruded { profile, .. } | SurfaceKind::Revolved { profile, .. } => {
                profile.curve == curve
            }
            _ => false,
        };
        generator || self.loops.iter().flatten().any(|u| u.curve == curve)
    }

    pub fn is_planar_region(&self) -> bool {
        matches!(self.kind, SurfaceKind::Plane { .. })
    }
}

/// Triangles for display.
#[derive(Clone, Debug, Default)]
pub struct Tessellation {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

impl Geometry {
    /// The curve a use names, with the direction of the use applied.
    pub(crate) fn used(&self, u: CurveUse) -> Result<Used> {
        Ok(Used {
            shape: self.shape(u.curve)?,
            reversed: u.reversed,
        })
    }

    /// Points along a loop, within `tolerance`, without repeating the first.
    pub fn loop_points(&self, uses: &[CurveUse], tolerance: f64) -> Result<Vec<V3>> {
        let mut out: Vec<V3> = Vec::new();
        for u in uses {
            let mut p = self.shape(u.curve)?.tessellate(tolerance);
            if u.reversed {
                p.reverse();
            }
            p.pop();
            out.extend(p);
        }
        Ok(out)
    }

    /// The position at parameters `(u, v)`. For a planar surface these are
    /// lengths in its plane; for the others both run 0..1.
    pub fn surface_point(&self, id: Id, u: f64, v: f64) -> Result<V3> {
        let s = self.surface(id)?;
        Ok(match &s.kind {
            SurfaceKind::Plane {
                origin,
                u: du,
                v: dv,
            } => add(*origin, add(scale(*du, u), scale(*dv, v))),
            SurfaceKind::Ruled { a, b } => lerp(
                self.used(*a)?.point(u),
                self.used(*b)?.point(u),
                v.clamp(0.0, 1.0),
            ),
            SurfaceKind::Extruded { profile, vector } => add(
                self.used(*profile)?.point(u),
                scale(*vector, v.clamp(0.0, 1.0)),
            ),
            SurfaceKind::Revolved {
                profile,
                origin,
                axis,
                angle,
            } => {
                let Some(k) = unit(*axis) else {
                    return degenerate(format!("surface {id} has no axis"));
                };
                let p = sub(self.used(*profile)?.point(u), *origin);
                add(*origin, rotate(p, k, angle * v.clamp(0.0, 1.0)))
            }
            SurfaceKind::Spline(n) => {
                n.check()?;
                n.point(u, v)
            }
            // Analytic surfaces: angle in radians, then height or angle.
            SurfaceKind::Cylinder { .. }
            | SurfaceKind::Cone { .. }
            | SurfaceKind::Sphere { .. }
            | SurfaceKind::Torus { .. } => Face::new(self, id)?.point([u, v]),
        })
    }

    /// The unit normal at `(u, v)`.
    pub fn surface_normal(&self, id: Id, u: f64, v: f64) -> Result<V3> {
        if let SurfaceKind::Plane { u: du, v: dv, .. } = &self.surface(id)?.kind {
            return unit(cross(*du, *dv))
                .map_or_else(|| degenerate(format!("surface {id} has no plane")), Ok);
        }
        if matches!(
            self.surface(id)?.kind,
            SurfaceKind::Cylinder { .. }
                | SurfaceKind::Cone { .. }
                | SurfaceKind::Sphere { .. }
                | SurfaceKind::Torus { .. }
        ) {
            return Ok(Face::new(self, id)?.normal([u, v]));
        }
        let h = 1e-5;
        let (u, v) = (u.clamp(h, 1.0 - h), v.clamp(h, 1.0 - h));
        let du = sub(
            self.surface_point(id, u + h, v)?,
            self.surface_point(id, u - h, v)?,
        );
        let dv = sub(
            self.surface_point(id, u, v + h)?,
            self.surface_point(id, u, v - h)?,
        );
        unit(cross(du, dv)).map_or_else(|| degenerate(format!("surface {id} folds over")), Ok)
    }

    /// Area: exact for planar regions (to quadrature accuracy on splines),
    /// numerical for the others.
    pub fn surface_area(&self, id: Id) -> Result<f64> {
        let s = self.surface(id)?;
        if let SurfaceKind::Plane { origin, u, v } = &s.kind {
            // Green's theorem around each loop.
            let mut total = 0.0;
            for (k, l) in s.loops.iter().enumerate() {
                let mut a = 0.0;
                for cu in l {
                    let used = self.used(*cu)?;
                    let pieces = match used.shape {
                        Shape::Line(..) => 1,
                        Shape::Arc { .. } => 8,
                        Shape::Spline(ref n) => (n.points.len() * 4).clamp(16, 2000),
                    };
                    for i in 0..pieces {
                        let half = 0.5 / pieces as f64;
                        let mid = (2 * i + 1) as f64 * half;
                        for (x, w) in GAUSS {
                            let t = mid + half * x;
                            let p = sub(used.point(t), *origin);
                            let d = used.derivative(t);
                            a += 0.5
                                * w
                                * half
                                * (dot(p, *u) * dot(d, *v) - dot(p, *v) * dot(d, *u));
                        }
                    }
                }
                total += if k == 0 { a.abs() } else { -a.abs() };
            }
            return Ok(total);
        }
        // Curved: two triangulations of the trimmed face, extrapolated.
        let area = |tolerance: f64| -> Result<f64> {
            let t = self.tessellate_surface(id, tolerance)?;
            Ok(t.triangles
                .iter()
                .map(|tri| {
                    let [a, b, c] = tri.map(|i| t.points[i as usize]);
                    norm(cross(sub(b, a), sub(c, a))) / 2.0
                })
                .sum())
        };
        let coarse = self.extent() * 4e-5;
        let (a, b) = (area(coarse)?, area(coarse / 4.0)?);
        Ok(b + (b - a) / 3.0)
    }
    /// The closest place on a surface to `p`.
    pub fn closest_on_surface(&self, id: Id, p: V3) -> Result<V3> {
        let s = self.surface(id)?;
        if let SurfaceKind::Plane { origin, u, v } = &s.kind {
            let d = sub(p, *origin);
            let q = [dot(d, *u), dot(d, *v)];
            let tol = self.extent() * 1e-6;
            let mut segments = Vec::new();
            for l in &s.loops {
                let pts = self.loop_points(l, tol)?;
                for i in 0..pts.len() {
                    let at = |w: V3| {
                        let d = sub(w, *origin);
                        [dot(d, *u), dot(d, *v)]
                    };
                    segments.push((at(pts[i]), at(pts[(i + 1) % pts.len()])));
                }
            }
            if crate::mesh2d::inside(q, &segments) {
                return Ok(add(*origin, add(scale(*u, q[0]), scale(*v, q[1]))));
            }
            let mut best: Option<(f64, V3)> = None;
            for cu in s.loops.iter().flatten() {
                let (_, c) = self.shape(cu.curve)?.closest(p);
                if best.is_none_or(|(d, _)| dist(c, p) < d) {
                    best = Some((dist(c, p), c));
                }
            }
            return best.map_or_else(|| degenerate("the surface has no boundary"), |b| Ok(b.1));
        }
        if matches!(
            s.kind,
            SurfaceKind::Cylinder { .. }
                | SurfaceKind::Cone { .. }
                | SurfaceKind::Sphere { .. }
                | SurfaceKind::Torus { .. }
        ) {
            let face = Face::new(self, id)?;
            return Ok(face.point(face.invert(p, None)));
        }
        let n = 24;
        let mut best = (f64::INFINITY, 0.0, 0.0);
        for i in 0..=n {
            for j in 0..=n {
                let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                let d = dist(self.surface_point(id, u, v)?, p);
                if d < best.0 {
                    best = (d, u, v);
                }
            }
        }
        // Compass search about the best sample.
        let mut step = 1.0 / n as f64;
        while step > 1e-9 {
            let mut moved = false;
            for (du, dv) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
                let (u, v) = ((best.1 + du).clamp(0.0, 1.0), (best.2 + dv).clamp(0.0, 1.0));
                let d = dist(self.surface_point(id, u, v)?, p);
                if d < best.0 {
                    best = (d, u, v);
                    moved = true;
                }
            }
            if !moved {
                step *= 0.5;
            }
        }
        self.surface_point(id, best.1, best.2)
    }

    /// The diagonal of the box around every point and curve.
    pub fn extent(&self) -> f64 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut take = |p: V3| {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        };
        self.points.values().for_each(|p| take(p.xyz));
        for c in self.curves.keys() {
            if let Ok(s) = self.shape(*c) {
                [0.25, 0.5, 0.75].iter().for_each(|&t| take(s.point(t)));
            }
        }
        let d = dist(lo, hi);
        if d.is_finite() && d > 0.0 {
            d
        } else {
            1.0
        }
    }

    /// Triangles of a surface for display, within `tolerance`.
    pub fn tessellate_surface(&self, id: Id, tolerance: f64) -> Result<Tessellation> {
        let s = self.surface(id)?;
        let tolerance = if tolerance > 0.0 && tolerance.is_finite() {
            tolerance
        } else {
            self.extent() * 1e-3
        };
        if let SurfaceKind::Plane { origin, u, v } = &s.kind {
            let mut loops = Vec::new();
            for l in &s.loops {
                loops.push(
                    self.loop_points(l, tolerance)?
                        .into_iter()
                        .map(|p| {
                            let d = sub(p, *origin);
                            [dot(d, *u), dot(d, *v)]
                        })
                        .collect::<Vec<_>>(),
                );
            }
            let (points, triangles) = crate::mesh2d::triangulate(&loops)?;
            return Ok(Tessellation {
                points: points
                    .into_iter()
                    .map(|q| add(*origin, add(scale(*u, q[0]), scale(*v, q[1]))))
                    .collect(),
                triangles,
            });
        }
        let shell = self.tessellate_shell(&[id], tolerance)?;
        Ok(Tessellation {
            points: shell.points,
            triangles: shell.triangles,
        })
    }
}
/// A curve walked in the direction of its use.
pub(crate) struct Used {
    pub shape: Shape,
    pub reversed: bool,
}

impl Used {
    pub fn point(&self, t: f64) -> V3 {
        self.shape.point(if self.reversed { 1.0 - t } else { t })
    }
    pub fn derivative(&self, t: f64) -> V3 {
        if self.reversed {
            scale(self.shape.derivative(1.0 - t), -1.0)
        } else {
            self.shape.derivative(t)
        }
    }
}
