//! Interlaminar tension (and shear) in a curved laminate.
//!
//! Plane-stress curved beam of unit width, inner radius `Ri`, outer `Ro`,
//! cylindrically orthotropic (r, theta). Loads at the section, per unit width:
//! * `moment` M about the mid radius, positive when it **opens** the corner
//!   (inner surface in hoop tension, radial stress tensile);
//! * `hoop_force` N along the tangent, tension positive, acting at the mid radius;
//! * `shear_force` V, `V = ∫tau_r_theta dr`.
//!
//! The stress is the sum of Lekhnitskii's pure bending solution with moment
//! `M - N Rm` and the end-force solution carrying N and V (whose hoop stress
//! has no moment about the centre of curvature).

use serde::{Deserialize, Serialize};

use crate::error::{invalid, require_finite, require_positive};
use crate::LamError;

/// Geometry, orthotropy and section loads of a corner.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct CurvedBeam {
    /// Inner radius.
    pub ri: f64,
    /// Outer radius.
    pub ro: f64,
    /// Hoop (in-plane) modulus.
    pub e_theta: f64,
    /// Radial (through-thickness) modulus.
    pub e_r: f64,
    /// Shear modulus G_r_theta; needed only when N or V is non-zero.
    pub g_r_theta: Option<f64>,
    /// Poisson ratio (radial strain over hoop strain under hoop stress);
    /// used only with N or V.
    pub nu_theta_r: f64,
    /// Opening moment per unit width about the mid radius.
    pub moment: f64,
    /// Hoop force per unit width, tension positive.
    pub hoop_force: f64,
    /// Radial shear force per unit width.
    pub shear_force: f64,
}

impl CurvedBeam {
    /// Pure bending.
    pub fn bending(ri: f64, ro: f64, e_theta: f64, e_r: f64, moment: f64) -> CurvedBeam {
        CurvedBeam {
            ri,
            ro,
            e_theta,
            e_r,
            g_r_theta: None,
            nu_theta_r: 0.0,
            moment,
            hoop_force: 0.0,
            shear_force: 0.0,
        }
    }
}

/// Stress at one radius.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct RadialStress {
    /// Radius.
    pub r: f64,
    /// Radial (interlaminar normal) stress.
    pub sigma_r: f64,
    /// Hoop stress.
    pub sigma_theta: f64,
    /// Interlaminar shear.
    pub tau_r_theta: f64,
}

/// The solved curved beam.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct CurvedBeamSolution {
    /// Inputs.
    pub input: CurvedBeam,
    /// `kappa = sqrt(E_theta / E_r)`.
    pub kappa: f64,
    /// `beta = sqrt(1 + E_theta/E_r - 2 nu + E_theta/G)` (only with N or V).
    pub beta: Option<f64>,
    /// Moment taken by the pure bending field, `M - N Rm`.
    pub bending_moment: f64,
    /// Radius of the largest radial stress.
    pub max_sigma_r_location: f64,
    /// Largest radial stress (0 at a face if none is tensile).
    pub max_sigma_r: f64,
    /// Radius of the largest |tau_r_theta|.
    pub max_tau_location: f64,
    /// Largest |tau_r_theta|.
    pub max_tau: f64,
    /// Thin-section estimate `3 M / (2 t sqrt(Ri Ro))` using `moment` alone.
    pub thin_section_sigma_r: f64,
}

/// Thin-section interlaminar tension `sigma_r_max = 3 M / (2 t sqrt(Ri Ro))`,
/// `t = Ro - Ri`.
pub fn thin_section_ilt(ri: f64, ro: f64, moment: f64) -> Result<f64, LamError> {
    check_radii(ri, ro)?;
    require_finite(&[moment], "moment")?;
    Ok(3.0 * moment / (2.0 * (ro - ri) * (ri * ro).sqrt()))
}

fn check_radii(ri: f64, ro: f64) -> Result<(), LamError> {
    require_positive(ri, "Ri")?;
    require_positive(ro, "Ro")?;
    if ri >= ro {
        return invalid(format!("Ri = {ri} must be smaller than Ro = {ro}"));
    }
    if (ro - ri) / ro < 1e-3 {
        return invalid(
            "t/Ro < 0.001: the closed forms lose all precision; use the thin-section formula",
        );
    }
    Ok(())
}

