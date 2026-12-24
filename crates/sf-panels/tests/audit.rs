//! Independent checks for rows P1 to P10 of `docs/guide/theory/audit.md`.
//!
//! None of these calls the crate routine it checks to produce the reference
//! value: each builds its own series, finite elements or collocation.

use sf_panels::notched::*;
use sf_panels::plate::*;
use sf_panels::ritz::{self, Edge, Edges, PanelLoads, RitzOptions};
use sf_panels::sandwich::*;
use std::f64::consts::PI;

// ---------------------------------------------------------------- helpers ---

/// Gaussian elimination with partial pivoting.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap();
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    for r in (0..n).rev() {
        for k in r + 1..n {
            b[r] -= a[r][k] * b[k];
        }
        b[r] /= a[r][r];
    }
    b
}

/// Householder least squares, columns scaled to unit length.
fn least_squares(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let (m, n) = (a.len(), a[0].len());
    let scale: Vec<f64> = (0..n)
        .map(|j| a.iter().map(|r| r[j] * r[j]).sum::<f64>().sqrt())
        .collect();
    for row in &mut a {
        for j in 0..n {
            row[j] /= scale[j];
        }
    }
    for c in 0..n {
        let norm = (c..m).map(|i| a[i][c] * a[i][c]).sum::<f64>().sqrt();
        let alpha = -norm.copysign(a[c][c]);
        let mut v: Vec<f64> = (c..m).map(|i| a[i][c]).collect();
        v[0] -= alpha;
        let vv: f64 = v.iter().map(|x| x * x).sum();
        for j in c..n {
            let s = 2.0 * (c..m).map(|i| v[i - c] * a[i][j]).sum::<f64>() / vv;
            for i in c..m {
                a[i][j] -= s * v[i - c];
            }
        }
        let s = 2.0 * (c..m).map(|i| v[i - c] * b[i]).sum::<f64>() / vv;
        for i in c..m {
            b[i] -= s * v[i - c];
        }
    }
    for r in (0..n).rev() {
        for k in r + 1..n {
            b[r] -= a[r][k] * b[k];
        }
        b[r] /= a[r][r];
    }
    (0..n).map(|j| b[j] / scale[j]).collect()
}

