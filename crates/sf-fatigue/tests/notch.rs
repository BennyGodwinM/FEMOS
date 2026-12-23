use sf_fatigue::notch::*;

#[test]
fn kf_limits_and_hand_values() {
    for s in [
        NotchSensitivity::Peterson { a: 0.25 },
        NotchSensitivity::Neuber { rho: 0.25 },
    ] {
        let big = fatigue_notch_factor(3.0, 1e9, s).unwrap();
        assert!((big.kf - 3.0).abs() < 1e-4);
        let zero = fatigue_notch_factor(3.0, 0.0, s).unwrap();
        assert_eq!(zero.kf, 1.0);
        let tiny = fatigue_notch_factor(3.0, 1e-12, s).unwrap();
        assert!((tiny.kf - 1.0).abs() < 1e-5);
    }
    // r = a: q = 0.5 in both forms.
    let p = fatigue_notch_factor(3.0, 0.25, NotchSensitivity::Peterson { a: 0.25 }).unwrap();
    let n = fatigue_notch_factor(3.0, 0.25, NotchSensitivity::Neuber { rho: 0.25 }).unwrap();
    assert_eq!((p.q, p.kf, n.q), (0.5, 2.0, 0.5));
    let n4 = fatigue_notch_factor(3.0, 1.0, NotchSensitivity::Neuber { rho: 0.25 }).unwrap();
    assert!((n4.q - 2.0 / 3.0).abs() < 1e-12);
}

#[test]
fn analytic_kt_cases() {
    assert_eq!(circular_hole(1.0, 0.0).unwrap().maximum, 3.0);
    assert_eq!(circular_hole(1.0, 1.0).unwrap().maximum, 2.0);
    assert_eq!(circular_hole(1.0, -1.0).unwrap().maximum, 4.0);
    assert_eq!(elliptical_hole(1.0, 1.0).unwrap(), 3.0);
    assert_eq!(elliptical_hole(2.0, 0.5).unwrap(), 9.0);
    assert!(elliptical_hole(1.0, 0.0).is_err());
}

#[test]
fn finite_width_hole_limits_and_agreement() {
    for fit in [FiniteWidthFit::Heywood, FiniteWidthFit::Pilkey] {
        let k = finite_width_hole(0.0, 100.0, fit).unwrap();
        assert_eq!((k.kt_net, k.kt_gross), (3.0, 3.0));
    }
    let narrow = finite_width_hole(99.999, 100.0, FiniteWidthFit::Heywood).unwrap();
    assert!((narrow.kt_net - 2.0).abs() < 1e-6);
    let narrow = finite_width_hole(99.999, 100.0, FiniteWidthFit::Pilkey).unwrap();
    assert!((narrow.kt_net - 2.0).abs() < 1e-3);
    for i in 0..=50 {
        let h = finite_width_hole(f64::from(i), 100.0, FiniteWidthFit::Heywood).unwrap();
        let p = finite_width_hole(f64::from(i), 100.0, FiniteWidthFit::Pilkey).unwrap();
        assert!((h.kt_net / p.kt_net - 1.0).abs() < 0.02, "d/W = {i}%");
    }
    assert!(finite_width_hole(100.0, 100.0, FiniteWidthFit::Heywood).is_err());
}
