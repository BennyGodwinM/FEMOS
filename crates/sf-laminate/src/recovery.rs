//! Ply strain and stress recovery.

use serde::{Deserialize, Serialize};

use crate::error::require_finite;
use crate::laminate::{strain_transform, stress_transform};
use crate::math::{add, mul, sub};
use crate::{LamError, Laminate, PlyLayer, ThermalResultants};

/// Position through a ply.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum PlyLocation {
    /// The -z face of the ply.
    Bottom,
    /// Mid-thickness.
    Middle,
    /// The +z face of the ply.
    Top,
}

/// Stress and strain at one point of one ply. Shear strains are engineering strains.
///
/// `stress_xy = stress_load_xy + stress_residual_xy`: the load part is
/// proportional to the applied resultants; the residual part is the thermal
/// self-stress, which does not scale with load. `elastic_strain = strain - alpha ΔT`
/// is the strain that produces stress.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct PointState {
    /// Where in the ply.
    pub location: PlyLocation,
    /// z coordinate.
    pub z: f64,
    /// Total strain in laminate axes (x, y, xy): `eps0 + z kappa`.
    pub strain_xy: [f64; 3],
    /// Total strain in material axes (1, 2, 12).
    pub strain_12: [f64; 3],
    /// Stress in laminate axes (x, y, xy).
    pub stress_xy: [f64; 3],
    /// Stress in material axes (1, 2, 12).
    pub stress_12: [f64; 3],
    /// Load part of the material-axis stress.
    pub load_stress_12: [f64; 3],
    /// Residual (thermal) part of the material-axis stress.
    pub residual_stress_12: [f64; 3],
    /// Load part of the elastic material-axis strain.
    pub load_strain_12: [f64; 3],
    /// Residual part of the elastic material-axis strain.
    pub residual_strain_12: [f64; 3],
}

/// Results for one ply.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct PlyState {
    /// Ply index, 0 = bottom ply.
    pub ply: usize,
    /// Ply angle, degrees.
    pub angle: f64,
    /// Bottom, middle and top.
    pub points: [PointState; 3],
}

/// Laminate strain state and ply results.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Recovery {
    /// Total mid-plane (reference-plane) strains.
    pub eps0: [f64; 3],
    /// Total curvatures (engineering twist).
    pub kappa: [f64; 3],
    /// Mechanical resultants N that belong to this state.
    pub n: [f64; 3],
    /// Mechanical resultants M that belong to this state.
    pub m: [f64; 3],
    /// Temperature change used.
    pub delta_t: f64,
    /// Thermal resultants for that change.
    pub thermal: ThermalResultants,
    /// One entry per ply, bottom to top.
    pub plies: Vec<PlyState>,
}

/// Ply results from section resultants and a uniform temperature change:
/// `[eps0; kappa] = abd ([N; M] + [N_T; M_T])`,
/// `sigma = Qbar (eps0 + z kappa - alpha_bar ΔT)`.
pub fn recover_from_resultants(
    lam: &Laminate,
    n: [f64; 3],
    m: [f64; 3],
    delta_t: f64,
) -> Result<Recovery, LamError> {
    require_finite(&n, "N")?;
    require_finite(&m, "M")?;
    require_finite(&[delta_t], "temperature change")?;
    let load = lam.strains_from_resultants(n, m);
    Ok(build(lam, load, n, m, delta_t))
}

/// Ply results from total mid-plane strains and curvatures (and a temperature change).
pub fn recover_from_strains(
    lam: &Laminate,
    eps0: [f64; 3],
    kappa: [f64; 3],
    delta_t: f64,
) -> Result<Recovery, LamError> {
    require_finite(&eps0, "mid-plane strain")?;
    require_finite(&kappa, "curvature")?;
    require_finite(&[delta_t], "temperature change")?;
    let t = lam.thermal_resultants(delta_t);
    let (et, kt) = lam.strains_from_resultants(t.n, t.m);
    let load = (sub(&eps0, &et), sub(&kappa, &kt));
    let (n, m) = lam.resultants_from_strains(load.0, load.1);
    Ok(build(lam, load, n, m, delta_t))
}

fn build(
    lam: &Laminate,
    load: ([f64; 3], [f64; 3]),
    n: [f64; 3],
    m: [f64; 3],
    delta_t: f64,
) -> Recovery {
    let thermal = lam.thermal_resultants(delta_t);
    let (et, kt) = lam.strains_from_resultants(thermal.n, thermal.m);
    let eps0 = add(&load.0, &et);
    let kappa = add(&load.1, &kt);
    let plies = lam
        .plies
        .iter()
        .enumerate()
        .map(|(i, p)| PlyState {
            ply: i,
            angle: p.def.angle,
            points: [
                point(p, PlyLocation::Bottom, p.z_bottom, load, (et, kt), delta_t),
                point(
                    p,
                    PlyLocation::Middle,
                    0.5 * (p.z_bottom + p.z_top),
                    load,
                    (et, kt),
                    delta_t,
                ),
                point(p, PlyLocation::Top, p.z_top, load, (et, kt), delta_t),
            ],
        })
        .collect();
    Recovery {
        eps0,
        kappa,
        n,
        m,
        delta_t,
        thermal,
        plies,
    }
}

fn point(
    p: &PlyLayer,
    location: PlyLocation,
    z: f64,
    load: ([f64; 3], [f64; 3]),
    thermal: ([f64; 3], [f64; 3]),
    delta_t: f64,
) -> PointState {
    let at = |s: ([f64; 3], [f64; 3])| -> [f64; 3] { std::array::from_fn(|i| s.0[i] + z * s.1[i]) };
    let load_xy = at(load);
    let free: [f64; 3] = std::array::from_fn(|i| p.alpha_bar[i] * delta_t);
    let thermal_xy = at(thermal);
    let residual_xy = sub(&thermal_xy, &free);
    let strain_xy = add(&load_xy, &thermal_xy);
    let te = strain_transform(p.def.angle);
    let ts = stress_transform(p.def.angle);
    let load_stress = mul(&p.qbar, &load_xy);
    let residual_stress = mul(&p.qbar, &residual_xy);
    let stress_xy = add(&load_stress, &residual_stress);
    PointState {
        location,
        z,
        strain_xy,
        strain_12: mul(&te, &strain_xy),
        stress_xy,
        stress_12: mul(&ts, &stress_xy),
        load_stress_12: mul(&ts, &load_stress),
        residual_stress_12: mul(&ts, &residual_stress),
        load_strain_12: mul(&te, &load_xy),
        residual_strain_12: mul(&te, &residual_xy),
    }
}
