//! Fastener strength check: resultant shear, tension and their interaction.

use crate::{finite, margin, positive, strength_ratio, Factors, JointError};
use serde::{Deserialize, Serialize};

/// Fastener allowables and interaction exponents.
///
/// The check is `Rs^m + Rt^n <= 1`. Default `m = n = 2`. Other common choices:
/// `m = 3, n = 2` (steel aircraft bolts, Bruhn / MIL-HDBK-5 practice),
/// `m = n = 1` (linear, conservative), and `m = 2.5, n = 1.5` or
/// `m = 1.2, n = 2` (NASA-STD-5020, shank or threads in the shear plane).
/// Confirm the choice against the governing design manual.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FastenerAllowables {
    /// Allowable shear load of the fastener (all its shear planes together).
    pub shear: f64,
    /// Allowable tension load.
    pub tension: f64,
    /// Optional pull-through allowable of the clamped sheet, checked against
    /// tension on its own.
    pub pull_through: Option<f64>,
    /// Exponent `m` on the shear ratio.
    pub shear_exponent: f64,
    /// Exponent `n` on the tension ratio.
    pub tension_exponent: f64,
}

impl FastenerAllowables {
    /// Allowables with the default exponents `m = n = 2`.
    pub fn new(shear: f64, tension: f64) -> Self {
        FastenerAllowables {
            shear,
            tension,
            pull_through: None,
            shear_exponent: 2.0,
            tension_exponent: 2.0,
        }
    }
}

/// Applied loads on one fastener.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct FastenerLoads {
    /// Shear components in the faying plane.
    pub shear: [f64; 2],
    /// Axial load, tension positive. Compression is taken as zero tension
    /// (it is reacted by the clamped plates).
    pub tension: f64,
}

/// Working and margins of a fastener check.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FastenerCheck {
    pub shear_resultant: f64,
    /// Tension used (compression removed).
    pub tension: f64,
    /// `safety * fitting`.
    pub load_factor: f64,
    pub factored_shear: f64,
    pub factored_tension: f64,
    /// `Rs` and `Rt`, factored load over allowable.
    pub shear_ratio: f64,
    pub tension_ratio: f64,
    /// `Rs^m + Rt^n`.
    pub interaction: f64,
    /// Multiplier on the factored loads that reaches the interaction curve;
    /// `None` when unloaded.
    pub strength_ratio: Option<f64>,
    /// `strength_ratio - 1`.
    pub margin: Option<f64>,
    pub shear_margin: Option<f64>,
    pub tension_margin: Option<f64>,
    pub pull_through_margin: Option<f64>,
}

/// Checks one fastener: `V = sqrt(Vx² + Vy²)`, `Rs = f V / Ps`,
/// `Rt = f T / Pt`, `Rs^m + Rt^n <= 1`, margin `= SR - 1` where
/// `(SR Rs)^m + (SR Rt)^n = 1` and `f` is the product of the load factors.
pub fn check_fastener(
    loads: &FastenerLoads,
    allow: &FastenerAllowables,
    factors: Factors,
) -> Result<FastenerCheck, JointError> {
    finite("shear x", loads.shear[0])?;
    finite("shear y", loads.shear[1])?;
    finite("tension", loads.tension)?;
    positive("shear allowable", allow.shear)?;
    positive("tension allowable", allow.tension)?;
    if let Some(p) = allow.pull_through {
        positive("pull-through allowable", p)?;
    }
    positive("shear exponent", allow.shear_exponent)?;
    positive("tension exponent", allow.tension_exponent)?;
    let f = factors.total()?;
    let v = loads.shear[0].hypot(loads.shear[1]);
    let t = loads.tension.max(0.0);
    let rs = f * v / allow.shear;
    let rt = f * t / allow.tension;
    let sr = strength_ratio(rs, rt, allow.shear_exponent, allow.tension_exponent)?;
    Ok(FastenerCheck {
        shear_resultant: v,
        tension: t,
        load_factor: f,
        factored_shear: f * v,
        factored_tension: f * t,
        shear_ratio: rs,
        tension_ratio: rt,
        interaction: rs.powf(allow.shear_exponent) + rt.powf(allow.tension_exponent),
        strength_ratio: sr,
        margin: sr.map(|s| s - 1.0),
        shear_margin: margin(allow.shear, f * v),
        tension_margin: margin(allow.tension, f * t),
        pull_through_margin: allow.pull_through.and_then(|p| margin(p, f * t)),
    })
}
