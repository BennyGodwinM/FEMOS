//! Adhesive bonded lap joints: Volkersen shear lag, Goland-Reissner single lap,
//! Hart-Smith double lap with an elastic-plastic adhesive, and margins.
//!
//! All loads are per unit width. The coordinate `x` runs along the overlap with
//! `x = 0` at its middle.

use crate::{finite, margin, non_negative, poisson, positive, strength_ratio, Factors, JointError};
use serde::{Deserialize, Serialize};
use std::f64::consts::SQRT_2;

/// An adherend: modulus along the load and thickness.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Adherend {
    pub e: f64,
    pub t: f64,
}

/// Lap configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LapKind {
    /// Two adherends, one bond line; bending is ignored by Volkersen.
    Single,
    /// `adherend1` is each of the two outer plates and `adherend2` the whole
    /// inner plate; two bond lines share the load.
    Double,
}

/// Thermal mismatch of the adherends, elastic analysis only.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Thermal {
    /// Expansion coefficient of adherend 1.
    pub alpha1: f64,
    /// Expansion coefficient of adherend 2.
    pub alpha2: f64,
    /// Temperature change from the stress-free (cure) state.
    pub delta_t: f64,
}

/// Input of the Volkersen analysis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VolkersenInput {
    pub kind: LapKind,
    /// Loaded at `x = -L/2`.
    pub adherend1: Adherend,
    /// Loaded at `x = +L/2`.
    pub adherend2: Adherend,
    pub shear_modulus: f64,
    pub adhesive_thickness: f64,
    pub overlap: f64,
    /// Total joint load per unit width.
    pub load: f64,
    pub thermal: Option<Thermal>,
}

/// Volkersen solution. Shear is per bond line.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Volkersen {
    /// `ω = sqrt(Ga/ta (1/C1 + 1/C2))`.
    pub omega: f64,
    /// Axial rigidities `C = E t` seen by one bond line.
    pub c1: f64,
    pub c2: f64,
    /// Load carried by one bond line.
    pub bond_load: f64,
    pub half_overlap: f64,
    /// Coefficients of the normalised even and odd solutions.
    pub even: f64,
    pub odd: f64,
    pub average: f64,
    pub tau_start: f64,
    pub tau_end: f64,
    /// Shear of largest magnitude and where it is (`±L/2`).
    pub peak: f64,
    pub peak_x: f64,
    /// `peak / average`; `None` when the average is zero.
    pub concentration: Option<f64>,
    /// Net stresses of adherend 1 and 2 where each carries the whole load.
    pub adherend_stress: [f64; 2],
}

/// `cosh(ωx)/sinh(ωh)` and `sinh(ωx)/cosh(ωh)`, stable for large `ωh`.
fn hyperbolic(omega: f64, x: f64, h: f64) -> (f64, f64) {
    let a = (omega * (x - h)).exp();
    let b = (-omega * (x + h)).exp();
    let e = (-2.0 * omega * h).exp_m1();
    ((a + b) / -e, (a - b) / (2.0 + e))
}

impl Volkersen {
    /// Adhesive shear stress at `x` (−L/2..L/2).
    pub fn tau(&self, x: f64) -> f64 {
        let (even, odd) = hyperbolic(self.omega, x, self.half_overlap);
        self.even * even + self.odd * odd
    }
}

