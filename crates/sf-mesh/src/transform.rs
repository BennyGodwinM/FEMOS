//! Translation, rotation, reflection and scaling in any coordinate system.

use crate::vec::*;
use crate::{invalid, Geo, MeshError, Result};
use sf_model::{CoordKind, Id, Model, V3};

/// A movement, given in coordinate system `cs` (0 = basic).
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Transform {
    /// In a rectangular system, `vector` is along its axes. In a cylindrical or
    /// spherical one it is added to the point's coordinates (radius, angles in
    /// degrees, ...).
    Translate { cs: Id, vector: V3 },
    /// `origin` in the system's coordinates, `axis` along its local directions there.
    Rotate {
        cs: Id,
        origin: V3,
        axis: V3,
        angle: f64,
    },
    /// Mirror in the plane through `origin` with this normal.
    Reflect { cs: Id, origin: V3, normal: V3 },
    /// Factors along the system's axes at `origin`.
    Scale { cs: Id, origin: V3, factors: V3 },
}

impl Transform {
    pub fn cs(&self) -> Id {
        match *self {
            Transform::Translate { cs, .. }
            | Transform::Rotate { cs, .. }
            | Transform::Reflect { cs, .. }
            | Transform::Scale { cs, .. } => cs,
        }
    }
}

enum Kind {
    Shift {
        cs: Id,
        vector: V3,
        curved: bool,
    },
    Turn {
        origin: V3,
        axis: V3,
        angle: f64,
    },
    Mirror {
        origin: V3,
        normal: V3,
    },
    Stretch {
        origin: V3,
        axes: [V3; 3],
        factors: V3,
    },
}

/// A transform resolved against a model.
pub(crate) struct Mapper<'a> {
    kind: Kind,
    geo: &'a Geo,
}

fn finite(v: V3, what: &str) -> Result<()> {
    if v.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        invalid(format!("the {what} must be numbers"))
    }
}