/// Half-width of the band around kappa = 1 where Lekhnitskii's expression
/// cancels badly and is interpolated instead.
const ISOTROPIC_BAND: f64 = 1e-3;

/// (sigma_r, sigma_theta) of pure bending by an opening moment `m`.
/// Inside the band |kappa - 1| < 1e-3 the field is interpolated linearly in
/// kappa^2 between the isotropic solution and Lekhnitskii at the band edge.
fn bending_field(a: f64, b: f64, k: f64, m: f64, r: f64) -> (f64, f64) {
    if (k - 1.0).abs() >= ISOTROPIC_BAND {
        return lekhnitskii(a, b, k, m, r);
    }
    let iso = isotropic(a, b, m, r);
    let edge = 1.0 + ISOTROPIC_BAND.copysign(k - 1.0);
    let off = lekhnitskii(a, b, edge, m, r);
    let w = (k * k - 1.0) / (edge * edge - 1.0);
    (iso.0 + w * (off.0 - iso.0), iso.1 + w * (off.1 - iso.1))
}

/// Lame / Timoshenko curved bar in pure bending.
fn isotropic(a: f64, b: f64, m: f64, r: f64) -> (f64, f64) {
    let l = (b / a).ln();
    let n = (b * b - a * a).powi(2) - 4.0 * a * a * b * b * l * l;
    let q = a * a * b * b / (r * r) * l;
    let rest = b * b * (r / b).ln() + a * a * (a / r).ln();
    let f = -4.0 * m / n;
    (f * (q + rest), f * (-q + rest + b * b - a * a))
}

/// Lekhnitskii's cylindrically orthotropic curved beam in pure bending.
fn lekhnitskii(a: f64, b: f64, k: f64, m: f64, r: f64) -> (f64, f64) {
    let c = a / b;
    let d = 1.0 - c.powf(2.0 * k);
    let p = (1.0 - c.powf(k + 1.0)) / d;
    let q = (1.0 - c.powf(k - 1.0)) / d;
    let g = (1.0 - c * c) / 2.0 - k / (k + 1.0) * (1.0 - c.powf(k + 1.0)).powi(2) / d
        + k * c * c / (k - 1.0) * (1.0 - c.powf(k - 1.0)).powi(2) / d;
    let inner = (r / b).powf(k - 1.0);
    // c^(k+1) (b/r)^(k+1) = (a/r)^(k+1)
    let outer = (a / r).powf(k + 1.0);
    let f = -m / (b * b * g);
    (
        f * (1.0 - p * inner - q * outer),
        f * (1.0 - p * k * inner + q * k * outer),
    )
}

/// g(r) with `∫g dr = 1`, g(Ri) = g(Ro) = 0, and its companion sigma_theta shape.
fn force_field(a: f64, b: f64, beta: f64, r: f64) -> (f64, f64) {
    let cb = (a / b).powf(beta);
    // c^beta (b/r)^beta = (a/r)^beta
    let up = (r / b).powf(beta) / (1.0 + cb);
    let down = (a / r).powf(beta) / (1.0 + cb);
    let area = (b / a).ln() - 2.0 * (1.0 - cb) / (beta * (1.0 + cb));
    let g = (1.0 - up - down) / (r * area);
    // sigma_theta = f'' = d(r g + f/r)/dr = 2 g + r g'
    let h = (1.0 - (1.0 + beta) * up - (1.0 - beta) * down) / (r * area);
    (g, h)
}

impl CurvedBeamSolution {
    /// Stresses at radius `r` in [Ri, Ro].
    pub fn at(&self, r: f64) -> RadialStress {
        let i = &self.input;
        let (mut sr, mut st) = bending_field(i.ri, i.ro, self.kappa, self.bending_moment, r);
        let mut tau = 0.0;
        if let Some(beta) = self.beta {
            let (g, h) = force_field(i.ri, i.ro, beta, r);
            sr += i.hoop_force * g;
            st += i.hoop_force * h;
            tau = i.shear_force * g;
        }
        RadialStress {
            r,
            sigma_r: sr,
            sigma_theta: st,
            tau_r_theta: tau,
        }
    }
}

