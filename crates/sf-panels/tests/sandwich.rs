use sf_panels::plate::*;
use sf_panels::sandwich::*;
use std::f64::consts::PI;

fn face(t: f64, e: f64, nu: f64) -> Face {
    Face {
        thickness: t,
        modulus: e,
        poisson: nu,
        tension_allowable: Some(400.0),
        compression_allowable: Some(350.0),
        shear_allowable: Some(200.0),
    }
}

fn core(c: f64) -> Core {
    Core {
        thickness: c,
        shear_modulus_x: 140.0,
        shear_modulus_y: 90.0,
        flatwise_modulus: 310.0,
        cell_size: Some(6.0),
        shear_allowable_x: Some(1.4),
        shear_allowable_y: Some(0.9),
        compression_allowable: Some(2.4),
        tension_allowable: Some(3.0),
    }
}

fn panel() -> SandwichPanel {
    SandwichPanel {
        face1: face(0.5, 70000.0, 0.33),
        face2: face(0.5, 70000.0, 0.33),
        core: core(12.0),
    }
}

#[test]
fn bending_stiffness_limits() {
    let p = panel();
    let s = stiffness(&p, Behaviour::Beam).unwrap();
    let d: f64 = 12.5;
    assert!((s.bending_thin / (70000.0 * 0.5 * d * d / 2.0) - 1.0).abs() < 1e-12);
    assert!((s.shear_x - 140.0 * d * d / 12.0).abs() < 1e-9);
    // Zero core: two faces make one solid plate of thickness 2 t.
    let solid = SandwichPanel {
        core: core(1e-12),
        ..p
    };
    let s0 = stiffness(&solid, Behaviour::Beam).unwrap();
    assert!((s0.bending_thick / (70000.0 * 1.0 / 12.0) - 1.0).abs() < 1e-9);
    let plate = stiffness(&p, Behaviour::Plate).unwrap();
    assert!((plate.bending_thin / s.bending_thin - 1.0 / (1.0 - 0.33 * 0.33)).abs() < 1e-12);
    // Unequal faces against the parallel axis theorem about the neutral axis.
    let u = SandwichPanel {
        face2: face(1.5, 40000.0, 0.3),
        ..p
    };
    let s = stiffness(&u, Behaviour::Beam).unwrap();
    let d = 13.0;
    let (a1, a2) = (35000.0, 60000.0);
    let z = a2 * d / (a1 + a2);
    let direct = a1 * z * z + a2 * (d - z) * (d - z);
    assert!((s.neutral_axis - z).abs() < 1e-12);
    assert!((s.bending_thin / direct - 1.0).abs() < 1e-12);
    let own = (70000.0 * 0.125 + 40000.0 * 3.375) / 12.0;
    assert!((s.bending_thick - direct - own).abs() < 1e-6);
}

fn flat() -> Plate {
    Plate {
        a: 600.0,
        b: 400.0,
        stiffness: Stiffness::orthotropic(5.0e6, 1.5e6, 4.0e6, 1.7e6),
    }
}

#[test]
fn rigid_core_gives_classical_plate() {
    let p = flat();
    let classical = biaxial_compression(&p, 1.0, 0.3, 40).unwrap();
    for s in [1e14, f64::INFINITY] {
        let r = shear_flexible_buckling(&p, s, s, 1.0, 0.3, 40).unwrap();
        assert!((r.load_factor.unwrap() / classical.load_factor.unwrap() - 1.0).abs() < 1e-8);
        assert_eq!((r.m, r.n), (classical.m, classical.n));
    }
    // One direction rigid lies between soft and rigid in both.
    let f = |sx, sy| {
        shear_flexible_buckling(&p, sx, sy, 1.0, 0.3, 40)
            .unwrap()
            .load_factor
            .unwrap()
    };
    let (soft, half, stiff) = (f(800.0, 800.0), f(f64::INFINITY, 800.0), f(1e14, 1e14));
    assert!(soft < half && half < stiff);
    assert!((f(1e12, 800.0) / half - 1.0).abs() < 1e-6);
}

#[test]
fn shear_deformable_solution_matches_direct_determinant() {
    let p = flat();
    let d = p.stiffness;
    let (sx, sy, nx, ny) = (1800.0, 1100.0, 1.0, 0.4);
    let det3 = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let mut best = f64::INFINITY;
    for m in 1..=40 {
        for n in 1..=40 {
            let (al, be) = (m as f64 * PI / p.a, n as f64 * PI / p.b);
            let k = [
                [sx * al * al + sy * be * be, sx * al, sy * be],
                [
                    sx * al,
                    d.d11 * al * al + d.d66 * be * be + sx,
                    (d.d12 + d.d66) * al * be,
                ],
                [
                    sy * be,
                    (d.d12 + d.d66) * al * be,
                    d.d22 * be * be + d.d66 * al * al + sy,
                ],
            ];
            let sub = k[1][1] * k[2][2] - k[1][2] * k[2][1];
            best = best.min(det3(k) / sub / (nx * al * al + ny * be * be));
        }
    }
    let r = shear_flexible_buckling(&p, sx, sy, nx, ny, 40).unwrap();
    assert!((r.load_factor.unwrap() / best - 1.0).abs() < 1e-8);
}

