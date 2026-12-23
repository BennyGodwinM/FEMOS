//! Classical lamination theory.

use serde::{Deserialize, Serialize};

use crate::error::{invalid, require_finite, require_positive};
use crate::math::{invert, mul, M3, V3};
use crate::{LamError, Lamina, Strengths};

/// One ply of a stack. Plies are listed from the bottom (-z) face to the top.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlyDef {
    /// Elastic constants.
    pub lamina: Lamina,
    /// Strengths, needed only for failure checks.
    pub strengths: Option<Strengths>,
    /// Ply thickness.
    pub thickness: f64,
    /// Angle of the material 1 axis from the laminate x axis, degrees,
    /// positive counter-clockwise about +z.
    pub angle: f64,
}

/// A ply placed in the laminate, with its stiffnesses.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct PlyLayer {
    /// The ply as given.
    pub def: PlyDef,
    /// z of the bottom face.
    pub z_bottom: f64,
    /// z of the top face.
    pub z_top: f64,
    /// Reduced stiffness in material axes, order (1, 2, 12).
    pub q: [[f64; 3]; 3],
    /// Reduced stiffness in laminate axes, order (x, y, xy).
    pub qbar: [[f64; 3]; 3],
    /// Thermal expansion in laminate axes (x, y, engineering xy).
    pub alpha_bar: [f64; 3],
}

/// Membrane, coupling and bending stiffnesses about the reference plane.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct Abd {
    /// `A = Σ Qbar (z_k - z_{k-1})`.
    pub a: [[f64; 3]; 3],
    /// `B = Σ Qbar (z_k^2 - z_{k-1}^2) / 2`.
    pub b: [[f64; 3]; 3],
    /// `D = Σ Qbar (z_k^3 - z_{k-1}^3) / 3`.
    pub d: [[f64; 3]; 3],
}

/// Blocks of the inverse: `[eps0; kappa] = [a b; b^T d] [N; M]`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct Compliance {
    /// Membrane compliance.
    pub a: [[f64; 3]; 3],
    /// Coupling compliance (upper right block; not symmetric in general).
    pub b: [[f64; 3]; 3],
    /// Bending compliance.
    pub d: [[f64; 3]; 3],
}

/// Transverse shear stiffness, order (xz, yz).
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct ShearStiffness {
    /// Shear correction factor used.
    pub correction: f64,
    /// `[Qx; Qy] = A_s [gamma_xz; gamma_yz]`, `A_s = k Σ Gbar (z_k - z_{k-1})`.
    pub a_s: [[f64; 2]; 2],
}

/// Equivalent homogeneous constants, computed about the mid-plane (independent of z0).
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct EngineeringConstants {
    /// `1 / (h a11)`.
    pub ex: f64,
    /// `1 / (h a22)`.
    pub ey: f64,
    /// `1 / (h a66)`.
    pub gxy: f64,
    /// `-a12 / a11`.
    pub nu_xy: f64,
    /// `12 / (h^3 d11)`.
    pub ex_flex: f64,
    /// `12 / (h^3 d22)`.
    pub ey_flex: f64,
    /// `12 / (h^3 d66)`.
    pub gxy_flex: f64,
    /// `-d12 / d11`.
    pub nu_xy_flex: f64,
    /// Mid-plane B is zero. When false the constants are only apparent values
    /// (they assume the coupled curvatures/strains are free to occur).
    pub symmetric: bool,
    /// A16 = A26 = 0. When false, extension also shears the laminate.
    pub balanced: bool,
}

/// Thermal resultants `N_T = ∫Qbar alpha_bar ΔT dz`, `M_T = ∫Qbar alpha_bar ΔT z dz`.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize)]
pub struct ThermalResultants {
    /// Membrane.
    pub n: [f64; 3],
    /// Bending.
    pub m: [f64; 3],
}

/// A validated stack with its stiffnesses.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Laminate {
    /// Plies, bottom to top.
    pub plies: Vec<PlyLayer>,
    /// z of the bottom face (distance from the reference plane).
    pub z0: f64,
    /// Total thickness h.
    pub thickness: f64,
    /// Stiffnesses about the reference plane.
    pub abd: Abd,
    /// Inverse of the 6x6 ABD matrix.
    pub compliance: Compliance,
}

/// Expand a PCOMP-style layup option. `""` keeps the list; `"SYM"` takes it as
/// the bottom half and mirrors it: `[p1 .. pn, pn .. p1]`. Other options are
/// rejected.
pub fn expand_layup<T: Clone>(plies: &[T], layup: &str) -> Result<Vec<T>, LamError> {
    match layup.trim().to_ascii_uppercase().as_str() {
        "" => Ok(plies.to_vec()),
        "SYM" => Ok(plies.iter().chain(plies.iter().rev()).cloned().collect()),
        other => Err(LamError::Unsupported(format!("layup option {other}"))),
    }
}

