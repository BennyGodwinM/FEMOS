//! Formula audit, rows T1 to T15 of `docs/guide/theory/audit.md`.
//!
//! Three kinds of evidence are used, and each test says which:
//! an independent elasticity solution computed in this file, exact limits, and
//! values or equations read in a document (cited with the test).
//!
//! The independent solutions share nothing with the formulas under test:
//! * `collocation`: Muskhelishvili potentials as a Laurent series that leaves
//!   the crack or hole exactly traction free, with the outer rectangle
//!   satisfied by least squares.
//! * `hole_cracks`: cracks at a hole as distributed dislocations; the hole is
//!   satisfied exactly by the circle theorem and the crack faces by
//!   Gauss-Chebyshev collocation.

use sf_fatigue::growth::*;
use sf_fatigue::notch::*;
use sf_fatigue::sif::*;
use sf_fatigue::spectrum::*;
use sf_fatigue::strain_life::*;
use sf_fatigue::surface_crack::*;
use std::f64::consts::PI;
use std::ops::{Add, Div, Mul, Sub};

fn close(got: f64, want: f64, rel: f64) {
    assert!(
        (got - want).abs() <= rel * want.abs(),
        "{got} differs from {want} by more than {rel}"
    );
}

// ---------------------------------------------------------------- solvers

#[derive(Clone, Copy)]
struct C(f64, f64);
impl C {
    fn conj(self) -> C {
        C(self.0, -self.1)
    }
    fn sqrt(self) -> C {
        let r = self.0.hypot(self.1).sqrt();
        let t = 0.5 * self.1.atan2(self.0);
        C(r * t.cos(), r * t.sin())
    }
    fn powi(self, n: i32) -> C {
        let r = self.0.hypot(self.1).powi(n);
        let t = self.1.atan2(self.0) * f64::from(n);
        C(r * t.cos(), r * t.sin())
    }
}
impl Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
}
impl Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
}
impl Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
}
impl Div for C {
    type Output = C;
    fn div(self, o: C) -> C {
        let d = o.0 * o.0 + o.1 * o.1;
        let n = self * o.conj();
        C(n.0 / d, n.1 / d)
    }
}

/// Least squares by modified Gram-Schmidt on the columns.
fn least_squares(mut cols: Vec<Vec<f64>>, mut rhs: Vec<f64>) -> Vec<f64> {
    let n = cols.len();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let mut r = vec![vec![0.0; n]; n];
    let mut y = vec![0.0; n];
    for i in 0..n {
        r[i][i] = dot(&cols[i], &cols[i]).sqrt();
        let d = r[i][i];
        cols[i].iter_mut().for_each(|v| *v /= d);
        let q = cols[i].clone();
        for j in i + 1..n {
            r[i][j] = dot(&q, &cols[j]);
            let f = r[i][j];
            cols[j].iter_mut().zip(&q).for_each(|(v, q)| *v -= f * q);
        }
        y[i] = dot(&q, &rhs);
        let f = y[i];
        rhs.iter_mut().zip(&q).for_each(|(v, q)| *v -= f * q);
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| r[i][j] * x[j]).sum();
        x[i] = (y[i] - s) / r[i][i];
    }
    x
}

#[derive(Clone, Copy, PartialEq)]
enum Inner {
    /// Crack of half length `size`: `z = size (zeta + 1/zeta) / 2`.
    Crack,
    /// Hole of radius 1: `z = zeta`.
    Hole,
}

