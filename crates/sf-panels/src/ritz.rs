//! Rayleigh-Ritz buckling of rectangular anisotropic plates with any mix of
//! simply supported, clamped and free edges under combined `Nx`, `Ny`, `Nxy`.
//!
//! `w(x, y) = sum c_mn X_m(x) Y_n(y)`. A direction whose two edges are simply
//! supported uses `sin(m pi x / a)`; otherwise the functions are
//! `s^p (1 - s)^q P_k(2 s - 1)`, `s = x/a`, with `P_k` Legendre polynomials and
//! `p`, `q` = 0 (free), 1 (simply supported) or 2 (clamped). The strain energy
//!
//! `U = 1/2 int [D11 w_xx^2 + 2 D12 w_xx w_yy + D22 w_yy^2 + 4 D66 w_xy^2
//!              + 4 D16 w_xx w_xy + 4 D26 w_yy w_xy] dA`
//!
//! and the work of the loads
//! `V = 1/2 int [Nx w_x^2 + Ny w_y^2 - 2 Nxy w_x w_y] dA`
//! (`Nx`, `Ny` compression positive, `Nxy` with the lamination-theory sign)
//! give `K c = lambda G c`. `lambda` multiplies all three loads together, so it
//! is the exact proportional-loading interaction within the Ritz space. The
//! result is an upper bound that falls as terms are added.

use crate::linalg::largest_generalised;
use crate::plate::Plate;
use crate::{finite, input, positive, PanelError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Support of one edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Edge {
    #[default]
    Simple,
    Clamped,
    Free,
}

impl Edge {
    fn power(self) -> i32 {
        match self {
            Edge::Free => 0,
            Edge::Simple => 1,
            Edge::Clamped => 2,
        }
    }
}

/// Supports of the four edges: `x0` is the edge `x = 0`, `y1` is `y = b`, etc.
/// Default: all simply supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Edges {
    pub x0: Edge,
    pub x1: Edge,
    pub y0: Edge,
    pub y1: Edge,
}

impl Edges {
    pub fn all(e: Edge) -> Self {
        Edges {
            x0: e,
            x1: e,
            y0: e,
            y1: e,
        }
    }
}

/// Running loads; `nx`, `ny` compression positive.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct PanelLoads {
    pub nx: f64,
    pub ny: f64,
    pub nxy: f64,
}

/// Series length and convergence reporting.
///
/// Defaults: 12 terms in each direction and 3 convergence points, the earlier
/// ones with 2 and 4 terms fewer per direction. Long plates need about three
/// terms per expected half-wave.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RitzOptions {
    pub terms_x: usize,
    pub terms_y: usize,
    pub convergence_points: usize,
}

impl Default for RitzOptions {
    fn default() -> Self {
        RitzOptions {
            terms_x: 12,
            terms_y: 12,
            convergence_points: 3,
        }
    }
}

/// One solution of the convergence history.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConvergencePoint {
    pub terms_x: usize,
    pub terms_y: usize,
    pub load_factor: Option<f64>,
}

/// Result of a Ritz buckling analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RitzBuckling {
    /// Smallest positive multiplier on the loads that buckles the plate;
    /// `None` if these loads cannot buckle it.
    pub load_factor: Option<f64>,
    /// The loads at buckling.
    pub critical: Option<PanelLoads>,
    /// Coefficients `c_mn` of the mode, `terms_y` values for each x function.
    pub mode: Vec<f64>,
    /// Solutions with increasing numbers of terms; the last is the result.
    pub convergence: Vec<ConvergencePoint>,
    /// `|last - previous| / last` of the convergence history.
    pub relative_change: Option<f64>,
}

const MAX_SINE: usize = 80;
const MAX_POLYNOMIAL: usize = 24;
const MAX_UNKNOWNS: usize = 1000;

