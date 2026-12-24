mod common;
use common::close;
use sf_metallic::column::{johnson_euler, Column};
use sf_metallic::crippling::*;
use sf_metallic::material::*;
use std::f64::consts::PI;

/// Angle: g = 2, t = 1.6, A = 80, E = 72000, Fcy = 400.
/// x = 2 * 2.56 / 80 * sqrt(180) = 0.858650; 0.56 x^0.85 = 0.491929;
/// Fcs = 196.77.
#[test]
fn gerard_hand_case_and_limits() {
    let s = GerardSection {
        g: 2.0,
        thickness: 1.6,
        area: 80.0,
    };
    let r = gerard(
        &s,
        GerardCoefficients::distorted_edges(),
        72_000.0,
        400.0,
        1.0,
    )
    .unwrap();
    close(
        r.stress,
        0.56 * (0.064 * 180f64.sqrt()).powf(0.85) * 400.0,
        1e-13,
    );
    close(r.stress, 196.77, 1e-3);
    let z = gerard(&s, GerardCoefficients::two_corner(), 72_000.0, 400.0, 1.0).unwrap();
    close(
        z.ratio,
        3.2 * (2.0 * 2.56 / 80.0 * 180f64.powf(1.0 / 3.0)).powf(0.75),
        1e-13,
    );
    let mut last = 0.0;
    for t in [0.5, 1.0, 1.6, 2.5, 4.0, 8.0] {
        for c in [
            GerardCoefficients::distorted_edges(),
            GerardCoefficients::straight_edges(),
        ] {
            let r = gerard(
                &GerardSection { thickness: t, ..s },
                c,
                72_000.0,
                400.0,
                1.0,
            )
            .unwrap();
            assert!(r.stress <= 400.0 && r.cutoff_applied == (r.ratio > 1.0));
        }
        let now = gerard(
            &GerardSection { thickness: t, ..s },
            GerardCoefficients::distorted_edges(),
            72_000.0,
            400.0,
            1.0,
        )
        .unwrap()
        .stress;
        assert!(now >= last);
        last = now;
    }
    assert_eq!(last, 400.0);
}

/// Equal angle 25 x 25 x 1.6: b'/t = 15.625;
/// Fcs = 0.316 sqrt(400 * 72000) / 15.625^0.75 = 215.79.
#[test]
fn needham_hand_case_and_sum() {
    let el = AngleElement {
        a: 25.0,
        b: 25.0,
        t: 1.6,
        edges: FreeEdges::Two,
    };
    let c = NeedhamCoefficients::default();
    let r = needham(&[el], c, 72_000.0, 400.0, 1.0).unwrap();
    close(
        r.stress,
        0.316 * (400.0f64 * 72_000.0).sqrt() / 15.625f64.powf(0.75),
        1e-13,
    );
    close(r.stress, 215.79, 1e-3);
    let other = AngleElement {
        a: 10.0,
        b: 30.0,
        t: 2.0,
        edges: FreeEdges::None,
    };
    let both = needham(&[el, other], c, 72_000.0, 400.0, 1.0).unwrap();
    let want = (both.elements[0].stress * 80.0 + both.elements[1].stress * 80.0) / 160.0;
    close(both.stress, want, 1e-13);
    let thick = needham(&[AngleElement { t: 8.0, ..el }], c, 72_000.0, 400.0, 1.0).unwrap();
    assert_eq!(thick.stress, 400.0);
    assert!(needham(&[], c, 72_000.0, 400.0, 1.0).is_err());
}

#[test]
fn inter_rivet_buckling() {
    let r = inter_rivet(30.0, 1.0, 72_000.0, 0.0, 4.0, None, None).unwrap();
    // Column of length p, radius of gyration t/sqrt(12), fixity 4.
    let c = Column {
        length: 30.0,
        radius_of_gyration: 1.0 / 12f64.sqrt(),
        fixity: 4.0,
    };
    let col = johnson_euler(&c, 72_000.0, 1e9).unwrap();
    close(r.stress, col.euler_stress, 1e-12);
    close(r.stress, 4.0 * PI * PI * 72_000.0 / 12.0 / 900.0, 1e-13);
    let m = RambergOsgood::new(72_000.0, 400.0, 15.0).unwrap();
    let p = Plasticity::new(m, PlasticityReduction::TangentRatio);
    let s = inter_rivet(15.0, 1.0, 72_000.0, 0.3, 4.0, Some(&p), Some(350.0)).unwrap();
    assert!(s.stress <= 350.0 && s.cutoff_applied);
    assert!(inter_rivet(0.0, 1.0, 7e4, 0.3, 4.0, None, None).is_err());
}

#[test]
fn effective_width_cases() {
    let (b, t, e) = (150.0, 1.0, 72_000.0);
    let vk =
        |s: f64| effective_width(EffectiveWidth::VonKarman { c: 1.9 }, b, t, e, s, 0.0).unwrap();
    // 1.9 * 1 * sqrt(72000/200) = 36.05.
    close(vk(200.0).width, 36.050, 1e-4);
    assert_eq!(vk(0.1).width, b);
    let scr = 4.0 * PI * PI * e / (12.0 * 0.91) * (t / b).powi(2);
    // von Karman w/b = sqrt(scr/s) has C = sqrt(4 pi^2 / (12 (1 - nu^2))) = 1.90.
    close((4.0 * PI * PI / (12.0f64 * 0.91)).sqrt(), 1.90, 1e-3);
    for m in [
        EffectiveWidth::Marguerre,
        EffectiveWidth::Winter { a: 0.22 },
        EffectiveWidth::Koiter,
    ] {
        let at = |s: f64| effective_width(m, b, t, e, s, scr).unwrap().ratio;
        // Full width at a low stress, then monotonic decrease. Marguerre and
        // Koiter keep the full width until buckling; Winter's curve leaves it
        // at 0.453 scr (l = 0.673) and gives 0.78 at buckling.
        assert_eq!(at(scr * 0.4), 1.0);
        let at_half = at(scr * 0.5);
        if matches!(m, EffectiveWidth::Winter { .. }) {
            close(at_half, (1.0 - 0.22 / 0.5f64.sqrt()) / 0.5f64.sqrt(), 1e-12);
        } else {
            assert_eq!(at_half, 1.0);
        }
        let mut last = 1.0;
        for f in [1.0001, 1.5, 3.0, 10.0, 100.0] {
            let v = at(scr * f);
            assert!(v <= last && v > 0.0, "{m:?} {f} {v}");
            last = v;
        }
    }
    close(
        effective_width(EffectiveWidth::Marguerre, b, t, e, 8.0 * scr, scr)
            .unwrap()
            .ratio,
        0.5,
        1e-12,
    );
    close(
        effective_width(EffectiveWidth::Winter { a: 0.22 }, b, t, e, 4.0 * scr, scr)
            .unwrap()
            .ratio,
        0.445,
        1e-12,
    );
}

#[test]
fn johnson_euler_with_crippling_cutoff() {
    let s = GerardSection {
        g: 2.0,
        thickness: 1.6,
        area: 80.0,
    };
    let fcc = gerard(
        &s,
        GerardCoefficients::distorted_edges(),
        72_000.0,
        400.0,
        1.0,
    )
    .unwrap()
    .stress;
    let c = Column {
        length: 1e-3,
        radius_of_gyration: 8.0,
        fixity: 1.0,
    };
    close(johnson_euler(&c, 72_000.0, fcc).unwrap().stress, fcc, 1e-9);
}