/// Uniaxial tension 1 on a rectangle of half width `w`, half height `h`, with a
/// central crack or hole. Returns `phi'(zeta = 1)`.
fn collocation(inner: Inner, size: f64, w: f64, h: f64, terms: i32) -> f64 {
    let map = |z: C| match inner {
        Inner::Crack => {
            let u = z * C(1.0 / size, 0.0);
            u + (u - C(1.0, 0.0)).sqrt() * (u + C(1.0, 0.0)).sqrt()
        }
        Inner::Hole => z,
    };
    let count = 6 * terms;
    let mut points = Vec::new();
    for i in 0..count {
        let t = 0.5 * (1.0 - (PI * (f64::from(i) + 0.5) / f64::from(count)).cos());
        points.push(C(w, h * t));
        points.push(C(w * t, h));
    }
    let scale = map(C(w, h)).powi(1);
    let scale = scale.0.hypot(scale.1);
    let exponents: Vec<i32> = (-terms..terms).map(|k| 2 * k + 1).collect();
    let cols: Vec<Vec<f64>> = exponents
        .iter()
        .map(|&n| {
            let s = scale.powi(-n.abs());
            let phi = |v: C| v.powi(n) * C(s, 0.0);
            let dphi = |v: C| v.powi(n - 1) * C(s * f64::from(n), 0.0);
            let mut col = Vec::new();
            for &z in &points {
                let zeta = map(z);
                let inv = C(1.0, 0.0) / zeta;
                // omega'(zeta) dz/dzeta, and omega(1/zeta).
                let (d, mirrored) = match inner {
                    Inner::Crack => (
                        (C(1.0, 0.0) - inv * inv) * C(0.5 * size, 0.0),
                        (zeta + inv) * C(0.5 * size, 0.0),
                    ),
                    Inner::Hole => (C(1.0, 0.0), inv),
                };
                // psi(zeta) = -phi(1/zeta) - omega(1/zeta) phi'(zeta)/omega'.
                let psi = C(0.0, 0.0) - phi(inv) - mirrored * dphi(zeta) / d;
                let f = phi(zeta) + z * (dphi(zeta) / d).conj() + psi.conj();
                col.push(f.0);
                col.push(f.1);
            }
            col
        })
        .collect();
    // Force resultant of uniaxial tension: f = x on the outer boundary.
    let rhs = points.iter().flat_map(|z| [z.0, 0.0]).collect();
    let x = least_squares(cols, rhs);
    exponents
        .iter()
        .zip(&x)
        .map(|(&n, c)| c * f64::from(n) * scale.powi(-n.abs()))
        .sum()
}

/// `K / (S sqrt(pi a))` of a centre crack in a long strip, `l = 2a/W`.
fn centre_numerical(l: f64) -> f64 {
    2.0 * collocation(Inner::Crack, l, 1.0, 2.5, 24) / l
}

/// Net-section `Kt` of a central hole in a long strip, `x = d/W`.
fn strip_hole_numerical(x: f64) -> f64 {
    let w = 1.0 / x;
    // Hoop stress at the hole edge on the net section is 4 Re phi'(1).
    4.0 * collocation(Inner::Hole, 1.0, w, 2.5 * w, 24) * (1.0 - x)
}

/// Stress `s_yy` at `(x, 0)` from a unit opening dislocation at `(t, 0)` next
/// to a traction-free hole of radius 1.
fn dislocation_near_hole(x: f64, t: f64) -> f64 {
    let (w, dw, ddw) = (1.0 / x, -1.0 / (x * x), 2.0 / (x * x * x));
    let u = w - t;
    // Derivatives of the circle-theorem potentials; the last term of each
    // removes the remote stress that the images leave behind.
    let d1 = -1.0 / u + (x - t) * dw / (u * u) - dw / u - 1.0 / t;
    let d2 = 2.0 * dw / (u * u) + (x - t) * (ddw / (u * u) - 2.0 * dw * dw / (u * u * u)) - ddw / u
        + dw * dw / (u * u);
    let psi = -dw / u - dw * d1 - w * d2 - 1.0 / (t * x * x);
    // A dislocation of opposite sign at the centre, itself with a free hole,
    // closes the net opening of the crack.
    let closing = -2.0 / x - 2.0 / (x * x * x);
    2.0 / (x - t) + 2.0 * d1 + x * d2 + psi + closing
}