/// Minimum of a unimodal function by golden section.
fn minimise(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> (f64, f64) {
    let g = 0.5 * (5.0_f64.sqrt() - 1.0);
    for _ in 0..80 {
        let (x1, x2) = (hi - g * (hi - lo), lo + g * (hi - lo));
        if f(x1) < f(x2) {
            hi = x2;
        } else {
            lo = x1;
        }
    }
    let x = 0.5 * (lo + hi);
    (x, f(x))
}

// --------------------------------------------------------------------- P1 ---

/// Surface stiffness `p / w` of an isotropic plane-stress half space under
/// `w = cos x` at the surface with no in-plane surface displacement, unit
/// Young's modulus. Quadratic finite elements in depth, `u = U(y) sin x`,
/// `w = W(y) cos x`; the minimum energy is the stiffness.
fn half_space_stiffness(nu: f64) -> f64 {
    let elements = 80;
    let depth = 30.0;
    let nodes = 2 * elements + 1;
    let n = 2 * nodes;
    let mut k = vec![vec![0.0; n]; n];
    let c = 1.0 / (1.0 - nu * nu);
    let g = 0.5 / (1.0 + nu);
    let edge = |i: usize| depth * (i as f64 / elements as f64).powi(2);
    let gauss = [
        (-(0.6_f64.sqrt()), 5.0 / 9.0),
        (0.0, 8.0 / 9.0),
        (0.6_f64.sqrt(), 5.0 / 9.0),
    ];
    for e in 0..elements {
        let h = edge(e + 1) - edge(e);
        for (s, weight) in gauss {
            let shape = [0.5 * s * (s - 1.0), 1.0 - s * s, 0.5 * s * (s + 1.0)];
            let slope = [(s - 0.5) * 2.0 / h, -4.0 * s / h, (s + 0.5) * 2.0 / h];
            // Rows: eps_x, eps_y, gamma as functions of (U_i, W_i).
            let mut b = [[0.0; 6]; 3];
            for i in 0..3 {
                b[0][2 * i] = shape[i];
                b[1][2 * i + 1] = slope[i];
                b[2][2 * i] = slope[i];
                b[2][2 * i + 1] = -shape[i];
            }
            let w = weight * 0.5 * h;
            for i in 0..6 {
                for j in 0..6 {
                    let v = c * (b[0][i] * b[0][j] + b[1][i] * b[1][j])
                        + c * nu * (b[0][i] * b[1][j] + b[1][i] * b[0][j])
                        + g * b[2][i] * b[2][j];
                    k[4 * e + i][4 * e + j] += w * v;
                }
            }
        }
    }
    // Prescribed U(0) = 0, W(0) = 1.
    let a: Vec<Vec<f64>> = (2..n).map(|i| k[i][2..].to_vec()).collect();
    let rhs: Vec<f64> = (2..n).map(|i| -k[i][1]).collect();
    let free = solve(a, rhs);
    k[1][1] + (2..n).map(|j| k[1][j] * free[j - 2]).sum::<f64>()
}

/// Audit P1, Allen wrinkling 0.78. Method: a face strip (`D = Ef t^3 / 12`) on
/// a finite-element half-space core, minimised over the wavelength. The result
/// is `k (Ef Ec Gc)^(1/3)` with `k` from 0.794 (core `nu = 0`) through 0.780
/// (`nu = 1/3`). Tolerance: 0.1 % at `nu = 0.3`, 0.780 to 0.795 elsewhere.
#[test]
fn p1_allen_wrinkling_from_half_space_core() {
    let (ef, ec, t) = (70000.0, 150.0, 0.8);
    for nu in [0.0, 0.15, 0.3, 1.0 / 3.0, 0.5] {
        let kappa = ec * half_space_stiffness(nu);
        let bend = ef * t * t * t / 12.0;
        // Foundation stiffness is proportional to the wave number l.
        let (_, sigma) = minimise(|l| (bend * l * l + kappa / l) / t, 1e-3, 10.0);
        let gc = ec / (2.0 * (1.0 + nu));
        let k = sigma / (ef * ec * gc).cbrt();
        println!("P1: core nu = {nu:.3}, k = {k:.4}");
        assert!(k > 0.7795 && k < 0.795, "{nu}: {k}");
        let code = wrinkling_solid(SolidWrinkling::Allen, ef, ec, gc).unwrap();
        if nu == 0.3 {
            assert!((code.stress / sigma - 1.0).abs() < 1e-3);
        }
        assert!((code.stress / sigma - 1.0).abs() < 0.02);
    }
}

// --------------------------------------------------------------------- P2 ---

/// Audit P2, core shear exponent 2. No source was read. What can be shown: for
/// a core with equal allowables in x and y, exponent 2 is the choice under
/// which the margin depends on the resultant shear only, not its direction.
#[test]
fn p2_default_core_shear_exponent_is_direction_independent_for_equal_allowables() {
    let face = Face {
        thickness: 0.5,
        modulus: 70000.0,
        poisson: 0.3,
        tension_allowable: None,
        compression_allowable: None,
        shear_allowable: None,
    };
    let panel = SandwichPanel {
        face1: face,
        face2: face,
        core: Core {
            thickness: 12.0,
            shear_modulus_x: 100.0,
            shear_modulus_y: 100.0,
            flatwise_modulus: 300.0,
            cell_size: None,
            shear_allowable_x: Some(1.2),
            shear_allowable_y: Some(1.2),
            compression_allowable: None,
            tension_allowable: None,
        },
    };
    let margin = |angle: f64| {
        let loads = SandwichLoads {
            vx: 5.0 * angle.cos(),
            vy: 5.0 * angle.sin(),
            ..Default::default()
        };
        let r = check(&panel, &loads, &SandwichOptions::default()).unwrap();
        r.modes[0].margin
    };
    for angle in [0.3, 0.8, 1.2] {
        assert!((margin(angle) - margin(0.0)).abs() < 1e-12);
    }
}

// --------------------------------------------------------------------- P3 ---

/// Audit P3, sandwich stiffness. Method: numerical integration of `E' z^2`
/// through the two faces (core in-plane stiffness zero) and, for the shear
/// stiffness, of the core shear strain energy with `tau = V Q / D` from
/// equilibrium. Tolerance 1e-8.
#[test]
fn p3_stiffness_by_direct_section_integration() {
    let face = |t, e, nu| Face {
        thickness: t,
        modulus: e,
        poisson: nu,
        tension_allowable: None,
        compression_allowable: None,
        shear_allowable: None,
    };
    let (t1, t2, c, gx) = (0.6, 1.4, 15.0, 120.0);
    let panel = SandwichPanel {
        face1: face(t1, 70000.0, 0.33),
        face2: face(t2, 45000.0, 0.25),
        core: Core {
            thickness: c,
            shear_modulus_x: gx,
            shear_modulus_y: 70.0,
            flatwise_modulus: 300.0,
            cell_size: None,
            shear_allowable_x: None,
            shear_allowable_y: None,
            compression_allowable: None,
            tension_allowable: None,
        },
    };
    let e1 = 70000.0 / (1.0 - 0.33 * 0.33);
    let e2 = 45000.0 / (1.0 - 0.25 * 0.25);
    // z from the outer surface of face 1. Simpson is exact for these.
    let integral = |a: f64, b: f64, f: &dyn Fn(f64) -> f64| {
        (b - a) / 6.0 * (f(a) + 4.0 * f(0.5 * (a + b)) + f(b))
    };
    let faces = [(0.0, t1, e1), (t1 + c, t1 + c + t2, e2)];
    let sum = |f: &dyn Fn(f64, f64) -> f64| {
        faces
            .iter()
            .map(|&(a, b, e)| integral(a, b, &|z| f(z, e)))
            .sum::<f64>()
    };
    let ea = sum(&|_, e| e);
    let zbar = sum(&|z, e| e * z) / ea;
    let d = sum(&|z, e| e * (z - zbar) * (z - zbar));
    let s = stiffness(&panel, Behaviour::Plate).unwrap();
    assert!((s.membrane / ea - 1.0).abs() < 1e-8);
    assert!((s.neutral_axis / (zbar - 0.5 * t1) - 1.0).abs() < 1e-8);
    assert!((s.bending_thick / d - 1.0).abs() < 1e-8);
    let own = (e1 * t1.powi(3) + e2 * t2.powi(3)) / 12.0;
    assert!((s.bending_thin / (d - own) - 1.0).abs() < 1e-8);
    // Thin faces lumped at their mid-planes: Q is constant across the core.
    let q = integral(0.0, t1, &|z| e1 * (zbar - z));
    let tau = q / (d - own); // per unit V
    let flexibility = integral(t1, t1 + c, &|_| tau * tau / gx);
    assert!((s.shear_x * flexibility - 1.0).abs() < 1e-8);
}

// --------------------------------------------------------------------- P4 ---

/// `K / (sigma sqrt(pi c))` of a centre crack in a strip of half width 1 by
/// boundary collocation. Muskhelishvili potentials `phi' = f/r + g`,
/// `omega' = f/r - g`, `r = sqrt(z^2 - 1*c^2)`, `f` odd and `g` even
/// polynomials, leave the crack faces traction free exactly; the outer
/// boundary is fitted by least squares.
fn centre_crack_factor(c: f64, terms: usize) -> f64 {
    #[derive(Clone, Copy)]
    struct C(f64, f64);
    let add = |a: C, b: C| C(a.0 + b.0, a.1 + b.1);
    let sub = |a: C, b: C| C(a.0 - b.0, a.1 - b.1);
    let mul = |a: C, b: C| C(a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let div = |a: C, b: C| {
        let d = b.0 * b.0 + b.1 * b.1;
        C((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d)
    };
    let sqrt = |a: C| {
        let m = a.0.hypot(a.1);
        let re = (0.5 * (m + a.0)).max(0.0).sqrt();
        let im = (0.5 * (m - a.0)).max(0.0).sqrt();
        C(re, if a.1 < 0.0 { -im } else { im })
    };
    let power = |z: C, n: usize| (0..n).fold(C(1.0, 0.0), |p, _| mul(p, z));
    let conj = |a: C| C(a.0, -a.1);
    // r = sqrt(z - c) sqrt(z + c) behaves like z at infinity.
    let root = |z: C| mul(sqrt(C(z.0 - c, z.1)), sqrt(C(z.0 + c, z.1)));
    // (sigma_x, sigma_y, tau_xy) at z from basis function j.
    let stress = |z: C, j: usize| {
        let odd = j < terms;
        let n = if odd {
            2 * (j % terms) + 1
        } else {
            2 * (j % terms)
        };
        // phi', omega' and phi'' of this basis function.
        let parts = |z: C| -> (C, C, C) {
            let p = power(z, n);
            let dp = if n == 0 {
                C(0.0, 0.0)
            } else {
                mul(C(n as f64, 0.0), power(z, n - 1))
            };
            if odd {
                let r = root(z);
                let v = div(p, r);
                let dv = sub(div(dp, r), div(mul(p, z), mul(r, mul(r, r))));
                (v, v, dv)
            } else {
                (p, C(-p.0, -p.1), dp)
            }
        };
        let (phi, _, dphi) = parts(z);
        let (_, omega_bar, _) = parts(conj(z));
        // sigma_y - i tau = phi'(z) + omega'(conj z) + (z - conj z) conj(phi'')
        let t = add(add(phi, omega_bar), mul(sub(z, conj(z)), conj(dphi)));
        let trace = 4.0 * phi.0;
        [trace - t.0, t.0, -t.1]
    };
    let height = 2.0;
    let points = 6 * terms;
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for i in 0..points {
        let s = 0.5 * (1.0 - (PI * (i as f64 + 0.5) / points as f64).cos());
        let side = C(1.0, height * s);
        let end = C(s, height);
        for (z, component, target) in [(side, 0, 0.0), (side, 2, 0.0), (end, 1, 1.0), (end, 2, 0.0)]
        {
            a.push((0..2 * terms).map(|j| stress(z, j)[component]).collect());
            b.push(target);
        }
    }
    let x: Vec<f64> = least_squares(a, b);
    // K = 2 f(c) sqrt(pi / c).
    let f_tip: f64 = (0..terms).map(|j| x[j] * c.powi(2 * j as i32 + 1)).sum();
    2.0 * f_tip / c
}

/// Audit P4, Feddersen secant. Method: boundary collocation of a strip four
/// half-widths long. Tolerance 1 % for `2c/W` up to 0.8.
#[test]
fn p4_secant_factor_against_boundary_collocation() {
    for ratio in [0.1, 0.3, 0.5, 0.7, 0.8] {
        let coarse = centre_crack_factor(ratio, 28);
        let exact = centre_crack_factor(ratio, 32);
        assert!(
            (coarse / exact - 1.0).abs() < 3e-3,
            "{ratio}: {coarse} {exact}"
        );
        let code = crack_point_stress(ratio, 0.1, 1.0, CrackWidth::Secant(2.0))
            .unwrap()
            .width_factor;
        println!("P4: 2c/W = {ratio}: secant {code:.4}, collocation {exact:.4}");
        assert!((code / exact - 1.0).abs() < 0.01, "{ratio}: {code} {exact}");
    }
}

// --------------------------------------------------------------------- P6 ---

/// Net-section `Kt` of a central circular hole in a strip under tension
/// (Howland's problem) by boundary collocation of a Michell series whose terms
/// each leave the hole traction free. `ratio` = diameter / width.
fn howland_net_kt(ratio: f64, terms: usize) -> f64 {
    let a = ratio; // half width 1
    let height = 2.5;
    // Airy terms r^p (ln r)^q cos(2 n theta): (coefficient, p, q).
    type Term = (usize, Vec<(f64, i32, i32)>);
    let mut basis: Vec<Term> = vec![
        // n = 0: r^2 - 2 a^2 ln r.
        (0, vec![(1.0, 2, 0), (-2.0 * a * a, 0, 1)]),
    ];
    for n in 1..=terms {
        let k = 2 * n as i32;
        // F(a) = F'(a) = 0; C r^-k + D r^(2-k) cancel r^k or r^(k+2).
        for p in [k, k + 2] {
            let va = a.powi(p);
            let da = p as f64 * a.powi(p - 1);
            let (m11, m12) = (a.powi(-k), a.powi(2 - k));
            let (m21, m22) = (-k as f64 * a.powi(-k - 1), (2 - k) as f64 * a.powi(1 - k));
            let det = m11 * m22 - m12 * m21;
            let c = (-va * m22 + da * m12) / det;
            let d = (-da * m11 + va * m21) / det;
            basis.push((n, vec![(1.0, p, 0), (c, -k, 0), (d, 2 - k, 0)]));
        }
    }
    // (sigma_r, sigma_theta, tau) from the Airy function.
    let polar = |j: usize, r: f64, t: f64| {
        let (n, parts) = &basis[j];
        let (mut f, mut f1, mut f2) = (0.0, 0.0, 0.0);
        for &(c, p, q) in parts {
            let pf = p as f64;
            if q == 0 {
                f += c * r.powi(p);
                f1 += c * pf * r.powi(p - 1);
                f2 += c * pf * (pf - 1.0) * r.powi(p - 2);
            } else {
                f += c * r.ln();
                f1 += c / r;
                f2 -= c / (r * r);
            }
        }
        let m = 2.0 * *n as f64;
        let (s, co) = (m * t).sin_cos();
        [
            (f1 / r - m * m * f / (r * r)) * co,
            f2 * co,
            m * (f1 / r - f / (r * r)) * s,
        ]
    };
    let cartesian = |j: usize, x: f64, y: f64| {
        let (r, t) = (x.hypot(y), y.atan2(x));
        let [sr, st, tau] = polar(j, r, t);
        let (s, c) = t.sin_cos();
        [
            sr * c * c + st * s * s - 2.0 * tau * s * c,
            sr * s * s + st * c * c + 2.0 * tau * s * c,
            (sr - st) * s * c + tau * (c * c - s * s),
        ]
    };
    // Strip along x, unit tension at x = height, free edge y = 1.
    let points = 8 * terms;
    let (mut m, mut rhs) = (Vec::new(), Vec::new());
    for i in 0..points {
        let s = 0.5 * (1.0 - (PI * (i as f64 + 0.5) / points as f64).cos());
        for (x, y, component, target) in [
            (height * s, 1.0, 1, 0.0),
            (height * s, 1.0, 2, 0.0),
            (height, s, 0, 1.0),
            (height, s, 2, 0.0),
        ] {
            m.push(
                (0..basis.len())
                    .map(|j| cartesian(j, x, y)[component])
                    .collect(),
            );
            rhs.push(target);
        }
    }
    let x: Vec<f64> = least_squares(m, rhs);
    // The minimum section must carry the applied load: int_a^1 sigma_x dy = 1.
    let steps = 2000;
    let h = (1.0 - a) / steps as f64;
    let load: f64 = (0..steps)
        .map(|i| {
            let y = a + (i as f64 + 0.5) * h;
            h * (0..basis.len())
                .map(|j| x[j] * cartesian(j, 0.0, y)[0])
                .sum::<f64>()
        })
        .sum();
    assert!((load - 1.0).abs() < 2e-3, "{ratio}: section load {load}");
    let peak: f64 = (0..basis.len())
        .map(|j| x[j] * polar(j, a, 0.5 * PI)[1])
        .sum();
    peak * (1.0 - ratio)
}

/// Audit P6, the Peterson/Howland fit used as a cross-check in
/// `tests/notched.rs`, and the Heywood factor it checks. Method: collocation
/// solution of Howland's problem. Tolerance: fit 1 %, Heywood 3 %.
// 3.14 is a fitted coefficient of the published polynomial, not pi.
#[allow(clippy::approx_constant)]
#[test]
fn p6_width_factors_against_howland_collocation() {
    assert!((howland_net_kt(0.02, 10) - 3.0 * 0.98).abs() < 0.01);
    for x in [0.1, 0.2, 0.3, 0.4, 0.5] {
        let coarse = howland_net_kt(x, 16);
        let exact = howland_net_kt(x, 20);
        assert!((coarse / exact - 1.0).abs() < 1e-3, "{x}: {coarse} {exact}");
        let fit = 3.0 - 3.14 * x + 3.667 * x * x - 1.527 * x * x * x;
        let heywood = 3.0 * heywood_width_factor(x, 1.0).unwrap() * (1.0 - x);
        println!("P6: D/W = {x}: Howland {exact:.4}, fit {fit:.4}, Heywood {heywood:.4}");
        assert!((fit / exact - 1.0).abs() < 0.01);
        assert!((heywood / exact - 1.0).abs() < 0.03);
    }
}

// --------------------------------------------------------------------- P7 ---

/// Lowest `Nx` of an infinitely long simply supported strip for half
/// wavelength `l`: finite differences across the width (`n` intervals) of
/// `D22 Y'''' - 2 (D12 + 2 D66) al^2 Y'' + D11 al^4 Y = N al^2 Y`, solved by
/// inverse iteration.
fn strip_load(d: &Stiffness, b: f64, l: f64, n: usize) -> f64 {
    let m = n - 1;
    let h = b / n as f64;
    let al = PI / l;
    let mut t = vec![vec![0.0; m]; m];
    for i in 0..m {
        t[i][i] = 2.0 / (h * h);
        if i + 1 < m {
            t[i][i + 1] = -1.0 / (h * h);
            t[i + 1][i] = -1.0 / (h * h);
        }
    }
    let mut a = vec![vec![0.0; m]; m];
    for i in 0..m {
        for j in 0..m {
            let square: f64 = (0..m).map(|k| t[i][k] * t[k][j]).sum();
            a[i][j] = d.d22 * square + 2.0 * (d.d12 + 2.0 * d.d66) * al * al * t[i][j];
        }
        a[i][i] += d.d11 * al.powi(4);
    }
    let mut y: Vec<f64> = (0..m).map(|i| 1.0 + i as f64 / m as f64).collect();
    let mut value = 0.0;
    for _ in 0..12 {
        let x = solve(a.clone(), y.clone());
        let dot: f64 = x.iter().zip(&y).map(|(a, b)| a * b).sum();
        let norm: f64 = x.iter().map(|v| v * v).sum();
        value = dot / norm;
        y = x.iter().map(|v| v / norm.sqrt()).collect();
    }
    value / (al * al)
}

/// Audit P7, long orthotropic plate. Method: finite differences across the
/// width, minimised numerically over the half wavelength. Tolerance 1e-3.
#[test]
fn p7_long_plate_against_finite_differences() {
    let d = Stiffness::orthotropic(9000.0, 800.0, 2500.0, 1100.0);
    let b = 210.0;
    let (l, n) = minimise(|l| strip_load(&d, b, l, 40), 100.0, 600.0);
    let code = long_plate_compression(&d, b).unwrap();
    println!(
        "P7: finite differences {n:.5} at {l:.2}, code {:.5}",
        code.nx_cr
    );
    assert!((code.nx_cr / n - 1.0).abs() < 1e-3);
    assert!((code.half_wavelength / l - 1.0).abs() < 1e-2);
}

// ----------------------------------------------------------------- P9, P10 ---

/// One-dimensional integrals `int X_i^(p) X_j^(q)` over `0..1` by Simpson's
/// rule; `basis(i, x)` returns value, first and second derivative.
fn integrals(n: usize, basis: &dyn Fn(usize, f64) -> [f64; 3]) -> Vec<[[Vec<f64>; 3]; 3]> {
    let steps = 2000;
    let mut m: [[Vec<f64>; 3]; 3] =
        std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; n * n]));
    for s in 0..=steps {
        let x = s as f64 / steps as f64;
        let w = if s == 0 || s == steps {
            1.0
        } else if s % 2 == 1 {
            4.0
        } else {
            2.0
        } / (3.0 * steps as f64);
        let f: Vec<[f64; 3]> = (0..n).map(|i| basis(i, x)).collect();
        for p in 0..3 {
            for q in 0..3 {
                for i in 0..n {
                    for j in 0..n {
                        m[p][q][i * n + j] += w * f[i][p] * f[j][q];
                    }
                }
            }
        }
    }
    vec![m]
}

