//! Flat rectangular plate buckling.

use crate::material::Plasticity;
use crate::numeric::bisect;
use crate::strength::{interaction, Interaction, Term};
use crate::{check, poisson, positive, MetallicError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    SimplySupported,
    Clamped,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompressionCoefficient {
    /// Buckling coefficient on the width `b`.
    pub k: f64,
    /// Half-waves along the loaded direction.
    pub half_waves: u32,
    /// `a/b`.
    pub aspect: f64,
}

/// Compression coefficient of a plate of length `a` (loaded direction) and
/// width `b`, loaded edges simply supported, any combination of simply
/// supported, clamped and free unloaded edges.
///
/// Both unloaded edges simply supported: `k = min_m (m b/a + a/(m b))^2`
/// (Bryan). Otherwise the exact Levy solution `w = f(y) sin(m pi x / a)` is
/// solved for the lowest root of its boundary determinant (Timoshenko and
/// Gere ch. 9). `nu` matters only with a free edge.
pub fn compression_coefficient(
    a: f64,
    b: f64,
    unloaded: [Edge; 2],
    nu: f64,
) -> Result<CompressionCoefficient, MetallicError> {
    positive("plate length a", a)?;
    positive("plate width b", b)?;
    poisson("Poisson ratio", nu)?;
    let r = a / b;
    check(
        "aspect ratio a/b",
        r,
        (0.05..=50.0).contains(&r),
        "from 0.05 to 50",
    )?;
    let ss = unloaded == [Edge::SimplySupported; 2];
    let top = (2.0 * r).ceil() as u32 + 3;
    let mut best = (f64::INFINITY, 0);
    for m in 1..=top {
        let k = if ss {
            let h = f64::from(m) / r;
            (h + 1.0 / h).powi(2)
        } else {
            levy_k(f64::from(m) * PI / r, unloaded, nu)?
        };
        if k < best.0 {
            best = (k, m);
        }
    }
    Ok(CompressionCoefficient {
        k: best.0,
        half_waves: best.1,
        aspect: r,
    })
}

/// Value and first three derivatives at `y` (width 1) of the two solutions of
/// `f'' = s f`. Every basis used is a positive-determinant change of
/// `cosh, sinh/root`, so the boundary determinant keeps its sign convention.
fn basis(s: f64, y: f64) -> [[f64; 4]; 2] {
    if s > 4.0 {
        let l = s.sqrt();
        let (p, q) = ((-l * y).exp(), (-l * (1.0 - y)).exp());
        [[p, -l * p, s * p, -l * s * p], [q, l * q, s * q, l * s * q]]
    } else {
        let (c, sn) = if s > 1e-12 {
            let l = s.sqrt();
            ((l * y).cosh(), (l * y).sinh() / l)
        } else if s < -1e-12 {
            let l = (-s).sqrt();
            ((l * y).cos(), (l * y).sin() / l)
        } else {
            (1.0, y)
        };
        [[c, s * sn, s * c, s * s * sn], [sn, c, s * sn, s * c]]
    }
}

/// Two boundary rows (applied to a derivative vector) for one edge.
fn edge_rows(edge: Edge, f: [f64; 4], al2: f64, nu: f64) -> [f64; 2] {
    match edge {
        Edge::SimplySupported => [f[0], f[2]],
        Edge::Clamped => [f[0], f[1]],
        Edge::Free => [f[2] - nu * al2 * f[0], f[3] - (2.0 - nu) * al2 * f[1]],
    }
}

fn det4(mut m: [[f64; 4]; 4]) -> f64 {
    let mut det = 1.0;
    for c in 0..4 {
        let mut p = c;
        for r in c + 1..4 {
            if m[r][c].abs() > m[p][c].abs() {
                p = r;
            }
        }
        if p != c {
            m.swap(p, c);
            det = -det;
        }
        det *= m[c][c];
        if m[c][c] == 0.0 {
            return 0.0;
        }
        for r in c + 1..4 {
            let f = m[r][c] / m[c][c];
            for k in c..4 {
                m[r][k] -= f * m[c][k];
            }
        }
    }
    det
}

/// Lowest `k = N b^2 / (pi^2 D)` for wave number `al = m pi b / a`.
fn levy_k(al: f64, edges: [Edge; 2], nu: f64) -> Result<f64, MetallicError> {
    let al2 = al * al;
    // p = b sqrt(N/D); the two roots are f'' = (al^2 +- al p) f.
    let det = |p: f64| {
        let mut m = [[0.0; 4]; 4];
        for (j, s) in [al2 + al * p, al2 - al * p].into_iter().enumerate() {
            let at0 = basis(s, 0.0);
            let at1 = basis(s, 1.0);
            for i in 0..2 {
                let col = 2 * j + i;
                let [a, b] = edge_rows(edges[0], at0[i], al2, nu);
                let [c, d] = edge_rows(edges[1], at1[i], al2, nu);
                m[0][col] = a;
                m[1][col] = b;
                m[2][col] = c;
                m[3][col] = d;
            }
        }
        det4(m)
    };
    let mut lo = 0.3 * al;
    let sign = det(lo) > 0.0;
    let limit = al + (4.0 * PI).powi(2) / al;
    while lo < limit {
        // Successive roots are at least about 29 / al apart.
        let hi = lo + (0.005 * lo).min(2.0 / al).max(0.01);
        if (det(hi) > 0.0) != sign {
            let p = bisect(lo, hi, |p| (det(p) > 0.0) != sign);
            return Ok((p / PI).powi(2));
        }
        lo = hi;
    }
    Err(MetallicError::Unsolvable(
        "no buckling root found for the plate".to_string(),
    ))
}

/// Coefficients of `ks = constant + aspect_term / (long/short)^2`, based on
/// the short side.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShearCoefficients {
    pub constant: f64,
    pub aspect_term: f64,
}