/// `K / (S sqrt(pi l))` for one or two radial cracks of length `l` from a hole
/// of radius 1 in an infinite plate in tension.
fn hole_cracks(l: f64, two: bool, n: usize) -> f64 {
    let h = 0.5 * l;
    let tau = |k: usize| (PI * (2 * k + 1) as f64 / (2 * n) as f64).cos();
    let mut m = vec![vec![0.0; n + 1]; n];
    for (r, row) in m.iter_mut().enumerate().take(n - 1) {
        let x = 1.0 + h * (1.0 + (PI * (r + 1) as f64 / n as f64).cos());
        for (k, v) in row.iter_mut().take(n).enumerate() {
            let t = 1.0 + h * (1.0 + tau(k));
            let mut g = dislocation_near_hole(x, t);
            if two {
                g -= dislocation_near_hole(x, -t);
            }
            *v = PI / n as f64 * h * g;
        }
        // Minus the Kirsch hoop stress on the crack line.
        row[n] = -(1.0 + 0.5 / (x * x) + 1.5 / x.powi(4));
    }
    // Interpolation weights for the density at tau = -1: it is zero there.
    let end = |k: usize| {
        let a = PI * (2 * k + 1) as f64 / (4 * n) as f64;
        (a * (2 * n - 1) as f64).sin() / a.sin() / n as f64
    };
    for (k, v) in m[n - 1].iter_mut().take(n).enumerate() {
        *v = end(n - 1 - k);
    }
    // Gaussian elimination with partial pivoting.
    for c in 0..n {
        let p = (c..n)
            .max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))
            .unwrap();
        m.swap(c, p);
        for i in c + 1..n {
            let f = m[i][c] / m[c][c];
            for j in c..=n {
                m[i][j] -= f * m[c][j];
            }
        }
    }
    let mut f = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| m[i][j] * f[j]).sum();
        f[i] = (m[i][n] - s) / m[i][i];
    }
    let tip: f64 = (0..n).map(|k| end(k) * f[k]).sum();
    // K = 2 pi^(3/2) f(1) sqrt(h).
    2.0 * PI.powf(1.5) * tip * h.sqrt() / (PI * l).sqrt()
}

// ------------------------------------------------------- the solvers' checks

/// The independent solvers must meet exact limits before they judge anything:
/// 1 (centre crack, wide plate), 3 (Kirsch), 3 x 1.1215 (crack of no length at
/// a hole) and the long-crack limits `sqrt((l + 2r)/2l)`, `sqrt((l + r)/l)`.
/// The two-resolution checks show they are converged.
#[test]
fn audit_independent_solvers_meet_exact_limits() {
    close(centre_numerical(0.001), 1.0, 1e-5);
    close(strip_hole_numerical(0.001), 3.0, 2e-3);
    for two in [false, true] {
        close(hole_cracks(0.001, two, 60), 3.0 * 1.1215, 3e-3);
        close(hole_cracks(1.3, two, 60), hole_cracks(1.3, two, 100), 1e-4);
    }
    close(
        hole_cracks(100.0, false, 60),
        (102.0_f64 / 200.0).sqrt(),
        2e-3,
    );
    close(hole_cracks(100.0, true, 60), 1.01_f64.sqrt(), 2e-3);
    let finer = 2.0 * collocation(Inner::Crack, 0.6, 1.0, 3.5, 30) / 0.6;
    close(centre_numerical(0.6), finer, 1e-4);
}

// ------------------------------------------------------------- T1, T2, T3

