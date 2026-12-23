//! Ply elastic properties and strengths.

use serde::{Deserialize, Serialize};
use sf_model::types::MaterialData;

use crate::error::{invalid, require_finite, require_positive};
use crate::LamError;

/// Elastic constants of one lamina in its material axes (1 = fibre, 2 = in-plane
/// transverse, 3 = through thickness).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lamina {
    /// Young's modulus along 1.
    pub e1: f64,
    /// Young's modulus along 2.
    pub e2: f64,
    /// Major Poisson ratio (strain 2 over strain 1 under stress 1).
    pub nu12: f64,
    /// In-plane shear modulus.
    pub g12: f64,
    /// Transverse shear modulus 1-3, if known.
    pub g13: Option<f64>,
    /// Transverse shear modulus 2-3, if known.
    pub g23: Option<f64>,
    /// Thermal expansion coefficients along 1 and 2.
    pub alpha: [f64; 2],
}

impl Lamina {
    /// An isotropic ply: `G = E / (2 (1 + nu))`.
    pub fn isotropic(e: f64, nu: f64, alpha: f64) -> Lamina {
        let g = e / (2.0 * (1.0 + nu));
        Lamina {
            e1: e,
            e2: e,
            nu12: nu,
            g12: g,
            g13: Some(g),
            g23: Some(g),
            alpha: [alpha, alpha],
        }
    }

    /// Check that the constants give a positive definite reduced stiffness:
    /// moduli positive and `1 - nu12^2 E2/E1 > 0`.
    pub fn validate(&self) -> Result<(), LamError> {
        require_positive(self.e1, "E1")?;
        require_positive(self.e2, "E2")?;
        require_positive(self.g12, "G12")?;
        require_finite(&[self.nu12, self.alpha[0], self.alpha[1]], "nu12/alpha")?;
        if let Some(g) = self.g13 {
            require_positive(g, "G13")?;
        }
        if let Some(g) = self.g23 {
            require_positive(g, "G23")?;
        }
        if 1.0 - self.nu12 * self.nu12 * self.e2 / self.e1 <= 0.0 {
            return invalid(format!(
                "nu12 = {} is too large: 1 - nu12*nu21 must be positive",
                self.nu12
            ));
        }
        Ok(())
    }

    /// Elastic constants from a model material (`Isotropic` or `Orthotropic2d`).
    /// For isotropic materials two of E, G, nu suffice. MAT8 transverse shear
    /// moduli of 0 mean "not given".
    pub fn from_material(data: &MaterialData) -> Result<Lamina, LamError> {
        let lamina = match data {
            MaterialData::Isotropic {
                e, g, nu, alpha, ..
            } => {
                let (e, nu) = match (*e, *g, *nu) {
                    (Some(e), _, Some(nu)) => (e, nu),
                    (Some(e), Some(g), None) => (e, e / (2.0 * g) - 1.0),
                    (None, Some(g), Some(nu)) => (2.0 * g * (1.0 + nu), nu),
                    _ => {
                        return Err(LamError::MissingData(
                            "isotropic material needs two of E, G, nu".into(),
                        ))
                    }
                };
                let mut l = Lamina::isotropic(e, nu, *alpha);
                // A G given on the material is used as written (as MAT1 does).
                if let Some(g) = *g {
                    l.g12 = g;
                    l.g13 = Some(g);
                    l.g23 = Some(g);
                }
                l
            }
            MaterialData::Orthotropic2d {
                e1,
                e2,
                nu12,
                g12,
                g1z,
                g2z,
                alpha,
                ..
            } => Lamina {
                e1: *e1,
                e2: *e2,
                nu12: *nu12,
                g12: *g12,
                g13: (*g1z != 0.0).then_some(*g1z),
                g23: (*g2z != 0.0).then_some(*g2z),
                alpha: *alpha,
            },
            _ => {
                return Err(LamError::Unsupported(
                    "laminate plies must use an isotropic or 2D orthotropic material".into(),
                ))
            }
        };
        lamina.validate()?;
        Ok(lamina)
    }
}

/// Strain allowables for the maximum strain criterion, all positive magnitudes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct StrainAllowables {
    /// Fibre tension strain.
    pub e1t: f64,
    /// Fibre compression strain.
    pub e1c: f64,
    /// Transverse tension strain.
    pub e2t: f64,
    /// Transverse compression strain.
    pub e2c: f64,
    /// Engineering shear strain.
    pub g12: f64,
}

/// Lamina strengths in material axes, all positive magnitudes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Strengths {
    /// Fibre tension.
    pub xt: f64,
    /// Fibre compression.
    pub xc: f64,
    /// Transverse tension.
    pub yt: f64,
    /// Transverse compression.
    pub yc: f64,
    /// In-plane shear.
    pub s: f64,
    /// Transverse shear strength S23 (Hashin matrix compression). `None` uses `yc / 2`.
    pub s23: Option<f64>,
    /// Strain allowables. `None` derives them as strength / modulus.
    pub strain: Option<StrainAllowables>,
}

impl Strengths {
    /// Strengths with `s23` and strain allowables left to their defaults.
    pub fn new(xt: f64, xc: f64, yt: f64, yc: f64, s: f64) -> Strengths {
        Strengths {
            xt,
            xc,
            yt,
            yc,
            s,
            s23: None,
            strain: None,
        }
    }

    /// All values must be positive.
    pub fn validate(&self) -> Result<(), LamError> {
        require_positive(self.xt, "Xt")?;
        require_positive(self.xc, "Xc")?;
        require_positive(self.yt, "Yt")?;
        require_positive(self.yc, "Yc")?;
        require_positive(self.s, "S")?;
        if let Some(s23) = self.s23 {
            require_positive(s23, "S23")?;
        }
        if let Some(e) = self.strain {
            for (v, n) in [
                (e.e1t, "e1t"),
                (e.e1c, "e1c"),
                (e.e2t, "e2t"),
                (e.e2c, "e2c"),
                (e.g12, "g12 strain"),
            ] {
                require_positive(v, n)?;
            }
        }
        Ok(())
    }

    /// Strengths stored on a model material, or `None` when any of the needed
    /// values is zero (not given). MAT1 gives (tension, compression, shear),
    /// used for both directions. Signs are dropped (magnitudes).
    pub fn from_material(data: &MaterialData) -> Option<Strengths> {
        let v = match data {
            MaterialData::Orthotropic2d { allowables, .. } => *allowables,
            MaterialData::Isotropic {
                allowables: [t, c, s],
                ..
            } => [*t, *c, *t, *c, *s],
            _ => return None,
        };
        if v.contains(&0.0) {
            return None;
        }
        Some(Strengths::new(
            v[0].abs(),
            v[1].abs(),
            v[2].abs(),
            v[3].abs(),
            v[4].abs(),
        ))
    }
}
