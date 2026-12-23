//! Interlaminar shear from transverse shear resultants.
//!
//! Cylindrical bending: under Qx everything varies with x only, with
//! `dN/dx = 0` and `dM/dx = (Qx, 0, 0)`; under Qy likewise in y with
//! `dM/dy = (0, Qy, 0)`. Equilibrium then gives, from the free bottom face,
//! `tau_xz(z) = -∫ (dsigma_x/dx + dtau_xy/dy) dz`,
//! `tau_yz(z) = -∫ (dtau_xy/dx + dsigma_y/dy) dz`.

use serde::Serialize;

use crate::error::{require_finite, require_positive};
use crate::math::{add, mul};
use crate::{LamError, Laminate};

/// What a through-thickness station is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum StationKind {
    /// Outer face (stress is zero).
    FreeSurface,
    /// Interface between two plies.
    Interface,
    /// Mid-plane of a ply.
    PlyMiddle,
    /// Interior extremum inside a ply.
    Extremum,
}

/// Transverse shear at one z.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct ShearStation {
    /// z coordinate.
    pub z: f64,
    /// Ply that contains z (lower ply at an interface).
    pub ply: usize,
    /// Station kind.
    pub kind: StationKind,
    /// tau_xz.
    pub tau_xz: f64,
    /// tau_yz.
    pub tau_yz: f64,
    /// `sqrt(tau_xz^2 + tau_yz^2)`.
    pub resultant: f64,
}

/// Interlaminar shear distribution and margin.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct IlsResult {
    /// Qx used.
    pub qx: f64,
    /// Qy used.
    pub qy: f64,
    /// Stations, bottom to top.
    pub stations: Vec<ShearStation>,
    /// Station with the largest resultant.
    pub peak: ShearStation,
    /// Interface with the largest resultant (`None` for a single ply).
    pub peak_interface: Option<ShearStation>,
    /// Allowable used (`None` if not given).
    pub allowable: Option<f64>,
    /// Factor of safety used.
    pub factor_of_safety: f64,
    /// `allowable / peak` (infinite for zero shear).
    pub strength_ratio: Option<f64>,
    /// `strength_ratio / factor_of_safety - 1`.
    pub margin: Option<f64>,
}

/// tau (xz, yz) inside one ply: `t0 + g0 u + g1 u^2 / 2`, `u = z - z_bottom`.
struct PlyShear {
    t0: [f64; 2],
    g0: [f64; 2],
    g1: [f64; 2],
}

impl PlyShear {
    fn at(&self, u: f64) -> [f64; 2] {
        std::array::from_fn(|i| self.t0[i] + u * (self.g0[i] + 0.5 * u * self.g1[i]))
    }

    /// Points in (0, h) where tau_xz, tau_yz or the resultant may peak.
    fn extrema(&self, h: f64) -> Vec<f64> {
        let mut out: Vec<f64> = (0..2)
            .filter(|&i| self.g1[i] != 0.0)
            .map(|i| -self.g0[i] / self.g1[i])
            .filter(|u| *u > 0.0 && *u < h)
            .collect();
        // Half the derivative of tau_xz^2 + tau_yz^2 (a cubic in u).
        let slope = |u: f64| {
            let t = self.at(u);
            (0..2)
                .map(|i| t[i] * (self.g0[i] + self.g1[i] * u))
                .sum::<f64>()
        };
        const N: usize = 64;
        for k in 0..N {
            let (mut lo, mut hi) = (h * k as f64 / N as f64, h * (k + 1) as f64 / N as f64);
            if slope(lo) > 0.0 && slope(hi) <= 0.0 {
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    if slope(mid) > 0.0 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                out.push(0.5 * (lo + hi));
            }
        }
        out
    }
}

/// Through-thickness transverse shear for resultants `qx`, `qy`. The margin is
/// on the resultant `sqrt(tau_xz^2 + tau_yz^2)` against `allowable`.
pub fn interlaminar_shear(
    lam: &Laminate,
    qx: f64,
    qy: f64,
    allowable: Option<f64>,
    factor_of_safety: f64,
) -> Result<IlsResult, LamError> {
    require_finite(&[qx, qy], "Q")?;
    require_positive(factor_of_safety, "factor of safety")?;
    if let Some(f) = allowable {
        require_positive(f, "ILS allowable")?;
    }
    // Strain gradients d(eps0)/ds, d(kappa)/ds for s = x (from Qx) and y (from Qy).
    let gx = lam.strains_from_resultants([0.0; 3], [qx, 0.0, 0.0]);
    let gy = lam.strains_from_resultants([0.0; 3], [0.0, qy, 0.0]);

    let n = lam.plies.len();
    let mut stations: Vec<ShearStation> = Vec::new();
    let mut tau = [0.0; 2];
    let station = |z: f64, ply: usize, kind: StationKind, t: [f64; 2]| ShearStation {
        z,
        ply,
        kind,
        tau_xz: t[0],
        tau_yz: t[1],
        resultant: t[0].hypot(t[1]),
    };
    for (k, p) in lam.plies.iter().enumerate() {
        // d(tau_xz)/dz and d(tau_yz)/dz at height z.
        let grad = |z: f64| -> [f64; 2] {
            let at = |g: &([f64; 3], [f64; 3])| -> [f64; 3] {
                add(&g.0, &std::array::from_fn(|i| z * g.1[i]))
            };
            let dx = mul(&p.qbar, &at(&gx));
            let dy = mul(&p.qbar, &at(&gy));
            [-(dx[0] + dy[2]), -(dx[2] + dy[1])]
        };
        let h = p.z_top - p.z_bottom;
        let g0 = grad(p.z_bottom);
        let top = grad(p.z_top);
        let shear = PlyShear {
            t0: tau,
            g0,
            g1: std::array::from_fn(|i| (top[i] - g0[i]) / h),
        };
        if k == 0 {
            stations.push(station(p.z_bottom, 0, StationKind::FreeSurface, tau));
        }
        let mut inner: Vec<(f64, StationKind)> = shear
            .extrema(h)
            .into_iter()
            .map(|u| (u, StationKind::Extremum))
            .collect();
        inner.push((h / 2.0, StationKind::PlyMiddle));
        inner.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (u, kind) in inner {
            stations.push(station(p.z_bottom + u, k, kind, shear.at(u)));
        }
        tau = shear.at(h);
        let kind = if k + 1 == n {
            StationKind::FreeSurface
        } else {
            StationKind::Interface
        };
        stations.push(station(p.z_top, k, kind, tau));
    }

    let largest = |it: &mut dyn Iterator<Item = &ShearStation>| {
        it.fold(None::<ShearStation>, |best, s| match best {
            Some(b) if b.resultant >= s.resultant => Some(b),
            _ => Some(*s),
        })
    };
    let Some(peak) = largest(&mut stations.iter()) else {
        return Err(LamError::InvalidInput("laminate has no plies".into()));
    };
    let peak_interface = largest(&mut stations.iter().filter(|s| s.kind == StationKind::Interface));
    let strength_ratio = allowable.map(|f| {
        if peak.resultant > 0.0 {
            f / peak.resultant
        } else {
            f64::INFINITY
        }
    });
    Ok(IlsResult {
        qx,
        qy,
        stations,
        peak,
        peak_interface,
        allowable,
        factor_of_safety,
        strength_ratio,
        margin: strength_ratio.map(|r| r / factor_of_safety - 1.0),
    })
}
