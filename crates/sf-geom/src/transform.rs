//! Moving, rotating, reflecting, scaling and copying geometry.

use crate::curve::CurveKind;
use crate::surface::SurfaceKind;
use crate::vec::*;
use crate::{degenerate, invalid, next_id, GeomError, Geometry, Id, Result, V3};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Transform {
    Move(V3),
    /// About the axis through `origin`, degrees.
    Rotate {
        origin: V3,
        axis: V3,
        degrees: f64,
    },
    /// In the plane through `origin` with normal `normal`.
    Reflect {
        origin: V3,
        normal: V3,
    },
    /// The same factor in every direction, so that arcs stay arcs.
    Scale {
        origin: V3,
        factor: f64,
    },
}

impl Transform {
    pub fn check(&self) -> Result<()> {
        match *self {
            Transform::Move(v) if finite(v) => Ok(()),
            Transform::Rotate {
                origin,
                axis,
                degrees,
            } if finite(origin) && degrees.is_finite() && unit(axis).is_some() => Ok(()),
            Transform::Reflect { origin, normal } if finite(origin) && unit(normal).is_some() => {
                Ok(())
            }
            Transform::Scale { origin, factor }
                if finite(origin) && factor.is_finite() && factor > 0.0 =>
            {
                Ok(())
            }
            Transform::Scale { .. } => degenerate("the scale factor must be above zero"),
            _ => invalid("the transform needs finite numbers and a direction"),
        }
    }

    /// A position after the transform.
    pub fn point(&self, p: V3) -> V3 {
        match *self {
            Transform::Move(v) => add(p, v),
            Transform::Rotate {
                origin,
                axis,
                degrees,
            } => {
                let k = unit(axis).unwrap_or([0.0, 0.0, 1.0]);
                add(origin, rotate(sub(p, origin), k, degrees.to_radians()))
            }
            Transform::Reflect { origin, normal } => {
                let n = unit(normal).unwrap_or([0.0, 0.0, 1.0]);
                sub(p, scale(n, 2.0 * dot(sub(p, origin), n)))
            }
            Transform::Scale { origin, factor } => add(origin, scale(sub(p, origin), factor)),
        }
    }

    /// A free vector (a direction or offset) after the transform.
    pub fn direction(&self, v: V3) -> V3 {
        sub(self.point(v), self.point([0.0; 3]))
    }

    /// An axis of rotation (which a reflection turns over) after the transform.
    fn axial(&self, v: V3) -> V3 {
        let d = self.direction(v);
        match self {
            Transform::Reflect { .. } => scale(d, -1.0),
            _ => unit(d).map_or(d, |u| scale(u, norm(v))),
        }
    }
}

/// The frame of an analytic surface. The axis is a direction here: under a
/// reflection the surface is mirrored and its angle runs the other way.
fn frame_moved(t: &Transform, origin: &mut V3, axis: &mut V3, x: &mut V3) {
    *origin = t.point(*origin);
    *axis = unit(t.direction(*axis)).unwrap_or(*axis);
    *x = unit(t.direction(*x)).unwrap_or(*x);
}

fn scaled(t: &Transform, length: &mut f64) {
    if let Transform::Scale { factor, .. } = t {
        *length *= factor;
    }
}

/// What to transform, by id.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Picked {
    pub points: Vec<Id>,
    pub curves: Vec<Id>,
    pub surfaces: Vec<Id>,
    pub solids: Vec<Id>,
}

impl Geometry {
    /// Every curve and point the picked entities are built from.
    fn closure(&self, what: &Picked) -> Result<(BTreeSet<Id>, BTreeSet<Id>, BTreeSet<Id>)> {
        let mut surfaces = BTreeSet::new();
        let mut curves = BTreeSet::new();
        let mut points = BTreeSet::new();
        let mut picked = what.surfaces.clone();
        for &s in &what.solids {
            picked.extend(self.solid(s)?.surfaces.iter().copied());
        }
        for &s in &picked {
            self.surface(s)?;
            surfaces.insert(s);
            curves.extend(self.curves_of_surface(s));
        }
        for &c in &what.curves {
            self.curve(c)?;
            curves.insert(c);
        }
        for &p in &what.points {
            self.point(p)?;
            points.insert(p);
        }
        points.extend(self.points_of(&curves).keys());
        Ok((points, curves, surfaces))
    }

    fn apply_curve(&mut self, id: Id, t: &Transform) {
        if let Some(c) = self.curves.get_mut(&id) {
            match &mut c.kind {
                CurveKind::Line => {}
                CurveKind::Arc { center, normal, .. } => {
                    *center = t.point(*center);
                    *normal = t.axial(*normal);
                }
                CurveKind::Spline(n) => {
                    n.points.iter_mut().for_each(|p| *p = t.point(*p));
                }
            }
            if let Some(size) = &mut c.sizing.size {
                if let Transform::Scale { factor, .. } = t {
                    *size *= factor;
                }
            }
        }
    }

