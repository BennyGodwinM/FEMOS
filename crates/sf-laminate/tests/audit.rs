//! Formula audit, rows L1 to L7 of `docs/guide/theory/audit.md`.
//! Each test states its row, method and tolerance.

mod common;
use common::*;
use sf_laminate::*;

/// L1. Method: with `s23` not given, Hashin matrix compression must equal the
/// form that NASA/TM-2003-212663 (below eq. 10) gives for `S_T = Yc/2`, the
/// 45 degree fracture plane: `(s2/Yc)^2 + (t/S)^2`. Its eq. 10 is evaluated at
/// 45 degrees to obtain that value. Tolerance 1e-12.
#[test]
fn l1_default_s23_is_the_45_degree_value() {
    let st = strengths();
    let a: f64 = 45.0_f64.to_radians();
    let eq10 = st.yc * a.cos() * (a.sin() + a.cos() / (2.0 * a).tan());
    close(eq10, 0.5 * st.yc, 1e-12);
    let set = FailureSettings::new(Criterion::Hashin);
    for (s2, t) in [(-0.5 * st.yc, 0.5 * st.s), (-0.8 * st.yc, 0.2 * st.s)] {
        let r = evaluate(&carbon(), &st, &set, [0.0, s2, t], [0.0; 3]).unwrap();
        close(r.strengths.s23.unwrap(), eq10, 1e-12);
        close(
            r.failure_index,
            (s2 / st.yc).powi(2) + (t / st.s).powi(2),
            1e-12,
        );
    }
}

/// L2. Method: for an isotropic strength set (`Xt = Xc = Yt = Yc = X`,
/// `S = X/sqrt 3`) the default Tsai-Wu index must be the von Mises ratio
/// `(s1^2 - s1 s2 + s2^2 + 3 t^2)/X^2`, which holds only for `F12* = -0.5`.
/// Tolerance 1e-12.
#[test]
fn l2_default_f12_star_reduces_to_von_mises() {
    let x = 300.0;
    let st = Strengths::new(x, x, x, x, x / 3.0_f64.sqrt());
    let set = FailureSettings::new(Criterion::TsaiWu);
    for [s1, s2, t] in [[200.0, 150.0, 40.0], [-120.0, 90.0, 10.0]] {
        let r = evaluate(&carbon(), &st, &set, [s1, s2, t], [0.0; 3]).unwrap();
        let mises = (s1 * s1 - s1 * s2 + s2 * s2 + 3.0 * t * t) / (x * x);
        close(r.failure_index, mises, 1e-12);
    }
}

/// L3. Method: take the shear stress the crate recovers for a homogeneous
/// section, equate the shear strain energy `int tau^2/(2G) dz` to
/// `Q^2/(2 k G h)` to get `k`, and check that the crate's shear stiffness with
/// that `k` is `5/6 G h`. Simpson over 64 plies; tolerance 1e-7.
#[test]
fn l3_shear_correction_of_a_homogeneous_section_is_five_sixths() {
    let (e, nu, h, q) = (70_000.0, 0.33, 2.0, 80.0);
    let iso = Lamina::isotropic(e, nu, 0.0);
    let lam = Laminate::new(&vec![ply(iso, h / 64.0, 0.0); 64], None).unwrap();
    let r = interlaminar_shear(&lam, q, 0.0, None, 1.0).unwrap();
    let tau = |z: f64| {
        r.stations
            .iter()
            .find(|s| (s.z - z).abs() < 1e-9)
            .unwrap()
            .tau_xz
    };
    let energy: f64 = lam
        .plies
        .iter()
        .map(|p| {
            let (a, b) = (p.z_bottom, p.z_top);
            (b - a) / 6.0 * (tau(a).powi(2) + 4.0 * tau(0.5 * (a + b)).powi(2) + tau(b).powi(2))
        })
        .sum();
    let k = q * q / (h * energy);
    close(k, 5.0 / 6.0, 1e-7);
    let g = e / (2.0 * (1.0 + nu));
    close(
        lam.shear_stiffness(k).unwrap().a_s[0][0],
        5.0 / 6.0 * g * h,
        1e-7,
    );
}

