//! Lamina failure criteria with exact strength ratios.
//!
//! The stress is `sigma(R) = R sigma_load + sigma_residual`. The strength ratio
//! is the smallest `R >= 0` at which any mode of the criterion reaches 1. Each
//! mode is a polynomial of degree <= 2 in `R`, valid where its sign conditions
//! hold, so `R` is found by solving the quadratic.

use serde::{Deserialize, Serialize};

use crate::error::{invalid, require_finite, require_positive};
use crate::{LamError, Lamina, StrainAllowables, Strengths};

/// Which criterion.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Criterion {
    /// `max(sigma1/X, sigma2/Y, |tau|/S)`.
    MaxStress,
    /// The same on elastic strains.
    MaxStrain,
    /// `(s1/X)^2 - s1 s2/X^2 + (s2/Y)^2 + (t/S)^2`, X and Y by sign.
    TsaiHill,
    /// `F1 s1 + F2 s2 + F11 s1^2 + F22 s2^2 + F66 t^2 + 2 F12 s1 s2`.
    TsaiWu,
    /// Tsai-Wu form with `F12 = -1/(2 Xt Xc)`.
    Hoffman,
    /// Hashin 1980 plane stress, four modes.
    Hashin,
}

/// The part of the material that governs.
///
/// For Tsai-Hill, Tsai-Wu and Hoffman the criterion has no separate modes; the
/// label is the direction with the largest stress / strength ratio at failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FailureMode {
    /// Fibre (1) tension.
    FibreTension,
    /// Fibre (1) compression.
    FibreCompression,
    /// Matrix (2) tension.
    MatrixTension,
    /// Matrix (2) compression.
    MatrixCompression,
    /// In-plane shear.
    Shear,
}

/// Criterion choice and its adjustable parameters.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct FailureSettings {
    /// The criterion.
    pub criterion: Criterion,
    /// Tsai-Wu interaction term F12 (units 1/stress^2). `None` uses
    /// `f12_star * sqrt(F11 F22)`.
    pub f12: Option<f64>,
    /// Normalised Tsai-Wu interaction, default -0.5.
    pub f12_star: f64,
    /// Weight of `(tau/S)^2` in Hashin fibre tension, default 1 (Hashin 1980).
    pub hashin_alpha: f64,
    /// Factor on every strength and strain allowable, default 1.
    pub knockdown: f64,
    /// Factor of safety, default 1. `margin = strength_ratio / factor_of_safety - 1`.
    pub factor_of_safety: f64,
}

impl FailureSettings {
    /// Defaults for a criterion.
    pub fn new(criterion: Criterion) -> FailureSettings {
        FailureSettings {
            criterion,
            f12: None,
            f12_star: -0.5,
            hashin_alpha: 1.0,
            knockdown: 1.0,
            factor_of_safety: 1.0,
        }
    }

    fn validate(&self) -> Result<(), LamError> {
        require_positive(self.knockdown, "knockdown")?;
        require_positive(self.factor_of_safety, "factor of safety")?;
        require_finite(
            &[self.f12.unwrap_or(0.0), self.f12_star, self.hashin_alpha],
            "criterion parameter",
        )?;
        if self.hashin_alpha < 0.0 {
            return invalid("Hashin alpha must not be negative");
        }
        Ok(())
    }
}

/// Polynomial coefficients of the tensor criteria (Tsai-Wu, Hoffman).
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize)]
pub struct TensorCoefficients {
    /// Linear in sigma1.
    pub f1: f64,
    /// Linear in sigma2.
    pub f2: f64,
    /// sigma1 squared.
    pub f11: f64,
    /// sigma2 squared.
    pub f22: f64,
    /// Shear squared.
    pub f66: f64,
    /// Interaction (appears as `2 f12 s1 s2`).
    pub f12: f64,
}

/// One mode's value and strength ratio.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct ModeResult {
    /// Mode (for Tsai-Hill: the sign quadrant).
    pub mode: FailureMode,
    /// Mode value at the applied load (R = 1); `None` if its sign condition does not hold there.
    pub index: Option<f64>,
    /// R at which this mode reaches 1 (infinite if never).
    pub strength_ratio: f64,
}