/// Volkersen (1938) shear lag: adherends stretch, adhesive shears.
///
/// `τ'' = ω² τ`, `τ'(-L/2) = Ga/ta (-q/C1 + Δε)`, `τ'(L/2) = Ga/ta (q/C2 + Δε)`,
/// `Δε = (α2 - α1) ΔT`, with `q` the load per bond line. Without the thermal
/// term `τ = (ω q/2) cosh ωx / sinh(ωL/2)
/// + (ω q/2) (C1-C2)/(C1+C2) sinh ωx / cosh(ωL/2)`.
pub fn volkersen(i: &VolkersenInput) -> Result<Volkersen, JointError> {
    positive("adherend 1 modulus", i.adherend1.e)?;
    positive("adherend 1 thickness", i.adherend1.t)?;
    positive("adherend 2 modulus", i.adherend2.e)?;
    positive("adherend 2 thickness", i.adherend2.t)?;
    positive("adhesive shear modulus", i.shear_modulus)?;
    positive("adhesive thickness", i.adhesive_thickness)?;
    positive("overlap length", i.overlap)?;
    non_negative("load per unit width", i.load)?;
    let mismatch = match i.thermal {
        Some(th) => {
            finite("alpha 1", th.alpha1)?;
            finite("alpha 2", th.alpha2)?;
            finite("temperature change", th.delta_t)?;
            (th.alpha2 - th.alpha1) * th.delta_t
        }
        None => 0.0,
    };
    let c1 = i.adherend1.e * i.adherend1.t;
    let (c2, q) = match i.kind {
        LapKind::Single => (i.adherend2.e * i.adherend2.t, i.load),
        LapKind::Double => (0.5 * i.adherend2.e * i.adherend2.t, 0.5 * i.load),
    };
    let stiffness = i.shear_modulus / i.adhesive_thickness;
    let omega = (stiffness * (1.0 / c1 + 1.0 / c2)).sqrt();
    let h = 0.5 * i.overlap;
    let mut r = Volkersen {
        omega,
        c1,
        c2,
        bond_load: q,
        half_overlap: h,
        even: 0.5 * omega * q,
        odd: stiffness / omega * (0.5 * q * (1.0 / c2 - 1.0 / c1) + mismatch),
        average: q / i.overlap,
        tau_start: 0.0,
        tau_end: 0.0,
        peak: 0.0,
        peak_x: h,
        concentration: None,
        adherend_stress: [
            i.load
                / (match i.kind {
                    LapKind::Single => 1.0,
                    LapKind::Double => 2.0,
                } * i.adherend1.t),
            i.load / i.adherend2.t,
        ],
    };
    r.tau_start = r.tau(-h);
    r.tau_end = r.tau(h);
    (r.peak, r.peak_x) = if r.tau_start.abs() > r.tau_end.abs() {
        (r.tau_start, -h)
    } else {
        (r.tau_end, h)
    };
    r.concentration = (r.average > 0.0).then(|| r.peak.abs() / r.average);
    Ok(r)
}

/// Input of the Goland-Reissner single lap analysis (identical adherends).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GolandReissnerInput {
    pub adherend: Adherend,
    /// Adherend Poisson ratio.
    pub poisson: f64,
    pub shear_modulus: f64,
    /// Adhesive through-thickness (peel) modulus.
    pub peel_modulus: f64,
    pub adhesive_thickness: f64,
    /// Overlap length `2c`.
    pub overlap: f64,
    /// Load per unit width.
    pub load: f64,
}

/// Goland-Reissner solution.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GolandReissner {
    pub half_overlap: f64,
    pub thickness: f64,
    pub load: f64,
    /// Bending moment factor `k`.
    pub k: f64,
    /// Transverse force factor `k'`.
    pub k_prime: f64,
    /// Argument `u2 c` of the moment factor.
    pub u2c: f64,
    /// Moment `k P t/2` at the overlap ends.
    pub edge_moment: f64,
    /// Transverse force `k' P t/c` at the overlap ends.
    pub edge_shear_force: f64,
    /// `β = sqrt(8 Ga t/(E ta))`.
    pub beta: f64,
    /// `γ = (6 Ea t/(E ta))^(1/4)` and `λ = γ c/t`.
    pub gamma: f64,
    pub lambda: f64,
    pub average_shear: f64,
    /// Peak shear and peel, both at `x = ±c`.
    pub peak_shear: f64,
    pub peak_peel: f64,
    /// Adherend net stress `P/t`, bending stress `3 k P/t` and their sum.
    pub net_stress: f64,
    pub bending_stress: f64,
    pub max_adherend_stress: f64,
}

impl GolandReissner {
    /// Adhesive shear stress at `x` (−c..c).
    pub fn shear(&self, x: f64) -> f64 {
        let (c, t) = (self.half_overlap, self.thickness);
        let w = self.beta / t;
        let (even, _) = hyperbolic(w, x, c);
        self.load / (8.0 * c) * (w * c * (1.0 + 3.0 * self.k) * even + 3.0 * (1.0 - self.k))
    }

