use sf_joints::flexibility::*;

fn typical() -> JointGeometry {
    // 2 mm + 2 mm aluminium, 4.8 mm titanium fastener; N, mm, MPa.
    JointGeometry {
        t1: 2.0,
        e1: 72_000.0,
        t2: 2.0,
        e2: 72_000.0,
        d: 4.8,
        ef: 110_000.0,
        nu_f: 0.31,
    }
}

fn all() -> Vec<FlexibilityMethod> {
    let huth = |constants, planes| FlexibilityMethod::Huth { constants, planes };
    vec![
        huth(HuthConstants::bolted_metallic(), ShearPlanes::Single),
        huth(HuthConstants::riveted_metallic(), ShearPlanes::Single),
        huth(HuthConstants::bolted_composite(), ShearPlanes::Single),
        huth(HuthConstants::bolted_metallic(), ShearPlanes::Double),
        FlexibilityMethod::Swift(Default::default()),
        FlexibilityMethod::TateRosenfeld(Default::default()),
        FlexibilityMethod::Boeing(Default::default()),
        FlexibilityMethod::Grumman(Default::default()),
    ]
}

fn c(j: &JointGeometry, m: FlexibilityMethod) -> f64 {
    shear_flexibility(j, m).unwrap().compliance
}

/// C is length/force = length / (modulus * length^2): scaling lengths by s and
/// moduli by m must give C / (s m).
#[test]
fn dimensional_scaling() {
    let j = JointGeometry {
        t1: 1.6,
        t2: 3.1,
        e2: 110_000.0,
        ..typical()
    };
    for (s, m) in [
        (25.4, 1.0),
        (1.0, 145.0),
        (0.0393701, 145.0377),
        (7.0, 0.001),
    ] {
        let k = JointGeometry {
            t1: j.t1 * s,
            t2: j.t2 * s,
            d: j.d * s,
            e1: j.e1 * m,
            e2: j.e2 * m,
            ef: j.ef * m,
            nu_f: j.nu_f,
        };
        for method in all() {
            let got = c(&k, method);
            let want = c(&j, method) / (s * m);
            assert!((got / want - 1.0).abs() < 1e-12, "{method:?}: {got} {want}");
        }
    }
}

#[test]
fn plate_swap_symmetry() {
    let j = JointGeometry {
        t1: 1.6,
        e1: 72_000.0,
        t2: 3.1,
        e2: 200_000.0,
        ..typical()
    };
    let s = JointGeometry {
        t1: j.t2,
        e1: j.e2,
        t2: j.t1,
        e2: j.e1,
        ..j
    };
    for method in all() {
        // Huth is symmetric in single shear only (double shear has a centre plate).
        let double = matches!(
            method,
            FlexibilityMethod::Huth {
                planes: ShearPlanes::Double,
                ..
            }
        );
        let same = (c(&j, method) / c(&s, method) - 1.0).abs() < 1e-12;
        assert_eq!(same, !double, "{method:?}");
    }
}

#[test]
fn typical_joint_methods_within_band() {
    let mut values: Vec<f64> = all().into_iter().map(|m| c(&typical(), m)).collect();
    for (m, v) in all().iter().zip(&values) {
        println!("{m:?}: C = {v:.4e} mm/N, k = {:.1} N/mm", 1.0 / v);
    }
    // The band is for single-shear methods; double shear (index 3) is a
    // different joint and is bounded only by the absolute limits below.
    let double = values.remove(3);
    assert!(double > 1e-5 && double < 1e-4);
    let max = values.iter().cloned().fold(0.0, f64::max);
    let min = values.iter().cloned().fold(f64::MAX, f64::min);
    assert!(max / min < 4.0, "spread {}", max / min);
    assert!(min > 1e-5 && max < 1e-4);
}

/// Arithmetic done by hand from the formulas as written in the specification.
#[test]
fn hand_values() {
    let v: Vec<f64> = all().into_iter().map(|m| c(&typical(), m)).collect();
    let close = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 2e-3, "{a:e} {b:e}");
    // Huth bolted metallic, a = 2/3, b = 3:
    //   ((2+2)/(2*4.8))^(2/3) = (5/12)^(2/3) = 0.557859
    //   b/n = 3, single shear
    //   1/(2*72000) + 1/(2*72000) + 1/(2*2*110000) + 1/(2*2*110000)
    //     = 6.944444e-6 + 6.944444e-6 + 2.272727e-6 + 2.272727e-6 = 1.8434343e-5
    //   C = 0.557859 * 3 * 1.8434343e-5 = 3.0851e-5 mm/N
    close(v[0], 3.0851e-5);
    // Same, double shear (n = 2):
    //   6.944444e-6 + 3.472222e-6 + 2.272727e-6 + 1.136364e-6 = 1.3825758e-5
    //   C = 0.557859 * 1.5 * 1.3825758e-5 = 1.1569e-5 mm/N
    close(v[3], 1.1569e-5);
    close(v[4], 2.058e-5); // Swift
    close(v[5], 2.616e-5); // Tate-Rosenfeld
    close(v[6], 2.404e-5); // Boeing
    close(v[7], 5.298e-5); // Grumman
}

#[test]
fn terms_and_bush() {
    let j = typical();
    let r = shear_flexibility(&j, FlexibilityMethod::TateRosenfeld(Default::default())).unwrap();
    let s: f64 = r.terms.iter().map(|t| t.value).sum();
    assert!((s / r.compliance - 1.0).abs() < 1e-14);
    let m = FlexibilityMethod::Swift(Default::default());
    let b = bush_stiffness(
        &j,
        m,
        AxialModel::Length(4.0),
        RotationModel::Beam { length: 4.0 },
        Axis::Z,
    )
    .unwrap();
    let ks = 1.0 / c(&j, m);
    let ka = 110_000.0 * std::f64::consts::PI * 4.8 * 4.8 / 4.0 / 4.0;
    assert_eq!(b.k[0], ks);
    assert_eq!(b.k[1], ks);
    assert!((b.k[2] / ka - 1.0).abs() < 1e-12);
    let i = std::f64::consts::PI * 4.8f64.powi(4) / 64.0;
    assert!((b.k[3] / (110_000.0 * i / 4.0) - 1.0).abs() < 1e-12);
    assert_eq!(b.k[3], b.k[4]);
    assert!((b.k[5] / (110_000.0 / 2.62 * 2.0 * i / 4.0) - 1.0).abs() < 1e-12);
    let g = bush_stiffness(
        &j,
        m,
        AxialModel::Given(5.0),
        RotationModel::Given {
            torsion: 1.0,
            bending: 2.0,
        },
        Axis::X,
    )
    .unwrap();
    assert_eq!(g.k, [5.0, ks, ks, 1.0, 2.0, 2.0]);
}

#[test]
fn invalid_input_is_reported() {
    let m = FlexibilityMethod::Swift(Default::default());
    for bad in [
        JointGeometry {
            t1: 0.0,
            ..typical()
        },
        JointGeometry {
            d: 0.0,
            ..typical()
        },
        JointGeometry {
            e2: -1.0,
            ..typical()
        },
        JointGeometry {
            ef: f64::NAN,
            ..typical()
        },
    ] {
        let e = shear_flexibility(&bad, m).unwrap_err();
        assert!(e.to_string().contains("invalid input"), "{e}");
    }
    assert!(axial_stiffness(1.0, 1.0, 0.0).is_err());
}
