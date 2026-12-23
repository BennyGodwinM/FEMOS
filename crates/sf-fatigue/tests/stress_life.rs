use sf_fatigue::spectrum::LoadCycle;
use sf_fatigue::stress_life::*;

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-300), "{a} != {b}");
}

const CURVE: SnCurve = SnCurve::Basquin {
    sf: 900.0,
    b: -0.1,
    endurance_limit: None,
};

#[test]
fn constant_amplitude_damage_is_n_over_n() {
    let life = CURVE.life(200.0).unwrap().cycles.unwrap();
    close(life, 0.5 * (900.0f64 / 200.0).powi(10), 1e-12);
    let spectrum = [LoadCycle {
        max: 200.0,
        min: -200.0,
        count: 1000.0,
    }];
    let r = spectrum_life(
        &spectrum,
        &CURVE,
        MeanStress::None,
        CompressiveMean::Equation,
        1.0,
        4.0,
    )
    .unwrap();
    assert_eq!(r.miner.damage_per_block, 1000.0 / life);
    close(r.miner.blocks_to_failure.unwrap(), life / 1000.0, 1e-12);
    close(r.miner.factored_blocks.unwrap(), life / 4000.0, 1e-12);
    // User critical damage sum.
    let m = miner(&[(1000.0, Some(life))], 0.5, 1.0).unwrap();
    close(m.blocks_to_failure.unwrap(), 0.5 * life / 1000.0, 1e-12);
}

fn models() -> [MeanStress; 7] {
    [
        MeanStress::Goodman { ultimate: 500.0 },
        MeanStress::Gerber { ultimate: 500.0 },
        MeanStress::Soderberg {
            yield_strength: 400.0,
        },
        MeanStress::Morrow { sf: 800.0 },
        MeanStress::Swt,
        MeanStress::Walker { gamma: 0.6 },
        MeanStress::None,
    ]
}

#[test]
fn mean_stress_corrections_are_neutral_at_zero_mean() {
    let s = StressState::from_amplitude_mean(100.0, 0.0).unwrap();
    for m in models() {
        let e = equivalent_amplitude(s, m, CompressiveMean::Equation).unwrap();
        close(e.amplitude, 100.0, 1e-12);
    }
}

/// Hand case: max 300, min 100, so Sa = 100, Sm = 200.
#[test]
fn mean_stress_corrections_match_their_equations() {
    let s = StressState::from_max_min(300.0, 100.0).unwrap();
    let expected = [
        100.0 / (1.0 - 200.0 / 500.0), // 166.667
        100.0 / (1.0 - 0.16),          // 119.048
        100.0 / (1.0 - 0.5),           // 200
        100.0 / (1.0 - 0.25),          // 133.333
        173.205_080_756_887_73,        // sqrt(300 * 100)
        100.0 * 3f64.powf(0.4),        // 300^0.4 100^0.6
        100.0,
    ];
    for (m, x) in models().into_iter().zip(expected) {
        close(
            equivalent_amplitude(s, m, CompressiveMean::Equation)
                .unwrap()
                .amplitude,
            x,
            1e-12,
        );
    }
    // Walker with 0.5 is SWT.
    let w = equivalent_amplitude(
        s,
        MeanStress::Walker { gamma: 0.5 },
        CompressiveMean::Equation,
    )
    .unwrap();
    close(w.amplitude, 173.205_080_756_887_73, 1e-12);
}

#[test]
fn goodman_gerber_soderberg_ordering() {
    for mean in [10.0, 100.0, 300.0] {
        let s = StressState::from_amplitude_mean(50.0, mean).unwrap();
        let eq = |m| {
            equivalent_amplitude(s, m, CompressiveMean::Equation)
                .unwrap()
                .amplitude
        };
        let gerber = eq(MeanStress::Gerber { ultimate: 500.0 });
        let goodman = eq(MeanStress::Goodman { ultimate: 500.0 });
        let soderberg = eq(MeanStress::Soderberg {
            yield_strength: 400.0,
        });
        assert!(gerber < goodman && goodman < soderberg);
    }
    let high = StressState::from_amplitude_mean(50.0, 600.0).unwrap();
    assert!(equivalent_amplitude(
        high,
        MeanStress::Goodman { ultimate: 500.0 },
        CompressiveMean::Equation
    )
    .is_err());
    let low = StressState::from_amplitude_mean(50.0, -100.0).unwrap();
    let goodman = MeanStress::Goodman { ultimate: 500.0 };
    assert!(
        equivalent_amplitude(low, goodman, CompressiveMean::Equation)
            .unwrap()
            .amplitude
            < 50.0
    );
    assert_eq!(
        equivalent_amplitude(low, goodman, CompressiveMean::Ignore)
            .unwrap()
            .amplitude,
        50.0
    );
}

#[test]
fn doubling_amplitude_scales_life_by_two_to_one_over_b() {
    let n1 = CURVE.life(150.0).unwrap().cycles.unwrap();
    let n2 = CURVE.life(300.0).unwrap().cycles.unwrap();
    close(n2 / n1, 2f64.powf(1.0 / -0.1), 1e-12);
}

#[test]
fn stress_ratio_conversions_agree() {
    let s = StressState::from_max_min(300.0, 60.0).unwrap();
    assert_eq!(s.r, Some(0.2));
    for t in [
        StressState::from_amplitude_mean(120.0, 180.0).unwrap(),
        StressState::from_max_r(300.0, 0.2).unwrap(),
        StressState::from_amplitude_r(120.0, 0.2).unwrap(),
        StressState::from_mean_r(180.0, 0.2).unwrap(),
        StressState::from_min_r(60.0, 0.2).unwrap(),
    ] {
        close(t.max, s.max, 1e-12);
        close(t.min, s.min, 1e-12);
    }
    assert!(StressState::from_mean_r(1.0, -1.0).is_err());
    assert!(StressState::from_amplitude_r(1.0, 1.0).is_err());
}

#[test]
fn tabulated_curve_interpolates_in_log_log_and_handles_runout() {
    let table = |endurance_limit, below, extrapolate_above| SnCurve::Table {
        points: vec![[1e3, 400.0], [1e5, 200.0], [1e7, 100.0]],
        endurance_limit,
        below,
        extrapolate_above,
    };
    let t = table(None, BelowCurve::Infinite, false);
    close(t.life(400.0).unwrap().cycles.unwrap(), 1e3, 1e-12);
    close(t.life(200.0).unwrap().cycles.unwrap(), 1e5, 1e-12);
    close(
        t.life(100.0 * 2f64.sqrt()).unwrap().cycles.unwrap(),
        1e6,
        1e-12,
    );
    assert_eq!(t.life(99.0).unwrap().cycles, None);
    assert!(t.life(500.0).is_err());
    let e = table(None, BelowCurve::Extrapolate, true);
    close(e.life(50.0).unwrap().cycles.unwrap(), 1e9, 1e-12);
    close(e.life(800.0).unwrap().cycles.unwrap(), 10.0, 1e-12);
    assert!(e.life(800.0).unwrap().extrapolated);
    let l = table(Some(150.0), BelowCurve::Extrapolate, false);
    assert_eq!(l.life(150.0).unwrap().cycles, None);
    let b = SnCurve::Basquin {
        sf: 900.0,
        b: -0.1,
        endurance_limit: Some(100.0),
    };
    assert_eq!(b.life(100.0).unwrap().cycles, None);
    assert!(b.life(-1.0).is_err());
}
