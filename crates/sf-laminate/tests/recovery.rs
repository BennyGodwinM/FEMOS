mod common;
use common::*;
use sf_laminate::*;

#[test]
fn unidirectional_under_nx_gives_n_over_t() {
    let lam = stack(&[0.0; 4], 0.125);
    let r = recover_from_resultants(&lam, [100.0, 0.0, 0.0], [0.0; 3], 0.0).unwrap();
    for p in r.plies.iter().flat_map(|p| p.points) {
        close(p.stress_12[0], 200.0, 1e-12);
        near(p.stress_12[1], 0.0, 1e-10);
        near(p.stress_12[2], 0.0, 1e-10);
    }
}

#[test]
fn isotropic_plate_under_mx_gives_6m_over_t2_tension_on_plus_z() {
    let (m, t) = (50.0, 3.0);
    let lam = Laminate::new(&[ply(Lamina::isotropic(70_000.0, 0.33, 0.0), t, 0.0)], None).unwrap();
    let r = recover_from_resultants(&lam, [0.0; 3], [m, 0.0, 0.0], 0.0).unwrap();
    let pts = r.plies[0].points;
    assert_eq!(pts[2].location, PlyLocation::Top);
    close(pts[2].stress_xy[0], 6.0 * m / (t * t), 1e-12);
    close(pts[0].stress_xy[0], -6.0 * m / (t * t), 1e-12);
    near(pts[1].stress_xy[0], 0.0, 1e-10);
    assert!(r.kappa[0] > 0.0);
}

#[test]
fn material_axes_at_90_and_45_degrees() {
    let lam = stack(&[90.0], 1.0);
    let p = recover_from_resultants(&lam, [10.0, 0.0, 0.0], [0.0; 3], 0.0)
        .unwrap()
        .plies[0]
        .points[1];
    close(p.stress_12[1], 10.0, 1e-12);
    near(p.stress_12[0], 0.0, 1e-10);
    // Mohr's circle: uniaxial stress on a 45 degree ply.
    let lam = stack(&[45.0], 1.0);
    let p = recover_from_resultants(&lam, [10.0, 0.0, 0.0], [0.0; 3], 0.0)
        .unwrap()
        .plies[0]
        .points[1];
    close(p.stress_12[0], 5.0, 1e-12);
    close(p.stress_12[1], 5.0, 1e-12);
    close(p.stress_12[2], -5.0, 1e-12);
    // Material strains are compliance times material stresses.
    let e = lamina_strain(&carbon(), p.stress_12);
    for i in 0..3 {
        close(p.strain_12[i], e[i], 1e-10);
    }
}

/// Stress integrated through the thickness returns N and M for random stacks,
/// with and without temperature. Stress is linear in each ply, so Simpson's
/// rule on bottom, middle and top is exact.
#[test]
fn equilibrium_for_random_stacks() {
    let mut rng = Rng(12345);
    for case in 0..300 {
        let lam = if case == 0 {
            stack(&[0.0, 90.0, 90.0, 0.0], 0.2)
        } else {
            rng.laminate()
        };
        let (n, m) = (rng.three(200.0), rng.three(200.0));
        let dt = if case % 2 == 0 {
            0.0
        } else {
            rng.range(-150.0, 80.0)
        };
        let r = recover_from_resultants(&lam, n, m, dt).unwrap();
        let (mut sn, mut sm) = ([0.0; 3], [0.0; 3]);
        for s in &r.plies {
            let [a, b, c] = s.points;
            let h = c.z - a.z;
            for i in 0..3 {
                sn[i] += h / 6.0 * (a.stress_xy[i] + 4.0 * b.stress_xy[i] + c.stress_xy[i]);
                sm[i] += h / 6.0
                    * (a.stress_xy[i] * a.z + 4.0 * b.stress_xy[i] * b.z + c.stress_xy[i] * c.z);
            }
        }
        // A reference plane far outside a thin stack makes large stresses that
        // cancel, so the round-off allowance follows the stress level.
        let peak = r
            .plies
            .iter()
            .flat_map(|p| p.points)
            .flat_map(|p| p.stress_xy)
            .fold(0.0, |a: f64, s| a.max(s.abs()));
        let tol = 1e-6 + 1e-9 * peak * lam.thickness;
        for i in 0..3 {
            near(sn[i], n[i], tol);
            near(sm[i], m[i], tol);
        }
    }
}

#[test]
fn strain_input_agrees_with_resultant_input() {
    let mut rng = Rng(99);
    for _ in 0..40 {
        let lam = rng.laminate();
        let (n, m, dt) = (rng.three(100.0), rng.three(100.0), rng.range(-100.0, 100.0));
        let a = recover_from_resultants(&lam, n, m, dt).unwrap();
        let b = recover_from_strains(&lam, a.eps0, a.kappa, dt).unwrap();
        for i in 0..3 {
            near(b.n[i], n[i], 1e-6);
            near(b.m[i], m[i], 1e-6);
        }
        for (p, q) in a.plies.iter().zip(&b.plies) {
            for (x, y) in p.points.iter().zip(&q.points) {
                for i in 0..3 {
                    near(x.stress_12[i], y.stress_12[i], 1e-6);
                    near(
                        x.load_stress_12[i] + x.residual_stress_12[i],
                        x.stress_12[i],
                        1e-7,
                    );
                }
            }
        }
    }
}
