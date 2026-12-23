//! Elastic stress concentration factors and fatigue notch factors.

use crate::{check, non_negative, positive, Result};
use serde::{Deserialize, Serialize};

/// Notch-sensitivity relation; the material length is an input.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum NotchSensitivity {
    /// Peterson: `q = 1 / (1 + a/r)`.
    Peterson { a: f64 },
    /// Neuber (Kuhn-Hardrath form): `q = 1 / (1 + sqrt(rho/r))`.
    Neuber { rho: f64 },
}

/// Fatigue notch factor `Kf = 1 + q (Kt - 1)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NotchFactor {
    pub kt: f64,
    pub radius: f64,
    pub q: f64,
    pub kf: f64,
}

pub fn fatigue_notch_factor(
    kt: f64,
    radius: f64,
    sensitivity: NotchSensitivity,
) -> Result<NotchFactor> {
    check("Kt", kt, kt >= 1.0, "at least 1")?;
    non_negative("notch radius", radius)?;
    let q = match sensitivity {
        NotchSensitivity::Peterson { a } => {
            positive("Peterson material length", a)?;
            radius / (radius + a)
        }
        NotchSensitivity::Neuber { rho } => {
            positive("Neuber material length", rho)?;
            radius.sqrt() / (radius.sqrt() + rho.sqrt())
        }
    };
    Ok(NotchFactor {
        kt,
        radius,
        q,
        kf: 1.0 + q * (kt - 1.0),
    })
}

/// Largest and smallest hoop stress at a circular hole in an infinite plate
/// under remote principal stresses `s1`, `s2` (Kirsch).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HoleStress {
    pub maximum: f64,
    pub minimum: f64,
}

/// Kirsch: `s_theta = (s1 + s2) - 2 (s1 - s2) cos 2theta`, so the extremes are
/// `3 s1 - s2` and `3 s2 - s1`. Uniaxial gives Kt = 3, equal biaxial 2, pure
/// shear (`s2 = -s1`) 4.
pub fn circular_hole(s1: f64, s2: f64) -> Result<HoleStress> {
    crate::finite("first principal stress", s1)?;
    crate::finite("second principal stress", s2)?;
    let (a, b) = (3.0 * s1 - s2, 3.0 * s2 - s1);
    Ok(HoleStress {
        maximum: a.max(b),
        minimum: a.min(b),
    })
}

/// Elliptical hole in an infinite plate in uniaxial tension (Inglis):
/// `Kt = 1 + 2 a/b`, `a` the semi-axis across the load, `b` along it.
pub fn elliptical_hole(a: f64, b: f64) -> Result<f64> {
    non_negative("semi-axis across the load", a)?;
    positive("semi-axis along the load", b)?;
    Ok(1.0 + 2.0 * a / b)
}

/// Fit used for a central circular hole in a finite-width strip in tension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FiniteWidthFit {
    /// Heywood: `Ktn = 2 + (1 - d/W)^3`.
    Heywood,
    /// Peterson/Pilkey chart fit to Howland:
    /// `Ktn = 3.00 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3`.
    Pilkey,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FiniteWidthKt {
    pub d_over_w: f64,
    /// Peak stress over net-section stress.
    pub kt_net: f64,
    /// Peak stress over gross-section stress, `Ktn / (1 - d/W)`.
    pub kt_gross: f64,
}

// The 3.14 of the Pilkey fit is a fit coefficient, not pi.
#[allow(clippy::approx_constant)]
pub fn finite_width_hole(diameter: f64, width: f64, fit: FiniteWidthFit) -> Result<FiniteWidthKt> {
    non_negative("hole diameter", diameter)?;
    positive("width", width)?;
    check(
        "hole diameter",
        diameter,
        diameter < width,
        "below the width",
    )?;
    let x = diameter / width;
    let kt_net = match fit {
        FiniteWidthFit::Heywood => 2.0 + (1.0 - x).powi(3),
        FiniteWidthFit::Pilkey => 3.0 - 3.14 * x + 3.667 * x * x - 1.527 * x * x * x,
    };
    Ok(FiniteWidthKt {
        d_over_w: x,
        kt_net,
        kt_gross: kt_net / (1.0 - x),
    })
}
