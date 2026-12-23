//! Mid-surface strains and curvatures of a shell element from the
//! displacements and rotations of its nodes.
//!
//! The formulation is the first-order (Mindlin) shell: in the element system,
//! with `z` along the element normal and the displacement of a node `u, v, w`,
//! `θx, θy` (rotations about the element x and y axes, right hand),
//!
//! ```text
//! u(z) = u + z θy          v(z) = v - z θx
//! εx  = ∂u/∂x              κx  =  ∂θy/∂x
//! εy  = ∂v/∂y              κy  = -∂θx/∂y
//! γxy = ∂u/∂y + ∂v/∂x      κxy =  ∂θy/∂y - ∂θx/∂x
//! ```
//!
//! The fields are interpolated with the isoparametric functions of the corner
//! nodes (linear triangle, bilinear quadrilateral) and differentiated at the
//! element centre. The values are exact for displacement and rotation fields
//! that are linear over the element, on any element shape, which covers every
//! state of constant strain and constant curvature. In a varying field they are
//! the element-centre values, with an error of the order of the element size
//! squared on a regular mesh.

use crate::error::invalid;
use crate::LamError;

/// Motion of one corner node in the element system.
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct NodeMotion {
    /// Position in the element plane.
    pub xy: [f64; 2],
    /// Displacement along element x, y.
    pub u: [f64; 2],
    /// Rotation about element x, y (right hand).
    pub theta: [f64; 2],
}

/// Strain of the reference surface.
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ShellStrain {
    /// (εx, εy, γxy).
    pub eps0: [f64; 3],
    /// (κx, κy, κxy), twist in the engineering sense.
    pub kappa: [f64; 3],
}

impl ShellStrain {
    /// The same state in axes turned by `angle` degrees about the normal
    /// (anticlockwise).
    pub fn rotated(&self, angle: f64) -> ShellStrain {
        let (s, c) = angle.to_radians().sin_cos();
        let turn = |[x, y, g]: [f64; 3]| {
            [
                x * c * c + y * s * s + g * s * c,
                x * s * s + y * c * c - g * s * c,
                2.0 * (y - x) * s * c + g * (c * c - s * s),
            ]
        };
        ShellStrain {
            eps0: turn(self.eps0),
            kappa: turn(self.kappa),
        }
    }
}

/// Strains and curvatures at the centre of a 3- or 4-node element, corners in
/// order round the element.
pub fn shell_strain(corners: &[NodeMotion]) -> Result<ShellStrain, LamError> {
    // Derivatives of the shape functions in the natural coordinates.
    let natural: &[[f64; 2]] = match corners.len() {
        3 => &[[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]],
        4 => &[[-0.25, -0.25], [0.25, -0.25], [0.25, 0.25], [-0.25, 0.25]],
        n => return invalid(format!("an element with {n} corners is not supported")),
    };
    let mut j = [[0.0; 2]; 2];
    for (c, d) in corners.iter().zip(natural) {
        for a in 0..2 {
            for b in 0..2 {
                j[a][b] += d[a] * c.xy[b];
            }
        }
    }
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let size = corners
        .iter()
        .flat_map(|c| c.xy)
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    if !det.is_finite() || det.abs() <= 1e-12 * size * size {
        return invalid("the element has no area in its plane");
    }
    let inv = [
        [j[1][1] / det, -j[0][1] / det],
        [-j[1][0] / det, j[0][0] / det],
    ];
    let mut out = ShellStrain::default();
    for (c, d) in corners.iter().zip(natural) {
        let dx = inv[0][0] * d[0] + inv[0][1] * d[1];
        let dy = inv[1][0] * d[0] + inv[1][1] * d[1];
        let [u, v] = c.u;
        let [tx, ty] = c.theta;
        out.eps0[0] += dx * u;
        out.eps0[1] += dy * v;
        out.eps0[2] += dy * u + dx * v;
        out.kappa[0] += dx * ty;
        out.kappa[1] -= dy * tx;
        out.kappa[2] += dy * ty - dx * tx;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A skewed quadrilateral and triangle.
    const QUAD: [[f64; 2]; 4] = [[0.0, 0.0], [3.0, 0.4], [3.6, 2.5], [-0.3, 1.9]];
    const TRI: [[f64; 2]; 3] = [[0.2, 0.1], [2.7, 0.3], [1.0, 2.2]];

    const E: [f64; 3] = [1.0e-3, -4.0e-4, 6.0e-4];
    const K: [f64; 3] = [2.0e-3, -5.0e-4, 8.0e-4];

    /// Motion of the constant state (E, K) plus a rigid body motion.
    fn motion(xy: [f64; 2]) -> NodeMotion {
        let [x, y] = xy;
        let spin = 0.01;
        // Rigid rotation about x and y: w = a y - b x gives θx = a, θy = b.
        let (a, b) = (0.02, -0.03);
        NodeMotion {
            xy,
            u: [
                E[0] * x + 0.5 * E[2] * y - spin * y + 0.1,
                E[1] * y + 0.5 * E[2] * x + spin * x - 0.2,
            ],
            // w = -(κx x² + κy y² + κxy x y) / 2: θy = -∂w/∂x, θx = ∂w/∂y.
            theta: [
                -(K[1] * y + 0.5 * K[2] * x) + a,
                K[0] * x + 0.5 * K[2] * y + b,
            ],
        }
    }

    #[test]
    fn constant_strain_and_curvature_are_exact_on_skewed_elements() {
        for nodes in [&QUAD[..], &TRI[..]] {
            let corners: Vec<NodeMotion> = nodes.iter().map(|&p| motion(p)).collect();
            let s = shell_strain(&corners).unwrap_or_default();
            for i in 0..3 {
                assert!((s.eps0[i] - E[i]).abs() < 1e-15, "{:?}", s.eps0);
                assert!((s.kappa[i] - K[i]).abs() < 1e-15, "{:?}", s.kappa);
            }
        }
    }

    #[test]
    fn a_turned_state_has_the_strain_of_the_turned_direction() {
        let state = ShellStrain { eps0: E, kappa: K };
        let turned = state.rotated(45.0);
        // Normal strain along 45 degrees: (ex + ey + g) / 2.
        assert!((turned.eps0[0] - 0.5 * (E[0] + E[1] + E[2])).abs() < 1e-15);
        assert!((turned.kappa[2] - (K[1] - K[0])).abs() < 1e-15);
        let back = turned.rotated(-45.0);
        assert!((back.eps0[2] - E[2]).abs() < 1e-15);
    }

    #[test]
    fn a_degenerate_element_is_refused() {
        let flat = [NodeMotion::default(); 4];
        assert!(shell_strain(&flat).is_err());
        assert!(shell_strain(&flat[..2]).is_err());
    }
}