impl ShearCoefficients {
    /// `5.34 + 4.00 (short/long)^2` (Timoshenko and Gere ch. 9).
    pub fn simply_supported() -> Self {
        ShearCoefficients {
            constant: 5.34,
            aspect_term: 4.0,
        }
    }

    /// `8.98 + 5.60 (short/long)^2` (all edges clamped).
    pub fn clamped() -> Self {
        ShearCoefficients {
            constant: 8.98,
            aspect_term: 5.60,
        }
    }

    /// `ks` for side lengths `a` and `b`.
    pub fn k(&self, a: f64, b: f64) -> Result<f64, MetallicError> {
        positive("plate length a", a)?;
        positive("plate width b", b)?;
        positive("shear constant", self.constant)?;
        crate::non_negative("shear aspect term", self.aspect_term)?;
        let r = a.min(b) / a.max(b);
        Ok(self.constant + self.aspect_term * r * r)
    }
}

/// In-plane bending coefficient of a plate with both unloaded edges simply
/// supported: the long-plate minimum 23.9 (Timoshenko and Gere ch. 9), a
/// lower bound for any length.
pub const BENDING_K_SIMPLY_SUPPORTED: f64 = 23.9;
/// The same with both unloaded edges clamped: 39.6.
pub const BENDING_K_CLAMPED: f64 = 39.6;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlateMaterial {
    pub e: f64,
    pub nu: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlateBuckling {
    pub k: f64,
    /// `k pi^2 E / (12 (1 - nu^2)) (t/b)^2`.
    pub elastic_stress: f64,
    /// Plasticity reduction at the critical stress.
    pub eta: f64,
    /// `eta * elastic_stress`, then limited by the cut-off.
    pub stress: f64,
    pub cutoff_applied: bool,
}

fn buckle(
    k: f64,
    b: f64,
    t: f64,
    mat: PlateMaterial,
    plasticity: Option<&Plasticity>,
    cutoff: Option<f64>,
    equivalent: f64,
) -> Result<PlateBuckling, MetallicError> {
    positive("buckling coefficient", k)?;
    positive("plate width b", b)?;
    positive("thickness", t)?;
    positive("elastic modulus", mat.e)?;
    poisson("Poisson ratio", mat.nu)?;
    let elastic = k * PI * PI * mat.e / (12.0 * (1.0 - mat.nu * mat.nu)) * (t / b).powi(2);
    let (mut stress, eta) = match plasticity {
        Some(p) => p.solve(elastic, mat.nu, equivalent)?,
        None => (elastic, 1.0),
    };
    let mut applied = false;
    if let Some(c) = cutoff {
        positive("cut-off stress", c)?;
        if stress > c {
            stress = c;
            applied = true;
        }
    }
    Ok(PlateBuckling {
        k,
        elastic_stress: elastic,
        eta,
        stress,
        cutoff_applied: applied,
    })
}

/// `s_cr = eta k pi^2 E / (12 (1 - nu^2)) (t/b)^2` for compression or in-plane
/// bending (extreme compressive stress). `b` is the width the coefficient is
/// based on; any `k` may be given.
pub fn buckling_stress(
    k: f64,
    b: f64,
    t: f64,
    material: PlateMaterial,
    plasticity: Option<&Plasticity>,
    cutoff: Option<f64>,
) -> Result<PlateBuckling, MetallicError> {
    buckle(k, b, t, material, plasticity, cutoff, 1.0)
}

/// The same for shear: the plasticity factor is evaluated at the equivalent
/// stress `sqrt(3) tau` and `cutoff` is a shear stress. `b` is the short side.
pub fn shear_buckling_stress(
    k: f64,
    b: f64,
    t: f64,
    material: PlateMaterial,
    plasticity: Option<&Plasticity>,
    cutoff: Option<f64>,
) -> Result<PlateBuckling, MetallicError> {
    buckle(k, b, t, material, plasticity, cutoff, 3f64.sqrt())
}

/// Exponents of `Rc^p + Rb^q + Rs^r <= 1`.
///
/// Default `p = 1`, `q = 1.75`, `r = 2`, which reduces to `Rc + Rb^1.75`
/// and `Rc + Rs^2` (NASA TM X-73305, Astronautic Structures Manual vol. 1,
/// section B4.8, eqs 10 and 13) and is slightly conservative against
/// `Rb^2 + Rs^2` for bending with shear.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlateInteraction {
    pub compression: f64,
    pub bending: f64,
    pub shear: f64,
}

impl Default for PlateInteraction {
    fn default() -> Self {
        PlateInteraction {
            compression: 1.0,
            bending: 1.75,
            shear: 2.0,
        }
    }
}

impl PlateInteraction {
    /// `Rb^2 + Rs^2` when there is no compression.
    pub fn bending_shear() -> Self {
        PlateInteraction {
            bending: 2.0,
            ..Default::default()
        }
    }
}

/// Combined compression, in-plane bending and shear buckling. Each ratio is
/// the applied stress over the buckling stress for that load alone.
pub fn combined(
    rc: f64,
    rb: f64,
    rs: f64,
    exponents: PlateInteraction,
) -> Result<Interaction, MetallicError> {
    interaction(&[
        Term::new(rc, exponents.compression),
        Term::new(rb, exponents.bending),
        Term::new(rs, exponents.shear),
    ])
}
