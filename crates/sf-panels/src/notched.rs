//! Notched laminates: the stress next to a circular hole in an infinite
//! orthotropic plate and the Whitney-Nuismer strength criteria for holes and
//! centre cracks. The load is uniaxial along x; `y` is measured from the hole
//! centre across the load.
//!
//! The characteristic distances `d0`, `a0` have the units of length and are
//! material and laminate dependent, so they have no defaults: take them from
//! notched coupon tests.

use crate::{finite, input, non_negative, positive, PanelError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// In-plane laminate engineering constants, x along the load.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Orthotropy {
    pub ex: f64,
    pub ey: f64,
    pub gxy: f64,
    /// Major Poisson's ratio (strain in y under load in x).
    pub nuxy: f64,
}

/// Edge stress concentration of a circular hole in an infinite plate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HoleConcentration {
    /// `2 (sqrt(Ex/Ey) - nu_xy)`.
    pub term_stiffness_ratio: f64,
    /// `Ex / Gxy`.
    pub term_shear: f64,
    /// `Kt_inf`, peak stress over far-field stress.
    pub kt: f64,
}

/// `Kt_inf = 1 + sqrt(2 (sqrt(Ex/Ey) - nu_xy) + Ex/Gxy)` (S. G. Lekhnitskii,
/// *Anisotropic Plates*, 1968). 3 for an isotropic plate.
pub fn kt_infinite(m: &Orthotropy) -> Result<HoleConcentration, PanelError> {
    positive("Ex", m.ex)?;
    positive("Ey", m.ey)?;
    positive("Gxy", m.gxy)?;
    finite("nu_xy", m.nuxy)?;
    if m.nuxy * m.nuxy * m.ey >= m.ex {
        return Err(input("nu_xy", m.nuxy, "smaller than sqrt(Ex/Ey)"));
    }
    let t1 = 2.0 * ((m.ex / m.ey).sqrt() - m.nuxy);
    let t2 = m.ex / m.gxy;
    if t1 + t2 < 0.0 {
        return Err(PanelError::Unsolvable(
            "negative radicand in Kt: the elastic constants are inconsistent".into(),
        ));
    }
    Ok(HoleConcentration {
        term_stiffness_ratio: t1,
        term_shear: t2,
        kt: 1.0 + (t1 + t2).sqrt(),
    })
}

/// `sigma_x(0, y) / sigma_far` for `y >= radius`:
///
/// `1 + (R/y)^2/2 + 3 (R/y)^4/2 - (Kt - 3)/2 [5 (R/y)^6 - 7 (R/y)^8]`
///
/// (H. J. Konish and J. M. Whitney, J. Composite Materials 9, 1975). Exact for
/// the isotropic plate and at `y = R`; approximate elsewhere, worse for high
/// anisotropy.
pub fn net_section_stress(kt: f64, radius: f64, y: f64) -> Result<f64, PanelError> {
    positive("Kt", kt)?;
    positive("hole radius", radius)?;
    if !(y.is_finite() && y >= radius) {
        return Err(input("y", y, "not inside the hole"));
    }
    let r2 = (radius / y).powi(2);
    Ok(1.0 + 0.5 * r2 + 1.5 * r2 * r2 - 0.5 * (kt - 3.0) * (5.0 * r2.powi(3) - 7.0 * r2.powi(4)))
}

/// Finite-width treatment of an open hole.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum HoleWidth {
    /// Infinite plate.
    #[default]
    Infinite,
    /// Central hole in a strip of this width, gross-section stress:
    /// `Kt_gross / Kt_inf = (2 + (1 - D/W)^3) / (3 (1 - D/W))`, `D = 2R`
    /// (R. B. Heywood, *Designing by Photoelasticity*, 1952). An isotropic
    /// result; for orthotropic laminates it is an approximation.
    Heywood(f64),
}

/// Ratio `Kt_gross(width) / Kt_inf` of the Heywood correction.
pub fn heywood_width_factor(diameter: f64, width: f64) -> Result<f64, PanelError> {
    non_negative("hole diameter", diameter)?;
    positive("width", width)?;
    if diameter >= width {
        return Err(input("hole diameter", diameter, "smaller than the width"));
    }
    let c = 1.0 - diameter / width;
    Ok((2.0 + c.powi(3)) / (3.0 * c))
}

/// Notched strength of a laminate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NotchedStrength {
    /// `R/(R + d)` or `c/(c + a)`.
    pub xi: f64,
    /// Notched over unnotched strength of the infinite plate.
    pub ratio_infinite: f64,
    /// Divisor for finite width, 1 for an infinite plate.
    pub width_factor: f64,
    /// `ratio_infinite / width_factor`.
    pub ratio: f64,
    /// Far-field (gross) failure stress, `ratio * unnotched`.
    pub strength: f64,
}

fn result(xi: f64, ratio_infinite: f64, width_factor: f64, unnotched: f64) -> NotchedStrength {
    let ratio = ratio_infinite / width_factor;
    NotchedStrength {
        xi,
        ratio_infinite,
        width_factor,
        ratio,
        strength: ratio * unnotched,
    }
}