/// cos and sin of an angle in degrees, exact at multiples of 90.
pub(crate) fn cos_sin(deg: f64) -> (f64, f64) {
    let a = deg.rem_euclid(360.0);
    if a == 0.0 {
        (1.0, 0.0)
    } else if a == 90.0 {
        (0.0, 1.0)
    } else if a == 180.0 {
        (-1.0, 0.0)
    } else if a == 270.0 {
        (0.0, -1.0)
    } else {
        let r = a.to_radians();
        (r.cos(), r.sin())
    }
}

/// Strain transformation laminate to material axes (engineering shear):
/// `eps_12 = T_e eps_xy`.
pub(crate) fn strain_transform(angle: f64) -> M3 {
    let (c, s) = cos_sin(angle);
    [
        [c * c, s * s, s * c],
        [s * s, c * c, -s * c],
        [-2.0 * s * c, 2.0 * s * c, c * c - s * s],
    ]
}

/// Stress transformation laminate to material axes: `sigma_12 = T sigma_xy`.
pub(crate) fn stress_transform(angle: f64) -> M3 {
    let (c, s) = cos_sin(angle);
    [
        [c * c, s * s, 2.0 * s * c],
        [s * s, c * c, -2.0 * s * c],
        [-s * c, s * c, c * c - s * s],
    ]
}

/// Plane stress reduced stiffness: `Q11 = E1/(1 - nu12 nu21)`,
/// `Q22 = E2/(1 - nu12 nu21)`, `Q12 = nu12 E2/(1 - nu12 nu21)`, `Q66 = G12`,
/// with `nu21 = nu12 E2/E1`.
pub fn reduced_stiffness(m: &Lamina) -> Result<[[f64; 3]; 3], LamError> {
    m.validate()?;
    let k = 1.0 - m.nu12 * m.nu12 * m.e2 / m.e1;
    let q12 = m.nu12 * m.e2 / k;
    Ok([
        [m.e1 / k, q12, 0.0],
        [q12, m.e2 / k, 0.0],
        [0.0, 0.0, m.g12],
    ])
}

/// `Qbar = T_e^T Q T_e` for a ply at `angle` degrees.
pub fn transformed_stiffness(q: &[[f64; 3]; 3], angle: f64) -> [[f64; 3]; 3] {
    let t = strain_transform(angle);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let mut v = 0.0;
            for k in 0..3 {
                for l in 0..3 {
                    v += t[k][i] * q[k][l] * t[l][j];
                }
            }
            v
        })
    })
}

impl Laminate {
    /// Build a laminate from plies listed bottom to top (already expanded).
    /// `z0` is the z of the bottom face; `None` puts the reference at mid-thickness.
    pub fn new(plies: &[PlyDef], z0: Option<f64>) -> Result<Laminate, LamError> {
        if plies.is_empty() {
            return invalid("laminate has no plies");
        }
        for p in plies {
            require_positive(p.thickness, "ply thickness")?;
            require_finite(&[p.angle], "ply angle")?;
        }
        let h: f64 = plies.iter().map(|p| p.thickness).sum();
        let z0 = z0.unwrap_or(-h / 2.0);
        require_finite(&[z0, h], "z0/thickness")?;
        let mut z = z0;
        let mut layers = Vec::with_capacity(plies.len());
        for p in plies {
            let q = reduced_stiffness(&p.lamina)?;
            if let Some(s) = &p.strengths {
                s.validate()?;
            }
            let (c, s) = cos_sin(p.angle);
            let [a1, a2] = p.lamina.alpha;
            layers.push(PlyLayer {
                def: *p,
                z_bottom: z,
                z_top: z + p.thickness,
                q,
                qbar: transformed_stiffness(&q, p.angle),
                alpha_bar: [
                    a1 * c * c + a2 * s * s,
                    a1 * s * s + a2 * c * c,
                    2.0 * s * c * (a1 - a2),
                ],
            });
            z += p.thickness;
        }
        let abd = assemble(&layers, 0.0);
        let compliance = invert_abd(&abd)?;
        Ok(Laminate {
            plies: layers,
            z0,
            thickness: h,
            abd,
            compliance,
        })
    }

    /// Mid-plane strains and curvatures for resultants `n`, `m` (no thermal part).
    pub fn strains_from_resultants(&self, n: [f64; 3], m: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let c = &self.compliance;
        let eps =
            std::array::from_fn(|i| (0..3).map(|j| c.a[i][j] * n[j] + c.b[i][j] * m[j]).sum());
        let kap =
            std::array::from_fn(|i| (0..3).map(|j| c.b[j][i] * n[j] + c.d[i][j] * m[j]).sum());
        (eps, kap)
    }