/// Outcome of one criterion at one point.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct CriterionResult {
    /// Criterion used.
    pub criterion: Criterion,
    /// Criterion value at the applied load plus residual.
    pub failure_index: f64,
    /// Factor on the applied load that reaches failure: 0 if the residual
    /// state alone fails, infinite if the load cannot cause failure.
    pub strength_ratio: f64,
    /// `strength_ratio / factor_of_safety - 1`.
    pub margin: f64,
    /// Governing mode.
    pub mode: FailureMode,
    /// Per-mode working.
    pub modes: Vec<ModeResult>,
    /// Load-proportional stress (1, 2, 12) used.
    pub load_stress: [f64; 3],
    /// Residual stress used.
    pub residual_stress: [f64; 3],
    /// Load-proportional elastic strain (maximum strain only).
    pub load_strain: Option<[f64; 3]>,
    /// Residual elastic strain (maximum strain only).
    pub residual_strain: Option<[f64; 3]>,
    /// Strengths after knock-down (S23 filled in).
    pub strengths: Strengths,
    /// Strain allowables after knock-down (maximum strain only).
    pub strain_allowables: Option<StrainAllowables>,
    /// Tensor coefficients (Tsai-Wu and Hoffman only).
    pub coefficients: Option<TensorCoefficients>,
}

/// `value(R) = a R^2 + b R + c`, valid for R in [lo, hi].
struct Branch {
    mode: FailureMode,
    a: f64,
    b: f64,
    c: f64,
    lo: f64,
    hi: f64,
}

impl Branch {
    fn all(mode: FailureMode, a: f64, b: f64, c: f64) -> Branch {
        Branch {
            mode,
            a,
            b,
            c,
            lo: 0.0,
            hi: f64::INFINITY,
        }
    }

    /// Restrict to the R where `sign * (load R + residual) >= 0`.
    fn where_sign(mut self, sign: f64, load: f64, residual: f64) -> Branch {
        let (p, q) = (sign * load, sign * residual);
        if p > 0.0 {
            self.lo = self.lo.max(-q / p);
        } else if p < 0.0 {
            self.hi = self.hi.min(-q / p);
        } else if q < 0.0 {
            self.hi = -1.0;
        }
        self
    }

    fn value(&self, r: f64) -> f64 {
        (self.a * r + self.b) * r + self.c
    }

    /// Smallest R in [lo, hi] with value >= 1.
    fn ratio(&self) -> f64 {
        if self.hi < self.lo {
            return f64::INFINITY;
        }
        if self.value(self.lo) >= 1.0 {
            return self.lo;
        }
        let (a, b, c) = (self.a, self.b, self.c - 1.0);
        let mut roots = [f64::INFINITY; 2];
        if a == 0.0 {
            if b != 0.0 {
                roots[0] = -c / b;
            }
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let q = -0.5 * (b + disc.sqrt().copysign(b));
                roots[0] = q / a;
                if q != 0.0 {
                    roots[1] = c / q;
                }
            }
        }
        roots
            .into_iter()
            .filter(|r| *r > self.lo && *r <= self.hi)
            .fold(f64::INFINITY, f64::min)
    }
}

/// Elastic strain (1, 2, 12) from plane stress: `eps = S sigma`.
pub fn lamina_strain(m: &Lamina, s: [f64; 3]) -> [f64; 3] {
    let nu21 = m.nu12 * m.e2 / m.e1;
    [
        s[0] / m.e1 - nu21 * s[1] / m.e2,
        s[1] / m.e2 - m.nu12 * s[0] / m.e1,
        s[2] / m.g12,
    ]
}