/// Maximum of `f` on [a, b]: scan then golden-section refinement.
fn maximise(a: f64, b: f64, f: impl Fn(f64) -> f64) -> (f64, f64) {
    const N: usize = 400;
    let step = (b - a) / N as f64;
    let mut best = (a, f(a));
    for i in 1..=N {
        let x = a + step * i as f64;
        let v = f(x);
        if v > best.1 {
            best = (x, v);
        }
    }
    let (mut lo, mut hi) = ((best.0 - step).max(a), (best.0 + step).min(b));
    let phi = 0.618_033_988_749_894_9;
    for _ in 0..60 {
        let x1 = hi - phi * (hi - lo);
        let x2 = lo + phi * (hi - lo);
        if f(x1) > f(x2) {
            hi = x2;
        } else {
            lo = x1;
        }
    }
    let x = 0.5 * (lo + hi);
    let v = f(x);
    if v > best.1 {
        (x, v)
    } else {
        best
    }
}

/// Solve the curved beam and locate the peak interlaminar stresses.
pub fn curved_beam(input: &CurvedBeam) -> Result<CurvedBeamSolution, LamError> {
    let i = *input;
    check_radii(i.ri, i.ro)?;
    require_positive(i.e_theta, "E_theta")?;
    require_positive(i.e_r, "E_r")?;
    require_finite(
        &[i.moment, i.hoop_force, i.shear_force, i.nu_theta_r],
        "section load",
    )?;
    let kappa = (i.e_theta / i.e_r).sqrt();
    let beta = if i.hoop_force != 0.0 || i.shear_force != 0.0 {
        let Some(g) = i.g_r_theta else {
            return Err(LamError::MissingData(
                "G_r_theta is needed with a hoop or shear force".into(),
            ));
        };
        require_positive(g, "G_r_theta")?;
        let b2 = 1.0 + i.e_theta / i.e_r - 2.0 * i.nu_theta_r + i.e_theta / g;
        require_positive(b2, "beta^2 = 1 + E_theta/E_r - 2 nu + E_theta/G")?;
        Some(b2.sqrt())
    } else {
        None
    };
    let mut sol = CurvedBeamSolution {
        input: i,
        kappa,
        beta,
        bending_moment: i.moment - i.hoop_force * 0.5 * (i.ri + i.ro),
        max_sigma_r_location: i.ri,
        max_sigma_r: 0.0,
        max_tau_location: i.ri,
        max_tau: 0.0,
        thin_section_sigma_r: thin_section_ilt(i.ri, i.ro, i.moment)?,
    };
    let (r, v) = maximise(i.ri, i.ro, |r| sol.at(r).sigma_r);
    if v > 0.0 {
        sol.max_sigma_r_location = r;
        sol.max_sigma_r = v;
    }
    let (r, v) = maximise(i.ri, i.ro, |r| sol.at(r).tau_r_theta.abs());
    if v > 0.0 {
        sol.max_tau_location = r;
        sol.max_tau = v;
    }
    Ok(sol)
}

/// Interlaminar allowables and interaction exponents.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct InterlaminarAllowables {
    /// Interlaminar tension strength.
    pub f_ilt: f64,
    /// Interlaminar shear strength.
    pub f_ils: f64,
    /// Exponent on the tension ratio, default 2.
    pub m: f64,
    /// Exponent on the shear ratio, default 2.
    pub n: f64,
    /// Factor on both allowables, default 1.
    pub knockdown: f64,
    /// Factor of safety, default 1.
    pub factor_of_safety: f64,
}

impl InterlaminarAllowables {
    /// Default exponents (2, 2), no knock-down, factor of safety 1.
    pub fn new(f_ilt: f64, f_ils: f64) -> InterlaminarAllowables {
        InterlaminarAllowables {
            f_ilt,
            f_ils,
            m: 2.0,
            n: 2.0,
            knockdown: 1.0,
            factor_of_safety: 1.0,
        }
    }

