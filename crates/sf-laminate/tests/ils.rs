mod common;
use common::*;
use sf_laminate::*;

#[test]
fn homogeneous_section_is_the_parabola() {
    let (q, t) = (80.0, 2.0);
    for lam in [
        Laminate::new(&[ply(Lamina::isotropic(70_000.0, 0.33, 0.0), t, 0.0)], None).unwrap(),
        stack(&[0.0; 8], t / 8.0),
    ] {
        for (qx, qy) in [(q, 0.0), (0.0, q)] {
            let r = interlaminar_shear(&lam, qx, qy, Some(90.0), 1.5).unwrap();
            close(r.peak.resultant, 1.5 * q / t, 1e-12);
            near(r.peak.z, 0.0, 1e-9);
            let (first, last) = (r.stations[0], r.stations[r.stations.len() - 1]);
            near(first.resultant, 0.0, 1e-10);
            near(last.resultant, 0.0, 1e-10);
            for s in &r.stations {
                let want = 1.5 * q / t * (1.0 - (2.0 * s.z / t).powi(2));
                near(if qx != 0.0 { s.tau_xz } else { s.tau_yz }, want, 1e-9);
            }
            close(r.strength_ratio.unwrap(), 90.0 / 60.0, 1e-12);
            near(r.margin.unwrap(), 0.0, 1e-12);
        }
    }
}

/// Simpson over each ply using its bottom, middle and top stations (tau is
/// quadratic inside a ply).
fn integrate(lam: &Laminate, r: &IlsResult) -> [f64; 2] {
    let mut sum = [0.0; 2];
    for p in &lam.plies {
        let h = p.z_top - p.z_bottom;
        let at = |z: f64| *r.stations.iter().find(|s| (s.z - z).abs() < 1e-12).unwrap();
        let (a, b, c) = (at(p.z_bottom), at(p.z_bottom + h / 2.0), at(p.z_top));
        sum[0] += h / 6.0 * (a.tau_xz + 4.0 * b.tau_xz + c.tau_xz);
        sum[1] += h / 6.0 * (a.tau_yz + 4.0 * b.tau_yz + c.tau_yz);
    }
    sum
}

#[test]
fn integral_is_q_and_faces_are_free_for_random_stacks() {
    let mut rng = Rng(2024);
    for _ in 0..300 {
        let lam = rng.laminate();
        let (qx, qy) = (rng.range(-100.0, 100.0), rng.range(-100.0, 100.0));
        let r = interlaminar_shear(&lam, qx, qy, None, 1.0).unwrap();
        let s = integrate(&lam, &r);
        near(s[0], qx, 1e-6);
        near(s[1], qy, 1e-6);
        near(r.stations[0].resultant, 0.0, 1e-9);
        near(r.stations[r.stations.len() - 1].resultant, 0.0, 1e-6);
        assert!(r.margin.is_none());
        assert!(r.stations.iter().all(|s| s.resultant <= r.peak.resultant));
    }
}

/// Independent route: difference the in-plane ply stresses of two neighbouring
/// sections and integrate the equilibrium equations numerically.
#[test]
fn matches_finite_difference_of_ply_stresses() {
    let mut rng = Rng(77);
    for _ in 0..50 {
        let lam = rng.laminate();
        let (qx, qy) = (rng.range(-100.0, 100.0), rng.range(-100.0, 100.0));
        let r = interlaminar_shear(&lam, qx, qy, None, 1.0).unwrap();
        // With unit spacing the (linear) stress difference is the derivative.
        let dx = recover_from_resultants(&lam, [0.0; 3], [qx, 0.0, 0.0], 0.0).unwrap();
        let dy = recover_from_resultants(&lam, [0.0; 3], [0.0, qy, 0.0], 0.0).unwrap();
        let mut tau = [0.0; 2];
        for (k, p) in lam.plies.iter().enumerate() {
            let h = p.z_top - p.z_bottom;
            for i in 0..3 {
                let w = h / 6.0 * [1.0, 4.0, 1.0][i];
                let (sx, sy) = (
                    dx.plies[k].points[i].stress_xy,
                    dy.plies[k].points[i].stress_xy,
                );
                tau[0] -= w * (sx[0] + sy[2]);
                tau[1] -= w * (sx[2] + sy[1]);
            }
            let s = r
                .stations
                .iter()
                .find(|s| s.ply == k && (s.z - p.z_top).abs() < 1e-12)
                .unwrap();
            near(s.tau_xz, tau[0], 1e-6);
            near(s.tau_yz, tau[1], 1e-6);
        }
    }
}

/// Layered beam formula tau(z) = Q/(EI) * int_z^top E z dz for a symmetric
/// cross-ply with nu12 = 0.
#[test]
fn cross_ply_matches_layered_beam_formula() {
    let mut m = carbon();
    m.nu12 = 0.0;
    let h = 0.25;
    let plies: Vec<PlyDef> = [0.0, 90.0, 90.0, 0.0]
        .iter()
        .map(|&a| ply(m, h, a))
        .collect();
    let lam = Laminate::new(&plies, None).unwrap();
    let q = 50.0;
    let (e1, e2) = (m.e1, m.e2);
    let ei = 2.0 / 3.0 * (e2 * h.powi(3) + e1 * ((2.0 * h).powi(3) - h.powi(3)));
    let at_interface = q / ei * e1 * ((2.0 * h).powi(2) - h * h) / 2.0;
    let at_middle = at_interface + q / ei * e2 * h * h / 2.0;
    let r = interlaminar_shear(&lam, q, 0.0, None, 1.0).unwrap();
    close(r.peak.tau_xz, at_middle, 1e-12);
    near(r.peak.z, 0.0, 1e-12);
    let first = r
        .stations
        .iter()
        .find(|s| s.kind == StationKind::Interface)
        .unwrap();
    close(first.tau_xz, at_interface, 1e-12);
}

#[test]
fn bad_input() {
    let lam = stack(&[0.0], 1.0);
    assert!(interlaminar_shear(&lam, f64::NAN, 0.0, None, 1.0).is_err());
    assert!(interlaminar_shear(&lam, 1.0, 0.0, Some(0.0), 1.0).is_err());
}
