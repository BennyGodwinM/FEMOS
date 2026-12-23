//! Columns: Euler, Johnson, Engesser, torsional and flexural-torsional
//! buckling, and beam-columns.

use crate::material::RambergOsgood;
use crate::numeric::bisect;
use crate::{finite, non_negative, positive, MetallicError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Column data. `fixity` is the end-fixity coefficient `c` (1 pinned-pinned,
/// 4 fixed-fixed, 2.046 fixed-pinned, 0.25 cantilever), so that the effective
/// length is `L' = L / sqrt(c)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub length: f64,
    /// Least radius of gyration.
    pub radius_of_gyration: f64,
    pub fixity: f64,
}

impl Column {
    /// `(L / sqrt(c)) / rho`.
    pub fn slenderness(&self) -> Result<f64, MetallicError> {
        positive("column length", self.length)?;
        positive("radius of gyration", self.radius_of_gyration)?;
        positive("end fixity", self.fixity)?;
        Ok(self.length / self.fixity.sqrt() / self.radius_of_gyration)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnRegime {
    Johnson,
    Euler,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColumnStrength {
    /// `L'/rho`.
    pub slenderness: f64,
    /// `pi sqrt(2E/Fco)`.
    pub transition_slenderness: f64,
    /// `pi^2 E / (L'/rho)^2`.
    pub euler_stress: f64,
    /// `Fco - Fco^2 (L'/rho)^2 / (4 pi^2 E)`.
    pub johnson_stress: f64,
    pub regime: ColumnRegime,
    /// The governing allowable stress.
    pub stress: f64,
}

/// Johnson parabola below the transition slenderness, Euler above it
/// (Bruhn ch. C2 and C7). `cutoff` is the short-column stress `Fco`: the
/// compressive yield or the crippling stress.
pub fn johnson_euler(
    column: &Column,
    e: f64,
    cutoff: f64,
) -> Result<ColumnStrength, MetallicError> {
    positive("elastic modulus", e)?;
    positive("short-column cut-off stress", cutoff)?;
    let l = column.slenderness()?;
    let transition = PI * (2.0 * e / cutoff).sqrt();
    let euler = PI * PI * e / (l * l);
    let johnson = cutoff - cutoff * cutoff * l * l / (4.0 * PI * PI * e);
    let regime = if l < transition {
        ColumnRegime::Johnson
    } else {
        ColumnRegime::Euler
    };
    Ok(ColumnStrength {
        slenderness: l,
        transition_slenderness: transition,
        euler_stress: euler,
        johnson_stress: johnson,
        regime,
        stress: match regime {
            ColumnRegime::Johnson => johnson,
            ColumnRegime::Euler => euler,
        },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TangentColumn {
    pub slenderness: f64,
    pub stress: f64,
    pub tangent_modulus: f64,
    /// `pi^2 E / (L'/rho)^2` for comparison.
    pub euler_stress: f64,
}

/// Engesser tangent-modulus column: solves `s = pi^2 Et(s) / (L'/rho)^2` on
/// the Ramberg-Osgood curve by bisection.
pub fn engesser(column: &Column, curve: &RambergOsgood) -> Result<TangentColumn, MetallicError> {
    curve.validate()?;
    let l = column.slenderness()?;
    let euler = PI * PI * curve.e / (l * l);
    let et = |s: f64| curve.tangent_modulus(s).unwrap_or(0.0);
    let s = bisect(0.0, euler, |s| s * l * l > PI * PI * et(s));
    Ok(TangentColumn {
        slenderness: l,
        stress: s,
        tangent_modulus: et(s),
        euler_stress: euler,
    })
}

/// Constants of a thin-walled open section. `x`, `y` are principal centroidal
/// axes; `x0`, `y0` locate the shear centre from the centroid. The effective
/// lengths are for bending about x, bending about y and twist.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OpenSection {
    pub area: f64,
    pub ix: f64,
    pub iy: f64,
    /// St Venant torsion constant `J`.
    pub j: f64,
    /// Warping constant `Cw`.
    pub cw: f64,
    pub x0: f64,
    pub y0: f64,
    pub length_x: f64,
    pub length_y: f64,
    pub length_torsion: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TorsionalBuckling {
    /// Polar radius of gyration about the shear centre, squared.
    pub r0_squared: f64,
    pub flexural_x: f64,
    pub flexural_y: f64,
    /// Pure torsional stress `(G J + pi^2 E Cw / Lt^2) / (A r0^2)`.
    pub torsional: f64,
    /// Lowest root of the coupled flexural-torsional equation.
    pub critical: f64,
}

/// Elastic flexural, torsional and flexural-torsional buckling of a column
/// (Timoshenko and Gere, Theory of Elastic Stability, ch. 5): the lowest root
/// of `(F-Fx)(F-Fy)(F-Fz) - F^2 (F-Fy)(x0/r0)^2 - F^2 (F-Fx)(y0/r0)^2 = 0`.
pub fn flexural_torsional(
    s: &OpenSection,
    e: f64,
    g: f64,
) -> Result<TorsionalBuckling, MetallicError> {
    positive("elastic modulus", e)?;
    positive("shear modulus", g)?;
    positive("area", s.area)?;
    positive("Ix", s.ix)?;
    positive("Iy", s.iy)?;
    positive("torsion constant", s.j)?;
    non_negative("warping constant", s.cw)?;
    finite("shear centre x0", s.x0)?;
    finite("shear centre y0", s.y0)?;
    positive("length for bending about x", s.length_x)?;
    positive("length for bending about y", s.length_y)?;
    positive("length for torsion", s.length_torsion)?;
    let r2 = s.x0 * s.x0 + s.y0 * s.y0 + (s.ix + s.iy) / s.area;
    let fx = PI * PI * e * s.ix / (s.area * s.length_x * s.length_x);
    let fy = PI * PI * e * s.iy / (s.area * s.length_y * s.length_y);
    let fz = (g * s.j + PI * PI * e * s.cw / (s.length_torsion * s.length_torsion)) / (s.area * r2);
    // Lowest eigenvalue: the load at which the stiffness matrix stops being
    // positive definite (leading minors).
    let unstable = |f: f64| {
        let (a, b, c) = (fy - f, fx - f, r2 * (fz - f));
        let (p, q) = (-f * s.y0, f * s.x0);
        a <= 0.0 || b <= 0.0 || a * b * c - a * q * q - b * p * p <= 0.0
    };
    let critical = bisect(0.0, fx.min(fy).min(fz), unstable);
    Ok(TorsionalBuckling {
        r0_squared: r2,
        flexural_x: fx,
        flexural_y: fy,
        torsional: fz,
        critical,
    })
}

/// Lateral loading of a pin-ended beam-column.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LateralLoad {
    /// Equal end moments bending the column in single curvature.
    EndMoments(f64),
    /// Load per unit length.
    Uniform(f64),
    /// Single load at mid-span.
    Central(f64),
    /// Axial load applied at this eccentricity at both ends (secant formula).
    Eccentric(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeamColumnData {
    pub length: f64,
    pub area: f64,
    /// Second moment of area in the bending plane.
    pub i: f64,
    /// Extreme fibre distance on the compression side.
    pub c: f64,
    pub e: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeamColumn {
    /// `pi^2 E I / L^2`.
    pub euler_load: f64,
    /// Largest moment without the axial load effect.
    pub primary_moment: f64,
    /// Exact largest moment (at mid-span).
    pub max_moment: f64,
    /// `M0 / (1 - P/Pe)`, the usual approximation.
    pub approximate_moment: f64,
    /// `P/A + M c / I`, compression positive.
    pub max_stress: f64,
}

/// Exact solution of `E I w'' + P w = -M0(x)` for a pin-ended member with
/// compression `p` below the Euler load (Timoshenko and Gere ch. 1; for
/// `Eccentric` the secant formula).
pub fn beam_column(
    data: &BeamColumnData,
    p: f64,
    load: LateralLoad,
) -> Result<BeamColumn, MetallicError> {
    positive("length", data.length)?;
    positive("area", data.area)?;
    positive("second moment of area", data.i)?;
    positive("extreme fibre distance", data.c)?;
    positive("elastic modulus", data.e)?;
    non_negative("axial compression", p)?;
    let l = data.length;
    let pe = PI * PI * data.e * data.i / (l * l);
    if p >= pe {
        return Err(MetallicError::Unsolvable(format!(
            "axial load {p} is not below the Euler load {pe}"
        )));
    }
    // u = k L / 2; the series limits are used when the axial load vanishes.
    let u = 0.5 * l * (p / (data.e * data.i)).sqrt();
    let small = u < 1e-4;
    let sec = 1.0 / u.cos();
    let (m0, m) = match load {
        LateralLoad::EndMoments(m0) => (m0, m0 * sec),
        LateralLoad::Eccentric(ecc) => (p * ecc, p * ecc * sec),
        LateralLoad::Uniform(w) => {
            let m0 = w * l * l / 8.0;
            let f = if small {
                1.0 + 5.0 * u * u / 12.0
            } else {
                2.0 * (sec - 1.0) / (u * u)
            };
            (m0, m0 * f)
        }
        LateralLoad::Central(q) => {
            let m0 = q * l / 4.0;
            let f = if small {
                1.0 + u * u / 3.0
            } else {
                u.tan() / u
            };
            (m0, m0 * f)
        }
    };
    finite("lateral load", m0)?;
    Ok(BeamColumn {
        euler_load: pe,
        primary_moment: m0,
        max_moment: m,
        approximate_moment: m0 / (1.0 - p / pe),
        max_stress: p / data.area + m.abs() * data.c / data.i,
    })
}
