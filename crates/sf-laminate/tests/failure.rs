mod common;
use common::*;
use sf_laminate::*;

const ALL: [Criterion; 6] = [
    Criterion::MaxStress,
    Criterion::MaxStrain,
    Criterion::TsaiHill,
    Criterion::TsaiWu,
    Criterion::Hoffman,
    Criterion::Hashin,
];

fn run(c: Criterion, load: [f64; 3], res: [f64; 3]) -> CriterionResult {
    evaluate(&carbon(), &strengths(), &FailureSettings::new(c), load, res).unwrap()
}

#[test]
fn uniaxial_stress_at_the_allowable_has_ratio_one() {
    let s = strengths();
    let cases = [
        ([s.xt, 0.0, 0.0], FailureMode::FibreTension),
        ([-s.xc, 0.0, 0.0], FailureMode::FibreCompression),
        ([0.0, s.yt, 0.0], FailureMode::MatrixTension),
        ([0.0, -s.yc, 0.0], FailureMode::MatrixCompression),
        ([0.0, 0.0, s.s], FailureMode::Shear),
        ([0.0, 0.0, -s.s], FailureMode::Shear),
    ];
    for c in ALL {
        for (stress, mode) in cases {
            let r = run(c, stress, [0.0; 3]);
            close(r.strength_ratio, 1.0, 1e-12);
            close(r.failure_index, 1.0, 1e-12);
            near(r.margin, 0.0, 1e-12);
            let half = run(c, stress.map(|v| 0.5 * v), [0.0; 3]);
            close(half.strength_ratio, 2.0, 1e-12);
            // Hashin reports shear inside its matrix or fibre modes.
            if !(c == Criterion::Hashin && mode == FailureMode::Shear) {
                assert_eq!(r.mode, mode, "{c:?} {stress:?}");
            }
        }
    }
}

#[test]
fn tsai_hill_equals_tsai_wu_for_equal_strengths() {
    let (x, y, s) = (1500.0, 80.0, 90.0);
    let st = Strengths::new(x, x, y, y, s);
    let hill = FailureSettings::new(Criterion::TsaiHill);
    let mut wu = FailureSettings::new(Criterion::TsaiWu);
    wu.f12 = Some(-0.5 / (x * x));
    let mut rng = Rng(5);
    for _ in 0..200 {
        let load = [
            rng.range(-1500.0, 1500.0),
            rng.range(-80.0, 80.0),
            rng.range(-90.0, 90.0),
        ];
        let res = [
            rng.range(-200.0, 200.0),
            rng.range(-20.0, 20.0),
            rng.range(-10.0, 10.0),
        ];
        let a = evaluate(&carbon(), &st, &hill, load, res).unwrap();
        let b = evaluate(&carbon(), &st, &wu, load, res).unwrap();
        close(a.failure_index, b.failure_index, 1e-9);
        close(a.strength_ratio, b.strength_ratio, 1e-9);
    }
}

/// Scaling the load part by the strength ratio puts the index at exactly 1,
/// and no smaller factor reaches it.
#[test]
fn strength_ratio_reaches_index_one() {
    let mut rng = Rng(7);
    for c in ALL {
        let mut checked = 0;
        for k in 0..600 {
            let load = [
                rng.range(-900.0, 900.0),
                rng.range(-120.0, 90.0),
                rng.range(-60.0, 60.0),
            ];
            let res = if k % 3 == 0 {
                [0.0; 3]
            } else {
                [
                    rng.range(-300.0, 300.0),
                    rng.range(-30.0, 30.0),
                    rng.range(-20.0, 20.0),
                ]
            };
            if run(c, [0.0; 3], res).failure_index >= 1.0 {
                continue;
            }
            let r = run(c, load, res).strength_ratio;
            assert!(r.is_finite() && r > 0.0, "{c:?} {load:?} {res:?} {r}");
            let at = |f: f64| run(c, load.map(|v| v * f), res).failure_index;
            // Hashin's envelope jumps where a normal stress changes sign (the
            // shear term switches), so there the first index may exceed 1.
            if c == Criterion::Hashin && at(r) > 1.0 + 1e-9 {
                assert!(at(r * (1.0 - 1e-9)) < 1.0);
                continue;
            }
            near(at(r), 1.0, 1e-9);
            for i in 1..20 {
                assert!(at(r * i as f64 / 20.0) < 1.0);
            }
            checked += 1;
        }
        assert!(checked > 400, "{c:?} {checked}");
    }
}

#[test]
fn tsai_wu_hand_value() {
    // Xt 2000, Xc 1500, Yt 60, Yc 200, S 90; stress (500, 30, 40).
    // F1 = -1.666667e-4, F2 = 0.01166667, F11 = 3.333333e-7, F22 = 8.333333e-5,
    // F66 = 1.234568e-4, F12 = -0.5 sqrt(F11 F22) = -2.635231e-6.
    // a = 0.0833333 + 0.0750000 + 0.1975309 - 0.0790569 = 0.2768074
    // b = -0.0833333 + 0.3500000 = 0.2666667
    // R = (-b + sqrt(b^2 + 4a)) / (2a) = 1.479093
    let r = run(Criterion::TsaiWu, [500.0, 30.0, 40.0], [0.0; 3]);
    close(r.failure_index, 0.543474, 1e-5);
    close(r.strength_ratio, 1.479093, 1e-5);
    let t = r.coefficients.unwrap();
    close(t.f12, -2.635231e-6, 1e-6);
}

