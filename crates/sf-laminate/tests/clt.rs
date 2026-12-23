mod common;
use common::*;
use sf_laminate::*;

#[test]
fn isotropic_single_ply_matches_plate_theory() {
    let (e, nu, t) = (70_000.0, 0.33, 2.5);
    let lam = Laminate::new(&[ply(Lamina::isotropic(e, nu, 0.0), t, 0.0)], None).unwrap();
    let a = e * t / (1.0 - nu * nu);
    let d = e * t * t * t / (12.0 * (1.0 - nu * nu));
    close(lam.abd.a[0][0], a, 1e-12);
    close(lam.abd.a[1][1], a, 1e-12);
    close(lam.abd.a[0][1], nu * a, 1e-12);
    close(lam.abd.a[2][2], e * t / (2.0 * (1.0 + nu)), 1e-12);
    close(lam.abd.d[0][0], d, 1e-12);
    close(lam.abd.d[0][1], nu * d, 1e-12);
    close(lam.abd.d[2][2], d * (1.0 - nu) / 2.0, 1e-12);
    assert!(lam.abd.b.iter().flatten().all(|v| v.abs() < 1e-9));
    let k = lam.engineering_constants().unwrap();
    for (v, w) in [
        (k.ex, e),
        (k.ey, e),
        (k.ex_flex, e),
        (k.ey_flex, e),
        (k.nu_xy, nu),
        (k.nu_xy_flex, nu),
    ] {
        close(v, w, 1e-12);
    }
    assert!(k.symmetric && k.balanced);
    let s = lam.shear_stiffness(5.0 / 6.0).unwrap();
    close(s.a_s[0][0], 5.0 / 6.0 * e / (2.0 * (1.0 + nu)) * t, 1e-12);
}

#[test]
fn symmetric_layups_have_no_coupling() {
    let lam = stack(&[30.0, -45.0, 90.0, 90.0, -45.0, 30.0], 0.2);
    let scale = lam.abd.a[0][0] * lam.thickness;
    assert!(lam.abd.b.iter().flatten().all(|v| v.abs() < 1e-12 * scale));
    assert!(lam.engineering_constants().unwrap().symmetric);
    assert!(
        !stack(&[0.0, 90.0], 0.2)
            .engineering_constants()
            .unwrap()
            .symmetric
    );
}

#[test]
fn qbar_rotation_identities() {
    let q = reduced_stiffness(&carbon()).unwrap();
    assert_eq!(transformed_stiffness(&q, 0.0), q);
    let r = transformed_stiffness(&q, 90.0);
    close(r[0][0], q[1][1], 1e-14);
    close(r[1][1], q[0][0], 1e-14);
    close(r[0][1], q[0][1], 1e-14);
    close(r[2][2], q[2][2], 1e-14);
    let inv1 = |m: &[[f64; 3]; 3]| m[0][0] + m[1][1] + 2.0 * m[0][1];
    let inv2 = |m: &[[f64; 3]; 3]| m[2][2] - m[0][1];
    for k in 0..37 {
        let th = -180.0 + 10.0 * k as f64 + 0.7;
        let b = transformed_stiffness(&q, th);
        close(inv1(&b), inv1(&q), 1e-12);
        close(inv2(&b), inv2(&q), 1e-12);
        // The expanded textbook form (Jones, "Mechanics of Composite Materials").
        let (s, c) = th.to_radians().sin_cos();
        let (q11, q22, q12, q66) = (q[0][0], q[1][1], q[0][1], q[2][2]);
        let e = |i: usize, j: usize, v: f64| near(b[i][j], v, 1e-7);
        e(
            0,
            0,
            q11 * c.powi(4) + 2.0 * (q12 + 2.0 * q66) * s * s * c * c + q22 * s.powi(4),
        );
        e(
            0,
            1,
            (q11 + q22 - 4.0 * q66) * s * s * c * c + q12 * (s.powi(4) + c.powi(4)),
        );
        e(
            1,
            1,
            q11 * s.powi(4) + 2.0 * (q12 + 2.0 * q66) * s * s * c * c + q22 * c.powi(4),
        );
        e(
            0,
            2,
            (q11 - q12 - 2.0 * q66) * s * c.powi(3) + (q12 - q22 + 2.0 * q66) * s.powi(3) * c,
        );
        e(
            1,
            2,
            (q11 - q12 - 2.0 * q66) * s.powi(3) * c + (q12 - q22 + 2.0 * q66) * s * c.powi(3),
        );
        e(
            2,
            2,
            (q11 + q22 - 2.0 * q12 - 2.0 * q66) * s * s * c * c + q66 * (s.powi(4) + c.powi(4)),
        );
    }
}