/// Buckling load factor of `plate` with supports `edges` under `loads`.
/// See the module documentation for the method.
pub fn buckling(
    plate: &Plate,
    edges: &Edges,
    loads: &PanelLoads,
    options: &RitzOptions,
) -> Result<RitzBuckling, PanelError> {
    positive("plate length a", plate.a)?;
    positive("plate width b", plate.b)?;
    plate.stiffness.validate()?;
    finite("Nx", loads.nx)?;
    finite("Ny", loads.ny)?;
    finite("Nxy", loads.nxy)?;
    check_terms("terms in x", options.terms_x, edges.x0, edges.x1)?;
    check_terms("terms in y", options.terms_y, edges.y0, edges.y1)?;
    let unknowns = options.terms_x * options.terms_y;
    if unknowns > MAX_UNKNOWNS {
        return Err(input(
            "terms x * terms y",
            unknowns as f64,
            "not above 1000",
        ));
    }
    let points = options.convergence_points.max(1);
    let mut history = Vec::new();
    let mut mode = Vec::new();
    for i in (0..points).rev() {
        let (Some(tx), Some(ty)) = (
            options.terms_x.checked_sub(2 * i).filter(|t| *t > 0),
            options.terms_y.checked_sub(2 * i).filter(|t| *t > 0),
        ) else {
            continue;
        };
        let (lambda, vector) = solve(plate, edges, loads, tx, ty)?;
        history.push(ConvergencePoint {
            terms_x: tx,
            terms_y: ty,
            load_factor: lambda,
        });
        mode = vector;
    }
    let load_factor = history.last().and_then(|p| p.load_factor);
    let previous = history
        .len()
        .checked_sub(2)
        .and_then(|i| history[i].load_factor);
    Ok(RitzBuckling {
        load_factor,
        critical: load_factor.map(|l| PanelLoads {
            nx: l * loads.nx,
            ny: l * loads.ny,
            nxy: l * loads.nxy,
        }),
        mode: if load_factor.is_some() {
            mode
        } else {
            Vec::new()
        },
        relative_change: match (load_factor, previous) {
            (Some(l), Some(p)) => Some(((l - p) / l).abs()),
            _ => None,
        },
        convergence: history,
    })
}

fn sine(e0: Edge, e1: Edge) -> bool {
    e0 == Edge::Simple && e1 == Edge::Simple
}

fn check_terms(name: &str, n: usize, e0: Edge, e1: Edge) -> Result<(), PanelError> {
    let max = if sine(e0, e1) {
        MAX_SINE
    } else {
        MAX_POLYNOMIAL
    };
    if n == 0 || n > max {
        let req = format!("between 1 and {max}");
        return Err(input(name, n as f64, &req));
    }
    Ok(())
}

/// `m[p][q][i * n + j] = int X_i^(p) X_j^(q) dx` over `0..len`.
struct Integrals {
    n: usize,
    m: [[Vec<f64>; 3]; 3],
}

fn integrals(len: f64, e0: Edge, e1: Edge, n: usize) -> Integrals {
    let (nodes, weights) = gauss_legendre(4 * n + 24);
    let mut m: [[Vec<f64>; 3]; 3] =
        std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; n * n]));
    for (s, w) in nodes.iter().zip(&weights) {
        let f = if sine(e0, e1) {
            (1..=n)
                .map(|k| {
                    let c = k as f64 * PI;
                    let (sin, cos) = (c * s).sin_cos();
                    [sin, c * cos, -c * c * sin]
                })
                .collect()
        } else {
            polynomials(*s, e0.power(), e1.power(), n)
        };
        for (p, row) in m.iter_mut().enumerate() {
            for (q, mat) in row.iter_mut().enumerate() {
                let scale = w * len / len.powi(p as i32 + q as i32);
                for i in 0..n {
                    for j in 0..n {
                        mat[i * n + j] += scale * f[i][p] * f[j][q];
                    }
                }
            }
        }
    }
    Integrals { n, m }
}