    /// `[N; M] = [A B; B D] [eps0; kappa]`.
    pub fn resultants_from_strains(&self, eps0: [f64; 3], kappa: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let s = &self.abd;
        let n = crate::math::add(&mul(&s.a, &eps0), &mul(&s.b, &kappa));
        let m = crate::math::add(&mul(&s.b, &eps0), &mul(&s.d, &kappa));
        (n, m)
    }

    /// Thermal resultants for a uniform temperature change from the stress-free state.
    pub fn thermal_resultants(&self, delta_t: f64) -> ThermalResultants {
        let mut t = ThermalResultants::default();
        for p in &self.plies {
            let s: V3 = mul(&p.qbar, &p.alpha_bar);
            let h1 = p.z_top - p.z_bottom;
            let h2 = (p.z_top * p.z_top - p.z_bottom * p.z_bottom) / 2.0;
            for i in 0..3 {
                t.n[i] += s[i] * delta_t * h1;
                t.m[i] += s[i] * delta_t * h2;
            }
        }
        t
    }

    /// Transverse shear stiffness with a shear correction factor (5/6 is the
    /// homogeneous-section value). Every ply needs G13 and G23.
    pub fn shear_stiffness(&self, correction: f64) -> Result<ShearStiffness, LamError> {
        require_positive(correction, "shear correction factor")?;
        let mut a = [[0.0; 2]; 2];
        for p in &self.plies {
            let (Some(g13), Some(g23)) = (p.def.lamina.g13, p.def.lamina.g23) else {
                return Err(LamError::MissingData(
                    "transverse shear moduli G13, G23".into(),
                ));
            };
            let (c, s) = cos_sin(p.def.angle);
            let t = correction * p.def.thickness;
            a[0][0] += t * (g13 * c * c + g23 * s * s);
            a[1][1] += t * (g13 * s * s + g23 * c * c);
            a[0][1] += t * (g13 - g23) * s * c;
        }
        a[1][0] = a[0][1];
        Ok(ShearStiffness { correction, a_s: a })
    }

    /// Equivalent in-plane and flexural constants (see [`EngineeringConstants`]).
    pub fn engineering_constants(&self) -> Result<EngineeringConstants, LamError> {
        // Re-assemble about the mid-plane so that z0 does not matter.
        let mid = assemble(&self.plies, self.z0 + self.thickness / 2.0);
        let c = invert_abd(&mid)?;
        let h = self.thickness;
        let h3 = h * h * h;
        let scale = mid.a[0][0].abs().max(mid.a[1][1].abs());
        let symmetric = mid.b.iter().flatten().all(|v| v.abs() <= 1e-9 * scale * h);
        let balanced = mid.a[0][2].abs() <= 1e-9 * scale && mid.a[1][2].abs() <= 1e-9 * scale;
        Ok(EngineeringConstants {
            ex: 1.0 / (h * c.a[0][0]),
            ey: 1.0 / (h * c.a[1][1]),
            gxy: 1.0 / (h * c.a[2][2]),
            nu_xy: -c.a[0][1] / c.a[0][0],
            ex_flex: 12.0 / (h3 * c.d[0][0]),
            ey_flex: 12.0 / (h3 * c.d[1][1]),
            gxy_flex: 12.0 / (h3 * c.d[2][2]),
            nu_xy_flex: -c.d[0][1] / c.d[0][0],
            symmetric,
            balanced,
        })
    }
}

/// ABD with z measured from `shift` above the reference plane.
fn assemble(layers: &[PlyLayer], shift: f64) -> Abd {
    let mut abd = Abd {
        a: [[0.0; 3]; 3],
        b: [[0.0; 3]; 3],
        d: [[0.0; 3]; 3],
    };
    for p in layers {
        let (lo, hi) = (p.z_bottom - shift, p.z_top - shift);
        let h1 = hi - lo;
        let h2 = (hi * hi - lo * lo) / 2.0;
        let h3 = (hi * hi * hi - lo * lo * lo) / 3.0;
        for i in 0..3 {
            for j in 0..3 {
                abd.a[i][j] += p.qbar[i][j] * h1;
                abd.b[i][j] += p.qbar[i][j] * h2;
                abd.d[i][j] += p.qbar[i][j] * h3;
            }
        }
    }
    abd
}

fn invert_abd(s: &Abd) -> Result<Compliance, LamError> {
    let full: [[f64; 6]; 6] = std::array::from_fn(|i| {
        std::array::from_fn(|j| match (i < 3, j < 3) {
            (true, true) => s.a[i][j],
            (true, false) => s.b[i][j - 3],
            (false, true) => s.b[i - 3][j],
            (false, false) => s.d[i - 3][j - 3],
        })
    });
    let inv = invert(&full, "ABD")?;
    let block =
        |r: usize, c: usize| std::array::from_fn(|i| std::array::from_fn(|j| inv[i + r][j + c]));
    Ok(Compliance {
        a: block(0, 0),
        b: block(0, 3),
        d: block(3, 3),
    })
}