/// Buckling coefficient `k = N b^2 / (pi^2 D)` of a square isotropic plate
/// with the same basis both ways, for unit `nx` or unit `nxy`.
fn square_k(n: usize, basis: &dyn Fn(usize, f64) -> [f64; 3], shear: bool) -> f64 {
    let nu = 0.3;
    let m = &integrals(n, basis)[0];
    let size = n * n;
    let mut k = vec![vec![0.0; size]; size];
    let mut g = vec![vec![0.0; size]; size];
    for r in 0..size {
        for c in 0..size {
            let (i, p, j, q) = (r / n, r % n, c / n, c % n);
            let x = |a: usize, b: usize| m[a][b][i * n + j];
            let y = |a: usize, b: usize| m[a][b][p * n + q];
            k[r][c] = x(2, 2) * y(0, 0)
                + x(0, 0) * y(2, 2)
                + nu * (x(2, 0) * y(0, 2) + x(0, 2) * y(2, 0))
                + 2.0 * (1.0 - nu) * x(1, 1) * y(1, 1);
            g[r][c] = if shear {
                -(x(1, 0) * y(0, 1) + x(0, 1) * y(1, 0))
            } else {
                x(1, 1) * y(0, 0)
            };
        }
    }
    // Cholesky K = L L^T.
    let mut l = vec![vec![0.0; size]; size];
    for i in 0..size {
        for j in 0..=i {
            let s = k[i][j] - (0..j).map(|p| l[i][p] * l[j][p]).sum::<f64>();
            l[i][j] = if i == j { s.sqrt() } else { s / l[j][j] };
        }
    }
    let apply = |v: &[f64]| {
        let mut x: Vec<f64> = (0..size)
            .map(|i| (0..size).map(|j| g[i][j] * v[j]).sum())
            .collect();
        for i in 0..size {
            let s: f64 = (0..i).map(|j| l[i][j] * x[j]).sum();
            x[i] = (x[i] - s) / l[i][i];
        }
        for i in (0..size).rev() {
            let s: f64 = (i + 1..size).map(|j| l[j][i] * x[j]).sum();
            x[i] = (x[i] - s) / l[i][i];
        }
        x
    };
    let energy = |v: &[f64]| {
        (0..size)
            .map(|i| v[i] * (0..size).map(|j| k[i][j] * v[j]).sum::<f64>())
            .sum::<f64>()
    };
    // Power iteration on (K^-1 G)^2: shear eigenvalues come in +- pairs.
    let mut v: Vec<f64> = (0..size).map(|i| 1.0 / (1.0 + i as f64)).collect();
    let mut mu2 = 0.0;
    for _ in 0..400 {
        let w = apply(&apply(&v));
        let norm = energy(&w).sqrt();
        let next = norm / energy(&v).sqrt();
        v = w.iter().map(|x| x / norm).collect();
        if (next / mu2 - 1.0_f64).abs() < 1e-11 {
            mu2 = next;
            break;
        }
        mu2 = next;
    }
    1.0 / mu2.sqrt() / (PI * PI)
}

