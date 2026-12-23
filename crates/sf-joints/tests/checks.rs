use sf_joints::fastener::*;
use sf_joints::hole::*;
use sf_joints::{strength_ratio, Factors};

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-12 * b.abs().max(1.0), "{a} {b}");
}

#[test]
fn strength_ratio_lands_on_the_curve() {
    for (m, n) in [(2.0, 2.0), (3.0, 2.0), (1.0, 1.0), (2.5, 1.5), (1.2, 2.0)] {
        for (v, t) in [
            (100.0, 900.0),
            (2000.0, 50.0),
            (700.0, 700.0),
            (0.0, 10.0),
            (10.0, 0.0),
        ] {
            let mut a = FastenerAllowables::new(5000.0, 6000.0);
            (a.shear_exponent, a.tension_exponent) = (m, n);
            let f = Factors {
                safety: 1.5,
                fitting: 1.15,
            };
            let loads = FastenerLoads {
                shear: [v * 0.6, v * 0.8],
                tension: t,
            };
            let r = check_fastener(&loads, &a, f).unwrap();
            let s = r.strength_ratio.unwrap();
            let scaled = FastenerLoads {
                shear: [v * 0.6 * s, v * 0.8 * s],
                tension: t * s,
            };
            let on = check_fastener(&scaled, &a, f).unwrap();
            assert!((on.interaction - 1.0).abs() < 1e-12, "{}", on.interaction);
            close(r.margin.unwrap(), s - 1.0);
        }
    }
    assert_eq!(strength_ratio(0.0, 0.0, 2.0, 2.0).unwrap(), None);
}

#[test]
fn fastener_hand_case() {
    let mut a = FastenerAllowables::new(1000.0, 2000.0);
    a.pull_through = Some(1600.0);
    let r = check_fastener(
        &FastenerLoads {
            shear: [300.0, 400.0],
            tension: 800.0,
        },
        &a,
        Factors {
            safety: 1.5,
            fitting: 1.0,
        },
    )
    .unwrap();
    close(r.shear_resultant, 500.0);
    close(r.shear_ratio, 0.75);
    close(r.tension_ratio, 0.6);
    close(r.interaction, 0.9225);
    close(r.strength_ratio.unwrap(), 1.0 / 0.9225f64.sqrt());
    close(r.shear_margin.unwrap(), 1.0 / 0.75 - 1.0);
    close(r.pull_through_margin.unwrap(), 1600.0 / 1200.0 - 1.0);
    let c = check_fastener(
        &FastenerLoads {
            shear: [0.0, 0.0],
            tension: -500.0,
        },
        &a,
        Factors::default(),
    )
    .unwrap();
    assert_eq!((c.tension, c.margin), (0.0, None));
}

#[test]
fn bearing_net_section_shear_out_hand_cases() {
    let f = Factors {
        safety: 1.5,
        fitting: 1.0,
    };
    let b = bearing(2400.0, 4.8, 2.0, 600.0, f).unwrap();
    close(b.stress, 250.0);
    close(b.margin.unwrap(), 600.0 / 375.0 - 1.0);
    // (24 - 4.8) * 2 = 38.4
    let n = net_section(3840.0, 24.0, 4.8, 1, 2.0, 1.0, 450.0, f).unwrap();
    close(n.stress, 100.0);
    close(n.margin.unwrap(), 2.0);
    // e = 9.6: 2 * (9.6-2.4) * 2 = 28.8
    let s = shear_out(2880.0, 9.6, 4.8, 2.0, ShearOutLength::HoleEdge, 300.0, f).unwrap();
    close(s.stress, 100.0);
    close(s.margin.unwrap(), 1.0);
    let s = shear_out(3840.0, 9.6, 4.8, 2.0, ShearOutLength::HoleCentre, 300.0, f).unwrap();
    close(s.stress, 100.0);
    let s = shear_out(100.0, 9.6, 4.8, 2.0, ShearOutLength::Angle(40.0), 300.0, f).unwrap();
    close(
        s.stress,
        100.0 / (4.0 * (9.6 - 2.4 * 40f64.to_radians().cos())),
    );
}

#[test]
fn bearing_bypass_envelope() {
    // [bypass stress, bearing stress]: compression side, corner, tension side.
    let env = [[-400.0, 0.0], [-300.0, 600.0], [200.0, 600.0], [400.0, 0.0]];
    let f = Factors::default();
    let run = |p: f64, n: f64| bearing_bypass(p, 5.0, 2.0, n, BypassMeasure::Stress, &env, f);
    // bearing 300, bypass 200: ray (200,300)s meets 600 = 3 (400 - x).
    let r = run(3000.0, 400.0).unwrap();
    close(r.bearing_stress, 300.0);
    close(r.bypass, 200.0);
    close(r.strength_ratio.unwrap(), 1200.0 / 900.0);
    assert_eq!(r.segment, Some(2));
    close(run(0.0, 400.0).unwrap().strength_ratio.unwrap(), 2.0);
    close(run(3000.0, 0.0).unwrap().strength_ratio.unwrap(), 2.0);
    close(run(0.0, -400.0).unwrap().strength_ratio.unwrap(), 2.0);
    assert_eq!(run(0.0, 0.0).unwrap().margin, None);
    let strain = bearing_bypass(
        0.0,
        5.0,
        2.0,
        400.0,
        BypassMeasure::Strain { modulus: 50_000.0 },
        &[[0.008, 0.0], [0.0, 600.0]],
        f,
    )
    .unwrap();
    close(strain.bypass, 0.004);
    close(strain.margin.unwrap(), 1.0);
    close(bypass_running_load(500.0, 2400.0, 24.0).unwrap(), 400.0);
    // Envelope that never meets the ray.
    assert!(bearing_bypass(
        10.0,
        5.0,
        2.0,
        -10.0,
        BypassMeasure::Stress,
        &[[400.0, 0.0], [0.0, 600.0]],
        f
    )
    .is_err());
}

#[test]
fn invalid_input_is_reported() {
    let f = Factors::default();
    assert!(bearing(1.0, 0.0, 1.0, 1.0, f).is_err());
    assert!(bearing(1.0, 1.0, 0.0, 1.0, f).is_err());
    assert!(net_section(1.0, 4.0, 4.8, 1, 1.0, 1.0, 1.0, f).is_err());
    assert!(shear_out(1.0, 2.0, 4.8, 1.0, ShearOutLength::HoleCentre, 1.0, f).is_err());
    assert!(bearing_bypass(1.0, 1.0, 1.0, 1.0, BypassMeasure::Stress, &[], f).is_err());
    let a = FastenerAllowables::new(0.0, 1.0);
    assert!(check_fastener(&FastenerLoads::default(), &a, f).is_err());
    assert!(Factors {
        safety: 0.0,
        fitting: 1.0
    }
    .total()
    .is_err());
}