    /// Adhesive peel stress at `x` (−c..c), tension positive.
    pub fn peel(&self, x: f64) -> f64 {
        let (c, t, l) = (self.half_overlap, self.thickness, self.lambda);
        let y = l * x / c;
        // Hyperbolic functions scaled by exp(-λ) so that large λ cannot overflow.
        let ch = |v: f64| 0.5 * ((v - l).exp() + (-v - l).exp());
        let sh = |v: f64| 0.5 * ((v - l).exp() - (-v - l).exp());
        let (s, co) = l.sin_cos();
        let r1 = ch(l) * s + sh(l) * co;
        let r2 = sh(l) * co - ch(l) * s;
        let r3 = 0.25 * (-(-4.0 * l).exp_m1()) + 0.5 * (2.0 * l).sin() * (-2.0 * l).exp();
        let m = 0.5 * l * l * self.k;
        let a = m * r2 + l * self.k_prime * ch(l) * co;
        let b = m * r1 + l * self.k_prime * sh(l) * s;
        self.load * t / (c * c * r3) * (a * ch(y) * y.cos() + b * sh(y) * y.sin())
    }
}

/// Goland and Reissner (1944) single lap with a thin, flexible adhesive.
///
/// `k = 1/(1 + 2√2 tanh u2c)`, `u2c = (c/t) sqrt(3(1-ν²)/2 · P/(E t))`,
/// `k' = (k c/t) sqrt(3(1-ν²) P/(E t))`; the shear and peel distributions are
/// given in `docs/theory/joints.md` and by [`GolandReissner::shear`] and
/// [`GolandReissner::peel`].
pub fn goland_reissner(i: &GolandReissnerInput) -> Result<GolandReissner, JointError> {
    let (e, t) = (i.adherend.e, i.adherend.t);
    positive("adherend modulus", e)?;
    positive("adherend thickness", t)?;
    poisson("adherend Poisson ratio", i.poisson)?;
    positive("adhesive shear modulus", i.shear_modulus)?;
    positive("adhesive peel modulus", i.peel_modulus)?;
    positive("adhesive thickness", i.adhesive_thickness)?;
    positive("overlap length", i.overlap)?;
    non_negative("load per unit width", i.load)?;
    let c = 0.5 * i.overlap;
    let p = i.load;
    let plane = 1.0 - i.poisson * i.poisson;
    let u2c = c / t * (1.5 * plane * p / (e * t)).sqrt();
    let k = 1.0 / (1.0 + 2.0 * SQRT_2 * u2c.tanh());
    let k_prime = k * c / t * (3.0 * plane * p / (e * t)).sqrt();
    let beta = (8.0 * i.shear_modulus * t / (e * i.adhesive_thickness)).sqrt();
    let gamma = (6.0 * i.peel_modulus * t / (e * i.adhesive_thickness)).powf(0.25);
    let mut r = GolandReissner {
        half_overlap: c,
        thickness: t,
        load: p,
        k,
        k_prime,
        u2c,
        edge_moment: 0.5 * k * p * t,
        edge_shear_force: k_prime * p * t / c,
        beta,
        gamma,
        lambda: gamma * c / t,
        average_shear: p / i.overlap,
        peak_shear: 0.0,
        peak_peel: 0.0,
        net_stress: p / t,
        bending_stress: 3.0 * k * p / t,
        max_adherend_stress: (1.0 + 3.0 * k) * p / t,
    };
    r.peak_shear = r.shear(c);
    r.peak_peel = r.peel(c);
    Ok(r)
}

/// Input of the Hart-Smith double lap analysis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HartSmithInput {
    /// Each of the two outer plates.
    pub outer: Adherend,
    /// The whole inner plate.
    pub inner: Adherend,
    pub shear_modulus: f64,
    pub adhesive_thickness: f64,
    /// Adhesive plateau (yield) shear stress.
    pub shear_strength: f64,
    /// Plastic shear strain capacity beyond the elastic strain.
    pub plastic_strain: f64,
    pub overlap: f64,
}

/// Which part of the bond has yielded at failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum YieldState {
    /// Yield at the more highly strained end only (or none, if
    /// `plastic_strain` is zero).
    OneEnd,
    BothEnds,
    /// The whole overlap is at the plateau stress before the strain limit.
    FullOverlap,
}