fn crate_k(edge: Edge, loads: PanelLoads, terms: usize) -> f64 {
    let plate = Plate {
        a: 1.0,
        b: 1.0,
        stiffness: Stiffness::isotropic(1.0, 0.3),
    };
    let options = RitzOptions {
        terms_x: terms,
        terms_y: terms,
        convergence_points: 1,
    };
    ritz::buckling(&plate, &Edges::all(edge), &loads, &options)
        .unwrap()
        .load_factor
        .unwrap()
        / (PI * PI)
}

/// Audit P9, square simply supported plate in shear (9.34 against 9.325).
/// Method: Ritz with the basis `x (1 - x) T_i(2x - 1)` (the crate uses sines
/// here). Converged value 9.3245: 9.325 is the closer, 9.34 is 0.17 % high.
#[test]
fn p9_square_shear_coefficient() {
    let basis = |i: usize, x: f64| {
        let z = 2.0 * x - 1.0;
        // Chebyshev polynomial and derivatives in z by recurrence.
        let (mut prev, mut cur) = ([1.0, 0.0, 0.0], [z, 1.0, 0.0]);
        for _ in 1..i {
            let next = [
                2.0 * z * cur[0] - prev[0],
                2.0 * cur[0] + 2.0 * z * cur[1] - prev[1],
                4.0 * cur[1] + 2.0 * z * cur[2] - prev[2],
            ];
            prev = cur;
            cur = next;
        }
        let t = if i == 0 { prev } else { cur };
        let (g, g1, g2) = (x * (1.0 - x), 1.0 - 2.0 * x, -2.0);
        [
            g * t[0],
            g1 * t[0] + g * 2.0 * t[1],
            g2 * t[0] + 4.0 * g1 * t[1] + g * 4.0 * t[2],
        ]
    };
    let coarse = square_k(8, &basis, true);
    let k = square_k(10, &basis, true);
    println!("P9: k = {coarse:.5} (8 terms), {k:.5} (10 terms)");
    assert!((coarse / k - 1.0).abs() < 2e-4);
    assert!((k - 9.3245).abs() < 5e-4);
    assert!((k - 9.325).abs() < (k - 9.34).abs());
    let nxy = PanelLoads {
        nxy: 1.0,
        ..Default::default()
    };
    assert!((crate_k(Edge::Simple, nxy, 14) / k - 1.0).abs() < 2e-4);
}

