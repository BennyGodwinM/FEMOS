//! Mode I stress intensity factors for through cracks, written as
//! `K = beta(a) S sqrt(pi a)` with `S` the remote (gross-section) stress.
//!
//! Widths are total plate widths `W`.

use crate::{check, finite, non_negative, positive, unsolvable, Result};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Finite-width factor for a centre crack of length `2a` in width `W`,
/// `l = 2a/W`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CentreWidth {
    /// Feddersen's secant formula `sqrt(sec(pi l/2))`.
    Secant,
    /// Tada: `(1 - 0.025 l^2 + 0.06 l^4) sqrt(sec(pi l/2))`.
    Tada,
    /// Brown and Srawley's polynomial fit to Isida:
    /// `1 + 0.128 l - 0.288 l^2 + 1.525 l^3`, for `l <= 0.7`.
    Isida,
    /// Koiter: `(1 - 0.5 l + 0.326 l^2) / sqrt(1 - l)`.
    Koiter,
    /// Irwin's tangent formula `sqrt(tan(pi l/2) / (pi l/2))`.
    IrwinTangent,
}

/// Single edge crack of length `a` in width `W`, tension, `l = a/W`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SingleEdge {
    /// `1.122 - 0.231 l + 10.550 l^2 - 21.710 l^3 + 30.382 l^4`, for `l <= 0.6`.
    /// Checked against secondary sources only (`docs/theory/SOURCES.md`).
    Polynomial,
    /// Tada: `sqrt(tan(x)/x) (0.752 + 2.02 l + 0.37 (1 - sin x)^3) / cos x`,
    /// `x = pi l/2`, any `l < 1`.
    Tada,
}

/// Two edge cracks each of length `a` in width `W`, `l = 2a/W`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DoubleEdge {
    /// Tada: `(1.122 - 0.561 l - 0.205 l^2 + 0.471 l^3 - 0.190 l^4) / sqrt(1 - l)`.
    Polynomial,
    /// Tada: `(1 + 0.122 cos^4 x) sqrt(tan(x)/x)`, `x = pi l/2`.
    Tangent,
}

/// Number of radial through cracks at a circular hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoleCracks {
    One,
    /// Two equal, diametrically opposite cracks.
    Two,
}

fn tan_ratio(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        x.tan() / x
    }
}

pub fn centre_factor(a: f64, width: f64, formula: CentreWidth) -> Result<f64> {
    non_negative("half crack length", a)?;
    positive("width", width)?;
    let l = 2.0 * a / width;
    check("half crack length", a, l < 1.0, "less than half the width")?;
    let secant = || (1.0 / (0.5 * PI * l).cos()).sqrt();
    Ok(match formula {
        CentreWidth::Secant => secant(),
        CentreWidth::Tada => (1.0 - 0.025 * l * l + 0.06 * l.powi(4)) * secant(),
        CentreWidth::Isida => {
            check("2a/W", l, l <= 0.7, "at most 0.7 for the Isida polynomial")?;
            1.0 + 0.128 * l - 0.288 * l * l + 1.525 * l * l * l
        }
        CentreWidth::Koiter => (1.0 - 0.5 * l + 0.326 * l * l) / (1.0 - l).sqrt(),
        CentreWidth::IrwinTangent => tan_ratio(0.5 * PI * l).sqrt(),
    })
}

pub fn single_edge_factor(a: f64, width: f64, formula: SingleEdge) -> Result<f64> {
    non_negative("crack length", a)?;
    positive("width", width)?;
    let l = a / width;
    check("crack length", a, l < 1.0, "less than the width")?;
    Ok(match formula {
        SingleEdge::Polynomial => {
            check(
                "a/W",
                l,
                l <= 0.6,
                "at most 0.6 for the edge-crack polynomial",
            )?;
            1.122 - 0.231 * l + 10.550 * l.powi(2) - 21.710 * l.powi(3) + 30.382 * l.powi(4)
        }
        SingleEdge::Tada => {
            let x = 0.5 * PI * l;
            tan_ratio(x).sqrt() * (0.752 + 2.02 * l + 0.37 * (1.0 - x.sin()).powi(3)) / x.cos()
        }
    })
}