    fn apply_surface(&mut self, id: Id, t: &Transform) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            match &mut s.kind {
                SurfaceKind::Plane { origin, u, v } => {
                    *origin = t.point(*origin);
                    *u = unit(t.direction(*u)).unwrap_or(*u);
                    *v = unit(t.direction(*v)).unwrap_or(*v);
                }
                SurfaceKind::Ruled { .. } => {}
                SurfaceKind::Extruded { vector, .. } => *vector = t.direction(*vector),
                SurfaceKind::Revolved { origin, axis, .. } => {
                    *origin = t.point(*origin);
                    *axis = t.axial(*axis);
                }
                SurfaceKind::Spline(n) => n.points.iter_mut().for_each(|p| *p = t.point(*p)),
                SurfaceKind::Cylinder {
                    origin,
                    axis,
                    x,
                    radius,
                }
                | SurfaceKind::Sphere {
                    origin,
                    axis,
                    x,
                    radius,
                } => {
                    frame_moved(t, origin, axis, x);
                    scaled(t, radius);
                }
                SurfaceKind::Cone {
                    origin,
                    axis,
                    x,
                    radius,
                    ..
                } => {
                    frame_moved(t, origin, axis, x);
                    scaled(t, radius);
                }
                SurfaceKind::Torus {
                    origin,
                    axis,
                    x,
                    major,
                    minor,
                } => {
                    frame_moved(t, origin, axis, x);
                    scaled(t, major);
                    scaled(t, minor);
                }
            }
            if let (Some(size), Transform::Scale { factor, .. }) = (&mut s.mesh_size, t) {
                *size *= factor;
            }
        }
    }

    /// Transforms the picked entities and everything they are built from, in
    /// place. Refused when that would distort something not picked.
    pub fn transform(&mut self, what: &Picked, t: &Transform) -> Result<()> {
        t.check()?;
        let (points, mut curves, mut surfaces) = self.closure(what)?;
        // Curves and surfaces wholly made of moved points move with them.
        for c in self.curves.values() {
            if points.contains(&c.start) && points.contains(&c.end) && c.kind == CurveKind::Line {
                curves.insert(c.id);
            }
        }
        for c in self.curves.values() {
            if curves.contains(&c.id) {
                continue;
            }
            let moved = points.contains(&c.start) || points.contains(&c.end);
            if moved && c.kind != CurveKind::Line {
                return Err(GeomError::InUse(format!(
                    "moving those points would distort curve {}; include it",
                    c.id
                )));
            }
        }
        for s in self.surfaces.values() {
            let mine = self.curves_of_surface(s.id);
            let all = mine.iter().all(|c| curves.contains(c));
            let touched = mine.iter().any(|c| {
                curves.contains(c)
                    || self
                        .curves
                        .get(c)
                        .is_some_and(|c| points.contains(&c.start) || points.contains(&c.end))
            });
            if all {
                surfaces.insert(s.id);
            } else if touched {
                return Err(GeomError::InUse(format!(
                    "surface {} shares only part of its boundary with what is picked; include it",
                    s.id
                )));
            }
        }
        for p in &points {
            if let Some(p) = self.points.get_mut(p) {
                p.xyz = t.point(p.xyz);
            }
        }
        curves.iter().for_each(|&c| self.apply_curve(c, t));
        surfaces.iter().for_each(|&s| self.apply_surface(s, t));
        Ok(())
    }

    /// Adds transformed copies of the picked entities and returns their ids.
    pub fn copy(&mut self, what: &Picked, t: &Transform) -> Result<Picked> {
        t.check()?;
        let (points, curves, surfaces) = self.closure(what)?;
        let mut made = Picked::default();
        let mut point_map = BTreeMap::new();
        for p in points {
            let q = t.point(self.point(p)?);
            let id = self.add_point(q)?;
            point_map.insert(p, id);
            made.points.push(id);
        }
        let mut curve_map = BTreeMap::new();
        let mut surface_map = BTreeMap::new();
        for c in curves {
            let mut k = self.curve(c)?.clone();
            k.id = next_id(&self.curves);
            k.start = point_map.get(&k.start).copied().unwrap_or(k.start);
            k.end = point_map.get(&k.end).copied().unwrap_or(k.end);
            curve_map.insert(c, k.id);
            made.curves.push(k.id);
            let id = k.id;
            self.curves.insert(id, k);
            self.apply_curve(id, t);
        }
        for s in surfaces {
            let mut k = self.surface(s)?.clone();
            k.id = next_id(&self.surfaces);
            let id = k.id;
            k.remap_curves(|c| curve_map.get(&c).copied().unwrap_or(c));
            surface_map.insert(s, id);
            made.surfaces.push(id);
            self.surfaces.insert(id, k);
            self.apply_surface(id, t);
        }
        for &s in &what.solids {
            let mut k = self.solid(s)?.clone();
            k.id = next_id(&self.solids);
            k.surfaces
                .iter_mut()
                .for_each(|f| *f = surface_map.get(f).copied().unwrap_or(*f));
            made.solids.push(k.id);
            self.solids.insert(k.id, k);
        }
        Ok(made)
    }
}