/// Value, first and second derivative in `s` of `s^p (1-s)^q P_k(2s-1)`.
fn polynomials(s: f64, p: i32, q: i32, n: usize) -> Vec<[f64; 3]> {
    let pow = |x: f64, e: i32| if e < 0 { 0.0 } else { x.powi(e) };
    let (pf, qf) = (p as f64, q as f64);
    let r = 1.0 - s;
    let g = pow(s, p) * pow(r, q);
    let g1 = pf * pow(s, p - 1) * pow(r, q) - qf * pow(s, p) * pow(r, q - 1);
    let g2 = pf * (pf - 1.0) * pow(s, p - 2) * pow(r, q)
        - 2.0 * pf * qf * pow(s, p - 1) * pow(r, q - 1)
        + qf * (qf - 1.0) * pow(s, p) * pow(r, q - 2);
    let x = 2.0 * s - 1.0;
    let mut leg = vec![[1.0, 0.0, 0.0]; n];
    for k in 1..n {
        let kf = k as f64;
        let before = if k >= 2 { leg[k - 2] } else { [0.0; 3] };
        let last = leg[k - 1];
        let v = ((2.0 * kf - 1.0) * x * last[0] - (kf - 1.0) * before[0]) / kf;
        // P'_k = P'_(k-2) + (2k-1) P_(k-1), and its derivative.
        let v1 = before[1] + (2.0 * kf - 1.0) * last[0];
        let v2 = before[2] + (2.0 * kf - 1.0) * last[1];
        leg[k] = [v, v1, v2];
    }
    leg.iter()
        .map(|l| {
            let (v, v1, v2) = (l[0], 2.0 * l[1], 4.0 * l[2]);
            [g * v, g1 * v + g * v1, g2 * v + 2.0 * g1 * v1 + g * v2]
        })
        .collect()
}

/// Gauss-Legendre nodes and weights on `0..1`.
fn gauss_legendre(n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut x = vec![0.0; n];
    let mut w = vec![0.0; n];
    for i in 0..n {
        let mut z = (PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
        let mut dp = 1.0;
        for _ in 0..100 {
            let (mut p0, mut p1) = (1.0, z);
            for k in 2..=n {
                let kf = k as f64;
                (p0, p1) = (p1, ((2.0 * kf - 1.0) * z * p1 - (kf - 1.0) * p0) / kf);
            }
            dp = n as f64 * (z * p1 - p0) / (z * z - 1.0);
            let step = p1 / dp;
            z -= step;
            if step.abs() < 1e-15 {
                break;
            }
        }
        x[i] = 0.5 * (1.0 + z);
        w[i] = 1.0 / ((1.0 - z * z) * dp * dp);
    }
    (x, w)
}

fn solve(
    plate: &Plate,
    edges: &Edges,
    loads: &PanelLoads,
    tx: usize,
    ty: usize,
) -> Result<(Option<f64>, Vec<f64>), PanelError> {
    let ix = integrals(plate.a, edges.x0, edges.x1, tx);
    let iy = integrals(plate.b, edges.y0, edges.y1, ty);
    let d = plate.stiffness;
    let size = ix.n * iy.n;
    let mut k = vec![0.0; size * size];
    let mut g = vec![0.0; size * size];
    for r in 0..size {
        let (i, p) = (r / ty, r % ty);
        for c in 0..size {
            let (j, q) = (c / ty, c % ty);
            let x = |a: usize, b: usize| ix.m[a][b][i * tx + j];
            let y = |a: usize, b: usize| iy.m[a][b][p * ty + q];
            k[r * size + c] = d.d11 * x(2, 2) * y(0, 0)
                + d.d22 * x(0, 0) * y(2, 2)
                + d.d12 * (x(2, 0) * y(0, 2) + x(0, 2) * y(2, 0))
                + 4.0 * d.d66 * x(1, 1) * y(1, 1)
                + 2.0 * d.d16 * (x(2, 1) * y(0, 1) + x(1, 2) * y(1, 0))
                + 2.0 * d.d26 * (x(0, 1) * y(2, 1) + x(1, 0) * y(1, 2));
            g[r * size + c] = loads.nx * x(1, 1) * y(0, 0) + loads.ny * x(0, 0) * y(1, 1)
                - loads.nxy * (x(1, 0) * y(0, 1) + x(0, 1) * y(1, 0));
        }
    }
    let e = largest_generalised(size, k, g)?;
    let lambda = (e.mu > 1e-9 * e.largest_magnitude).then(|| 1.0 / e.mu);
    Ok((lambda, e.vector))
}
