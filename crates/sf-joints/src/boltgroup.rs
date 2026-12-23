//! Load distribution in a fastener group on a rigid plate.
//!
//! The fasteners lie in the plane `z = 0`. In-plane loads are shared by the
//! elastic (instantaneous-centre free) method; out-of-plane loads by the
//! linear rigid-plate method.

use crate::{finite, non_negative, positive, JointError};
use serde::{Deserialize, Serialize};

/// One fastener of a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GroupFastener {
    pub x: f64,
    pub y: f64,
    /// Shear stiffness or area weight (> 0).
    pub shear_weight: f64,
    /// Axial stiffness or area weight (>= 0; 0 takes no tension).
    pub tension_weight: f64,
}

impl GroupFastener {
    /// Fastener at `(x, y)` with unit weights.
    pub fn new(x: f64, y: f64) -> Self {
        GroupFastener {
            x,
            y,
            shear_weight: 1.0,
            tension_weight: 1.0,
        }
    }
}

/// Resultant applied to the group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct GroupLoad {
    /// `[Fx, Fy, Fz]`; positive `Fz` pulls the fasteners in tension.
    pub force: [f64; 3],
    /// `[Mx, My, Mz]` about `point`, right-hand rule.
    pub moment: [f64; 3],
    /// Point of application `[x, y, z]`; the fastener plane is `z = 0`.
    pub point: [f64; 3],
}

/// Load on one fastener (the load the applied resultant puts into it).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FastenerShare {
    /// Distance from the shear centroid.
    pub radius: f64,
    pub direct_shear: [f64; 2],
    pub torsional_shear: [f64; 2],
    /// Sum of direct and torsional shear.
    pub shear: [f64; 2],
    pub shear_resultant: f64,
    /// Axial load, tension positive.
    pub tension: f64,
    /// `sqrt(shear² + tension²)`.
    pub resultant: f64,
}

/// Resultant of the fastener loads about the load point, and the error.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Equilibrium {
    pub force: [f64; 3],
    pub moment: [f64; 3],
    /// Fastener resultant minus applied.
    pub force_residual: [f64; 3],
    pub moment_residual: [f64; 3],
}

/// Solution of a bolt group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoltGroup {
    pub shear_centroid: [f64; 2],
    /// Equal to the shear centroid when no fastener takes tension.
    pub tension_centroid: [f64; 2],
    /// Polar inertia `J = Σ ks r²`.
    pub polar_inertia: f64,
    /// `[Σ kt x², Σ kt y², Σ kt x y]` about the tension centroid.
    pub tension_inertia: [f64; 3],
    /// Torsion about the shear centroid.
    pub torsion: f64,
    /// `[Mx, My]` about the tension centroid.
    pub bending: [f64; 2],
    pub shares: Vec<FastenerShare>,
    /// Indices of the largest shear, tension and resultant.
    pub max_shear: usize,
    pub max_tension: usize,
    pub max_resultant: usize,
    pub equilibrium: Equilibrium,
}