/// Hart-Smith joint strength.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HartSmith {
    /// Total joint strength per unit width.
    pub strength: f64,
    pub elastic_strain: f64,
    pub plastic_strain: f64,
    pub omega: f64,
    pub state: YieldState,
    /// Plastic zone at the end where the softer side is loaded (inner or
    /// outer, whichever has the smaller `E t` per bond line).
    pub plastic_length_soft_end: f64,
    pub plastic_length_stiff_end: f64,
    pub elastic_length: f64,
    /// Strength of an elastic adhesive limited to the same stress.
    pub elastic_strength: f64,
    /// Strength of an infinitely long overlap:
    /// `2 sqrt(τp ta (γe/2+γp) 2 C_soft (1 + C_soft/C_stiff))`, `C = E t` per
    /// bond line (Hart-Smith, NASA CR-112235, eqs 22, 54, 55).
    pub long_overlap_strength: f64,
}

/// Root of an increasing function on `[lo, hi]` by bisection.
fn bisect(mut lo: f64, mut hi: f64, f: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if f(mid) > 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Hart-Smith (NASA CR-112235, 1973) double lap, adhesive elastic-perfectly
/// plastic: the load at which the adhesive strain first reaches `γe + γp`
/// (`γe = τp/G`).
///
/// Solves `ta γ'' = τ(γ) (1/C1 + 1/C2)` piecewise: parabolic in the plastic
/// zones, hyperbolic in the elastic zone, continuous in value and slope.
/// Thermal mismatch is not included.
pub fn hart_smith(i: &HartSmithInput) -> Result<HartSmith, JointError> {
    positive("outer modulus", i.outer.e)?;
    positive("outer thickness", i.outer.t)?;
    positive("inner modulus", i.inner.e)?;
    positive("inner thickness", i.inner.t)?;
    positive("adhesive shear modulus", i.shear_modulus)?;
    positive("adhesive thickness", i.adhesive_thickness)?;
    positive("adhesive shear strength", i.shear_strength)?;
    non_negative("adhesive plastic strain", i.plastic_strain)?;
    positive("overlap length", i.overlap)?;
    let co = i.outer.e * i.outer.t;
    let ci = 0.5 * i.inner.e * i.inner.t;
    let (soft, stiff) = (co.min(ci), co.max(ci));
    let rho = soft / stiff;
    let tau = i.shear_strength;
    let ge = tau / i.shear_modulus;
    let w = (i.shear_modulus / i.adhesive_thickness * (1.0 / soft + 1.0 / stiff)).sqrt();
    let l = i.overlap;
    let ratio = 1.0 + i.plastic_strain / ge;
    let extra = 2.0 * (ratio - 1.0);
    // Slope unit: load per bond line q = C δe ω (end slope in units of δe ω).
    let unit = i.adhesive_thickness * ge * w;

    // Scaled plastic lengths B = ωb (soft end), A = ωa, for elastic half-length h.
    let zones = |h: f64| {
        let t = (w * h).tanh();
        let b = (t * t + extra).sqrt() - t;
        let a = rho * (t + b) - t;
        (t, a, b)
    };
    let closure = |h: f64| {
        let (_, a, b) = zones(h);
        2.0 * h + (a + b) / w - l
    };
    // Single plastic zone of length b at the soft end.
    let one_end = |b: f64| {
        let e = w * (l - b);
        let sech = 1.0 / e.cosh();
        let q = unit * (e.tanh() + w * b) / (1.0 / soft + sech / stiff);
        let slope = e.tanh() - q * sech / (stiff * unit);
        (q, 1.0 + slope * w * b + 0.5 * (w * b).powi(2))
    };

    let (q, state, b, a) = if closure(0.0) >= 0.0 {
        let q = tau * l;
        let b = l / (1.0 + rho);
        (q, YieldState::FullOverlap, b, l - b)
    } else {
        let mut both = None;
        if closure(0.5 * l) >= 0.0 {
            let h = bisect(0.0, 0.5 * l, closure);
            let (t, a, b) = zones(h);
            if a >= 0.0 {
                both = Some((soft * unit * (t + b), YieldState::BothEnds, b / w, a / w));
            }
        }
        match both {
            Some(v) => v,
            None => {
                let b = if ratio > 1.0 {
                    bisect(0.0, l, |b| one_end(b).1 - ratio)
                } else {
                    0.0
                };
                (one_end(b).0, YieldState::OneEnd, b, 0.0)
            }
        }
    };
    let elastic = volkersen(&VolkersenInput {
        kind: LapKind::Double,
        adherend1: i.outer,
        adherend2: i.inner,
        shear_modulus: i.shear_modulus,
        adhesive_thickness: i.adhesive_thickness,
        overlap: l,
        load: 1.0,
        thermal: None,
    })?;
    let area = tau * i.adhesive_thickness * (0.5 * ge + i.plastic_strain);
    Ok(HartSmith {
        strength: 2.0 * q,
        elastic_strain: ge,
        plastic_strain: i.plastic_strain,
        omega: w,
        state,
        plastic_length_soft_end: b,
        plastic_length_stiff_end: a,
        elastic_length: (l - a - b).max(0.0),
        elastic_strength: tau / elastic.peak.abs(),
        long_overlap_strength: 2.0 * (2.0 * area * soft * (1.0 + rho)).sqrt(),
    })
}

/// Allowables for the bond line.
///
/// For composite adherends give the laminate interlaminar tension (ILT) and
/// shear (ILS) strengths as well: the adhesive stresses are then also checked
/// against them, since the surface ply often fails first.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BondAllowables {
    pub shear: f64,
    pub peel: f64,
    pub adherend_ils: Option<f64>,
    pub adherend_ilt: Option<f64>,
    /// Exponents of `(τ/S)^m + (σ/N)^n <= 1`; default in [`Self::new`] is 2, 2.
    pub shear_exponent: f64,
    pub peel_exponent: f64,
}