    fn validate(&self) -> Result<(), LamError> {
        require_positive(self.f_ilt, "ILT allowable")?;
        require_positive(self.f_ils, "ILS allowable")?;
        require_positive(self.m, "exponent m")?;
        require_positive(self.n, "exponent n")?;
        require_positive(self.knockdown, "knockdown")?;
        require_positive(self.factor_of_safety, "factor of safety")
    }
}

/// Combined ILT / ILS check.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct InterlaminarCheck {
    /// Radial stress used (compression is ignored in the check).
    pub sigma_r: f64,
    /// Shear stress used.
    pub tau: f64,
    /// `max(sigma_r, 0) / F_ilt` (after knock-down).
    pub ilt_ratio: f64,
    /// `|tau| / F_ils` (after knock-down).
    pub ils_ratio: f64,
    /// `ilt_ratio^m + ils_ratio^n`; failure at 1.
    pub interaction: f64,
    /// Load factor to reach interaction = 1.
    pub strength_ratio: f64,
    /// `strength_ratio / factor_of_safety - 1`.
    pub margin: f64,
    /// Margin on tension alone.
    pub ilt_margin: f64,
    /// Margin on shear alone.
    pub ils_margin: f64,
}

/// `(sigma_r / F_ilt)^m + (tau / F_ils)^n <= 1` with its load factor.
pub fn interlaminar_interaction(
    sigma_r: f64,
    tau: f64,
    allow: &InterlaminarAllowables,
) -> Result<InterlaminarCheck, LamError> {
    allow.validate()?;
    require_finite(&[sigma_r, tau], "interlaminar stress")?;
    let a = sigma_r.max(0.0) / (allow.f_ilt * allow.knockdown);
    let b = tau.abs() / (allow.f_ils * allow.knockdown);
    let f = |r: f64| (r * a).powf(allow.m) + (r * b).powf(allow.n);
    let strength_ratio = if a == 0.0 && b == 0.0 {
        f64::INFINITY
    } else {
        // At 1/max(a, b) one term is already 1, so the root is below it.
        let (mut lo, mut hi) = (0.0, 1.0 / a.max(b));
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if f(mid) < 1.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        hi
    };
    let ms = |r: f64| r / allow.factor_of_safety - 1.0;
    Ok(InterlaminarCheck {
        sigma_r,
        tau,
        ilt_ratio: a,
        ils_ratio: b,
        interaction: f(1.0),
        strength_ratio,
        margin: ms(strength_ratio),
        ilt_margin: ms(1.0 / a),
        ils_margin: ms(1.0 / b),
    })
}

/// Corner check: the interaction evaluated radius by radius.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct CornerCheck {
    /// The stress solution.
    pub solution: CurvedBeamSolution,
    /// Radius with the largest interaction value.
    pub critical_radius: f64,
    /// Interaction check at that radius.
    pub at_critical: InterlaminarCheck,
    /// Margin of the peak radial stress against F_ilt.
    pub ilt_margin: f64,
    /// Margin of the peak shear against F_ils.
    pub ils_margin: f64,
}

/// Solve a corner and check it against the allowables.
pub fn check_corner(
    input: &CurvedBeam,
    allow: &InterlaminarAllowables,
) -> Result<CornerCheck, LamError> {
    allow.validate()?;
    let sol = curved_beam(input)?;
    let k = allow.knockdown;
    let (r, _) = maximise(input.ri, input.ro, |r| {
        let s = sol.at(r);
        (s.sigma_r.max(0.0) / (allow.f_ilt * k)).powf(allow.m)
            + (s.tau_r_theta.abs() / (allow.f_ils * k)).powf(allow.n)
    });
    let s = sol.at(r);
    let at_critical = interlaminar_interaction(s.sigma_r, s.tau_r_theta, allow)?;
    let peaks = interlaminar_interaction(sol.max_sigma_r, sol.max_tau, allow)?;
    Ok(CornerCheck {
        solution: sol,
        critical_radius: r,
        at_critical,
        ilt_margin: peaks.ilt_margin,
        ils_margin: peaks.ils_margin,
    })
}