#[test]
fn wide_column_equals_series_form() {
    // Very wide panel, no Poisson coupling: the two-term series form is exact.
    let p = Plate {
        a: 500.0,
        b: 1e8,
        stiffness: Stiffness::orthotropic(5.0e6, 0.0, 5.0e6, 2.5e6),
    };
    let s = 700.0;
    let r = shear_flexible_buckling(&p, s, s, 1.0, 0.0, 1).unwrap();
    let euler = PI * PI * 5.0e6 / (500.0 * 500.0);
    let series = transverse_shear_correction(euler, s).unwrap().n_corrected;
    assert!((r.load_factor.unwrap() / series - 1.0).abs() < 1e-8);
}

#[test]
fn crimping_is_the_short_wavelength_limit() {
    let p = flat();
    let s = 300.0;
    let mut last = f64::INFINITY;
    let mut values = Vec::new();
    for limit in [5, 20, 80, 320] {
        let r = shear_flexible_buckling(&p, s, s, 1.0, 0.0, limit).unwrap();
        let l = r.load_factor.unwrap();
        assert_eq!(r.m, limit);
        assert!(l < last && l > s);
        last = l;
        values.push(l / s);
    }
    println!("lambda / S against half-wave limit: {values:?}");
    assert!(last / s - 1.0 < 1e-3);
}

#[test]
fn wrinkling_hand_cases_and_derivation() {
    let w = wrinkling_solid(SolidWrinkling::HoffMautnerDesign, 70000.0, 100.0, 40.0).unwrap();
    assert!((w.stress - 0.5 * 2.8e8_f64.cbrt()).abs() < 1e-9);
    assert!((w.stress - 327.1).abs() < 0.05);
    let t = wrinkling_solid(SolidWrinkling::HoffMautnerTheory, 70000.0, 100.0, 40.0).unwrap();
    assert!((t.stress / w.stress - 1.82).abs() < 1e-12);
    for (k, v) in [
        (SolidWrinkling::Allen, 0.78),
        (SolidWrinkling::Plantema, 0.825),
    ] {
        assert_eq!(k.coefficient(), v);
    }
    // Face strip of thickness tf on a foundation of stiffness 2 Ec / c (each
    // face strains half the core): sigma = (D q^2 + K / q^2) / tf, minimised.
    let (e, ec, tf, c) = (70000.0_f64, 300.0, 0.5, 12.0);
    let bend = e * tf * tf * tf / 12.0;
    let found = 2.0 * ec / c;
    let numeric = (1..200_000)
        .map(|i| {
            let q = i as f64 * 1e-5;
            (bend * q * q + found / (q * q)) / tf
        })
        .fold(f64::INFINITY, f64::min);
    let h = wrinkling_honeycomb(HoneycombWrinkling::Theoretical, e, ec, tf, c).unwrap();
    assert!((h.stress / numeric - 1.0).abs() < 1e-6);
    let r = wrinkling_honeycomb(HoneycombWrinkling::Rounded, e, ec, tf, c).unwrap();
    assert!((r.stress - 0.82 * (ec * e * tf / c).sqrt()).abs() < 1e-9);
}

#[test]
fn dimpling_hand_case_and_trends() {
    let d = |t, s| {
        dimpling(DIMPLING_COEFFICIENT, 70000.0, 0.33, t, s)
            .unwrap()
            .stress
    };
    assert!((d(0.5, 6.0) - 1091.0).abs() < 0.5);
    assert!(d(0.6, 6.0) > d(0.5, 6.0));
    assert!(d(0.5, 9.0) < d(0.5, 6.0));
    let h = |t, c| {
        wrinkling_honeycomb(HoneycombWrinkling::Rounded, 70000.0, 300.0, t, c)
            .unwrap()
            .stress
    };
    assert!(h(0.6, 12.0) > h(0.5, 12.0) && h(0.5, 20.0) < h(0.5, 12.0));
    let thicker_core = stiffness(
        &SandwichPanel {
            core: core(20.0),
            ..panel()
        },
        Behaviour::Plate,
    )
    .unwrap();
    let base = stiffness(&panel(), Behaviour::Plate).unwrap();
    assert!(thicker_core.bending_thin > base.bending_thin);
    assert!(thicker_core.shear_x > base.shear_x);
}

fn find(r: &SandwichCheck, mode: FailureMode, f: Option<u8>) -> ModeResult {
    *r.modes
        .iter()
        .find(|m| m.mode == mode && m.face == f)
        .unwrap()
}