/// T1. Newman-Raju finite width. NASA TM-85793 eq. 11, read from the page
/// image: `fw = [sec((pi c / 2b) sqrt(a/t))]^(1/2)`, `c/b < 0.5`. The same
/// expression, with `W = 2b`, is eq. 36 of NASA TM-103591.
#[test]
fn audit_t01_surface_crack_finite_width() {
    let p = PartCrack {
        a: 0.64,
        c: 0.8,
        thickness: 1.0,
        b: 2.0,
        tension: 1.0,
        bending: 0.0,
    };
    // c/b = 0.4, sqrt(a/t) = 0.8, so the argument is 0.16 pi.
    let want = (1.0 / (0.16 * PI).cos()).sqrt();
    close(surface_crack(p, 90.0).unwrap().f_w, want, 1e-12);
}

/// T2. Forman: NASA TM-103591 eq. 48, `C dK^n / ((1 - R) Kc - dK)`.
/// Hand value: R = 0.5, dK = 15, so `1e-8 * 15^3 / (30 - 15) = 2.25e-6`.
#[test]
fn audit_t02_forman() {
    let law = GrowthLaw::Forman {
        c: 1e-8,
        n: 3.0,
        kc: 60.0,
        compression: Compression::Clip,
    };
    let r = law.rate(30.0, 15.0, 0.01).unwrap();
    close(r.da_dn.unwrap(), 2.25e-6, 1e-12);
}

/// T3. The plastic zone coefficient is an input (no constant in the code). The
/// documented typical values are NASA TM-103591 eqs. 15 and 16, Irwin's first
/// order radius: `(1/2pi)(K/sys)^2` in plane stress, `1/6pi` in plane strain.
/// This checks that the code's zone goes as `K^2`: just after one overload a
/// smaller cycle is retarded by `(rp / rp_ol)^m = (K / K_ol)^(2m)`.
#[test]
fn audit_t03_plastic_zone_form() {
    let law = GrowthLaw::Paris {
        c: 1e-9,
        m: 3.0,
        compression: Compression::Clip,
    };
    let cycle = |max| LoadCycle {
        max,
        min: 0.0,
        count: 1.0,
    };
    let grow_with = |retardation| {
        let options = GrowthOptions {
            max_blocks: 1,
            retardation,
            ..GrowthOptions::default()
        };
        let spectrum = [cycle(200.0), cycle(100.0)];
        let geometry = Geometry::Constant(1.0);
        grow(law, &geometry, &spectrum, 0.01, 1.0, options).unwrap()
    };
    let wheeler = Wheeler {
        exponent: 1.0,
        yield_strength: 400.0,
        zone_coefficient: 1.0 / (2.0 * PI),
    };
    let plain = grow_with(None).history;
    let slowed = grow_with(Some(wheeler)).history;
    let second = |h: &[[f64; 2]]| h[h.len() - 1][1] - h[1][1];
    // The zone left by the overload, less what the crack has grown into it.
    let a1 = plain[1][1];
    let zone = |k: f64| (k / 400.0).powi(2) / (2.0 * PI);
    let first = zone(200.0 * (PI * 0.01).sqrt());
    let next = zone(100.0 * (PI * a1).sqrt());
    let want = next / (first - (a1 - 0.01));
    close(second(&slowed) / second(&plain), want, 1e-3);
}

// ---------------------------------------------------------------- T4 to T7

/// T4. Feddersen secant. NASA TM-103591 section 3.4.1 item 1 (secondary):
/// `sqrt(sec(pi a / W))`, `a` the half length, `a/W <= 0.8` as printed there.
/// Also within 0.8 % of the independent strip solution up to `2a/W = 0.8`.
#[test]
fn audit_t04_secant() {
    for l in [0.1, 0.3, 0.5, 0.7, 0.8] {
        let got = centre_factor(0.5 * l, 1.0, CentreWidth::Secant).unwrap();
        close(got, (1.0 / (PI * 0.5 * l).cos()).sqrt(), 1e-12);
        close(got, centre_numerical(l), 0.008);
    }
}

fn centre_against_numerical(formula: CentreWidth, l_max: f64, tol: f64) {
    for i in 1..=16 {
        let l = f64::from(i) / 20.0;
        if l <= l_max {
            let got = centre_factor(0.5 * l, 1.0, formula).unwrap();
            close(got, centre_numerical(l), tol);
        }
    }
}

