//! Static strength: stress invariants, margins of safety and stress-ratio
//! interaction.

use crate::numeric::bisect;
use crate::{finite, non_negative, positive, MetallicError};
use serde::{Deserialize, Serialize};

/// Stress components at a point. For plane stress leave `zz`, `yz`, `zx` zero.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct StressState {
    pub xx: f64,
    pub yy: f64,
    pub zz: f64,
    pub xy: f64,
    pub yz: f64,
    pub zx: f64,
}

impl StressState {
    pub fn plane(xx: f64, yy: f64, xy: f64) -> Self {
        StressState {
            xx,
            yy,
            xy,
            ..Default::default()
        }
    }
}

/// Principal stresses and equivalent stresses.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Invariants {
    /// Principal stresses, largest first.
    pub principal: [f64; 3],
    /// `sqrt(((s1-s2)^2 + (s2-s3)^2 + (s3-s1)^2) / 2)`.
    pub von_mises: f64,
    /// `s1 - s3`.
    pub tresca: f64,
}

/// Principal values by cyclic Jacobi rotation of the 3x3 stress tensor, then
/// the von Mises and Tresca stresses.
pub fn invariants(s: &StressState) -> Result<Invariants, MetallicError> {
    for (name, v) in [
        ("sxx", s.xx),
        ("syy", s.yy),
        ("szz", s.zz),
        ("sxy", s.xy),
        ("syz", s.yz),
        ("szx", s.zx),
    ] {
        finite(name, v)?;
    }
    let mut a = [[s.xx, s.xy, s.zx], [s.xy, s.yy, s.yz], [s.zx, s.yz, s.zz]];
    for _ in 0..50 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + theta.hypot(1.0));
            let c = 1.0 / t.hypot(1.0);
            let sn = t * c;
            for row in a.iter_mut() {
                let (kp, kq) = (row[p], row[q]);
                row[p] = c * kp - sn * kq;
                row[q] = sn * kp + c * kq;
            }
            let (rp, rq) = (a[p], a[q]);
            for k in 0..3 {
                a[p][k] = c * rp[k] - sn * rq[k];
                a[q][k] = sn * rp[k] + c * rq[k];
            }
        }
    }
    let mut p = [a[0][0], a[1][1], a[2][2]];
    p.sort_by(|x, y| y.total_cmp(x));
    let [s1, s2, s3] = p;
    Ok(Invariants {
        principal: p,
        von_mises: (0.5 * ((s1 - s2).powi(2) + (s2 - s3).powi(2) + (s3 - s1).powi(2))).sqrt(),
        tresca: s1 - s3,
    })
}

/// Equivalent stress compared with the allowables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Criterion {
    #[default]
    VonMises,
    Tresca,
    /// Largest principal stress (tension only).
    MaxPrincipal,
    /// Largest magnitude of the principal stresses.
    MaxAbsPrincipal,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Allowables {
    pub yield_strength: f64,
    pub ultimate_strength: f64,
}

/// Factors multiplying the applied stress.
///
/// Default: all 1.0, so nothing is factored unless asked. Common aircraft
/// values are 1.0 on yield and 1.5 on ultimate (limit loads applied), a 1.15
/// fitting factor and a casting factor set by the casting class.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrengthFactors {
    pub yield_factor: f64,
    pub ultimate_factor: f64,
    pub fitting: f64,
    pub casting: f64,
}