#[test]
fn full_check_hand_values_and_governing_mode() {
    let loads = SandwichLoads {
        nx: 100.0,
        mx: 500.0,
        vx: 8.0,
        vy: 3.0,
        flatwise_force: 200.0,
        flatwise_area: 400.0,
        ..Default::default()
    };
    let options = SandwichOptions {
        safety_factor: 1.5,
        panel_size: Some((500.0, 400.0)),
        ..Default::default()
    };
    let r = check(&panel(), &loads, &options).unwrap();
    // Face 1 is compressed by both Nx and Mx; face 2 is relieved.
    let s1 = -100.0 / 1.0 - 500.0 / (12.5 * 0.5);
    let s2 = -100.0 / 1.0 + 500.0 / (12.5 * 0.5);
    assert!((r.face_stress[0].x - s1).abs() < 1e-9);
    assert!((r.face_stress[1].x - s2).abs() < 1e-9);
    let c1 = find(&r, FailureMode::FaceCompression, Some(1));
    assert!((c1.margin - (350.0 / (1.5 * 180.0) - 1.0)).abs() < 1e-12);
    let w = find(&r, FailureMode::Wrinkling, Some(1));
    assert!((w.allowable - 0.5 * (70000.0_f64 * 310.0 * 90.0).cbrt()).abs() < 1e-9);
    let dm = find(&r, FailureMode::Dimpling, Some(1));
    assert!(dm.allowable > 1000.0);
    let cs = find(&r, FailureMode::CoreShear, None);
    let ratio = ((8.0 / 12.5 / 1.4_f64).powi(2) + (3.0 / 12.5 / 0.9_f64).powi(2)).sqrt();
    assert!((cs.margin - (1.0 / (1.5 * ratio) - 1.0)).abs() < 1e-12);
    let ft = find(&r, FailureMode::FlatwiseTension, None);
    assert!((ft.margin - (3.0 / (1.5 * 0.5) - 1.0)).abs() < 1e-12);
    let cr = find(&r, FailureMode::ShearCrimping, None);
    assert!((cr.allowable - 90.0 * 12.5 * 12.5 / 12.0).abs() < 1e-9);
    let ob = find(&r, FailureMode::OverallBuckling, None);
    assert!(ob.allowable < cr.allowable);
    let g = r.modes[r.governing.unwrap()];
    assert!(r.modes.iter().all(|m| m.margin >= g.margin));
    assert!(r.not_checked.is_empty(), "{:?}", r.not_checked);
}

#[test]
fn check_reports_what_it_skips_and_handles_shear() {
    let mut p = panel();
    p.core.shear_allowable_x = None;
    p.core.cell_size = None;
    let loads = SandwichLoads {
        nxy: 60.0,
        vx: 2.0,
        flatwise_force: -100.0,
        flatwise_area: 100.0,
        ..Default::default()
    };
    let options = SandwichOptions {
        panel_size: Some((500.0, 500.0)),
        wrinkling: WrinklingModel::Honeycomb(HoneycombWrinkling::Rounded),
        ..Default::default()
    };
    let r = check(&p, &loads, &options).unwrap();
    assert!(r.not_checked.iter().any(|s| s.contains("core shear")));
    assert!(r.modes.iter().all(|m| m.mode != FailureMode::Dimpling));
    find(&r, FailureMode::CoreCrushing, None);
    find(&r, FailureMode::Wrinkling, Some(2));
    let ob = find(&r, FailureMode::OverallBuckling, None);
    let st = r.stiffness;
    let d = st.bending_thick;
    // Square plate shear coefficient 9.33, then the series reduction.
    let classical = 9.325 * PI * PI * d / (500.0 * 500.0);
    let expect = transverse_shear_correction(classical, st.shear_y)
        .unwrap()
        .n_corrected;
    assert!((ob.allowable / expect - 1.0).abs() < 0.005);
    // Tension only: no instability modes.
    let t = check(
        &p,
        &SandwichLoads {
            nx: -50.0,
            ny: -20.0,
            ..Default::default()
        },
        &options,
    )
    .unwrap();
    assert!(t.modes.iter().all(|m| m.mode == FailureMode::FaceTension));
    let none = check(&p, &SandwichLoads::default(), &options).unwrap();
    assert!(none.modes.is_empty() && none.governing.is_none());
}

#[test]
fn invalid_input() {
    let mut p = panel();
    p.core.thickness = -1.0;
    assert!(stiffness(&p, Behaviour::Plate).is_err());
    let loads = SandwichLoads {
        flatwise_force: 1.0,
        ..Default::default()
    };
    assert!(check(&panel(), &loads, &SandwichOptions::default()).is_err());
    assert!(dimpling(2.0, 70000.0, 0.3, 0.5, 0.0).is_err());
    assert!(shear_flexible_buckling(&flat(), 0.0, 1.0, 1.0, 0.0, 10).is_err());
}
