//! Intersections of lines and arcs.

use crate::curve::Shape;
use crate::vec::*;
use crate::{invalid, Geometry, Id, Result, V3};
use std::f64::consts::TAU;

/// Points common to two segments, within `tolerance`. Overlapping collinear
/// segments give none.
pub fn line_line(a: (V3, V3), b: (V3, V3), tolerance: f64) -> Option<V3> {
    let (d1, d2) = (sub(a.1, a.0), sub(b.1, b.0));
    let n = cross(d1, d2);
    let n2 = dot(n, n);
    if !(n2 > 1e-18 * dot(d1, d1) * dot(d2, d2)) {
        return None;
    }
    let w = sub(b.0, a.0);
    let s = dot(cross(w, d2), n) / n2;
    let t = dot(cross(w, d1), n) / n2;
    let (p, q) = (lerp(a.0, a.1, s), lerp(b.0, b.1, t));
    let within = |u: f64, l: f64| u * l >= -tolerance && (u - 1.0) * l <= tolerance;
    (dist(p, q) <= tolerance && within(s, norm(d1)) && within(t, norm(d2))).then(|| lerp(p, q, 0.5))
}

/// Where a segment meets an arc.
pub fn line_arc(line: (V3, V3), arc: &Shape, tolerance: f64) -> Vec<V3> {
    let Shape::Arc {
        center,
        x,
        y,
        sweep,
    } = arc
    else {
        return Vec::new();
    };
    let r = norm(*x);
    let Some(n) = unit(cross(*x, *y)) else {
        return Vec::new();
    };
    let d = sub(line.1, line.0);
    let w = sub(line.0, *center);
    let out_of_plane = dot(d, n);
    let mut candidates = Vec::new();
    if out_of_plane.abs() > 1e-9 * norm(d) {
        // The line pierces the plane once.
        let t = -dot(w, n) / out_of_plane;
        let p = lerp(line.0, line.1, t);
        if (dist(p, *center) - r).abs() <= tolerance {
            candidates.push((t, p));
        }
    } else if dot(w, n).abs() <= tolerance {
        let a = dot(d, d);
        let b = dot(w, d);
        let c = dot(w, w) - r * r;
        let disc = b * b - a * c;
        // Tangent within the tolerance counts as one point.
        if disc >= -a * 2.0 * r * tolerance && a > 0.0 {
            let root = disc.max(0.0).sqrt();
            let mut ts = vec![(-b - root) / a, (-b + root) / a];
            if root <= a.sqrt() * tolerance {
                ts = vec![-b / a];
            }
            candidates.extend(ts.into_iter().map(|t| (t, lerp(line.0, line.1, t))));
        }
    }
    let l = norm(d);
    candidates
        .into_iter()
        .filter(|(t, _)| t * l >= -tolerance && (t - 1.0) * l <= tolerance)
        .map(|c| c.1)
        .filter(|p| {
            let v = sub(*p, *center);
            let mut angle = (dot(v, *y)).atan2(dot(v, *x));
            if angle < -tolerance / r {
                angle += TAU;
            }
            angle <= sweep + tolerance / r
        })
        .collect()
}

impl Geometry {
    /// Intersection points of two curves: line with line, or line with arc.
    pub fn intersections(&self, a: Id, b: Id, tolerance: f64) -> Result<Vec<V3>> {
        let (sa, sb) = (self.shape(a)?, self.shape(b)?);
        match (&sa, &sb) {
            (Shape::Line(p, q), Shape::Line(r, s)) => Ok(line_line((*p, *q), (*r, *s), tolerance)
                .into_iter()
                .collect()),
            (Shape::Line(p, q), arc @ Shape::Arc { .. })
            | (arc @ Shape::Arc { .. }, Shape::Line(p, q)) => {
                Ok(line_arc((*p, *q), arc, tolerance))
            }
            _ => invalid("intersection is available for a line with a line or an arc"),
        }
    }
}