impl Default for StrengthFactors {
    fn default() -> Self {
        StrengthFactors {
            yield_factor: 1.0,
            ultimate_factor: 1.0,
            fitting: 1.0,
            casting: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StaticCheck {
    pub invariants: Invariants,
    /// The equivalent stress of the chosen criterion, unfactored.
    pub stress: f64,
    pub factored_yield_stress: f64,
    pub factored_ultimate_stress: f64,
    /// `allowable / factored - 1`; `None` when the stress is not positive.
    pub yield_margin: Option<f64>,
    pub ultimate_margin: Option<f64>,
}

/// `MS = F / (factor * fitting * casting * stress) - 1` for yield and ultimate.
pub fn check_static(
    state: &StressState,
    allow: &Allowables,
    factors: &StrengthFactors,
    criterion: Criterion,
) -> Result<StaticCheck, MetallicError> {
    positive("yield strength", allow.yield_strength)?;
    positive("ultimate strength", allow.ultimate_strength)?;
    positive("yield factor", factors.yield_factor)?;
    positive("ultimate factor", factors.ultimate_factor)?;
    positive("fitting factor", factors.fitting)?;
    positive("casting factor", factors.casting)?;
    let inv = invariants(state)?;
    let stress = match criterion {
        Criterion::VonMises => inv.von_mises,
        Criterion::Tresca => inv.tresca,
        Criterion::MaxPrincipal => inv.principal[0].max(0.0),
        Criterion::MaxAbsPrincipal => inv.principal[0].abs().max(inv.principal[2].abs()),
    };
    let common = factors.fitting * factors.casting * stress;
    let fy = factors.yield_factor * common;
    let fu = factors.ultimate_factor * common;
    let margin = |allowable: f64, s: f64| (s > 0.0).then(|| allowable / s - 1.0);
    Ok(StaticCheck {
        invariants: inv,
        stress,
        factored_yield_stress: fy,
        factored_ultimate_stress: fu,
        yield_margin: margin(allow.yield_strength, fy),
        ultimate_margin: margin(allow.ultimate_strength, fu),
    })
}

/// One term `R^e` of an interaction equation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Term {
    /// Stress or load ratio `R` (applied over allowable), not negative.
    pub ratio: f64,
    /// Exponent `e`, greater than zero.
    pub exponent: f64,
}

impl Term {
    pub fn new(ratio: f64, exponent: f64) -> Self {
        Term { ratio, exponent }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Interaction {
    /// `sum(R_i^e_i)` at the applied load.
    pub value: f64,
    /// Proportional-load multiplier `s` with `sum((s R_i)^e_i) = 1`; `None`
    /// when every ratio is zero.
    pub strength_ratio: Option<f64>,
    /// `s - 1`.
    pub margin: Option<f64>,
}

/// Evaluates `sum(R_i^e_i) <= 1` and finds the strength ratio by bisection.
pub fn interaction(terms: &[Term]) -> Result<Interaction, MetallicError> {
    for t in terms {
        non_negative("stress ratio", t.ratio)?;
        positive("interaction exponent", t.exponent)?;
    }
    let sum = |s: f64| -> f64 { terms.iter().map(|t| (s * t.ratio).powf(t.exponent)).sum() };
    let max = terms.iter().map(|t| t.ratio).fold(0.0, f64::max);
    // At s = 1/max one term alone is 1, so the root is not above it.
    let sr = (max > 0.0).then(|| bisect(0.0, 1.0 / max, |s| sum(s) > 1.0));
    Ok(Interaction {
        value: sum(1.0),
        strength_ratio: sr,
        margin: sr.map(|s| s - 1.0),
    })
}

/// `Ra + Rb <= 1` (linear; Bruhn ch. C4).
pub fn axial_bending(ra: f64, rb: f64) -> Result<Interaction, MetallicError> {
    interaction(&[Term::new(ra, 1.0), Term::new(rb, 1.0)])
}

/// `Rb^2 + Rs^2 <= 1` (Bruhn ch. C4).
pub fn bending_shear(rb: f64, rs: f64) -> Result<Interaction, MetallicError> {
    interaction(&[Term::new(rb, 2.0), Term::new(rs, 2.0)])
}

/// `Rt^2 + Rs^2 <= 1`. For fasteners use `sf-joints`, whose exponents differ.
pub fn tension_shear(rt: f64, rs: f64) -> Result<Interaction, MetallicError> {
    interaction(&[Term::new(rt, 2.0), Term::new(rs, 2.0)])
}
