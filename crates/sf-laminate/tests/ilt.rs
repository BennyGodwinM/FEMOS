mod common;
use common::*;
use sf_laminate::*;

fn simpson(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    const N: usize = 4000;
    let h = (b - a) / N as f64;
    let mut s = f(a) + f(b);
    for i in 1..N {
        s += f(a + h * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    s * h / 3.0
}

/// Geometries and moduli ratios used by the field checks.
fn cases() -> Vec<CurvedBeam> {
    let mut v = Vec::new();
    for t in [0.1, 0.5, 2.0, 6.0] {
        for ratio in [0.25, 1.0, 1.0 + 1e-4, 4.0, 14.0, 40.0] {
            v.push(CurvedBeam::bending(
                5.0,
                5.0 + 5.0 * t / 2.0,
                10_000.0 * ratio,
                10_000.0,
                120.0,
            ));
        }
    }
    v
}

fn loaded(mut c: CurvedBeam) -> CurvedBeam {
    c.g_r_theta = Some(4_000.0);
    c.nu_theta_r = 0.3;
    c.hoop_force = 90.0;
    c.shear_force = -40.0;
    c
}

#[test]
fn radial_stress_is_zero_at_both_faces() {
    for c in cases().into_iter().flat_map(|c| [c, loaded(c)]) {
        let s = curved_beam(&c).unwrap();
        let scale = s.max_sigma_r.abs().max(1.0);
        for r in [c.ri, c.ro] {
            near(s.at(r).sigma_r, 0.0, 1e-7 * scale);
            near(s.at(r).tau_r_theta, 0.0, 1e-7 * scale);
        }
    }
}

/// d(sigma_r)/dr + (sigma_r - sigma_theta)/r = 0 in pure bending. With end
/// forces N = H sin(th), V = -H cos(th) (so dN/dth = -V), both polar
/// equilibrium equations must hold.
#[test]
fn radial_and_tangential_equilibrium() {
    for base in cases() {
        for c in [base, loaded(base)] {
            let at = |th: f64, r: f64| {
                let mut x = c;
                if c.hoop_force != 0.0 {
                    x.hoop_force = 100.0 * th.sin();
                    x.shear_force = -100.0 * th.cos();
                    // Keep the pure bending part constant around the arc.
                    x.moment = 50.0 + x.hoop_force * 0.5 * (x.ri + x.ro);
                }
                curved_beam(&x).unwrap().at(r)
            };
            let (th, dth) = (0.7, 1e-5);
            let dr = 1e-5 * (c.ro - c.ri);
            for i in 1..10 {
                let r = c.ri + (c.ro - c.ri) * i as f64 / 10.0;
                let (mid, lo, hi) = (at(th, r), at(th, r - dr), at(th, r + dr));
                let (back, fwd) = (at(th - dth, r), at(th + dth, r));
                let d = |a: f64, b: f64, h: f64| (b - a) / (2.0 * h);
                let er = d(lo.sigma_r, hi.sigma_r, dr)
                    + d(back.tau_r_theta, fwd.tau_r_theta, dth) / r
                    + (mid.sigma_r - mid.sigma_theta) / r;
                let et = d(back.sigma_theta, fwd.sigma_theta, dth) / r
                    + d(lo.tau_r_theta, hi.tau_r_theta, dr)
                    + 2.0 * mid.tau_r_theta / r;
                let scale = (mid.sigma_theta.abs() + 100.0) / r;
                near(er, 0.0, 1e-4 * scale);
                near(et, 0.0, 1e-4 * scale);
            }
        }
    }
}

#[test]
fn section_resultants() {
    for c in cases().into_iter().flat_map(|c| [c, loaded(c)]) {
        let s = curved_beam(&c).unwrap();
        let rm = 0.5 * (c.ri + c.ro);
        let n = simpson(c.ri, c.ro, |r| s.at(r).sigma_theta);
        let m = simpson(c.ri, c.ro, |r| s.at(r).sigma_theta * (r - rm));
        let v = simpson(c.ri, c.ro, |r| s.at(r).tau_r_theta);
        near(n, c.hoop_force, 1e-4);
        near(m, -c.moment, 1e-4);
        near(v, c.shear_force, 1e-5);
    }
}

/// Timoshenko and Goodier, "Theory of Elasticity", art. 29 (pure bending).
fn timoshenko_bending(a: f64, b: f64, m: f64, r: f64) -> (f64, f64) {
    let l = (b / a).ln();
    let n = (b * b - a * a).powi(2) - 4.0 * a * a * b * b * l * l;
    let q = a * a * b * b / (r * r) * l;
    let rest = b * b * (r / b).ln() + a * a * (a / r).ln();
    (
        -4.0 * m / n * (q + rest),
        -4.0 * m / n * (-q + rest + b * b - a * a),
    )
}

#[test]
fn isotropic_limit_is_the_lame_timoshenko_solution() {
    let (a, b, m) = (4.0, 7.0, 100.0);
    // Just outside the interpolation band, so this is Lekhnitskii's formula.
    let k: f64 = 1.0 + 1.1e-3;
    let near_iso = curved_beam(&CurvedBeam::bending(a, b, k * k * 1000.0, 1000.0, m)).unwrap();
    let iso = curved_beam(&CurvedBeam::bending(a, b, 1000.0, 1000.0, m)).unwrap();
    for i in 1..10 {
        let r = a + (b - a) * i as f64 / 10.0;
        let (sr, st) = timoshenko_bending(a, b, m, r);
        for s in [near_iso.at(r), iso.at(r)] {
            near(s.sigma_r, sr, 1e-3 * iso.max_sigma_r);
            near(s.sigma_theta, st, 1e-3 * st.abs().max(iso.max_sigma_r));
        }
    }
    assert!(
        iso.at(a).sigma_theta > 0.0,
        "opening moment: inner face in tension"
    );
    assert!(iso.max_sigma_r > 0.0);
    // Location of the maximum, closed form from d(sigma_r)/dr = 0.
    let want = (2.0 * a * a * b * b * (b / a).ln() / (b * b - a * a)).sqrt();
    near(iso.max_sigma_r_location, want, 1e-5);
}

#[test]
fn orthotropic_hand_value_and_maximum_location() {
    // Ri = 5, Ro = 7, E_theta/E_r = 4 (kappa = 2), M = 100.
    // 12.443211 comes from a separate script that solves the stress function
    // F = A + B r^2 + C r^3 + D/r numerically for the three boundary conditions.
    let (a, b, k, m) = (5.0_f64, 7.0_f64, 2.0_f64, 100.0);
    let s = curved_beam(&CurvedBeam::bending(a, b, 4000.0, 1000.0, m)).unwrap();
    close(s.kappa, k, 1e-15);
    close(s.at(6.0).sigma_r, 12.443211, 1e-7);
    // d(sigma_r)/dr = 0 gives (r/b)^(2k) = q c^(k+1) (k+1) / (p (k-1)).
    let c = a / b;
    let p = (1.0 - c.powf(k + 1.0)) / (1.0 - c.powf(2.0 * k));
    let q = (1.0 - c.powf(k - 1.0)) / (1.0 - c.powf(2.0 * k));
    let rm = b * (q * c.powf(k + 1.0) * (k + 1.0) / (p * (k - 1.0))).powf(1.0 / (2.0 * k));
    near(s.max_sigma_r_location, rm, 1e-5);
    close(s.max_sigma_r, s.at(rm).sigma_r, 1e-10);
}

/// Differences between Lekhnitskii and 3M/(2t sqrt(Ri Ro)), measured.
#[test]
fn thin_section_approximation() {
    let ri = 10.0;
    let diff = |t_over_ri: f64, ratio: f64| {
        let s = curved_beam(&CurvedBeam::bending(
            ri,
            ri * (1.0 + t_over_ri),
            ratio * 1000.0,
            1000.0,
            100.0,
        ))
        .unwrap();
        (s.max_sigma_r - s.thin_section_sigma_r) / s.thin_section_sigma_r * 100.0
    };
    for ratio in [1.0, 14.0] {
        for t in [0.01, 0.1, 0.5] {
            println!(
                "E_theta/E_r = {ratio}, t/Ri = {t}: exact - approx = {:+.4} %",
                diff(t, ratio)
            );
        }
    }
    assert!(diff(0.01, 1.0).abs() < 0.05);
    assert!(diff(0.01, 14.0).abs() < 0.2);
    assert!(diff(0.1, 1.0).abs() < 1.0 && diff(0.1, 14.0).abs() < 3.0);
    assert!(diff(0.5, 1.0).abs() < 5.0 && diff(0.5, 14.0).abs() < 15.0);
    close(
        thin_section_ilt(9.0, 16.0, 100.0).unwrap(),
        300.0 / (2.0 * 7.0 * 12.0),
        1e-15,
    );
}

/// Timoshenko and Goodier, art. 33 (curved bar bent by a force at the end):
/// sigma_r = P/N (r + a^2 b^2/r^3 - (a^2+b^2)/r) sin(th),
/// N = a^2 - b^2 + (a^2+b^2) ln(b/a); isotropic means beta = 2.
#[test]
fn isotropic_end_force_matches_timoshenko() {
    let (a, b, e, nu) = (4.0_f64, 7.0_f64, 1000.0, 0.3);
    let mut c = CurvedBeam::bending(a, b, e, e, 0.0);
    c.g_r_theta = Some(e / (2.0 * (1.0 + nu)));
    c.nu_theta_r = nu;
    c.hoop_force = 75.0;
    c.moment = 75.0 * 0.5 * (a + b); // no pure bending part
    let s = curved_beam(&c).unwrap();
    close(s.beta.unwrap(), 2.0, 1e-12);
    let shape = |r: f64| r + a * a * b * b / r.powi(3) - (a * a + b * b) / r;
    let total = simpson(a, b, shape);
    for i in 1..10 {
        let r = a + (b - a) * i as f64 / 10.0;
        close(s.at(r).sigma_r, 75.0 * shape(r) / total, 1e-9);
    }
    let n = a * a - b * b + (a * a + b * b) * (b / a).ln();
    // Their sign convention for P makes the integral of the shape -N.
    close(total, -n, 1e-9);
}

#[test]
fn interaction_and_corner_check() {
    let al = InterlaminarAllowables::new(40.0, 80.0);
    let r = interlaminar_interaction(20.0, 40.0, &al).unwrap();
    close(r.interaction, 0.5, 1e-12);
    close(r.strength_ratio, 2.0_f64.sqrt(), 1e-12);
    close(r.ilt_margin, 1.0, 1e-12);
    let r = interlaminar_interaction(-100.0, 40.0, &al).unwrap();
    close(r.strength_ratio, 2.0, 1e-12);
    let mut x = al;
    (x.m, x.n, x.factor_of_safety, x.knockdown) = (1.0, 3.0, 1.5, 0.5);
    let r = interlaminar_interaction(10.0, 30.0, &x).unwrap();
    let f = r.strength_ratio;
    near(
        (f * 10.0 / 20.0) + (f * 30.0 / 40.0_f64).powi(3),
        1.0,
        1e-12,
    );
    close(r.margin, f / 1.5 - 1.0, 1e-12);
    assert!(interlaminar_interaction(0.0, 0.0, &al)
        .unwrap()
        .margin
        .is_infinite());

    let c = check_corner(
        &loaded(CurvedBeam::bending(5.0, 8.0, 60_000.0, 10_000.0, 150.0)),
        &al,
    )
    .unwrap();
    let s = c.solution;
    for i in 0..=100 {
        let p = s.at(5.0 + 3.0 * i as f64 / 100.0);
        assert!(p.sigma_r <= s.max_sigma_r + 1e-9 && p.tau_r_theta.abs() <= s.max_tau + 1e-9);
        let v = interlaminar_interaction(p.sigma_r, p.tau_r_theta, &al)
            .unwrap()
            .interaction;
        assert!(v <= c.at_critical.interaction + 1e-9);
    }
}

#[test]
fn bad_geometry_and_data() {
    assert!(curved_beam(&CurvedBeam::bending(5.0, 5.0, 1.0, 1.0, 1.0)).is_err());
    assert!(curved_beam(&CurvedBeam::bending(6.0, 5.0, 1.0, 1.0, 1.0)).is_err());
    assert!(curved_beam(&CurvedBeam::bending(0.0, 5.0, 1.0, 1.0, 1.0)).is_err());
    assert!(curved_beam(&CurvedBeam::bending(4.0, 5.0, 0.0, 1.0, 1.0)).is_err());
    assert!(thin_section_ilt(5.0, 4.0, 1.0).is_err());
    let mut c = CurvedBeam::bending(4.0, 5.0, 2.0, 1.0, 1.0);
    c.hoop_force = 1.0;
    assert!(matches!(curved_beam(&c), Err(LamError::MissingData(_))));
}
