//! Residual strength of a cracked part: fracture, net-section yield and R-curve
//! instability.

use crate::numeric::bisect;
use crate::sif::Geometry;
use crate::{check, non_negative, positive, unsolvable, Result};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Fraction of the gross section left as ligament at crack length `a`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NetSection {
    /// `1 - 2a/W`.
    CentreCrack { width: f64 },
    /// `1 - a/W` (bending from the eccentricity is ignored).
    SingleEdge { width: f64 },
    /// `1 - 2a/W`.
    DoubleEdge { width: f64 },
    /// `1 - (d + n a)/W` for `n` cracks at a hole of diameter `d`.
    Hole {
        width: f64,
        diameter: f64,
        cracks: u32,
    },
}

impl NetSection {
    pub fn fraction(&self, a: f64) -> Result<f64> {
        non_negative("crack length", a)?;
        let (width, removed) = match *self {
            NetSection::CentreCrack { width } | NetSection::DoubleEdge { width } => {
                (width, 2.0 * a)
            }
            NetSection::SingleEdge { width } => (width, a),
            NetSection::Hole {
                width,
                diameter,
                cracks,
            } => {
                non_negative("hole diameter", diameter)?;
                (width, diameter + f64::from(cracks) * a)
            }
        };
        positive("width", width)?;
        Ok((1.0 - removed / width).max(0.0))
    }
}

/// Strength at one crack length, as remote (gross) stress.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Residual {
    pub crack_length: f64,
    pub beta: f64,
    /// `Kc / (beta sqrt(pi a))`.
    pub fracture_stress: f64,
    /// `yield * net fraction`; `None` without a net-section model.
    pub yield_stress: Option<f64>,
    pub strength: f64,
    pub yield_governs: bool,
}

/// Lower of the fracture (`K = Kc`) and net-section yield stresses.
pub fn residual_strength(
    geometry: &Geometry,
    a: f64,
    toughness: f64,
    net: Option<(&NetSection, f64)>,
) -> Result<Residual> {
    positive("crack length", a)?;
    positive("toughness", toughness)?;
    let beta = geometry.beta(a)?;
    let fracture = toughness / (beta * (PI * a).sqrt());
    let yield_stress = match net {
        Some((section, yield_strength)) => {
            positive("yield strength", yield_strength)?;
            Some(yield_strength * section.fraction(a)?)
        }
        None => None,
    };
    let governs = yield_stress.is_some_and(|y| y < fracture);
    Ok(Residual {
        crack_length: a,
        beta,
        fracture_stress: fracture,
        yield_stress,
        strength: yield_stress.map_or(fracture, |y| y.min(fracture)),
        yield_governs: governs,
    })
}

/// Smallest crack length in `[low, high]` at which the residual strength falls
/// to `stress`, or `None` when the part carries `stress` over the whole range.
/// The range is scanned at 2000 points and the crossing refined by bisection.
pub fn critical_length(
    geometry: &Geometry,
    stress: f64,
    toughness: f64,
    net: Option<(&NetSection, f64)>,
    low: f64,
    high: f64,
) -> Result<Option<f64>> {
    positive("stress", stress)?;
    positive("lower crack length", low)?;
    check(
        "upper crack length",
        high,
        high > low,
        "above the lower one",
    )?;
    let excess = |a: f64| Ok(stress - residual_strength(geometry, a, toughness, net)?.strength);
    if excess(low)? >= 0.0 {
        return Ok(Some(low));
    }
    const SCAN: u32 = 2000;
    let mut previous = low;
    for i in 1..=SCAN {
        let a = if i == SCAN {
            high
        } else {
            low + (high - low) * f64::from(i) / f64::from(SCAN)
        };
        if excess(a)? >= 0.0 {
            return Ok(Some(bisect(previous, a, excess)?));
        }
        previous = a;
    }
    Ok(None)
}

/// R-curve instability point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Instability {
    /// Largest remote stress for which stable equilibrium `K = K_R` exists.
    pub stress: f64,
    pub extension: f64,
    pub resistance: f64,
    /// True when the maximum is at the end of the table, so the stress is only
    /// a lower bound on the instability stress.
    pub at_table_end: bool,
}

/// Instability of a crack of initial length `a0` against a user R-curve
/// `[extension, K_R]`: the maximum over extension of
/// `K_R(da) / (beta sqrt(pi (a0 + da)))`, which is the tangency condition.
/// The curve is linear between points and searched at 1000 points per segment.
pub fn r_curve_instability(
    geometry: &Geometry,
    a0: f64,
    r_curve: &[[f64; 2]],
) -> Result<Instability> {
    positive("initial crack length", a0)?;
    if r_curve.len() < 2 {
        return Err(unsolvable("an R-curve needs at least two points"));
    }
    for p in r_curve {
        non_negative("R-curve extension", p[0])?;
        non_negative("R-curve resistance", p[1])?;
    }
    if r_curve.windows(2).any(|w| w[1][0] <= w[0][0]) {
        return Err(unsolvable("R-curve extensions must increase"));
    }
    let end = r_curve[r_curve.len() - 1][0];
    let mut best = Instability {
        stress: 0.0,
        extension: 0.0,
        resistance: 0.0,
        at_table_end: false,
    };
    for w in r_curve.windows(2) {
        for i in 0..=1000 {
            let t = f64::from(i) / 1000.0;
            let da = w[0][0] + t * (w[1][0] - w[0][0]);
            let kr = w[0][1] + t * (w[1][1] - w[0][1]);
            let a = a0 + da;
            let stress = kr / (geometry.beta(a)? * (PI * a).sqrt());
            if stress > best.stress {
                best = Instability {
                    stress,
                    extension: da,
                    resistance: kr,
                    at_table_end: da >= end,
                };
            }
        }
    }
    Ok(best)
}