/// L4. Method: the thin-section value against the exact curved beam as `t/Ri`
/// tends to zero. The relative difference must fall with `t/Ri` and be below
/// `0.2 t/Ri` for `E_theta/E_r` of 1 and 14.
#[test]
fn l4_thin_section_formula_is_the_limit_of_the_curved_beam() {
    let ri = 10.0;
    for ratio in [1.0, 14.0] {
        let mut last = f64::INFINITY;
        for t in [0.2, 0.1, 0.05, 0.02, 0.01] {
            let ro = ri * (1.0 + t);
            let s = curved_beam(&CurvedBeam::bending(ri, ro, ratio * 1e3, 1e3, 100.0)).unwrap();
            let thin = thin_section_ilt(ri, ro, 100.0).unwrap();
            let err = (s.max_sigma_r / thin - 1.0).abs();
            assert!(err < 0.2 * t && err < last, "ratio {ratio}, t {t}: {err}");
            last = err;
        }
    }
}

fn rk4<const N: usize>(
    a: f64,
    b: f64,
    n: usize,
    start: [f64; N],
    f: impl Fn(f64, [f64; N]) -> [f64; N],
) -> Vec<(f64, [f64; N])> {
    let dx = (b - a) / n as f64;
    let mut y = start;
    let mut out = vec![(a, y)];
    for i in 0..n {
        let x = a + dx * i as f64;
        let step = |k: [f64; N], s: f64| std::array::from_fn(|j| y[j] + s * k[j]);
        let k1 = f(x, y);
        let k2 = f(x + 0.5 * dx, step(k1, 0.5 * dx));
        let k3 = f(x + 0.5 * dx, step(k2, 0.5 * dx));
        let k4 = f(x + dx, step(k3, dx));
        y = std::array::from_fn(|j| y[j] + dx / 6.0 * (k1[j] + 2.0 * k2[j] + 2.0 * k3[j] + k4[j]));
        out.push((x + dx, y));
    }
    out
}

fn simpson(v: &[(f64, f64)]) -> f64 {
    let n = v.len() - 1;
    let dx = (v[n].0 - v[0].0) / n as f64;
    let s: f64 = (0..=n)
        .map(|i| {
            let w = if i == 0 || i == n {
                1.0
            } else if i % 2 == 1 {
                4.0
            } else {
                2.0
            };
            w * v[i].1
        })
        .sum();
    s * dx / 3.0
}

/// L5 (pure bending). Method: integrate the polar-orthotropic plane-stress
/// equations numerically. Equilibrium `sr' = (st - sr)/r`; compatibility with
/// a circumferential displacement proportional to the angle,
/// `r st' + st - (E_theta/E_r) sr = K` (the Poisson terms cancel by
/// equilibrium); free faces `sr(Ri) = sr(Ro) = 0`; `K` set by the moment.
/// RK4, 4000 steps; tolerance 1e-7 of the peak hoop stress.
#[test]
fn l5_bending_field_solves_the_orthotropic_elasticity_equations() {
    let (a, b, m) = (5.0, 9.0, 120.0);
    for ratio in [0.25, 4.0, 14.0, 40.0] {
        let shoot = |st0: f64| {
            rk4(a, b, 4000, [0.0, st0], |r, [sr, st]| {
                [(st - sr) / r, (ratio * sr - st + 1.0) / r]
            })
        };
        let (e0, e1) = (shoot(0.0)[4000].1[0], shoot(1.0)[4000].1[0]);
        let y = shoot(-e0 / (e1 - e0));
        let moment: Vec<_> = y
            .iter()
            .map(|&(r, s)| (r, -s[1] * (r - 0.5 * (a + b))))
            .collect();
        let k = m / simpson(&moment);
        let sol = curved_beam(&CurvedBeam::bending(a, b, ratio * 1e4, 1e4, m)).unwrap();
        let scale = sol.at(a).sigma_theta.abs();
        for &(r, s) in y.iter().step_by(200) {
            let p = sol.at(r);
            near(p.sigma_r, k * s[0], 1e-7 * scale);
            near(p.sigma_theta, k * s[1], 1e-7 * scale);
        }
    }
}