/// Audit P10, square clamped plate in compression (10.07). Method: Ritz with
/// clamped-beam eigenfunctions (the crate uses
/// Legendre polynomials here). Converged value 10.074.
#[test]
fn p10_clamped_square_compression_coefficient() {
    let basis = |i: usize, x: f64| {
        // Roots of cos(L) cosh(L) = 1 near (i + 3/2) pi.
        let mut l = (i as f64 + 1.5) * PI;
        for _ in 0..30 {
            let e = 1.0 / l.cosh();
            l -= (l.cos() - e) / (-l.sin() + e * l.tanh());
        }
        // X = cosh - cos - s (sinh - sin), written so that the large
        // exponentials do not cancel.
        let den = l.sinh() - l.sin();
        let s = (l.cosh() - l.cos()) / den;
        let one_minus_s = (l.cos() - l.sin() - (-l).exp()) / den;
        let up = 0.5 * one_minus_s * (l * x).exp();
        let down = 0.5 * (1.0 + s) * (-l * x).exp();
        let (sin, cos) = (l * x).sin_cos();
        [
            up + down - cos + s * sin,
            l * (up - down + sin + s * cos),
            l * l * (up + down + cos - s * sin),
        ]
    };
    let coarse = square_k(8, &basis, false);
    let k = square_k(11, &basis, false);
    println!("P10: k = {coarse:.5} (8 terms), {k:.5} (11 terms)");
    assert!((coarse / k - 1.0).abs() < 2e-3);
    assert!((k - 10.074).abs() < 5e-3);
    let nx = PanelLoads {
        nx: 1.0,
        ..Default::default()
    };
    assert!((crate_k(Edge::Clamped, nx, 10) / k - 1.0).abs() < 5e-4);
}