#[test]
fn inverse_is_inverse() {
    let mut rng = Rng(11);
    for _ in 0..50 {
        let lam = rng.laminate();
        let (n, m) = (rng.three(100.0), rng.three(100.0));
        let (e, k) = lam.strains_from_resultants(n, m);
        let (n2, m2) = lam.resultants_from_strains(e, k);
        for i in 0..3 {
            near(n2[i], n[i], 1e-6);
            near(m2[i], m[i], 1e-6);
        }
    }
}

/// Kaw, "Mechanics of Composite Materials", 2nd ed., Examples 4.2 / 4.3:
/// [0/30/-45] graphite/epoxy (Table 2.1), plies 5 mm, SI units, z0 = -7.5 mm.
#[test]
fn textbook_kaw_example_4_2() {
    let m = Lamina {
        e1: 181e9,
        e2: 10.3e9,
        nu12: 0.28,
        g12: 7.17e9,
        g13: None,
        g23: None,
        alpha: [0.0; 2],
    };
    let plies: Vec<PlyDef> = [0.0, 30.0, -45.0]
        .iter()
        .map(|&a| PlyDef {
            lamina: m,
            strengths: None,
            thickness: 0.005,
            angle: a,
        })
        .collect();
    let lam = Laminate::new(&plies, None).unwrap();
    let a = [
        [1.739e9, 3.884e8, 5.663e7],
        [3.884e8, 4.533e8, -1.141e8],
        [5.663e7, -1.141e8, 4.525e8],
    ];
    let b = [
        [-3.129e6, 9.855e5, -1.072e6],
        [9.855e5, 1.158e6, -1.072e6],
        [-1.072e6, -1.072e6, 9.855e5],
    ];
    let d = [
        [3.343e4, 6.461e3, -5.240e3],
        [6.461e3, 9.320e3, -5.596e3],
        [-5.240e3, -5.596e3, 7.663e3],
    ];
    for i in 0..3 {
        for j in 0..3 {
            close(lam.abd.a[i][j], a[i][j], 1e-3);
            close(lam.abd.b[i][j], b[i][j], 1e-3);
            close(lam.abd.d[i][j], d[i][j], 1e-3);
        }
    }
    // Example 4.3: Nx = Ny = 1000 N/m.
    let (e, k) = lam.strains_from_resultants([1000.0, 1000.0, 0.0], [0.0; 3]);
    println!("Kaw 4.3 strains {e:?} curvatures {k:?}");
    for (v, w) in e.iter().zip([3.123e-7, 3.492e-6, -7.598e-7]) {
        close(*v, w, 1e-3);
    }
    for (v, w) in k.iter().zip([2.971e-5, -3.285e-4, 4.101e-4]) {
        close(*v, w, 2e-3);
    }
}

#[test]
fn layup_expansion() {
    assert_eq!(
        expand_layup(&[1, 2, 3], "SYM").unwrap(),
        vec![1, 2, 3, 3, 2, 1]
    );
    assert_eq!(expand_layup(&[1, 2], "").unwrap(), vec![1, 2]);
    assert!(matches!(
        expand_layup(&[1], "SMEAR"),
        Err(LamError::Unsupported(_))
    ));
}