impl<'a> Mapper<'a> {
    pub(crate) fn new(t: &Transform, geo: &'a Geo, model: &Model) -> Result<Mapper<'a>> {
        geo.has_cs(t.cs())?;
        let at = |cs: Id, origin: V3| -> Result<(V3, [V3; 3])> {
            finite(origin, "origin")?;
            let o = geo.to_basic(cs, origin)?;
            let frame = geo
                .frames
                .get(cs)
                .ok_or(MeshError::Missing("coordinate system", cs))?;
            Ok((o, frame.directions_at(o)))
        };
        let direction = |axes: [V3; 3], v: V3, what: &str| -> Result<V3> {
            finite(v, what)?;
            let b = add(
                add(scale(axes[0], v[0]), scale(axes[1], v[1])),
                scale(axes[2], v[2]),
            );
            unit(b).ok_or_else(|| MeshError::Degenerate(format!("the {what} has no length")))
        };
        let kind = match *t {
            Transform::Translate { cs, vector } => {
                finite(vector, "translation")?;
                let curved = cs != 0
                    && model
                        .coord_systems
                        .get(&cs)
                        .is_some_and(|c| c.kind != CoordKind::Rectangular);
                Kind::Shift { cs, vector, curved }
            }
            Transform::Rotate {
                cs,
                origin,
                axis,
                angle,
            } => {
                if !angle.is_finite() {
                    return invalid("the angle must be a number");
                }
                let (o, axes) = at(cs, origin)?;
                Kind::Turn {
                    origin: o,
                    axis: direction(axes, axis, "rotation axis")?,
                    angle,
                }
            }
            Transform::Reflect { cs, origin, normal } => {
                let (o, axes) = at(cs, origin)?;
                Kind::Mirror {
                    origin: o,
                    normal: direction(axes, normal, "plane normal")?,
                }
            }
            Transform::Scale {
                cs,
                origin,
                factors,
            } => {
                finite(factors, "scale factors")?;
                if factors.contains(&0.0) {
                    return invalid("a scale factor of zero would flatten the model");
                }
                let (o, axes) = at(cs, origin)?;
                Kind::Stretch {
                    origin: o,
                    axes,
                    factors,
                }
            }
        };
        Ok(Mapper { kind, geo })
    }

    /// Whether the `k`-th application turns elements inside out.
    pub(crate) fn mirrors(&self, k: u32) -> bool {
        match &self.kind {
            Kind::Shift { .. } | Kind::Turn { .. } => false,
            Kind::Mirror { .. } => k % 2 == 1,
            Kind::Stretch { factors, .. } => {
                k % 2 == 1 && factors[0] * factors[1] * factors[2] < 0.0
            }
        }
    }

    /// `p` moved `k` times.
    pub(crate) fn point(&self, p: V3, k: f64) -> Result<V3> {
        let q = match &self.kind {
            Kind::Shift {
                vector,
                curved: false,
                cs,
            } => {
                let axes = self.geo.frames.get(*cs).map(|f| f.axes);
                let axes = axes.ok_or(MeshError::Missing("coordinate system", *cs))?;
                let v = add(
                    add(scale(axes[0], vector[0]), scale(axes[1], vector[1])),
                    scale(axes[2], vector[2]),
                );
                add(p, scale(v, k))
            }
            Kind::Shift {
                vector,
                curved: true,
                cs,
            } => {
                let local = self.geo.local_of(*cs, p)?;
                self.geo.to_basic(*cs, add(local, scale(*vector, k)))?
            }
            Kind::Turn {
                origin,
                axis,
                angle,
            } => add(*origin, rotate(sub(p, *origin), *axis, angle * k)),
            Kind::Mirror { origin, normal } => {
                if (k as i64) % 2 == 0 {
                    p
                } else {
                    sub(p, scale(*normal, 2.0 * dot(sub(p, *origin), *normal)))
                }
            }
            Kind::Stretch {
                origin,
                axes,
                factors,
            } => {
                let d = sub(p, *origin);
                let mut q = *origin;
                for (axis, f) in axes.iter().zip(factors) {
                    q = add(q, scale(*axis, dot(d, *axis) * f.powf(k)));
                }
                q
            }
        };
        if q.iter().all(|x| x.is_finite()) {
            Ok(q)
        } else {
            invalid("the new position is out of range")
        }
    }

    /// A direction (force, orientation vector) at the point `from` after `k`
    /// applications. Scaling only changes its sense, never its size.
    pub(crate) fn direction(&self, from: V3, v: V3, k: u32) -> Result<V3> {
        Ok(match &self.kind {
            Kind::Shift { curved: false, .. } => v,
            Kind::Shift {
                curved: true, cs, ..
            } => {
                let frame = self
                    .geo
                    .frames
                    .get(*cs)
                    .ok_or(MeshError::Missing("coordinate system", *cs))?;
                let to = self.point(from, f64::from(k))?;
                let (a, b) = (frame.directions_at(from), frame.directions_at(to));
                let mut out = [0.0; 3];
                for (ea, eb) in a.iter().zip(&b) {
                    out = add(out, scale(*eb, dot(v, *ea)));
                }
                out
            }
            Kind::Turn { axis, angle, .. } => rotate(v, *axis, angle * f64::from(k)),
            Kind::Mirror { normal, .. } => {
                if k.is_multiple_of(2) {
                    v
                } else {
                    sub(v, scale(*normal, 2.0 * dot(v, *normal)))
                }
            }
            Kind::Stretch { axes, factors, .. } => {
                let mut out = [0.0; 3];
                for (axis, f) in axes.iter().zip(factors) {
                    out = add(
                        out,
                        scale(*axis, dot(v, *axis) * f.signum().powf(f64::from(k))),
                    );
                }
                out
            }
        })
    }

    /// A length-carrying vector (an offset): as [`Mapper::direction`] but scaled.
    pub(crate) fn offset(&self, from: V3, v: V3, k: u32) -> Result<V3> {
        match &self.kind {
            Kind::Stretch { axes, factors, .. } => {
                let mut out = [0.0; 3];
                for (axis, f) in axes.iter().zip(factors) {
                    out = add(out, scale(*axis, dot(v, *axis) * f.powf(f64::from(k))));
                }
                Ok(out)
            }
            _ => self.direction(from, v, k),
        }
    }

    /// True when the movement keeps the global directions (dof meanings stay).
    pub(crate) fn keeps_directions(&self) -> bool {
        matches!(self.kind, Kind::Shift { curved: false, .. })
    }
}