/// Distributes `load` over `fasteners`.
///
/// Shear: `Vi = (ki/Σk) F + T ki (-dy_i, dx_i)/J`, with `T` the torsion about
/// the `k`-weighted centroid. Tension: `Ti = kt_i (a + b dx_i + c dy_i)` with
/// `ΣTi = Fz`, `ΣTi dy_i = Mx`, `-ΣTi dx_i = My` about the `kt`-weighted
/// centroid. Compression under part of the plate is returned as negative
/// tension (no prying or contact).
pub fn solve_bolt_group(
    fasteners: &[GroupFastener],
    load: &GroupLoad,
) -> Result<BoltGroup, JointError> {
    if fasteners.is_empty() {
        return Err(JointError::Unsolvable(
            "the fastener pattern is empty".into(),
        ));
    }
    for p in fasteners {
        finite("fastener x", p.x)?;
        finite("fastener y", p.y)?;
        positive("shear weight", p.shear_weight)?;
        non_negative("tension weight", p.tension_weight)?;
    }
    for i in 0..3 {
        finite("applied force", load.force[i])?;
        finite("applied moment", load.moment[i])?;
        finite("load point", load.point[i])?;
    }
    let centroid = |w: &dyn Fn(&GroupFastener) -> f64| {
        let total: f64 = fasteners.iter().map(w).sum();
        let cx = fasteners.iter().map(|p| w(p) * p.x).sum::<f64>() / total;
        let cy = fasteners.iter().map(|p| w(p) * p.y).sum::<f64>() / total;
        (total, [cx, cy])
    };
    let size = fasteners
        .iter()
        .flat_map(|a| fasteners.iter().map(move |b| (a.x - b.x).hypot(a.y - b.y)))
        .fold(0.0_f64, f64::max);

    let [fx, fy, fz] = load.force;
    let [mx, my, mz] = load.moment;
    let [px, py, pz] = load.point;
    // Moment scale used to decide whether an unreactable moment is round-off.
    let scale = mx.abs().max(my.abs()).max(mz.abs())
        + fx.abs().max(fy.abs()).max(fz.abs()) * (size + px.abs() + py.abs() + pz.abs());
    let negligible = 1e-10 * scale;

    let (ks, sc) = centroid(&|p| p.shear_weight);
    let j: f64 = fasteners
        .iter()
        .map(|p| p.shear_weight * ((p.x - sc[0]).powi(2) + (p.y - sc[1]).powi(2)))
        .sum();
    let torsion = mz + (px - sc[0]) * fy - (py - sc[1]) * fx;
    let has_spread = j > 1e-20 * ks * size.max(1e-300).powi(2) && size > 0.0;
    if !has_spread && torsion.abs() > negligible {
        return Err(JointError::Unsolvable(
            "torsion cannot be reacted: all fasteners are at one point".into(),
        ));
    }

    let kt_total: f64 = fasteners.iter().map(|p| p.tension_weight).sum();
    let tc = if kt_total > 0.0 {
        centroid(&|p| p.tension_weight).1
    } else {
        sc
    };
    let (rx, ry) = (px - tc[0], py - tc[1]);
    let bx = mx + ry * fz - pz * fy;
    let by = my + pz * fx - rx * fz;
    let mut ixx = 0.0;
    let mut iyy = 0.0;
    let mut ixy = 0.0;
    for p in fasteners {
        let (x, y) = (p.x - tc[0], p.y - tc[1]);
        ixx += p.tension_weight * x * x;
        iyy += p.tension_weight * y * y;
        ixy += p.tension_weight * x * y;
    }
    // Plane T = kt (a + gx x + gy y).
    let (mut a, mut gx, mut gy) = (0.0, 0.0, 0.0);
    if kt_total > 0.0 {
        a = fz / kt_total;
        let trace = ixx + iyy;
        let det = ixx * iyy - ixy * ixy;
        if trace <= 1e-20 * kt_total * size.powi(2) || size == 0.0 {
            if bx.abs().max(by.abs()) > negligible {
                return Err(JointError::Unsolvable(
                    "bending cannot be reacted: the tension fasteners are at one point".into(),
                ));
            }
        } else if det <= 1e-10 * trace * trace {
            // Collinear: only bending normal to the line can be reacted.
            let theta = 0.5 * (2.0 * ixy).atan2(ixx - iyy);
            let (ex, ey) = (theta.cos(), theta.sin());
            if (bx * ex + by * ey).abs() > negligible {
                return Err(JointError::Unsolvable(
                    "bending about the line of a collinear pattern cannot be reacted".into(),
                ));
            }
            let g = (bx * ey - by * ex) / trace;
            gx = g * ex;
            gy = g * ey;
        } else {
            // ixy gx + iyy gy = Mx ; ixx gx + ixy gy = -My
            gx = (-by * iyy - bx * ixy) / det;
            gy = (bx * ixx + by * ixy) / det;
        }
    } else if fz != 0.0 || bx.abs().max(by.abs()) > negligible {
        return Err(JointError::Unsolvable(
            "out-of-plane load but no fastener has a tension weight".into(),
        ));
    }

    let shares: Vec<FastenerShare> = fasteners
        .iter()
        .map(|p| {
            let (dx, dy) = (p.x - sc[0], p.y - sc[1]);
            let k = p.shear_weight;
            let direct = [k / ks * fx, k / ks * fy];
            let torsional = if has_spread {
                [-torsion * k * dy / j, torsion * k * dx / j]
            } else {
                [0.0, 0.0]
            };
            let shear = [direct[0] + torsional[0], direct[1] + torsional[1]];
            let v = shear[0].hypot(shear[1]);
            let t = p.tension_weight * (a + gx * (p.x - tc[0]) + gy * (p.y - tc[1]));
            FastenerShare {
                radius: dx.hypot(dy),
                direct_shear: direct,
                torsional_shear: torsional,
                shear,
                shear_resultant: v,
                tension: t,
                resultant: v.hypot(t),
            }
        })
        .collect();

    let mut force = [0.0; 3];
    let mut moment = [0.0; 3];
    for (p, s) in fasteners.iter().zip(&shares) {
        let f = [s.shear[0], s.shear[1], s.tension];
        let r = [p.x - px, p.y - py, -pz];
        for i in 0..3 {
            force[i] += f[i];
        }
        moment[0] += r[1] * f[2] - r[2] * f[1];
        moment[1] += r[2] * f[0] - r[0] * f[2];
        moment[2] += r[0] * f[1] - r[1] * f[0];
    }
    let equilibrium = Equilibrium {
        force,
        moment,
        force_residual: std::array::from_fn(|i| force[i] - load.force[i]),
        moment_residual: std::array::from_fn(|i| moment[i] - load.moment[i]),
    };
    let largest = |key: fn(&FastenerShare) -> f64| {
        let mut best = 0;
        for (i, s) in shares.iter().enumerate() {
            if key(s) > key(&shares[best]) {
                best = i;
            }
        }
        best
    };
    Ok(BoltGroup {
        shear_centroid: sc,
        tension_centroid: tc,
        polar_inertia: j,
        tension_inertia: [ixx, iyy, ixy],
        torsion,
        bending: [bx, by],
        max_shear: largest(|s| s.shear_resultant),
        max_tension: largest(|s| s.tension),
        max_resultant: largest(|s| s.resultant),
        shares,
        equilibrium,
    })
}
