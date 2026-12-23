//! Rational B-spline curves: evaluation, knot insertion and interpolation
//! through points.

use crate::vec::*;
use crate::{degenerate, invalid, Result, V3};
use serde::{Deserialize, Serialize};

/// A clamped rational B-spline curve. `knots.len() == points.len() + degree + 1`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Nurbs {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub points: Vec<V3>,
    /// Empty means all 1.
    #[serde(default)]
    pub weights: Vec<f64>,
}

/// Index of the knot span holding `t`.
pub(crate) fn span(knots: &[f64], degree: usize, n: usize, t: f64) -> usize {
    if t >= knots[n] {
        return n - 1;
    }
    let (mut lo, mut hi) = (degree, n);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if t < knots[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo
}

/// The `degree + 1` basis functions that are non-zero at `t`.
pub(crate) fn basis(knots: &[f64], degree: usize, span: usize, t: f64) -> Vec<f64> {
    let mut n = vec![0.0; degree + 1];
    let (mut left, mut right) = (vec![0.0; degree + 1], vec![0.0; degree + 1]);
    n[0] = 1.0;
    for j in 1..=degree {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let d = right[r + 1] + left[j - r];
            let temp = if d != 0.0 { n[r] / d } else { 0.0 };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

impl Nurbs {
    pub fn check(&self) -> Result<()> {
        let n = self.points.len();
        if self.degree == 0 || self.degree > 9 || n <= self.degree {
            return invalid("a spline needs more control points than its degree");
        }
        if self.knots.len() != n + self.degree + 1 {
            return invalid("the spline has the wrong number of knots");
        }
        if self.knots.windows(2).any(|w| w[1] < w[0]) || !(self.domain().1 > self.domain().0) {
            return invalid("the spline knots do not increase");
        }
        if !(self.weights.is_empty() || self.weights.len() == n)
            || self.weights.iter().any(|w| !(*w > 0.0))
            || !self.points.iter().all(|p| finite(*p))
        {
            return invalid("the spline has unusable weights or control points");
        }
        Ok(())
    }

    pub fn domain(&self) -> (f64, f64) {
        (
            self.knots[self.degree],
            self.knots[self.knots.len() - 1 - self.degree],
        )
    }

    fn weight(&self, i: usize) -> f64 {
        self.weights.get(i).copied().unwrap_or(1.0)
    }

    /// The point at `s` in 0..1 over the knot domain.
    pub fn point(&self, s: f64) -> V3 {
        let (a, b) = self.domain();
        let t = a + (b - a) * s.clamp(0.0, 1.0);
        let n = self.points.len();
        let k = span(&self.knots, self.degree, n, t);
        let f = basis(&self.knots, self.degree, k, t);
        let (mut p, mut w) = ([0.0; 3], 0.0);
        for (j, v) in f.iter().enumerate() {
            let i = k - self.degree + j;
            let wi = v * self.weight(i);
            p = add(p, scale(self.points[i], wi));
            w += wi;
        }
        scale(p, 1.0 / w)
    }

    /// Inserts the knot `t` once (Boehm's algorithm).
    fn insert(&mut self, t: f64) {
        let p = self.degree;
        let n = self.points.len();
        let k = span(&self.knots, p, n, t);
        let homogeneous = |i: usize| {
            let w = self.weight(i);
            (scale(self.points[i], w), w)
        };
        let mut points = Vec::with_capacity(n + 1);
        let mut weights = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let (q, w) = if i + p <= k {
                homogeneous(i)
            } else if i > k {
                homogeneous(i - 1)
            } else {
                let d = self.knots[i + p] - self.knots[i];
                let a = if d != 0.0 {
                    (t - self.knots[i]) / d
                } else {
                    0.0
                };
                let (q0, w0) = homogeneous(i - 1);
                let (q1, w1) = homogeneous(i);
                (lerp(q0, q1, a), w0 + (w1 - w0) * a)
            };
            points.push(scale(q, 1.0 / w));
            weights.push(w);
        }
        if self.weights.is_empty() {
            weights.clear();
        }
        self.points = points;
        self.weights = weights;
        self.knots.insert(k + 1, t);
    }

    /// The two parts of the curve either side of `s` in (0, 1), unchanged in shape.
    pub fn split(&self, s: f64) -> Result<(Nurbs, Nurbs)> {
        self.check()?;
        let (a, b) = self.domain();
        let t = a + (b - a) * s;
        if !(t > a && t < b) {
            return invalid("the split point is at an end of the curve");
        }
        let mut c = self.clone();
        let p = c.degree;
        while c.knots.iter().filter(|&&k| k == t).count() < p {
            c.insert(t);
        }
        // The first knot equal to t; the control point before it lies on the curve.
        let first = c.knots.iter().position(|&k| k == t).unwrap_or(p);
        let cut = first - 1;
        let mut left_knots = c.knots[..first + p].to_vec();
        left_knots.push(t);
        let mut right_knots = vec![t];
        right_knots.extend_from_slice(&c.knots[first..]);
        let part = |from: usize, to: usize, knots: Vec<f64>| Nurbs {
            degree: p,
            knots,
            points: c.points[from..to].to_vec(),
            weights: if c.weights.is_empty() {
                Vec::new()
            } else {
                c.weights[from..to].to_vec()
            },
        };
        Ok((
            part(0, cut + 1, left_knots),
            part(cut, c.points.len(), right_knots),
        ))
    }

    /// A curve of the highest degree up to 3 that passes through `through`,
    /// parameterised by chord length.
    pub fn interpolate(through: &[V3]) -> Result<Nurbs> {
        let n = through.len();
        if n < 2 {
            return invalid("a spline needs at least two points");
        }
        if through.windows(2).any(|w| !(dist(w[0], w[1]) > 0.0)) {
            return degenerate("two consecutive spline points coincide");
        }
        if n > 2000 {
            return invalid("a spline may pass through at most 2000 points");
        }
        let degree = 3.min(n - 1);
        let mut at = vec![0.0];
        for w in through.windows(2) {
            at.push(at[at.len() - 1] + dist(w[0], w[1]));
        }
        let total = at[n - 1];
        at.iter_mut().for_each(|v| *v /= total);
        at[n - 1] = 1.0;
        let mut knots = vec![0.0; degree + 1];
        for j in 1..n - degree {
            knots.push(at[j..j + degree].iter().sum::<f64>() / degree as f64);
        }
        knots.extend(std::iter::repeat_n(1.0, degree + 1));
        // The collocation matrix is banded and totally positive: elimination
        // without pivoting is stable.
        let mut m = vec![vec![0.0; n]; n];
        let mut rhs = through.to_vec();
        for (i, row) in m.iter_mut().enumerate() {
            let k = span(&knots, degree, n, at[i]);
            for (j, v) in basis(&knots, degree, k, at[i]).into_iter().enumerate() {
                row[k - degree + j] = v;
            }
        }
        for c in 0..n {
            let pivot = m[c][c];
            if pivot.abs() < 1e-14 {
                return degenerate("the spline points are too unevenly spaced to fit");
            }
            for r in c + 1..(c + degree + 1).min(n) {
                let f = m[r][c] / pivot;
                if f != 0.0 {
                    for j in c..(c + degree + 1).min(n) {
                        m[r][j] -= f * m[c][j];
                    }
                    rhs[r] = sub(rhs[r], scale(rhs[c], f));
                }
            }
        }
        for c in (0..n).rev() {
            let mut v = rhs[c];
            for j in c + 1..(c + degree + 1).min(n) {
                v = sub(v, scale(rhs[j], m[c][j]));
            }
            rhs[c] = scale(v, 1.0 / m[c][c]);
        }
        let out = Nurbs {
            degree,
            knots,
            points: rhs,
            weights: Vec::new(),
        };
        out.check()?;
        Ok(out)
    }
}