/// T5. Tada's corrected secant: within 0.2 % of the independent strip solution
/// for `2a/W <= 0.8`. The second check pins the coefficients:
/// at l = 0.5, `(1 - 0.00625 + 0.00375) 2^(1/4)`.
#[test]
fn audit_t05_tada_centre() {
    centre_against_numerical(CentreWidth::Tada, 0.8, 0.002);
    let got = centre_factor(0.25, 1.0, CentreWidth::Tada).unwrap();
    close(got, 0.9975 * 2.0_f64.powf(0.25), 1e-12);
}

/// T6. Isida polynomial: within 1.2 % of the independent strip solution over
/// its range `2a/W <= 0.7`. Pinned at l = 0.5:
/// `1 + 0.064 - 0.072 + 0.190625`.
#[test]
fn audit_t06_isida_centre() {
    centre_against_numerical(CentreWidth::Isida, 0.7, 0.012);
    let got = centre_factor(0.25, 1.0, CentreWidth::Isida).unwrap();
    close(got, 1.182625, 1e-12);
}

/// T7. Irwin tangent. It is the factor for a row of collinear cracks, not for
/// one crack in a strip, and reads low against the strip: within 1 % to
/// `2a/W = 0.2`, 5 % low at 0.5, 14 % low at 0.8.
#[test]
fn audit_t07_irwin_tangent() {
    centre_against_numerical(CentreWidth::IrwinTangent, 0.2, 0.01);
    centre_against_numerical(CentreWidth::IrwinTangent, 0.5, 0.05);
    let at = |l: f64| centre_factor(0.5 * l, 1.0, CentreWidth::IrwinTangent).unwrap();
    close(at(0.5), (4.0 / PI).sqrt(), 1e-12);
    close(at(0.8) / centre_numerical(0.8), 0.864, 0.002);
}

// --------------------------------------------------------------- T8 to T10

/// T8. Single edge crack, Tada. Reference: boundary collocation values in
/// T. Fett, FZKA 6025 (1998), Table 1, `H/W = 1.5`, listed as
/// `F (1 - a/W)^(3/2)`. Limits: 1.1215 at 0 and as the ligament vanishes.
#[test]
fn audit_t08_single_edge_tada() {
    let table = [
        (0.1, 1.0170),
        (0.2, 0.9800),
        (0.3, 0.9722),
        (0.4, 0.9813),
        (0.5, 0.9985),
        (0.6, 1.0203),
        (0.7, 1.0440),
        (0.8, 1.0683),
    ];
    let f = |l| single_edge_factor(l, 1.0, SingleEdge::Tada).unwrap();
    for (l, v) in table {
        close(f(l), v / (1.0_f64 - l).powf(1.5), 0.005);
    }
    close(f(0.0), 1.1215, 1e-3);
    close(f(0.9999) * 0.0001_f64.powf(1.5), 1.1215, 3e-3);
    // Pins 0.752, 2.02 and 0.37 at l = 0.5.
    let s = 1.0 - (PI / 4.0).sin();
    let top = 0.752 + 1.01 + 0.37 * s.powi(3);
    close(f(0.5), (4.0 / PI).sqrt() * top / (PI / 4.0).cos(), 1e-12);
}

/// T9 and T10 references: Fett, FZKA 6025, Table 30, `L/W = 1.5`, listed as
/// `F (1 - a/b)^(1/2)` with `b` the half width.
const DOUBLE_EDGE_TABLE: [(f64, f64); 4] =
    [(0.4, 0.8891), (0.5, 0.8389), (0.6, 0.7900), (0.7, 0.7420)];

