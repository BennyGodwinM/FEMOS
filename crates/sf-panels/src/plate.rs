//! Closed-form buckling of specially orthotropic plates (`D16 = D26 = 0`) with
//! all four edges simply supported, plus the transverse shear and
//! bending-twisting corrections.
//!
//! The plate is `a` long in x and `b` wide in y. `Nx`, `Ny` are positive in
//! compression.

use crate::{finite, input, non_negative, positive, PanelError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Laminate bending stiffnesses (classical lamination theory `D` matrix).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Stiffness {
    pub d11: f64,
    pub d12: f64,
    pub d22: f64,
    pub d66: f64,
    pub d16: f64,
    pub d26: f64,
}

impl Stiffness {
    /// Specially orthotropic plate (`D16 = D26 = 0`).
    pub fn orthotropic(d11: f64, d12: f64, d22: f64, d66: f64) -> Self {
        Stiffness {
            d11,
            d12,
            d22,
            d66,
            d16: 0.0,
            d26: 0.0,
        }
    }

    /// Isotropic plate of flexural rigidity `d` and Poisson's ratio `nu`.
    pub fn isotropic(d: f64, nu: f64) -> Self {
        Self::orthotropic(d, nu * d, d, 0.5 * (1.0 - nu) * d)
    }

    /// Checks that the 3x3 matrix is positive definite.
    pub fn validate(&self) -> Result<(), PanelError> {
        positive("D11", self.d11)?;
        positive("D22", self.d22)?;
        positive("D66", self.d66)?;
        finite("D12", self.d12)?;
        finite("D16", self.d16)?;
        finite("D26", self.d26)?;
        let minor = self.d11 * self.d22 - self.d12 * self.d12;
        if minor <= 0.0 {
            return Err(input("D12", self.d12, "smaller than sqrt(D11 D22)"));
        }
        let det = self.d66 * minor - self.d11 * self.d26 * self.d26
            + 2.0 * self.d12 * self.d16 * self.d26
            - self.d22 * self.d16 * self.d16;
        if det <= 0.0 {
            return Err(PanelError::Unsolvable(
                "the bending stiffness matrix is not positive definite (D16/D26 too large)".into(),
            ));
        }
        Ok(())
    }

    /// Validates and also requires `D16 = D26 = 0`.
    pub(crate) fn validate_orthotropic(&self) -> Result<(), PanelError> {
        self.validate()?;
        for (name, v) in [("D16", self.d16), ("D26", self.d26)] {
            if v != 0.0 {
                return Err(input(
                    name,
                    v,
                    "zero for the closed form (use ritz::buckling)",
                ));
            }
        }
        Ok(())
    }
}

/// A rectangular plate, `a` along x and `b` along y.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plate {
    pub a: f64,
    pub b: f64,
    pub stiffness: Stiffness,
}

impl Plate {
    fn validate_orthotropic(&self) -> Result<(), PanelError> {
        positive("plate length a", self.a)?;
        positive("plate width b", self.b)?;
        self.stiffness.validate_orthotropic()
    }
}

/// Result of the uniaxial compression closed form.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UniaxialBuckling {
    /// Critical running load (compression positive).
    pub nx_cr: f64,
    /// Half-waves along x of the critical mode (one half-wave across y).
    pub m: usize,
    pub aspect_ratio: f64,
    /// `D11 (m b/a)^2`.
    pub term_d11: f64,
    /// `2 (D12 + 2 D66)`.
    pub term_d12_d66: f64,
    /// `D22 (a/(m b))^2`.
    pub term_d22: f64,
    /// `k = Nx,cr b^2 / (pi^2 sqrt(D11 D22))`.
    pub coefficient: f64,
}