impl BondAllowables {
    /// Adhesive allowables with quadratic interaction and no laminate values.
    pub fn new(shear: f64, peel: f64) -> Self {
        BondAllowables {
            shear,
            peel,
            adherend_ils: None,
            adherend_ilt: None,
            shear_exponent: 2.0,
            peel_exponent: 2.0,
        }
    }
}

/// Margins of the bond line.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BondCheck {
    pub load_factor: f64,
    pub factored_shear: f64,
    /// Compressive peel is taken as zero.
    pub factored_peel: f64,
    pub shear_margin: Option<f64>,
    pub peel_margin: Option<f64>,
    pub ils_margin: Option<f64>,
    pub ilt_margin: Option<f64>,
    /// Margin of the adhesive shear/peel interaction.
    pub interaction_margin: Option<f64>,
}

/// Margins of peak adhesive shear and peel stresses, `allowable/(f σ) - 1`,
/// and of their interaction.
pub fn check_bond(
    peak_shear: f64,
    peak_peel: f64,
    allow: &BondAllowables,
    factors: Factors,
) -> Result<BondCheck, JointError> {
    finite("peak shear", peak_shear)?;
    finite("peak peel", peak_peel)?;
    positive("shear allowable", allow.shear)?;
    positive("peel allowable", allow.peel)?;
    if let Some(v) = allow.adherend_ils {
        positive("adherend ILS", v)?;
    }
    if let Some(v) = allow.adherend_ilt {
        positive("adherend ILT", v)?;
    }
    let f = factors.total()?;
    let s = f * peak_shear.abs();
    let n = f * peak_peel.max(0.0);
    let ratio = strength_ratio(
        s / allow.shear,
        n / allow.peel,
        allow.shear_exponent,
        allow.peel_exponent,
    )?;
    Ok(BondCheck {
        load_factor: f,
        factored_shear: s,
        factored_peel: n,
        shear_margin: margin(allow.shear, s),
        peel_margin: margin(allow.peel, n),
        ils_margin: allow.adherend_ils.and_then(|a| margin(a, s)),
        ilt_margin: allow.adherend_ilt.and_then(|a| margin(a, n)),
        interaction_margin: ratio.map(|r| r - 1.0),
    })
}

/// Adherend stress check.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AdherendCheck {
    pub net_stress: f64,
    pub bending_stress: f64,
    pub factored_stress: f64,
    pub margin: Option<f64>,
}

/// Checks `f (|σ_net| + |σ_bending|)` against the allowable. For a
/// Goland-Reissner single lap pass `net_stress` and `bending_stress` from the
/// result; for double laps the bending stress is zero.
pub fn check_adherend(
    net_stress: f64,
    bending_stress: f64,
    allowable: f64,
    factors: Factors,
) -> Result<AdherendCheck, JointError> {
    finite("net stress", net_stress)?;
    finite("bending stress", bending_stress)?;
    positive("adherend allowable", allowable)?;
    let total = factors.total()? * (net_stress.abs() + bending_stress.abs());
    Ok(AdherendCheck {
        net_stress,
        bending_stress,
        factored_stress: total,
        margin: margin(allowable, total),
    })
}
