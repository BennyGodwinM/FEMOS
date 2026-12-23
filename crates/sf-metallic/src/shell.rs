//! Cylinders and cylindrical curved panels.

use crate::material::Plasticity;
use crate::numeric::largest_eigenvalue;
use crate::{check, poisson, positive, MetallicError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Knock-down factor `gamma` on a classical (perfect shell) buckling stress.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Knockdown {
    /// A value given by the user, in (0, 1].
    Factor(f64),
    /// NASA SP-8007 (1968), axial compression:
    /// `gamma = 1 - 0.901 (1 - exp(-phi))`, `phi = sqrt(R/t)/16`, `R/t < 1500`.
    Sp8007Axial,
    /// NASA SP-8007 (1968), bending:
    /// `gamma = 1 - 0.731 (1 - exp(-phi))`.
    Sp8007Bending,
}

impl Knockdown {
    /// `gamma` for a radius to thickness ratio.
    pub fn value(&self, r_over_t: f64) -> Result<f64, MetallicError> {
        positive("R/t", r_over_t)?;
        let empirical = |c: f64| -> Result<f64, MetallicError> {
            check("R/t", r_over_t, r_over_t < 1500.0, "below 1500 for SP-8007")?;
            Ok(1.0 - c * (1.0 - (-r_over_t.sqrt() / 16.0).exp()))
        };
        match *self {
            Knockdown::Factor(g) => {
                check(
                    "knock-down factor",
                    g,
                    g > 0.0 && g <= 1.0,
                    "above 0 and at most 1",
                )?;
                Ok(g)
            }
            Knockdown::Sp8007Axial => empirical(0.901),
            Knockdown::Sp8007Bending => empirical(0.731),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CylinderBuckling {
    /// `1 / sqrt(3 (1 - nu^2))`.
    pub coefficient: f64,
    /// `coefficient E t / R`.
    pub classical_stress: f64,
    pub knockdown: f64,
    pub eta: f64,
    /// `eta * knockdown * classical_stress`.
    pub stress: f64,
}

/// Axial buckling of a moderately long thin cylinder:
/// `s = gamma E t / (R sqrt(3 (1 - nu^2)))` (Lorenz, Timoshenko). Very short
/// (plate-like) and very long (Euler) cylinders are outside its range.
pub fn cylinder_axial(
    e: f64,
    nu: f64,
    radius: f64,
    thickness: f64,
    knockdown: Knockdown,
    plasticity: Option<&Plasticity>,
) -> Result<CylinderBuckling, MetallicError> {
    positive("elastic modulus", e)?;
    poisson("Poisson ratio", nu)?;
    positive("radius", radius)?;
    positive("thickness", thickness)?;
    let coefficient = 1.0 / (3.0 * (1.0 - nu * nu)).sqrt();
    let classical = coefficient * e * thickness / radius;
    let gamma = knockdown.value(radius / thickness)?;
    let (stress, eta) = match plasticity {
        Some(p) => p.solve(gamma * classical, nu, 1.0)?,
        None => (gamma * classical, 1.0),
    };
    Ok(CylinderBuckling {
        coefficient,
        classical_stress: classical,
        knockdown: gamma,
        eta,
        stress,
    })
}

/// Cylindrical panel: axial length `a`, arc width `b`, simply supported.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvedPanel {
    pub a: f64,
    pub b: f64,
    pub radius: f64,
    pub thickness: f64,
    pub e: f64,
    pub nu: f64,
}

impl CurvedPanel {
    fn validate(&self) -> Result<(), MetallicError> {
        positive("panel length a", self.a)?;
        positive("panel width b", self.b)?;
        positive("radius", self.radius)?;
        positive("thickness", self.thickness)?;
        positive("elastic modulus", self.e)?;
        poisson("Poisson ratio", self.nu)
    }

    /// Batdorf parameter `Z = b^2 sqrt(1 - nu^2) / (R t)`.
    pub fn batdorf_z(&self) -> Result<f64, MetallicError> {
        self.validate()?;
        Ok(self.b * self.b * (1.0 - self.nu * self.nu).sqrt() / (self.radius * self.thickness))
    }

    /// Modal stiffness per unit area of `sin sin` with wave numbers `al`, `be`
    /// (Donnell): `D (al^2+be^2)^2 + E t al^4 / (R^2 (al^2+be^2)^2)`.
    fn stiffness(&self, al: f64, be: f64) -> f64 {
        let t = self.thickness;
        let d = self.e * t.powi(3) / (12.0 * (1.0 - self.nu * self.nu));
        let s = (al * al + be * be).powi(2);
        d * s + self.e * t * al.powi(4) / (self.radius * self.radius * s)
    }

    /// Flat plate compression stress, `k = min_m (m b/a + a/(m b))^2`.
    fn flat_compression(&self) -> f64 {
        let r = self.a / self.b;
        let m = r.floor().max(1.0);
        let k = [m, m + 1.0]
            .iter()
            .map(|m| (m / r + r / m).powi(2))
            .fold(f64::INFINITY, f64::min);
        k * PI * PI * self.e / (12.0 * (1.0 - self.nu * self.nu))
            * (self.thickness / self.b).powi(2)
    }
}

/// How curvature is credited in compression.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CurvedCompression {
    /// Linear Donnell theory for the simply supported panel (Batdorf, NACA TR
    /// 874), times the knock-down, not below the flat plate.
    DonnellLinear(Knockdown),
    /// The larger of the flat plate and the knocked-down full cylinder.
    FlatOrCylinder(Knockdown),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvedResult {
    pub batdorf_z: f64,
    /// Flat plate of the same size.
    pub flat_stress: f64,
    /// Curved value before the knock-down.
    pub curved_stress: f64,
    pub knockdown: f64,
    /// `max(flat_stress, knockdown * curved_stress)`.
    pub stress: f64,
}

/// Axial compression buckling of a curved panel. Elastic.
pub fn curved_compression(
    panel: &CurvedPanel,
    method: CurvedCompression,
) -> Result<CurvedResult, MetallicError> {
    let z = panel.batdorf_z()?;
    let flat = panel.flat_compression();
    let (curved, knockdown) = match method {
        CurvedCompression::DonnellLinear(g) => {
            let scale = (panel.radius * panel.thickness).sqrt();
            let count = |len: f64| (len / scale).ceil().min(2000.0) as u32 + 10;
            let mut best = f64::INFINITY;
            for m in 1..=count(panel.a) {
                let al = f64::from(m) * PI / panel.a;
                for n in 1..=count(panel.b) {
                    let be = f64::from(n) * PI / panel.b;
                    best = best.min(panel.stiffness(al, be) / (panel.thickness * al * al));
                }
            }
            (best, g)
        }
        CurvedCompression::FlatOrCylinder(g) => (
            panel.e * panel.thickness / (panel.radius * (3.0 * (1.0 - panel.nu * panel.nu)).sqrt()),
            g,
        ),
    };
    let gamma = knockdown.value(panel.radius / panel.thickness)?;
    Ok(CurvedResult {
        batdorf_z: z,
        flat_stress: flat,
        curved_stress: curved,
        knockdown: gamma,
        stress: flat.max(gamma * curved),
    })
}

/// Shear buckling of a simply supported curved panel by a Galerkin solution of
/// linear Donnell theory with `terms` sine functions across the short side
/// (8 to 12 is enough; the count along the long side is scaled by the aspect
/// ratio). The result is `max(flat, knockdown * curved)`; stresses are shear
/// stresses. A large radius gives the flat plate value.
pub fn curved_shear(
    panel: &CurvedPanel,
    knockdown: Knockdown,
    terms: usize,
) -> Result<CurvedResult, MetallicError> {
    let z = panel.batdorf_z()?;
    check(
        "number of terms",
        terms as f64,
        (2..=16).contains(&terms),
        "from 2 to 16",
    )?;
    let gamma = knockdown.value(panel.radius / panel.thickness)?;
    let short = panel.a.min(panel.b);
    let count = |len: f64| ((terms as f64 * (len / short).sqrt()).ceil() as usize).min(24);
    let (nx, ny) = (count(panel.a), count(panel.b));
    let solve = |p: &CurvedPanel| {
        let modes: Vec<(f64, f64)> = (1..=nx)
            .flat_map(|m| (1..=ny).map(move |n| (m as f64, n as f64)))
            .collect();
        let k: Vec<f64> = modes
            .iter()
            .map(|&(m, n)| p.a * p.b / 4.0 * p.stiffness(m * PI / p.a, n * PI / p.b))
            .collect();
        let size = modes.len();
        let mut g = vec![0.0; size * size];
        for (i, &(m, n)) in modes.iter().enumerate() {
            for (j, &(r, s)) in modes.iter().enumerate() {
                if (m + r) % 2.0 == 1.0 && (n + s) % 2.0 == 1.0 {
                    let v = 4.0 * m * n * r * s / ((r * r - m * m) * (n * n - s * s));
                    g[i * size + j] = 2.0 * v / (k[i] * k[j]).sqrt();
                }
            }
        }
        1.0 / (largest_eigenvalue(g, size) * p.thickness)
    };
    let curved = solve(panel);
    let flat = solve(&CurvedPanel {
        radius: f64::MAX.sqrt(),
        ..*panel
    });
    Ok(CurvedResult {
        batdorf_z: z,
        flat_stress: flat,
        curved_stress: curved,
        knockdown: gamma,
        stress: flat.max(gamma * curved),
    })
}
