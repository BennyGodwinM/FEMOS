//! Derived material constants.

use crate::types::MaterialData;

/// The three isotropic elastic constants, related by E = 2G(1 + nu).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct IsotropicConstants {
    /// Young's modulus.
    pub e: f64,
    /// Shear modulus.
    pub g: f64,
    /// Poisson's ratio.
    pub nu: f64,
}

/// Completes E, G and nu from any two of them. Given values are returned
/// unchanged, even if all three are given and disagree. `None` when fewer than
/// two are given or the missing one is undefined (zero G, or nu = -1).
pub fn resolve_isotropic(
    e: Option<f64>,
    g: Option<f64>,
    nu: Option<f64>,
) -> Option<IsotropicConstants> {
    let (e, g, nu) = match (e, g, nu) {
        (Some(e), Some(g), Some(nu)) => (e, g, nu),
        (Some(e), Some(g), None) => (e, g, e / (2.0 * g) - 1.0),
        (Some(e), None, Some(nu)) => (e, e / (2.0 * (1.0 + nu)), nu),
        (None, Some(g), Some(nu)) => (2.0 * g * (1.0 + nu), g, nu),
        _ => return None,
    };
    (e.is_finite() && g.is_finite() && nu.is_finite()).then_some(IsotropicConstants { e, g, nu })
}

impl MaterialData {
    /// E, G and nu of an isotropic material; `None` for other material types
    /// or when they cannot be resolved.
    pub fn isotropic_constants(&self) -> Option<IsotropicConstants> {
        match *self {
            MaterialData::Isotropic { e, g, nu, .. } => resolve_isotropic(e, g, nu),
            _ => None,
        }
    }

    /// Mass density.
    pub fn density(&self) -> f64 {
        match *self {
            MaterialData::Isotropic { rho, .. }
            | MaterialData::Orthotropic2d { rho, .. }
            | MaterialData::Anisotropic2d { rho, .. }
            | MaterialData::Orthotropic3d { rho, .. } => rho,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_constant_follows() {
        let want = IsotropicConstants {
            e: 260.0,
            g: 100.0,
            nu: 0.3,
        };
        for (e, g, nu) in [
            (Some(260.0), Some(100.0), None),
            (Some(260.0), None, Some(0.3)),
            (None, Some(100.0), Some(0.3)),
        ] {
            let c = resolve_isotropic(e, g, nu).unwrap();
            assert!(
                (c.e - want.e).abs() < 1e-12
                    && (c.g - want.g).abs() < 1e-12
                    && (c.nu - want.nu).abs() < 1e-12
            );
        }
        assert_eq!(resolve_isotropic(Some(1.0), None, None), None);
        assert_eq!(resolve_isotropic(Some(1.0), Some(0.0), None), None);
        assert_eq!(resolve_isotropic(Some(1.0), None, Some(-1.0)), None);
    }
}