pub fn double_edge_factor(a: f64, width: f64, formula: DoubleEdge) -> Result<f64> {
    non_negative("crack length", a)?;
    positive("width", width)?;
    let l = 2.0 * a / width;
    check("crack length", a, l < 1.0, "less than half the width")?;
    Ok(match formula {
        DoubleEdge::Polynomial => {
            (1.122 - 0.561 * l - 0.205 * l * l + 0.471 * l.powi(3) - 0.190 * l.powi(4))
                / (1.0 - l).sqrt()
        }
        DoubleEdge::Tangent => {
            let x = 0.5 * PI * l;
            (1.0 + 0.122 * x.cos().powi(4)) * tan_ratio(x).sqrt()
        }
    })
}

/// Bowie's solution for through cracks of length `l` from a hole of radius `r`
/// in an infinite plate in uniaxial tension, in Grandt's fit
/// `K = S sqrt(pi l) (A/(B + l/r) + C)`. `l` is measured from the hole edge.
pub fn hole_factor(l: f64, radius: f64, cracks: HoleCracks) -> Result<f64> {
    non_negative("crack length from the hole edge", l)?;
    positive("hole radius", radius)?;
    let (a, b, c) = match cracks {
        HoleCracks::One => (0.8733, 0.3245, 0.6762),
        HoleCracks::Two => (0.6866, 0.2772, 0.9439),
    };
    Ok(a / (b + l / radius) + c)
}

/// Linear interpolation of a user table `[a, beta]`; no extrapolation.
pub fn table_factor(table: &[[f64; 2]], a: f64) -> Result<f64> {
    if table.is_empty() {
        return Err(unsolvable("the geometry factor table is empty"));
    }
    for p in table {
        finite("table crack length", p[0])?;
        finite("table geometry factor", p[1])?;
    }
    if table.windows(2).any(|w| w[1][0] <= w[0][0]) {
        return Err(unsolvable("table crack lengths must increase"));
    }
    let (first, last) = (table[0], table[table.len() - 1]);
    check(
        "crack length",
        a,
        a >= first[0] && a <= last[0],
        "inside the geometry factor table",
    )?;
    for w in table.windows(2) {
        if a <= w[1][0] {
            let t = (a - w[0][0]) / (w[1][0] - w[0][0]);
            return Ok(w[0][1] + t * (w[1][1] - w[0][1]));
        }
    }
    Ok(last[1])
}

/// A geometry factor as a function of crack length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Geometry {
    /// `beta` independent of crack length (1 = centre crack, infinite plate).
    Constant(f64),
    CentreCrack {
        width: f64,
        formula: CentreWidth,
    },
    SingleEdge {
        width: f64,
        formula: SingleEdge,
    },
    DoubleEdge {
        width: f64,
        formula: DoubleEdge,
    },
    /// Crack length is measured from the hole edge.
    Hole {
        radius: f64,
        cracks: HoleCracks,
    },
    /// User table of `[a, beta]`, for any solution not built in.
    Table(Vec<[f64; 2]>),
    /// Compounding: the product of the factors.
    Compound(Vec<Geometry>),
}

impl Geometry {
    pub fn beta(&self, a: f64) -> Result<f64> {
        non_negative("crack length", a)?;
        match self {
            Geometry::Constant(beta) => {
                positive("geometry factor", *beta)?;
                Ok(*beta)
            }
            Geometry::CentreCrack { width, formula } => centre_factor(a, *width, *formula),
            Geometry::SingleEdge { width, formula } => single_edge_factor(a, *width, *formula),
            Geometry::DoubleEdge { width, formula } => double_edge_factor(a, *width, *formula),
            Geometry::Hole { radius, cracks } => hole_factor(a, *radius, *cracks),
            Geometry::Table(t) => table_factor(t, a),
            Geometry::Compound(parts) => {
                let mut beta = 1.0;
                for p in parts {
                    beta *= p.beta(a)?;
                }
                Ok(beta)
            }
        }
    }
}

/// Stress intensity factor and its parts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sif {
    pub crack_length: f64,
    pub stress: f64,
    pub beta: f64,
    pub k: f64,
}

/// `K = beta(a) S sqrt(pi a)`.
pub fn stress_intensity(geometry: &Geometry, a: f64, stress: f64) -> Result<Sif> {
    finite("stress", stress)?;
    let beta = geometry.beta(a)?;
    Ok(Sif {
        crack_length: a,
        stress,
        beta,
        k: beta * stress * (PI * a).sqrt(),
    })
}