fn hole_checks(
    kt: f64,
    radius: f64,
    distance: f64,
    unnotched: f64,
    width: HoleWidth,
) -> Result<(f64, f64), PanelError> {
    if !(kt.is_finite() && kt >= 1.0) {
        return Err(input("Kt", kt, "at least 1"));
    }
    non_negative("hole radius", radius)?;
    positive("characteristic distance", distance)?;
    positive("unnotched strength", unnotched)?;
    let factor = match width {
        HoleWidth::Infinite => 1.0,
        HoleWidth::Heywood(w) => heywood_width_factor(2.0 * radius, w)?,
    };
    Ok((radius / (radius + distance), factor))
}

/// Point stress criterion (J. M. Whitney and R. J. Nuismer, J. Composite
/// Materials 8, 1974): failure when the stress at `R + d0` reaches the
/// unnotched strength,
///
/// `sigma_N/sigma_0 = 2 / (2 + xi^2 + 3 xi^4 - (Kt - 3)(5 xi^6 - 7 xi^8))`,
/// `xi = R/(R + d0)`.
pub fn point_stress(
    kt: f64,
    radius: f64,
    d0: f64,
    unnotched: f64,
    width: HoleWidth,
) -> Result<NotchedStrength, PanelError> {
    let (xi, factor) = hole_checks(kt, radius, d0, unnotched, width)?;
    let x2 = xi * xi;
    let den = 2.0 + x2 + 3.0 * x2 * x2 - (kt - 3.0) * (5.0 * x2.powi(3) - 7.0 * x2.powi(4));
    Ok(result(xi, 2.0 / den, factor, unnotched))
}

/// Average stress criterion (Whitney and Nuismer, 1974): failure when the mean
/// stress over `R..R + a0` reaches the unnotched strength,
///
/// `sigma_N/sigma_0 = 2 (1 - xi) / (2 - xi^2 - xi^4 + (Kt - 3)(xi^6 - xi^8))`,
/// `xi = R/(R + a0)`.
pub fn average_stress(
    kt: f64,
    radius: f64,
    a0: f64,
    unnotched: f64,
    width: HoleWidth,
) -> Result<NotchedStrength, PanelError> {
    let (xi, factor) = hole_checks(kt, radius, a0, unnotched, width)?;
    let x2 = xi * xi;
    let den = 2.0 - x2 - x2 * x2 + (kt - 3.0) * (x2.powi(3) - x2.powi(4));
    Ok(result(xi, 2.0 * (1.0 - xi) / den, factor, unnotched))
}

/// Finite-width treatment of a centre crack.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum CrackWidth {
    /// Infinite plate.
    #[default]
    Infinite,
    /// Secant correction `sqrt(sec(pi c / W))` for a strip of width `W`
    /// (C. E. Feddersen, ASTM STP 410, 1967). Isotropic.
    Secant(f64),
}

fn crack_checks(
    half_length: f64,
    distance: f64,
    unnotched: f64,
    width: CrackWidth,
) -> Result<(f64, f64), PanelError> {
    non_negative("crack half length", half_length)?;
    positive("characteristic distance", distance)?;
    positive("unnotched strength", unnotched)?;
    let factor = match width {
        CrackWidth::Infinite => 1.0,
        CrackWidth::Secant(w) => {
            positive("width", w)?;
            if 2.0 * half_length >= w {
                return Err(input(
                    "crack half length",
                    half_length,
                    "below half the width",
                ));
            }
            (1.0 / (PI * half_length / w).cos()).sqrt()
        }
    };
    Ok((half_length / (half_length + distance), factor))
}

/// Point stress criterion for a centre crack of half length `c`, from the
/// stress `sigma x / sqrt(x^2 - c^2)` ahead of the tip:
/// `sigma_N/sigma_0 = sqrt(1 - xi^2)`, `xi = c/(c + d0)` (Whitney and Nuismer,
/// 1974).
pub fn crack_point_stress(
    half_length: f64,
    d0: f64,
    unnotched: f64,
    width: CrackWidth,
) -> Result<NotchedStrength, PanelError> {
    let (xi, factor) = crack_checks(half_length, d0, unnotched, width)?;
    Ok(result(xi, (1.0 - xi * xi).sqrt(), factor, unnotched))
}

/// Average stress criterion for a centre crack:
/// `sigma_N/sigma_0 = sqrt((1 - xi)/(1 + xi))`, `xi = c/(c + a0)` (Whitney and
/// Nuismer, 1974).
pub fn crack_average_stress(
    half_length: f64,
    a0: f64,
    unnotched: f64,
    width: CrackWidth,
) -> Result<NotchedStrength, PanelError> {
    let (xi, factor) = crack_checks(half_length, a0, unnotched, width)?;
    Ok(result(
        xi,
        ((1.0 - xi) / (1.0 + xi)).sqrt(),
        factor,
        unnotched,
    ))
}