#[test]
fn hoffman_and_hashin_match_their_formulas() {
    let s = strengths();
    let (s1, s2, t) = (700.0, -90.0, 45.0);
    let h = run(Criterion::Hoffman, [s1, s2, t], [0.0; 3]);
    let want = (s1 * s1 - s1 * s2) / (s.xt * s.xc)
        + s2 * s2 / (s.yt * s.yc)
        + (s.xc - s.xt) * s1 / (s.xt * s.xc)
        + (s.yc - s.yt) * s2 / (s.yt * s.yc)
        + (t / s.s).powi(2);
    close(h.failure_index, want, 1e-12);

    let mut st = s;
    st.s23 = Some(70.0);
    let set = FailureSettings::new(Criterion::Hashin);
    let r = evaluate(&carbon(), &st, &set, [s1, s2, t], [0.0; 3]).unwrap();
    let ft = (s1 / s.xt).powi(2) + (t / s.s).powi(2);
    let mc =
        (s2 / 140.0_f64).powi(2) + ((s.yc / 140.0).powi(2) - 1.0) * s2 / s.yc + (t / s.s).powi(2);
    let get = |m: FailureMode| r.modes.iter().find(|x| x.mode == m).unwrap().index;
    close(get(FailureMode::FibreTension).unwrap(), ft, 1e-12);
    close(get(FailureMode::MatrixCompression).unwrap(), mc, 1e-12);
    assert!(
        get(FailureMode::FibreCompression).is_none() && get(FailureMode::MatrixTension).is_none()
    );
    close(r.failure_index, ft.max(mc), 1e-12);
}

#[test]
fn residual_alone_failing_and_unreachable_states() {
    let r = run(Criterion::MaxStress, [100.0, 0.0, 0.0], [0.0, 70.0, 0.0]);
    assert_eq!(r.strength_ratio, 0.0);
    close(r.margin, -1.0, 1e-12);
    let r = run(Criterion::TsaiWu, [0.0; 3], [0.0; 3]);
    assert!(r.strength_ratio.is_infinite() && r.margin.is_infinite());
}

#[test]
fn settings_are_applied_and_validated() {
    let mut s = FailureSettings::new(Criterion::MaxStress);
    s.factor_of_safety = 1.5;
    s.knockdown = 0.8;
    let r = evaluate(&carbon(), &strengths(), &s, [800.0, 0.0, 0.0], [0.0; 3]).unwrap();
    close(r.strength_ratio, 2.0, 1e-12);
    close(r.margin, 2.0 / 1.5 - 1.0, 1e-12);
    let mut bad = FailureSettings::new(Criterion::TsaiWu);
    bad.f12 = Some(1.0);
    assert!(evaluate(&carbon(), &strengths(), &bad, [1.0, 0.0, 0.0], [0.0; 3]).is_err());
    let mut st = strengths();
    st.yt = 0.0;
    assert!(evaluate(&carbon(), &st, &s, [1.0, 0.0, 0.0], [0.0; 3]).is_err());
}

#[test]
fn laminate_first_ply_failure_and_envelope() {
    let lam = stack(&[0.0, 90.0, 90.0, 0.0], 0.25);
    let set = FailureSettings::new(Criterion::MaxStress);
    let cases = [
        LoadCase {
            id: 10,
            n: [100.0, 0.0, 0.0],
            ..Default::default()
        },
        LoadCase {
            id: 20,
            n: [0.0, 40.0, 0.0],
            ..Default::default()
        },
        LoadCase {
            id: 30,
            m: [0.0, 0.0, 1.0],
            ..Default::default()
        },
    ];
    let single: Vec<_> = cases
        .iter()
        .map(|c| check_laminate(&lam, c, &set).unwrap())
        .collect();
    // Under Nx the 90 degree plies crack first.
    assert!(single[0].critical_ply == 1 || single[0].critical_ply == 2);
    let scaled = LoadCase {
        n: [100.0 * single[0].load_factor, 0.0, 0.0],
        ..cases[0]
    };
    close(
        check_laminate(&lam, &scaled, &set).unwrap().load_factor,
        1.0,
        1e-12,
    );

    let env = envelope(&lam, &cases, &set).unwrap();
    for (i, p) in env.plies.iter().enumerate() {
        let (mut best, mut id) = (f64::INFINITY, 0);
        for (c, r) in cases.iter().zip(&single) {
            if r.plies[i].result.margin < best {
                (best, id) = (r.plies[i].result.margin, c.id);
            }
        }
        assert_eq!(p.strength.result.margin, best);
        assert_eq!(p.case_id, id);
    }
    let min = single
        .iter()
        .map(|r| r.margin)
        .fold(f64::INFINITY, f64::min);
    assert_eq!(env.margin, min);
    assert!(envelope(&lam, &[], &set).is_err());
}

#[test]
fn thermal_part_does_not_scale_in_laminate_check() {
    let lam = stack(&[0.0, 90.0, 90.0, 0.0], 0.25);
    for c in ALL {
        let set = FailureSettings::new(c);
        let case = LoadCase {
            id: 1,
            n: [60.0, 10.0, 5.0],
            m: [2.0, 0.0, 0.0],
            delta_t: -120.0,
        };
        let r = check_laminate(&lam, &case, &set).unwrap();
        let f = r.load_factor;
        let scaled = LoadCase {
            n: case.n.map(|v| v * f),
            m: case.m.map(|v| v * f),
            ..case
        };
        let again = check_laminate(&lam, &scaled, &set).unwrap();
        near(again.plies[r.critical_ply].result.failure_index, 1.0, 1e-9);
    }
}
