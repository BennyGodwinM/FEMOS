//! Curves: lines, arcs (circles) and rational B-splines, all parameterised on
//! 0..1 from their start point to their end point.

use crate::nurbs::Nurbs;
use crate::vec::*;
use crate::{degenerate, invalid, Geometry, Id, Result, V3};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// How a curve is divided when meshed. `divisions` wins over `size`; with
/// neither, the surface or global size applies.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Sizing {
    pub divisions: Option<u32>,
    pub size: Option<f64>,
    /// Length of the last division over the first (or of the middle over the
    /// ends, when `symmetric`).
    pub bias: f64,
    pub symmetric: bool,
}

impl Default for Sizing {
    fn default() -> Self {
        Sizing {
            divisions: None,
            size: None,
            bias: 1.0,
            symmetric: false,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum CurveKind {
    #[default]
    Line,
    /// Turns counter-clockwise about `normal` through `sweep` radians
    /// (up to a full turn) from the start point.
    Arc {
        center: V3,
        normal: V3,
        sweep: f64,
    },
    Spline(Nurbs),
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Curve {
    pub id: Id,
    pub kind: CurveKind,
    pub start: Id,
    pub end: Id,
    #[serde(default)]
    pub sizing: Sizing,
}

impl Curve {
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            CurveKind::Line => "Line",
            CurveKind::Arc { sweep, .. } if *sweep > TAU - 1e-9 => "Circle",
            CurveKind::Arc { .. } => "Arc",
            CurveKind::Spline(_) => "Spline",
        }
    }
}

/// A curve with its end positions resolved, ready to evaluate.
#[derive(Clone, Debug)]
pub enum Shape {
    Line(V3, V3),
    Arc {
        center: V3,
        /// From the centre to the start.
        x: V3,
        /// A quarter turn on from `x`, of the same length.
        y: V3,
        sweep: f64,
    },
    Spline(Nurbs),
}

/// Gauss-Legendre abscissae and weights on -1..1.
pub(crate) const GAUSS: [(f64, f64); 5] = [
    (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
    (-0.538_469_310_105_683, 0.478_628_670_499_366_5),
    (0.0, 0.568_888_888_888_888_9),
    (0.538_469_310_105_683, 0.478_628_670_499_366_5),
    (0.906_179_845_938_664, 0.236_926_885_056_189_1),
];

impl Shape {
    pub fn point(&self, t: f64) -> V3 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Shape::Line(a, b) => lerp(*a, *b, t),
            Shape::Arc {
                center,
                x,
                y,
                sweep,
            } => {
                let (s, c) = (t * sweep).sin_cos();
                add(*center, add(scale(*x, c), scale(*y, s)))
            }
            Shape::Spline(n) => n.point(t),
        }
    }

    /// dP/dt.
    pub fn derivative(&self, t: f64) -> V3 {
        match self {
            Shape::Line(a, b) => sub(*b, *a),
            Shape::Arc { x, y, sweep, .. } => {
                let (s, c) = (t.clamp(0.0, 1.0) * sweep).sin_cos();
                scale(add(scale(*x, -s), scale(*y, c)), *sweep)
            }
            Shape::Spline(_) => {
                let h = 1e-6;
                let (a, b) = ((t - h).max(0.0), (t + h).min(1.0));
                scale(sub(self.point(b), self.point(a)), 1.0 / (b - a))
            }
        }
    }

    pub fn tangent(&self, t: f64) -> Option<V3> {
        unit(self.derivative(t))
    }

    /// The principal normal, towards the centre of curvature; `None` where the
    /// curve is straight.
    pub fn normal(&self, t: f64) -> Option<V3> {
        let h = 1e-4;
        let t = t.clamp(h, 1.0 - h);
        let (d0, d1) = (self.tangent(t - h)?, self.tangent(t + h)?);
        let d = sub(d1, d0);
        (norm(d) > 1e-9).then(|| unit(d)).flatten()
    }

    fn pieces(&self) -> usize {
        match self {
            Shape::Line(..) => 1,
            Shape::Arc { .. } => 4,
            Shape::Spline(n) => (n.points.len() * 4).clamp(8, 2000),
        }
    }

    fn length_between(&self, a: f64, b: f64) -> f64 {
        let (mid, half) = ((a + b) * 0.5, (b - a) * 0.5);
        GAUSS
            .iter()
            .map(|(x, w)| w * norm(self.derivative(mid + half * x)))
            .sum::<f64>()
            * half
    }

    pub fn length(&self) -> f64 {
        match self {
            Shape::Line(a, b) => dist(*a, *b),
            Shape::Arc { x, sweep, .. } => norm(*x) * sweep,
            Shape::Spline(_) => {
                let n = self.pieces();
                (0..n)
                    .map(|i| self.length_between(i as f64 / n as f64, (i + 1) as f64 / n as f64))
                    .sum()
            }
        }
    }

    /// The parameters at these fractions (ascending, 0..1) of the arc length.
    pub fn parameters(&self, fractions: &[f64]) -> Vec<f64> {
        if matches!(self, Shape::Line(..) | Shape::Arc { .. }) {
            return fractions.to_vec();
        }
        let n = self.pieces();
        let mut cum = vec![0.0];
        for i in 0..n {
            let l = self.length_between(i as f64 / n as f64, (i + 1) as f64 / n as f64);
            cum.push(cum[i] + l);
        }
        let total = cum[n];
        fractions
            .iter()
            .map(|&f| {
                if f <= 0.0 {
                    return 0.0;
                }
                if f >= 1.0 {
                    return 1.0;
                }
                let target = f * total;
                let i = cum.partition_point(|&c| c < target).clamp(1, n) - 1;
                let (mut lo, mut hi) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
                let a = lo;
                for _ in 0..40 {
                    let mid = (lo + hi) * 0.5;
                    if cum[i] + self.length_between(a, mid) < target {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                (lo + hi) * 0.5
            })
            .collect()
    }

    /// Parameter and point of the closest place on the curve to `p`.
    pub fn closest(&self, p: V3) -> (f64, V3) {
        if let Shape::Line(a, b) = self {
            let d = sub(*b, *a);
            let l2 = dot(d, d);
            let t = if l2 > 0.0 {
                (dot(sub(p, *a), d) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return (t, self.point(t));
        }
        let n = self.pieces() * 16;
        let at = |t: f64| dist(self.point(t), p);
        let mut best = 0.0;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            if at(t) < at(best) {
                best = t;
            }
        }
        // Ternary search about the best sample.
        let (mut lo, mut hi) = (
            (best - 1.0 / n as f64).max(0.0),
            (best + 1.0 / n as f64).min(1.0),
        );
        for _ in 0..80 {
            let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if at(a) < at(b) {
                hi = b;
            } else {
                lo = a;
            }
        }
        let t = (lo + hi) * 0.5;
        (t, self.point(t))
    }

    /// Points along the curve no further than `tolerance` from it.
    pub fn tessellate(&self, tolerance: f64) -> Vec<V3> {
        let tolerance = if tolerance > 0.0 && tolerance.is_finite() {
            tolerance
        } else {
            self.length() * 1e-3
        };
        match self {
            Shape::Line(a, b) => vec![*a, *b],
            Shape::Arc { x, sweep, .. } => {
                let r = norm(*x);
                let step = 2.0 * (1.0 - (tolerance / r).min(1.0)).acos();
                let n = ((sweep / step.max(1e-3)).ceil() as usize)
                    .max((sweep / (TAU / 8.0)).ceil() as usize)
                    .clamp(1, 4096);
                (0..=n).map(|i| self.point(i as f64 / n as f64)).collect()
            }
            Shape::Spline(_) => {
                let n0 = self.pieces();
                let mut out = vec![self.point(0.0)];
                for i in 0..n0 {
                    self.refine(
                        i as f64 / n0 as f64,
                        (i + 1) as f64 / n0 as f64,
                        tolerance,
                        0,
                        &mut out,
                    );
                }
                out
            }
        }
    }

    fn refine(&self, a: f64, b: f64, tolerance: f64, depth: u32, out: &mut Vec<V3>) {
        let m = (a + b) * 0.5;
        let (pa, pb, pm) = (self.point(a), self.point(b), self.point(m));
        if depth < 8 && dist(pm, lerp(pa, pb, 0.5)) > tolerance {
            self.refine(a, m, tolerance, depth + 1, out);
            self.refine(m, b, tolerance, depth + 1, out);
        } else {
            out.push(pb);
        }
    }
}

impl Geometry {
    /// The curve resolved against its points.
    pub fn shape(&self, id: Id) -> Result<Shape> {
        let c = self.curve(id)?;
        let (a, b) = (self.point(c.start)?, self.point(c.end)?);
        Ok(match &c.kind {
            CurveKind::Line => {
                if !(dist(a, b) > 0.0) {
                    return degenerate(format!("line {id} has zero length"));
                }
                Shape::Line(a, b)
            }
            CurveKind::Arc {
                center,
                normal,
                sweep,
            } => {
                let Some(n) = unit(*normal) else {
                    return degenerate(format!("arc {id} has no plane"));
                };
                let x = sub(a, *center);
                let x = sub(x, scale(n, dot(x, n)));
                if !(norm(x) > 0.0) {
                    return degenerate(format!("arc {id} has zero radius"));
                }
                if !(*sweep > 0.0 && *sweep <= TAU + 1e-9) {
                    return invalid(format!("arc {id} has an unusable angle"));
                }
                Shape::Arc {
                    center: *center,
                    x,
                    y: cross(n, x),
                    sweep: sweep.min(TAU),
                }
            }
            CurveKind::Spline(n) => {
                n.check()?;
                Shape::Spline(n.clone())
            }
        })
    }

    pub fn curve_length(&self, id: Id) -> Result<f64> {
        Ok(self.shape(id)?.length())
    }
}