/// Uniaxial compression `Nx` of a simply supported orthotropic plate:
///
/// `Nx,cr = (pi^2/b^2) [D11 (m b/a)^2 + 2 (D12 + 2 D66) + D22 (a/(m b))^2]`,
/// minimised over the integer `m`. Source: Lekhnitskii, *Anisotropic Plates*;
/// Jones, *Mechanics of Composite Materials*, section 5.3; Kollar and Springer,
/// *Mechanics of Composite Structures*.
pub fn uniaxial_compression(plate: &Plate) -> Result<UniaxialBuckling, PanelError> {
    plate.validate_orthotropic()?;
    let d = plate.stiffness;
    let r = plate.a / plate.b;
    // The continuous minimum is at m = r (D22/D11)^(1/4); the integer minimum
    // is next to it because the function of m is convex.
    let m_star = r * (d.d22 / d.d11).powf(0.25);
    if m_star > 1e9 {
        return Err(input("a/b", r, "small enough to count half-waves"));
    }
    let lo = (m_star.floor() as usize).max(1);
    let value = |m: usize| {
        let t1 = d.d11 * (m as f64 / r).powi(2);
        let t3 = d.d22 * (r / m as f64).powi(2);
        (t1, t3)
    };
    let m = if value(lo + 1).0 + value(lo + 1).1 < value(lo).0 + value(lo).1 {
        lo + 1
    } else {
        lo
    };
    let (t1, t3) = value(m);
    let t2 = 2.0 * (d.d12 + 2.0 * d.d66);
    let nx_cr = PI * PI / (plate.b * plate.b) * (t1 + t2 + t3);
    Ok(UniaxialBuckling {
        nx_cr,
        m,
        aspect_ratio: r,
        term_d11: t1,
        term_d12_d66: t2,
        term_d22: t3,
        coefficient: nx_cr * plate.b * plate.b / (PI * PI * (d.d11 * d.d22).sqrt()),
    })
}

/// Result of the biaxial closed form.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BiaxialBuckling {
    /// Multiplier on the given `(nx, ny)` at buckling; `None` if no half-wave
    /// combination up to the limit is destabilised.
    pub load_factor: Option<f64>,
    pub m: usize,
    pub n: usize,
    pub nx_cr: Option<f64>,
    pub ny_cr: Option<f64>,
}

/// Biaxial loading with a fixed load ratio, simply supported:
///
/// `lambda = pi^2 [D11 (m/a)^4 + 2 (D12 + 2 D66)(m/a)^2 (n/b)^2 + D22 (n/b)^4]
///           / [Nx (m/a)^2 + Ny (n/b)^2]`,
///
/// minimised over `m, n` from 1 to `max_half_waves` with a positive
/// denominator (Jones, section 5.3). Either load may be tensile (negative).
pub fn biaxial_compression(
    plate: &Plate,
    nx: f64,
    ny: f64,
    max_half_waves: usize,
) -> Result<BiaxialBuckling, PanelError> {
    plate.validate_orthotropic()?;
    finite("Nx", nx)?;
    finite("Ny", ny)?;
    if max_half_waves == 0 || max_half_waves > 5000 {
        return Err(input(
            "maximum half-waves",
            max_half_waves as f64,
            "between 1 and 5000",
        ));
    }
    let d = plate.stiffness;
    let mut best: Option<(f64, usize, usize)> = None;
    for m in 1..=max_half_waves {
        let al = (m as f64 / plate.a).powi(2);
        for n in 1..=max_half_waves {
            let be = (n as f64 / plate.b).powi(2);
            let load = nx * al + ny * be;
            if load <= 0.0 {
                continue;
            }
            let k = d.d11 * al * al + 2.0 * (d.d12 + 2.0 * d.d66) * al * be + d.d22 * be * be;
            let lambda = PI * PI * k / load;
            if best.is_none_or(|b| lambda < b.0) {
                best = Some((lambda, m, n));
            }
        }
    }
    if let Some((_, m, n)) = best {
        if m == max_half_waves || n == max_half_waves {
            return Err(PanelError::Unsolvable(format!(
                "the minimum is at the half-wave limit (m = {m}, n = {n}); raise the limit"
            )));
        }
    } else if nx > 0.0 || ny > 0.0 {
        return Err(PanelError::Unsolvable(
            "no destabilised mode within the half-wave limit; raise the limit".into(),
        ));
    }
    Ok(BiaxialBuckling {
        load_factor: best.map(|b| b.0),
        m: best.map_or(0, |b| b.1),
        n: best.map_or(0, |b| b.2),
        nx_cr: best.map(|b| b.0 * nx),
        ny_cr: best.map(|b| b.0 * ny),
    })
}