/// Evaluate one criterion for load stress `load` plus residual stress
/// `residual`, both in material axes (1, 2, 12). `lamina` is used by the
/// maximum strain criterion.
pub fn evaluate(
    lamina: &Lamina,
    strengths: &Strengths,
    settings: &FailureSettings,
    load: [f64; 3],
    residual: [f64; 3],
) -> Result<CriterionResult, LamError> {
    lamina.validate()?;
    strengths.validate()?;
    settings.validate()?;
    require_finite(&load, "load stress")?;
    require_finite(&residual, "residual stress")?;

    let k = settings.knockdown;
    let s23 = strengths.s23.unwrap_or(strengths.yc / 2.0) * k;
    let st = Strengths {
        xt: strengths.xt * k,
        xc: strengths.xc * k,
        yt: strengths.yt * k,
        yc: strengths.yc * k,
        s: strengths.s * k,
        s23: Some(s23),
        strain: strengths.strain,
    };

    let [m1, m2, m6] = load;
    let [r1, r2, r6] = residual;
    use FailureMode::*;
    let mut branches: Vec<Branch> = Vec::new();
    let mut load_strain = None;
    let mut residual_strain = None;
    let mut strain_allow = None;
    let mut coefficients = None;

    // Linear modes of the maximum stress / strain criteria.
    let linear = |v: &mut Vec<Branch>, l: [f64; 3], r: [f64; 3], lim: [f64; 5]| {
        v.push(Branch::all(FibreTension, 0.0, l[0] / lim[0], r[0] / lim[0]));
        v.push(Branch::all(
            FibreCompression,
            0.0,
            -l[0] / lim[1],
            -r[0] / lim[1],
        ));
        v.push(Branch::all(
            MatrixTension,
            0.0,
            l[1] / lim[2],
            r[1] / lim[2],
        ));
        v.push(Branch::all(
            MatrixCompression,
            0.0,
            -l[1] / lim[3],
            -r[1] / lim[3],
        ));
        v.push(Branch::all(Shear, 0.0, l[2] / lim[4], r[2] / lim[4]));
        v.push(Branch::all(Shear, 0.0, -l[2] / lim[4], -r[2] / lim[4]));
    };

    match settings.criterion {
        Criterion::MaxStress => linear(
            &mut branches,
            load,
            residual,
            [st.xt, st.xc, st.yt, st.yc, st.s],
        ),
        Criterion::MaxStrain => {
            let e = strengths.strain.unwrap_or(StrainAllowables {
                e1t: strengths.xt / lamina.e1,
                e1c: strengths.xc / lamina.e1,
                e2t: strengths.yt / lamina.e2,
                e2c: strengths.yc / lamina.e2,
                g12: strengths.s / lamina.g12,
            });
            let e = StrainAllowables {
                e1t: e.e1t * k,
                e1c: e.e1c * k,
                e2t: e.e2t * k,
                e2c: e.e2c * k,
                g12: e.g12 * k,
            };
            let (le, re) = (lamina_strain(lamina, load), lamina_strain(lamina, residual));
            linear(&mut branches, le, re, [e.e1t, e.e1c, e.e2t, e.e2c, e.g12]);
            load_strain = Some(le);
            residual_strain = Some(re);
            strain_allow = Some(e);
        }
        Criterion::TsaiHill => {
            for s1 in [1.0, -1.0] {
                for s2 in [1.0, -1.0] {
                    let x = if s1 > 0.0 { st.xt } else { st.xc };
                    let y = if s2 > 0.0 { st.yt } else { st.yc };
                    let (ix, iy, is) = (1.0 / (x * x), 1.0 / (y * y), 1.0 / (st.s * st.s));
                    let a = ix * m1 * m1 - ix * m1 * m2 + iy * m2 * m2 + is * m6 * m6;
                    let b = ix * 2.0 * m1 * r1 - ix * (m1 * r2 + m2 * r1)
                        + iy * 2.0 * m2 * r2
                        + is * 2.0 * m6 * r6;
                    let c = ix * r1 * r1 - ix * r1 * r2 + iy * r2 * r2 + is * r6 * r6;
                    let mode = if s1 > 0.0 {
                        FibreTension
                    } else {
                        FibreCompression
                    };
                    branches.push(
                        Branch::all(mode, a, b, c)
                            .where_sign(s1, m1, r1)
                            .where_sign(s2, m2, r2),
                    );
                }
            }
        }
        Criterion::TsaiWu | Criterion::Hoffman => {
            let f11 = 1.0 / (st.xt * st.xc);
            let f22 = 1.0 / (st.yt * st.yc);
            let f12 = if settings.criterion == Criterion::Hoffman {
                -0.5 * f11
            } else {
                let f12 = settings
                    .f12
                    .unwrap_or(settings.f12_star * (f11 * f22).sqrt());
                if f12 * f12 >= f11 * f22 {
                    return invalid(
                        "Tsai-Wu F12 gives an open failure surface (needs F12^2 < F11 F22)",
                    );
                }
                f12
            };
            let t = TensorCoefficients {
                f1: 1.0 / st.xt - 1.0 / st.xc,
                f2: 1.0 / st.yt - 1.0 / st.yc,
                f11,
                f22,
                f66: 1.0 / (st.s * st.s),
                f12,
            };
            let a = t.f11 * m1 * m1 + t.f22 * m2 * m2 + t.f66 * m6 * m6 + 2.0 * t.f12 * m1 * m2;
            let b = t.f1 * m1
                + t.f2 * m2
                + 2.0
                    * (t.f11 * m1 * r1
                        + t.f22 * m2 * r2
                        + t.f66 * m6 * r6
                        + t.f12 * (m1 * r2 + m2 * r1));
            let c = t.f1 * r1
                + t.f2 * r2
                + t.f11 * r1 * r1
                + t.f22 * r2 * r2
                + t.f66 * r6 * r6
                + 2.0 * t.f12 * r1 * r2;
            branches.push(Branch::all(FibreTension, a, b, c));
            coefficients = Some(t);
        }
        Criterion::Hashin => {
            let is = 1.0 / (st.s * st.s);
            let shear = |w: f64| (w * is * m6 * m6, w * is * 2.0 * m6 * r6, w * is * r6 * r6);
            let sq =
                |m: f64, r: f64, x: f64| (m * m / (x * x), 2.0 * m * r / (x * x), r * r / (x * x));
            let (a, b, c) = sq(m1, r1, st.xt);
            let (sa, sb, sc) = shear(settings.hashin_alpha);
            branches
                .push(Branch::all(FibreTension, a + sa, b + sb, c + sc).where_sign(1.0, m1, r1));
            let (a, b, c) = sq(m1, r1, st.xc);
            branches.push(Branch::all(FibreCompression, a, b, c).where_sign(-1.0, m1, r1));
            let (sa, sb, sc) = shear(1.0);
            let (a, b, c) = sq(m2, r2, st.yt);
            branches
                .push(Branch::all(MatrixTension, a + sa, b + sb, c + sc).where_sign(1.0, m2, r2));
            let (a, b, c) = sq(m2, r2, 2.0 * s23);
            let lin = ((st.yc / (2.0 * s23)).powi(2) - 1.0) / st.yc;
            branches.push(
                Branch::all(
                    MatrixCompression,
                    a + sa,
                    b + sb + lin * m2,
                    c + sc + lin * r2,
                )
                .where_sign(-1.0, m2, r2),
            );
        }
    }

    let modes: Vec<ModeResult> = branches
        .iter()
        .map(|br| ModeResult {
            mode: br.mode,
            index: (br.lo <= 1.0 && br.hi >= 1.0).then(|| br.value(1.0)),
            strength_ratio: br.ratio(),
        })
        .collect();
    let failure_index = modes
        .iter()
        .filter_map(|m| m.index)
        .fold(f64::NEG_INFINITY, f64::max);

    // Smallest ratio; when nothing can fail, the largest current index.
    let mut best = 0;
    for i in 1..modes.len() {
        let (x, y) = (&modes[i], &modes[best]);
        let higher = x.index.unwrap_or(f64::NEG_INFINITY) > y.index.unwrap_or(f64::NEG_INFINITY);
        if x.strength_ratio < y.strength_ratio || (x.strength_ratio == y.strength_ratio && higher) {
            best = i;
        }
    }
    let strength_ratio = modes[best].strength_ratio;
    let mode = match settings.criterion {
        Criterion::TsaiHill | Criterion::TsaiWu | Criterion::Hoffman => {
            let r = if strength_ratio.is_finite() {
                strength_ratio
            } else {
                1.0
            };
            dominant_direction(&st, [r * m1 + r1, r * m2 + r2, r * m6 + r6])
        }
        _ => modes[best].mode,
    };

    Ok(CriterionResult {
        criterion: settings.criterion,
        failure_index,
        strength_ratio,
        margin: strength_ratio / settings.factor_of_safety - 1.0,
        mode,
        modes,
        load_stress: load,
        residual_stress: residual,
        load_strain,
        residual_strain,
        strengths: st,
        strain_allowables: strain_allow,
        coefficients,
    })
}

fn dominant_direction(st: &Strengths, s: [f64; 3]) -> FailureMode {
    let r1 = if s[0] >= 0.0 {
        s[0] / st.xt
    } else {
        -s[0] / st.xc
    };
    let r2 = if s[1] >= 0.0 {
        s[1] / st.yt
    } else {
        -s[1] / st.yc
    };
    let r6 = s[2].abs() / st.s;
    if r6 > r1 && r6 > r2 {
        FailureMode::Shear
    } else if r1 >= r2 {
        if s[0] >= 0.0 {
            FailureMode::FibreTension
        } else {
            FailureMode::FibreCompression
        }
    } else if s[1] >= 0.0 {
        FailureMode::MatrixTension
    } else {
        FailureMode::MatrixCompression
    }
}