fn double_edge_checks(formula: DoubleEdge, tol: f64) {
    let f = |l: f64| double_edge_factor(0.5 * l, 1.0, formula).unwrap();
    for (l, v) in DOUBLE_EDGE_TABLE {
        close(f(l), v / (1.0 - l).sqrt(), tol);
    }
    close(f(0.0), 1.1215, 1e-3);
    // Vanishing ligament: F sqrt(1 - l) -> 2/pi.
    close(f(0.999_999) * 1e-6_f64.sqrt(), 2.0 / PI, 2e-3);
}

/// T9. Double edge polynomial: within 0.5 % of the collocation values.
#[test]
fn audit_t09_double_edge_polynomial() {
    double_edge_checks(DoubleEdge::Polynomial, 0.005);
    let got = double_edge_factor(0.25, 1.0, DoubleEdge::Polynomial).unwrap();
    // 1.122 - 0.2805 - 0.05125 + 0.058875 - 0.011875 = 0.83725.
    close(got, 0.83725 * 2.0_f64.sqrt(), 1e-12);
}

/// T10. Double edge tangent form: reads up to 2 % below the collocation values
/// (most at `2a/W = 0.5`); the polynomial of T9 is closer.
#[test]
fn audit_t10_double_edge_tangent() {
    double_edge_checks(DoubleEdge::Tangent, 0.021);
    let got = double_edge_factor(0.25, 1.0, DoubleEdge::Tangent).unwrap();
    // cos^4(pi/4) = 1/4.
    close(got, 1.0305 * (4.0 / PI).sqrt(), 1e-12);
}

// --------------------------------------------------------------------- T11

/// T11. Grandt's fit to Bowie against the independent dislocation solution,
/// `l/r` from 0 to 5: within 2.5 % (one crack and two). Beyond that the fit
/// tends to C (0.6762, 0.9439) instead of 0.7071 and 1, and reads about 4 %
/// and 5 % low at `l/r = 100`. Pins at `l/r = 1` hold the coefficients.
#[test]
fn audit_t11_bowie_fits() {
    for (two, cracks) in [(false, HoleCracks::One), (true, HoleCracks::Two)] {
        let fit = |l| hole_factor(l, 1.0, cracks).unwrap();
        for l in [0.001, 0.05, 0.1, 0.3, 0.5, 1.0, 2.0, 3.0, 5.0] {
            close(fit(l), hole_cracks(l, two, 60), 0.025);
        }
        let far = fit(100.0) / hole_cracks(100.0, two, 60);
        close(far, if two { 0.946 } else { 0.958 }, 0.003);
    }
    let one = hole_factor(1.0, 1.0, HoleCracks::One).unwrap();
    let two = hole_factor(1.0, 1.0, HoleCracks::Two).unwrap();
    close(one, 0.8733 / 1.3245 + 0.6762, 1e-12);
    close(two, 0.6866 / 1.2772 + 0.9439, 1e-12);
}

/// T11, one crack, second witness: NASA TM-103591 section 3.4.1 item 4
/// (secondary, a different fit of the same problem), `s = l/(r + l)`.
/// The two fits agree within 4 %.
#[test]
fn audit_t11_one_crack_against_second_fit() {
    for l in [0.0_f64, 0.1, 0.5, 1.0, 2.0, 5.0, 20.0] {
        let s = l / (1.0 + l);
        let other = (1.0 + 0.2 * (1.0 - s) + 0.3 * (1.0 - s).powi(6))
            * (2.243 - 2.64 * s + 1.352 * s * s - 0.248 * s.powi(3));
        let got = hole_factor(l, 1.0, HoleCracks::One).unwrap();
        close(got, other, 0.04);
    }
}

// ---------------------------------------------------------- T12, T13, T14

/// T12. Peterson `q = 1/(1 + a/r)`: stated in this form on anowysis.com,
/// "Notch Sensitivity", citing Peterson 1959 (secondary).
#[test]
fn audit_t12_peterson() {
    let n = fatigue_notch_factor(3.0, 3.0, NotchSensitivity::Peterson { a: 1.0 }).unwrap();
    close(n.q, 0.75, 1e-12);
    close(n.kf, 2.5, 1e-12);
}

