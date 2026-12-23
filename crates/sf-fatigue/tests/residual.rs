use sf_fatigue::residual::*;
use sf_fatigue::sif::{CentreWidth, Geometry};
use std::f64::consts::PI;

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs(), "{a} != {b}");
}

#[test]
fn critical_length_round_trip() {
    let g = Geometry::CentreCrack {
        width: 0.3,
        formula: CentreWidth::Secant,
    };
    let net = NetSection::CentreCrack { width: 0.3 };
    for stress in [80.0, 150.0, 280.0] {
        let a = critical_length(&g, stress, 40.0, Some((&net, 350.0)), 1e-5, 0.149)
            .unwrap()
            .unwrap();
        let r = residual_strength(&g, a, 40.0, Some((&net, 350.0))).unwrap();
        close(r.strength, stress, 1e-9);
    }
    let a = critical_length(&Geometry::Constant(1.0), 100.0, 40.0, None, 1e-5, 1.0)
        .unwrap()
        .unwrap();
    close(a, 0.16 / PI, 1e-10);
    assert_eq!(
        critical_length(&Geometry::Constant(1.0), 1.0, 40.0, None, 1e-5, 0.1).unwrap(),
        None
    );
}

#[test]
fn yield_cuts_off_fracture_for_short_cracks() {
    let g = Geometry::Constant(1.0);
    let net = NetSection::CentreCrack { width: 1.0 };
    let short = residual_strength(&g, 1e-4, 50.0, Some((&net, 300.0))).unwrap();
    assert!(short.yield_governs);
    close(short.strength, 300.0 * (1.0 - 2e-4), 1e-12);
    let long = residual_strength(&g, 0.05, 50.0, Some((&net, 300.0))).unwrap();
    assert!(!long.yield_governs);
    close(long.strength, 50.0 / (PI * 0.05).sqrt(), 1e-12);
    let hole = NetSection::Hole {
        width: 1.0,
        diameter: 0.2,
        cracks: 2,
    };
    close(hole.fraction(0.1).unwrap(), 0.6, 1e-12);
}

/// For `K_R = k da^0.25` and `beta = 1` the tangency is at `da = a0`.
#[test]
fn r_curve_tangency() {
    let table: Vec<[f64; 2]> = (0..=200)
        .map(|i| {
            let da = f64::from(i) * 0.0002;
            [da, 100.0 * da.powf(0.25)]
        })
        .collect();
    let r = r_curve_instability(&Geometry::Constant(1.0), 0.01, &table).unwrap();
    close(r.extension, 0.01, 0.03);
    close(
        r.stress,
        100.0 * 0.01f64.powf(0.25) / (0.02 * PI).sqrt(),
        1e-4,
    );
    assert!(!r.at_table_end);
    let flat = [[0.0, 40.0], [0.01, 40.0]];
    let r = r_curve_instability(&Geometry::Constant(1.0), 0.01, &flat).unwrap();
    close(r.stress, 40.0 / (PI * 0.01).sqrt(), 1e-12);
    assert_eq!(r.extension, 0.0);
}