#[test]
fn offset_reference_plane_shifts_stiffness() {
    let plies = [ply(carbon(), 0.3, 20.0), ply(carbon(), 0.5, -70.0)];
    let mid = Laminate::new(&plies, None).unwrap();
    let off = Laminate::new(&plies, Some(0.0)).unwrap();
    let d = 0.4; // shift of the plies relative to the reference
    for i in 0..3 {
        for j in 0..3 {
            let (a, b, dd) = (mid.abd.a[i][j], mid.abd.b[i][j], mid.abd.d[i][j]);
            near(off.abd.a[i][j], a, 1e-7);
            near(off.abd.b[i][j], b + d * a, 1e-7);
            near(off.abd.d[i][j], dd + 2.0 * d * b + d * d * a, 1e-7);
        }
    }
    let (p, q) = (
        mid.engineering_constants().unwrap(),
        off.engineering_constants().unwrap(),
    );
    close(p.ex, q.ex, 1e-10);
    close(p.gxy_flex, q.gxy_flex, 1e-10);
}

#[test]
fn thermal_free_expansion_of_one_material() {
    // A homogeneous ply stack expands freely: no stress, eps = alpha dT.
    let lam = stack(&[0.0, 0.0, 0.0], 0.2);
    let r = recover_from_resultants(&lam, [0.0; 3], [0.0; 3], -150.0).unwrap();
    close(r.eps0[0], -0.3e-6 * -150.0, 1e-10);
    close(r.eps0[1], 28e-6 * -150.0, 1e-10);
    for p in r.plies.iter().flat_map(|p| p.points) {
        assert!(p.stress_12.iter().all(|s| s.abs() < 1e-9));
    }
    // N_T of an isotropic plate: E alpha dT t / (1 - nu).
    let iso = Laminate::new(
        &[ply(Lamina::isotropic(70_000.0, 0.33, 23e-6), 2.0, 0.0)],
        None,
    )
    .unwrap();
    let t = iso.thermal_resultants(100.0);
    close(t.n[0], 70_000.0 * 23e-6 * 100.0 * 2.0 / (1.0 - 0.33), 1e-12);
    near(t.m[0], 0.0, 1e-12);
}

#[test]
fn cross_ply_thermal_stress_matches_bar_model() {
    // [0/90]s with nu12 = 0: compatibility of two parallel bars in x.
    let mut m = carbon();
    m.nu12 = 0.0;
    let plies: Vec<PlyDef> = [0.0, 90.0, 90.0, 0.0]
        .iter()
        .map(|&a| ply(m, 0.25, a))
        .collect();
    let lam = Laminate::new(&plies, None).unwrap();
    let dt = -100.0;
    let eps = (m.e1 * m.alpha[0] + m.e2 * m.alpha[1]) * dt / (m.e1 + m.e2);
    let r = recover_from_resultants(&lam, [0.0; 3], [0.0; 3], dt).unwrap();
    close(r.eps0[0], eps, 1e-12);
    close(
        r.plies[0].points[1].stress_xy[0],
        m.e1 * (eps - m.alpha[0] * dt),
        1e-10,
    );
    close(
        r.plies[1].points[1].stress_xy[0],
        m.e2 * (eps - m.alpha[1] * dt),
        1e-10,
    );
}

#[test]
fn invalid_input_is_reported() {
    let m = carbon();
    let bad = |p: PlyDef| Laminate::new(&[p], None).is_err();
    assert!(Laminate::new(&[], None).is_err());
    assert!(bad(ply(m, 0.0, 0.0)));
    assert!(bad(ply(m, -1.0, 0.0)));
    assert!(bad(ply(m, 1.0, f64::NAN)));
    let mut x = m;
    x.e1 = 0.0;
    assert!(bad(ply(x, 1.0, 0.0)));
    let mut x = m;
    x.nu12 = 4.0;
    assert!(bad(ply(x, 1.0, 0.0)));
    let mut x = m;
    x.g13 = None;
    let lam = Laminate::new(&[ply(x, 1.0, 0.0)], None).unwrap();
    assert!(matches!(
        lam.shear_stiffness(5.0 / 6.0),
        Err(LamError::MissingData(_))
    ));
}
