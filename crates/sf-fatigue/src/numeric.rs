//! Small numerical helpers written for this crate.

use crate::{unsolvable, Result};

/// Root of `f` in `[lo, hi]` by bisection. `f(lo)` and `f(hi)` must not have
/// the same sign. Runs until the interval cannot be halved any further.
pub fn bisect(mut lo: f64, mut hi: f64, f: impl Fn(f64) -> Result<f64>) -> Result<f64> {
    let (flo, fhi) = (f(lo)?, f(hi)?);
    if flo == 0.0 {
        return Ok(lo);
    }
    if fhi == 0.0 {
        return Ok(hi);
    }
    if flo.is_nan() || fhi.is_nan() || (flo > 0.0) == (fhi > 0.0) {
        return Err(unsolvable(format!(
            "no sign change between {lo} and {hi} (values {flo}, {fhi})"
        )));
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        let fm = f(mid)?;
        if fm == 0.0 {
            return Ok(mid);
        }
        if (fm > 0.0) == (flo > 0.0) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// Adaptive Simpson quadrature of `f` over `[a, b]` with relative tolerance
/// `tol`. The interval is first split into 32 panels so that a narrow feature
/// is not missed by the first estimate.
pub fn integrate(a: f64, b: f64, tol: f64, f: impl Fn(f64) -> Result<f64>) -> Result<f64> {
    const PANELS: u32 = 32;
    let h = (b - a) / f64::from(PANELS);
    let mut panels = Vec::new();
    let mut estimate = 0.0;
    for i in 0..PANELS {
        let x0 = a + h * f64::from(i);
        let x1 = if i + 1 == PANELS { b } else { x0 + h };
        let (f0, fm, f1) = (f(x0)?, f(0.5 * (x0 + x1))?, f(x1)?);
        let s = (x1 - x0) / 6.0 * (f0 + 4.0 * fm + f1);
        estimate += s.abs();
        panels.push((x0, x1, f0, fm, f1, s));
    }
    let eps = tol * estimate / f64::from(PANELS);
    let mut total = 0.0;
    for p in panels {
        total += refine(&f, p, eps, 40)?;
    }
    Ok(total)
}

type Panel = (f64, f64, f64, f64, f64, f64);

fn refine(f: &impl Fn(f64) -> Result<f64>, p: Panel, eps: f64, depth: u32) -> Result<f64> {
    let (a, b, fa, fm, fb, whole) = p;
    let m = 0.5 * (a + b);
    let (fl, fr) = (f(0.5 * (a + m))?, f(0.5 * (m + b))?);
    let left = (m - a) / 6.0 * (fa + 4.0 * fl + fm);
    let right = (b - m) / 6.0 * (fm + 4.0 * fr + fb);
    let delta = left + right - whole;
    if depth == 0 || delta.abs() <= 15.0 * eps {
        Ok(left + right + delta / 15.0)
    } else {
        Ok(refine(f, (a, m, fa, fl, fm, left), 0.5 * eps, depth - 1)?
            + refine(f, (m, b, fm, fr, fb, right), 0.5 * eps, depth - 1)?)
    }
}
