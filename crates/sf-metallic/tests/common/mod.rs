//! Independent numerical tools for the tests: Gauss quadrature, a Jacobi
//! eigen-solver and a Rayleigh-Ritz solution of plate buckling.
#![allow(dead_code)]

use std::f64::consts::PI;

/// Legendre value and first two derivatives at `z`.
fn legendre(n: usize, z: f64) -> [f64; 3] {
    let (mut p0, mut p1) = ([1.0, 0.0, 0.0], [z, 1.0, 0.0]);
    if n == 0 {
        return p0;
    }
    for k in 1..n {
        let kf = k as f64;
        let c = (2.0 * kf + 1.0) / (kf + 1.0);
        let d = kf / (kf + 1.0);
        let p2 = [
            c * z * p1[0] - d * p0[0],
            c * (p1[0] + z * p1[1]) - d * p0[1],
            c * (2.0 * p1[1] + z * p1[2]) - d * p0[2],
        ];
        p0 = p1;
        p1 = p2;
    }
    p1
}

/// Gauss-Legendre points and weights on [0, 1].
pub fn gauss(n: usize) -> Vec<(f64, f64)> {
    (1..=n)
        .map(|i| {
            let mut z = (PI * (i as f64 - 0.25) / (n as f64 + 0.5)).cos();
            for _ in 0..100 {
                let p = legendre(n, z);
                z -= p[0] / p[1];
            }
            let d = legendre(n, z)[1];
            (0.5 * (z + 1.0), 1.0 / ((1.0 - z * z) * d * d))
        })
        .collect()
}

/// `x^p (1-x)^q P_i(2x-1)` and its first two derivatives.
fn shape(p: i32, q: i32, i: usize, x: f64) -> [f64; 3] {
    let pw = |base: f64, e: i32, sign: f64| -> [f64; 3] {
        let ef = f64::from(e);
        [
            base.powi(e),
            if e >= 1 {
                sign * ef * base.powi(e - 1)
            } else {
                0.0
            },
            if e >= 2 {
                ef * (ef - 1.0) * base.powi(e - 2)
            } else {
                0.0
            },
        ]
    };
    let mul = |a: [f64; 3], b: [f64; 3]| {
        [
            a[0] * b[0],
            a[1] * b[0] + a[0] * b[1],
            a[2] * b[0] + 2.0 * a[1] * b[1] + a[0] * b[2],
        ]
    };
    let l = legendre(i, 2.0 * x - 1.0);
    mul(
        mul(pw(x, p, 1.0), pw(1.0 - x, q, -1.0)),
        [l[0], 2.0 * l[1], 4.0 * l[2]],
    )
}

/// Essential condition exponent of an edge: 0 free, 1 supported, 2 clamped.
pub const FREE: i32 = 0;
pub const SS: i32 = 1;
pub const CL: i32 = 2;

/// Eigenvalues and vectors of a symmetric matrix (rows), by Jacobi rotation.
pub fn jacobi(mut a: Vec<Vec<f64>>) -> Vec<f64> {
    let n = a.len();
    for _ in 0..60 {
        let off: f64 = (0..n)
            .map(|p| (p + 1..n).map(|q| a[p][q].powi(2)).sum::<f64>())
            .sum();
        let diag: f64 = (0..n).map(|p| a[p][p].powi(2)).sum();
        if off <= 1e-26 * diag {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q] == 0.0 {
                    continue;
                }
                let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = th.signum() / (th.abs() + th.hypot(1.0));
                let c = 1.0 / t.hypot(1.0);
                let s = t * c;
                for row in a.iter_mut() {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c * x - s * y;
                    row[q] = s * x + c * y;
                }
                for k in 0..n {
                    let (x, y) = (a[p][k], a[q][k]);
                    a[p][k] = c * x - s * y;
                    a[q][k] = s * x + c * y;
                }
            }
        }
    }
    (0..n).map(|i| a[i][i]).collect()
}

/// Smallest positive `lambda` of `K c = lambda G c`, `K` positive definite.
fn lowest(k: Vec<Vec<f64>>, g: Vec<Vec<f64>>) -> f64 {
    let n = k.len();
    let scale: Vec<f64> = (0..n).map(|i| 1.0 / k[i][i].sqrt()).collect();
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = k[i][j] * scale[i] * scale[j];
            for m in 0..j {
                s -= l[i][m] * l[j][m];
            }
            l[i][j] = if i == j {
                assert!(s > 0.0, "stiffness not positive definite");
                s.sqrt()
            } else {
                s / l[j][j]
            };
        }
    }
    let forward = |mut b: Vec<f64>| {
        for i in 0..n {
            for m in 0..i {
                b[i] -= l[i][m] * b[m];
            }
            b[i] /= l[i][i];
        }
        b
    };
    // Columns of L^-1 G, then L^-1 of its transpose.
    let half: Vec<Vec<f64>> = (0..n)
        .map(|j| forward((0..n).map(|i| g[i][j] * scale[i] * scale[j]).collect()))
        .collect();
    let full: Vec<Vec<f64>> = (0..n)
        .map(|i| forward((0..n).map(|j| half[j][i]).collect()))
        .collect();
    let mu = jacobi(full).into_iter().fold(f64::NEG_INFINITY, f64::max);
    1.0 / mu
}

