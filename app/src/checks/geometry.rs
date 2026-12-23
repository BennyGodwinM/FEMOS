//! Element coordinate systems, needed to put shell resultants into material and
//! panel axes. Nastran conventions.

use sf_model::coords::Frames;
use sf_model::{Element, ElementExtra, ElementKind, MaterialAngle, Model, Orient, V3};
use std::collections::BTreeMap;

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn unit(a: V3) -> Option<V3> {
    let n = dot(a, a).sqrt();
    (n > 0.0 && n.is_finite()).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

/// Node positions and coordinate systems of a model, resolved once.
pub struct Geometry {
    pub positions: BTreeMap<u32, V3>,
    pub frames: Frames,
}

/// A shell element's system: x, y in the plane, z the normal.
#[derive(Clone, Copy, Debug)]
pub struct ShellFrame {
    pub x: V3,
    pub y: V3,
    pub z: V3,
    pub area: f64,
}

impl Geometry {
    pub fn new(model: &Model) -> Geometry {
        Geometry {
            positions: model.node_positions(),
            frames: Frames::new(model).0,
        }
    }

    pub fn corners(&self, e: &Element) -> Result<Vec<V3>, String> {
        let n = e.kind.corner_count();
        e.nodes
            .iter()
            .take(if n == 0 { e.nodes.len() } else { n })
            .map(|id| {
                self.positions
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("node {id} has no position"))
            })
            .collect()
    }

    /// CQUAD: x bisects the diagonals. CTRIA: x runs from G1 to G2.
    pub fn shell(&self, e: &Element) -> Result<ShellFrame, String> {
        let p = self.corners(e)?;
        let flat = || "the element has no area".to_string();
        let (normal, x) = match *p.as_slice() {
            [a, b, c] => (
                cross(sub(b, a), sub(c, a)),
                unit(sub(b, a)).ok_or_else(flat)?,
            ),
            [a, b, c, d] => {
                let (d1, d2) = (
                    unit(sub(c, a)).ok_or_else(flat)?,
                    unit(sub(b, d)).ok_or_else(flat)?,
                );
                (
                    cross(sub(c, a), sub(d, b)),
                    unit(add(d1, d2)).ok_or_else(flat)?,
                )
            }
            _ => return Err("not a shell element".into()),
        };
        let z = unit(normal).ok_or_else(flat)?;
        let along = dot(x, z);
        let x = unit(sub(x, [z[0] * along, z[1] * along, z[2] * along])).ok_or_else(flat)?;
        let area = 0.5 * dot(normal, normal).sqrt();
        Ok(ShellFrame {
            x,
            y: cross(z, x),
            z,
            area,
        })
    }

    /// Angle in degrees, anticlockwise about the normal, from the element x
    /// axis to the direction `v` projected into the element.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // `!(x > 0.0)` also rejects NaN
    pub fn angle_in(frame: &ShellFrame, v: V3) -> Result<f64, String> {
        let (c, s) = (dot(v, frame.x), dot(v, frame.y));
        if c.hypot(s) < 1e-9 * dot(v, v).sqrt() || !(c.hypot(s) > 0.0) {
            return Err("the reference direction is normal to the element".into());
        }
        Ok(s.atan2(c).to_degrees())
    }

    /// Angle from the element x axis to the material reference axis.
    pub fn material_angle(&self, e: &Element, frame: &ShellFrame) -> Result<f64, String> {
        let angle = match &e.extra {
            ElementExtra::Shell { material_angle, .. } => material_angle.clone(),
            _ => MaterialAngle::Theta(0.0),
        };
        match angle {
            MaterialAngle::Theta(t) => {
                let p = self.corners(e)?;
                let edge = sub(
                    p.get(1).copied().unwrap_or_default(),
                    p.first().copied().unwrap_or_default(),
                );
                Ok(t + Self::angle_in(frame, edge)?)
            }
            MaterialAngle::Cs(cs) => {
                let system = self
                    .frames
                    .get(cs)
                    .ok_or_else(|| format!("material coordinate system {cs} cannot be resolved"))?;
                Self::angle_in(frame, system.axes[0])
            }
        }
    }

    /// Axes of a line or connector element. `None` where the model does not
    /// define them (coincident nodes, or a single node).
    pub fn line_axes(&self, e: &Element) -> Option<[V3; 3]> {
        if !matches!(
            e.kind,
            ElementKind::Bar | ElementKind::Beam | ElementKind::Bush | ElementKind::Rod
        ) {
            return None;
        }
        let a = *self.positions.get(e.nodes.first()?)?;
        let b = *self.positions.get(e.nodes.get(1)?)?;
        let x = unit(sub(b, a))?;
        let v = match &e.extra {
            ElementExtra::Line {
                orient: Orient::Vector(v),
                ..
            } => *v,
            ElementExtra::Line {
                orient: Orient::Node(n),
                ..
            } => sub(*self.positions.get(n)?, a),
            _ => return None,
        };
        let z = unit(cross(x, v))?;
        Some([x, cross(z, x), z])
    }
}