/// L5 (end force) and L6 (exponent beta). Method: for `sr = y(r) sin th`,
/// `tau = -y cos th`, `st = (2y + r y') sin th` (both equilibrium equations),
/// integrate the polar strain compatibility equation, a third-order ODE in
/// `y`, with `y(Ri) = y(Ro) = 0` and `int y dr = 1`, and compare with the
/// crate's force field. A wrong `beta` changes `y`. RK4, 4000 steps;
/// tolerance 1e-7 of the peak.
#[test]
fn l6_end_force_field_and_beta_solve_the_compatibility_equation() {
    let (a, b) = (5.0, 9.0);
    for (ratio, nu, et_g) in [(14.0, 0.3, 28.0), (4.0, 0.0, 2.0), (1.0, 0.3, 2.6)] {
        let e_t = 60_000.0;
        let (e_r, g) = (e_t / ratio, e_t / et_g);
        let shoot = |d1: f64, d2: f64| {
            rk4(a, b, 4000, [0.0, d1, d2], |r, [y, d1, d2]| {
                let h = 2.0 * y + r * d1;
                let dh = 3.0 * d1 + r * d2;
                // eps_r = y/Er - nu h/Et, eps_th = (h - nu y)/Et.
                let er = y / e_r - nu * h / e_t;
                let der = d1 / e_r - nu * dh / e_t;
                // r^2 eps_th'' + 2 r eps_th' - (r eps_r' + eps_r) - (h - y)/G = 0
                let ddh = nu * d2 - 2.0 / r * (dh - nu * d1)
                    + e_t / (r * r) * (r * der + er + (h - y) / g);
                [d1, d2, (ddh - 4.0 * d2) / r]
            })
        };
        let (u, v) = (shoot(1.0, 0.0), shoot(0.0, 1.0));
        let mix = -u[4000].1[0] / v[4000].1[0];
        let w: Vec<_> = u
            .iter()
            .zip(&v)
            .map(|(&(r, p), &(_, q))| {
                let y: [f64; 3] = std::array::from_fn(|i| p[i] + mix * q[i]);
                (r, y)
            })
            .collect();
        let area = simpson(&w.iter().map(|&(r, y)| (r, y[0])).collect::<Vec<_>>());

        let (n, shear) = (75.0, -40.0);
        let mut c = CurvedBeam::bending(a, b, e_t, e_r, n * 0.5 * (a + b));
        c.g_r_theta = Some(g);
        c.nu_theta_r = nu;
        c.hoop_force = n;
        c.shear_force = shear;
        let sol = curved_beam(&c).unwrap();
        let peak = w.iter().map(|&(_, y)| y[0] / area).fold(0.0, f64::max);
        let scale = sol.at(a).sigma_theta.abs();
        for &(r, y) in w.iter().step_by(200) {
            let p = sol.at(r);
            near(p.sigma_r, n * y[0] / area, 1e-7 * n * peak);
            near(p.tau_r_theta, shear * y[0] / area, 1e-7 * n * peak);
            near(
                p.sigma_theta,
                n * (2.0 * y[0] + r * y[1]) / area,
                1e-7 * scale,
            );
        }
    }
}

/// L7. Method: the default check must be the quadratic delamination criterion
/// of Brewer and Lagace as quoted in AIAA-98-1743 (NASA NTRS 19980236424),
/// `(s13/Zs)^2 + (s33/Zt)^2 = 1`. Tolerance 1e-12.
#[test]
fn l7_default_interlaminar_interaction_is_quadratic() {
    let al = InterlaminarAllowables::new(40.0, 80.0);
    for (sr, tau) in [(32.0, 24.0), (10.0, 70.0)] {
        let r = interlaminar_interaction(sr, tau, &al).unwrap();
        let q = (sr / 40.0_f64).powi(2) + (tau / 80.0_f64).powi(2);
        close(r.interaction, q, 1e-12);
        close(r.strength_ratio, 1.0 / q.sqrt(), 1e-12);
    }
}