/// A plate problem. Loaded edges (x = 0, a) are simply supported unless
/// `x_edges` says otherwise; `y_edges` are at y = 0 and y = b.
#[derive(Clone, Copy)]
pub struct Plate {
    pub a: f64,
    pub b: f64,
    pub x_edges: [i32; 2],
    pub y_edges: [i32; 2],
    /// D11, D12, D22, D66.
    pub d: [f64; 4],
    /// Uniform compression, peak in-plane bending (compression at y = 0) and
    /// shear, per unit length, at load factor 1.
    pub load: [f64; 3],
    pub terms: [usize; 2],
}

impl Plate {
    pub fn isotropic(a: f64, b: f64, y_edges: [i32; 2], nu: f64) -> Plate {
        Plate {
            a,
            b,
            x_edges: [SS, SS],
            y_edges,
            d: [1.0, nu, 1.0, (1.0 - nu) / 2.0],
            load: [1.0, 0.0, 0.0],
            terms: [(5.0 + 3.0 * a / b).round() as usize, 8],
        }
    }

    /// Lowest load factor.
    pub fn factor(&self) -> f64 {
        let pts = gauss(36);
        let table = |edges: [i32; 2], n: usize| -> Vec<Vec<[f64; 3]>> {
            (0..n)
                .map(|i| {
                    pts.iter()
                        .map(|&(x, _)| shape(edges[0], edges[1], i, x))
                        .collect()
                })
                .collect()
        };
        let (nx, ny) = (self.terms[0], self.terms[1]);
        let xs = table(self.x_edges, nx);
        let ys = table(self.y_edges, ny);
        let int =
            |t: &[Vec<[f64; 3]>], i: usize, k: usize, r: usize, s: usize, bend: bool| -> f64 {
                pts.iter()
                    .enumerate()
                    .map(|(q, &(x, w))| {
                        let f = if bend { 1.0 - 2.0 * x } else { 1.0 };
                        w * f * t[i][q][r] * t[k][q][s]
                    })
                    .sum()
            };
        // [i][k] -> (r, s) integrals: 00, 11, 22, 20, 02, 10, 01, bending 00.
        let pairs = [(0, 0), (1, 1), (2, 2), (2, 0), (0, 2), (1, 0), (0, 1)];
        let all = |t: &[Vec<[f64; 3]>], n: usize| -> Vec<Vec<[f64; 8]>> {
            (0..n)
                .map(|i| {
                    (0..n)
                        .map(|k| {
                            let mut v = [0.0; 8];
                            for (c, &(r, s)) in pairs.iter().enumerate() {
                                v[c] = int(t, i, k, r, s, false);
                            }
                            v[7] = int(t, i, k, 0, 0, true);
                            v
                        })
                        .collect()
                })
                .collect()
        };
        let x = all(&xs, nx);
        let y = all(&ys, ny);
        let (a, b) = (self.a, self.b);
        let [d11, d12, d22, d66] = self.d;
        let [nc, nb, ns] = self.load;
        let n = nx * ny;
        let mut k = vec![vec![0.0; n]; n];
        let mut g = vec![vec![0.0; n]; n];
        for p in 0..n {
            for q in 0..n {
                let ix = &x[p / ny][q / ny];
                let iy = &y[p % ny][q % ny];
                k[p][q] = d11 * ix[2] * iy[0] * b / a.powi(3)
                    + d22 * ix[0] * iy[2] * a / b.powi(3)
                    + d12 * (ix[3] * iy[4] + ix[4] * iy[3]) / (a * b)
                    + 4.0 * d66 * ix[1] * iy[1] / (a * b);
                g[p][q] = (nc * ix[1] * iy[0] + nb * ix[1] * iy[7]) * b / a
                    + ns * (ix[5] * iy[6] + ix[6] * iy[5]);
            }
        }
        lowest(k, g)
    }

    /// Buckling coefficient `lambda b^2 / pi^2` (for unit load and `D = 1`).
    pub fn k(&self) -> f64 {
        self.factor() * self.b * self.b / (PI * PI)
    }
}

/// Golden-section minimum of `f` on `[lo, hi]`.
pub fn minimum(mut lo: f64, mut hi: f64, f: impl Fn(f64) -> f64) -> f64 {
    let g = 0.618_033_988_749_895;
    let (mut x1, mut x2) = (hi - g * (hi - lo), lo + g * (hi - lo));
    let (mut f1, mut f2) = (f(x1), f(x2));
    for _ in 0..30 {
        if f1 < f2 {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = hi - g * (hi - lo);
            f1 = f(x1);
        } else {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = lo + g * (hi - lo);
            f2 = f(x2);
        }
    }
    f1.min(f2)
}

pub fn close(got: f64, want: f64, rel: f64) {
    assert!(
        (got - want).abs() <= rel * want.abs().max(1e-300),
        "got {got}, want {want} (rel {rel})"
    );
}