/// Result of the long-plate limit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LongPlateBuckling {
    pub nx_cr: f64,
    /// Critical half-wavelength `b (D11/D22)^(1/4)`.
    pub half_wavelength: f64,
    pub coefficient: f64,
}

/// Infinitely long simply supported plate in compression:
/// `Nx,cr = (2 pi^2/b^2) [sqrt(D11 D22) + D12 + 2 D66]`. It is the lower bound
/// of [`uniaxial_compression`] over the length.
pub fn long_plate_compression(
    stiffness: &Stiffness,
    b: f64,
) -> Result<LongPlateBuckling, PanelError> {
    stiffness.validate_orthotropic()?;
    positive("plate width b", b)?;
    let d = stiffness;
    let root = (d.d11 * d.d22).sqrt();
    let nx_cr = 2.0 * PI * PI / (b * b) * (root + d.d12 + 2.0 * d.d66);
    Ok(LongPlateBuckling {
        nx_cr,
        half_wavelength: b * (d.d11 / d.d22).powf(0.25),
        coefficient: nx_cr * b * b / (PI * PI * root),
    })
}

/// A buckling load reduced for transverse shear flexibility.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShearCorrection {
    pub n_bending: f64,
    pub n_shear: f64,
    pub n_corrected: f64,
    /// `n_corrected / n_bending`.
    pub knockdown: f64,
}

/// `N = 1 / (1/N_bend + 1/N_shear)`, where `N_shear` is the transverse shear
/// stiffness per unit width (`k G h` of a laminate, `Gc d^2/c` of a sandwich).
///
/// **An approximation**: exact for a wide column or a mode with one wave number
/// (Engesser), approximate for two-dimensional modes and shear loading.
/// `n_shear` may be infinite, which gives no reduction.
pub fn transverse_shear_correction(
    n_bending: f64,
    n_shear: f64,
) -> Result<ShearCorrection, PanelError> {
    positive("bending buckling load", n_bending)?;
    if n_shear.is_nan() || n_shear <= 0.0 {
        return Err(input("shear stiffness", n_shear, "greater than zero"));
    }
    let knockdown = 1.0 / (1.0 + n_bending / n_shear);
    Ok(ShearCorrection {
        n_bending,
        n_shear,
        n_corrected: n_bending * knockdown,
        knockdown,
    })
}

/// Non-dimensional bending-twisting coupling measures.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Anisotropy {
    /// `D16 / (D11^3 D22)^(1/4)`.
    pub gamma: f64,
    /// `D26 / (D11 D22^3)^(1/4)`.
    pub delta: f64,
    pub threshold: f64,
    /// `|gamma|` or `|delta|` exceeds the threshold.
    pub significant: bool,
}

/// Suggested threshold for [`anisotropy`]. It is this crate's choice, not a
/// published limit.
pub const DEFAULT_ANISOTROPY_THRESHOLD: f64 = 0.1;

/// Nemeth's anisotropy parameters (M. P. Nemeth, AIAA Journal 24(11), 1986).
/// When significant, the orthotropic closed forms are unconservative for some
/// loadings: use [`crate::ritz::buckling`] with `D16`, `D26`.
pub fn anisotropy(stiffness: &Stiffness, threshold: f64) -> Result<Anisotropy, PanelError> {
    stiffness.validate()?;
    non_negative("anisotropy threshold", threshold)?;
    let d = stiffness;
    let gamma = d.d16 / (d.d11.powi(3) * d.d22).powf(0.25);
    let delta = d.d26 / (d.d11 * d.d22.powi(3)).powf(0.25);
    Ok(Anisotropy {
        gamma,
        delta,
        threshold,
        significant: gamma.abs() > threshold || delta.abs() > threshold,
    })
}