/// T13. The cubic fit to Howland: within 1.2 % of the independent strip
/// solution for `d/W <= 0.8`, 3 at 0 and exactly
/// `3 - 3.14 + 3.667 - 1.527 = 2` as the ligament vanishes. Pinned at 0.5.
#[test]
fn audit_t13_pilkey_polynomial() {
    let fit = |x| {
        finite_width_hole(x, 1.0, FiniteWidthFit::Pilkey)
            .unwrap()
            .kt_net
    };
    for i in 1..=8 {
        let x = 0.1 * f64::from(i);
        close(fit(x), strip_hole_numerical(x), 0.012);
    }
    close(fit(0.0), 3.0, 1e-12);
    close(fit(0.999_999), 2.0, 1e-5);
    close(fit(0.5), 2.155875, 1e-12);
}

/// T14. Cyclic curve `e = s/E + (s/K')^(1/n')`: eq. 3 of arXiv 1806.04389
/// (secondary). Hand value: `500/200000 + 0.5^5`.
#[test]
fn audit_t14_cyclic_ramberg_osgood() {
    let curve = CyclicCurve {
        e: 200_000.0,
        k: 1000.0,
        n: 0.2,
    };
    close(curve.strain(500.0).unwrap(), 0.0025 + 0.03125, 1e-12);
    close(curve.stress(0.03375).unwrap(), 500.0, 1e-9);
}

// --------------------------------------------------------------------- T15

// The sequences and counts below are those of the ASTM E1049 examples as
// reproduced in the documentation of the `ffpack` Python package, "ASTM
// counting methods" (secondary; the standard itself was not read).

const E1049: [f64; 9] = [-2.0, 1.0, -3.0, 5.0, -1.0, 3.0, -4.0, 4.0, -2.0];

fn counts(cycles: &[Cycle]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for c in cycles {
        match out.iter_mut().find(|o| o.0 == c.range) {
            Some(o) => o.1 += c.count,
            None => out.push((c.range, c.count)),
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// T15, rainflow (5.4.4) and rainflow for repeating histories (5.4.5). Exact.
#[test]
fn audit_t15_rainflow() {
    let once = rainflow(&E1049, RainflowMethod::ThreePoint).unwrap();
    assert_eq!(
        counts(&once.cycles),
        [(3.0, 0.5), (4.0, 1.5), (6.0, 0.5), (8.0, 1.0), (9.0, 0.5)]
    );
    let repeating = rainflow(&E1049, RainflowMethod::Repeating).unwrap();
    assert_eq!(
        counts(&repeating.cycles),
        [(3.0, 1.0), (4.0, 1.0), (7.0, 1.0), (9.0, 1.0)]
    );
}

/// T15, range-pair (5.3). Exact.
#[test]
fn audit_t15_range_pair() {
    let r = range_pair(&E1049).unwrap();
    assert_eq!(
        counts(&r.cycles),
        [(3.0, 1.0), (4.0, 1.0), (6.0, 1.0), (8.0, 1.0)]
    );
}

/// T15, level-crossing (5.1), reference level 0. Exact.
#[test]
fn audit_t15_level_crossing() {
    let history = [
        -0.8, 1.3, 0.7, 3.4, 0.7, 2.5, -1.4, -0.5, -2.3, -2.2, -2.6, -2.4, -3.3, 1.5, 0.6, 3.4,
        -0.5,
    ];
    let levels = [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0];
    let got = level_crossings(&history, &levels, 0.0, CrossingRule::AwayFromReference).unwrap();
    let got: Vec<f64> = got.iter().map(|c| c.count).collect();
    assert_eq!(got, [1.0, 1.0, 2.0, 2.0, 5.0, 3.0, 2.0]);
}
