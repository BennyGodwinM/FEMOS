use sf_panels::notched::*;
use std::f64::consts::PI;
use std::ops::{Add, Div, Mul, Sub};

fn mat(ex: f64, ey: f64, gxy: f64, nuxy: f64) -> Orthotropy {
    Orthotropy { ex, ey, gxy, nuxy }
}

/// Simpson's rule with `n` (even) intervals.
fn simpson(f: impl Fn(f64) -> f64, a: f64, b: f64, n: usize) -> f64 {
    let h = (b - a) / n as f64;
    let mut s = f(a) + f(b);
    for i in 1..n {
        s += f(a + i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    s * h / 3.0
}

// Complex arithmetic for the exact Lekhnitskii solution.
#[derive(Clone, Copy)]
struct C(f64, f64);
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
        C(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
}
impl C {
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn sqrt(self) -> C {
        let r = self.abs();
        let re = (0.5 * (r + self.0)).max(0.0).sqrt();
        let im = (0.5 * (r - self.0)).max(0.0).sqrt();
        C(re, if self.1 < 0.0 { -im } else { im })
    }
}

/// Exact `sigma_x(0, y) / sigma` of an infinite orthotropic plate with a
/// circular hole of radius 1 (Lekhnitskii's complex potentials).
fn exact(m: &Orthotropy, y: f64) -> f64 {
    let b = m.ex / m.gxy - 2.0 * m.nuxy;
    let c = m.ex / m.ey;
    let disc = C(b * b - 4.0 * c, 0.0).sqrt();
    let root = |sq: C| {
        let r = sq.sqrt();
        if r.1 < 0.0 {
            C(-r.0, -r.1)
        } else {
            r
        }
    };
    let mu = [
        root((C(-b, 0.0) + disc) * C(0.5, 0.0)),
        root((C(-b, 0.0) - disc) * C(0.5, 0.0)),
    ];
    assert!((mu[0] - mu[1]).abs() > 1e-6, "repeated roots");
    let c1 = C(0.0, -0.5) / (mu[0] - mu[1]);
    let cs = [c1, C(-c1.0, -c1.1)];
    let mut sx = 1.0;
    for k in 0..2 {
        let z = mu[k] * C(y, 0.0);
        let mut w = (z * z - (C(1.0, 0.0) + mu[k] * mu[k])).sqrt();
        if (z + w).abs() < (z - w).abs() {
            w = C(-w.0, -w.1);
        }
        let zeta = (z + w) / (C(1.0, 0.0) - C(0.0, 1.0) * mu[k]);
        let dphi = C(-cs[k].0, -cs[k].1) / (zeta * w);
        sx += 2.0 * (mu[k] * mu[k] * dphi).0;
    }
    sx
}

#[test]
fn isotropic_kt_is_three() {
    for nu in [0.0, 0.3, 0.5] {
        let k = kt_infinite(&mat(70.0, 70.0, 70.0 / (2.0 * (1.0 + nu)), nu)).unwrap();
        assert!((k.kt - 3.0).abs() < 1e-12);
    }
}

#[test]
fn polynomial_against_exact_lekhnitskii_solution() {
    // (name, material, largest allowed error of sigma/sigma_far)
    let cases = [
        ("near isotropic", mat(70.0, 70.0, 26.0, 0.33), 0.02),
        ("quasi-isotropic-like", mat(60.0, 55.0, 22.0, 0.30), 0.05),
        ("0-dominated", mat(90.0, 40.0, 22.0, 0.35), 0.20),
        ("unidirectional", mat(140.0, 10.0, 5.0, 0.30), 1.5),
        ("+-45", mat(20.0, 20.0, 35.0, 0.75), 0.30),
    ];
    for (name, m, tol) in cases {
        let kt = kt_infinite(&m).unwrap().kt;
        assert!((exact(&m, 1.0) / kt - 1.0).abs() < 1e-9, "{name}");
        let mut worst: f64 = 0.0;
        for i in 0..=400 {
            let y = 1.0 + i as f64 * 0.01;
            let e = net_section_stress(kt, 1.0, y).unwrap() - exact(&m, y);
            worst = worst.max(e.abs());
        }
        println!("{name}: Kt = {kt:.3}, largest error {worst:.4}");
        assert!(worst < tol, "{name} {worst}");
    }
}

#[test]
fn net_section_carries_the_far_field_load() {
    // int_R^inf (sigma - sigma_far) dy = sigma_far R; substitute y = R/t.
    for kt in [2.0, 3.0, 5.5, 8.0] {
        let r = 2.5;
        let excess = simpson(
            |t| {
                if t == 0.0 {
                    0.5 * r
                } else {
                    (net_section_stress(kt, r, r / t).unwrap() - 1.0) * r / (t * t)
                }
            },
            0.0,
            1.0,
            400,
        );
        assert!((excess / r - 1.0).abs() < 1e-8, "{kt}: {excess}");
    }
    assert!((net_section_stress(5.5, 2.0, 2.0).unwrap() - 5.5).abs() < 1e-12);
}

#[test]
fn point_and_average_stress_match_the_stress_field() {
    for kt in [2.2, 3.0, 4.8] {
        for (r, d) in [(3.0, 1.0), (1.0, 4.0), (10.0, 0.5)] {
            let p = point_stress(kt, r, d, 500.0, HoleWidth::Infinite).unwrap();
            let s = net_section_stress(kt, r, r + d).unwrap();
            assert!((p.ratio * s - 1.0).abs() < 1e-12);
            assert!((p.strength - 500.0 * p.ratio).abs() < 1e-12);
            let a = average_stress(kt, r, d, 500.0, HoleWidth::Infinite).unwrap();
            let mean = simpson(|y| net_section_stress(kt, r, y).unwrap(), r, r + d, 2000) / d;
            assert!((a.ratio * mean - 1.0).abs() < 1e-9, "{kt} {r} {d}");
        }
    }
}

#[test]
fn hole_size_limits() {
    for kt in [2.2, 3.0, 4.8] {
        for f in [point_stress, average_stress] {
            let small = f(kt, 0.0, 1.0, 1.0, HoleWidth::Infinite).unwrap();
            assert!((small.ratio - 1.0).abs() < 1e-12);
            let large = f(kt, 1e6, 1.0, 1.0, HoleWidth::Infinite).unwrap();
            assert!((large.ratio * kt - 1.0).abs() < 1e-4, "{}", large.ratio);
        }
    }
}

#[test]
fn hand_case_point_stress() {
    // Kt = 3, R = 3, d0 = 1: xi = 0.75, 2 / (2 + 0.5625 + 3 * 0.31640625).
    let p = point_stress(3.0, 3.0, 1.0, 600.0, HoleWidth::Infinite).unwrap();
    assert!((p.ratio - 2.0 / 3.51171875).abs() < 1e-12);
    assert!((p.strength - 341.7).abs() < 0.05);
}

// 3.14 is a fitted coefficient of the published polynomial, not pi.
#[allow(clippy::approx_constant)]
#[test]
fn finite_width_factor_limits_and_published_fit() {
    assert!((heywood_width_factor(0.0, 1.0).unwrap() - 1.0).abs() < 1e-12);
    for x in [0.1, 0.2, 0.3, 0.4, 0.5] {
        let gross = 3.0 * heywood_width_factor(x, 1.0).unwrap();
        // Peterson's chart fit of Howland's solution, net-section Kt.
        let peterson = (3.0 - 3.14 * x + 3.667 * x * x - 1.527 * x * x * x) / (1.0 - x);
        println!("D/W = {x}: Heywood {gross:.3}, Peterson {peterson:.3}");
        assert!((gross / peterson - 1.0).abs() < 0.025);
    }
    // Net-section Kt tends to 2 as the ligaments vanish.
    let net = 3.0 * heywood_width_factor(0.9999, 1.0).unwrap() * 1e-4;
    assert!((net - 2.0).abs() < 1e-3);
    let wide = point_stress(3.0, 3.0, 1.0, 1.0, HoleWidth::Heywood(1e9)).unwrap();
    let inf = point_stress(3.0, 3.0, 1.0, 1.0, HoleWidth::Infinite).unwrap();
    assert!((wide.ratio - inf.ratio).abs() < 1e-8);
    let narrow = point_stress(3.0, 3.0, 1.0, 1.0, HoleWidth::Heywood(24.0)).unwrap();
    assert!(narrow.ratio < inf.ratio);
}

#[test]
fn centre_crack_criteria() {
    let (c, d) = (4.0, 1.5);
    let p = crack_point_stress(c, d, 1.0, CrackWidth::Infinite).unwrap();
    let x = c + d;
    assert!((p.ratio - (x * x - c * c).sqrt() / x).abs() < 1e-12);
    // Average of x / sqrt(x^2 - c^2); x = c cosh(u) removes the singularity.
    let u1 = ((c + d) / c).acosh();
    let mean = simpson(|u| c * u.cosh(), 0.0, u1, 200) / d;
    let a = crack_average_stress(c, d, 1.0, CrackWidth::Infinite).unwrap();
    assert!((a.ratio * mean - 1.0).abs() < 1e-9);
    for f in [crack_point_stress, crack_average_stress] {
        assert!((f(0.0, d, 1.0, CrackWidth::Infinite).unwrap().ratio - 1.0).abs() < 1e-12);
        assert!(f(1e9, d, 1.0, CrackWidth::Infinite).unwrap().ratio < 1e-4);
    }
    let s = crack_point_stress(c, d, 1.0, CrackWidth::Secant(16.0)).unwrap();
    assert!((s.width_factor - (1.0 / (PI / 4.0).cos()).sqrt()).abs() < 1e-12);
    assert!(s.ratio < p.ratio);
}

#[test]
fn invalid_input() {
    assert!(kt_infinite(&mat(0.0, 1.0, 1.0, 0.3)).is_err());
    assert!(net_section_stress(3.0, 2.0, 1.0).is_err());
    assert!(point_stress(3.0, 1.0, 0.0, 1.0, HoleWidth::Infinite).is_err());
    assert!(average_stress(3.0, 5.0, 1.0, 1.0, HoleWidth::Heywood(8.0)).is_err());
    assert!(crack_point_stress(5.0, 1.0, 1.0, CrackWidth::Secant(8.0)).is_err());
}
