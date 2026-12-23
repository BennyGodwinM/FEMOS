use sf_fatigue::growth::*;
use sf_fatigue::sif::{CentreWidth, Geometry};
use sf_fatigue::spectrum::LoadCycle;
use std::f64::consts::PI;

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs(), "{a} != {b}");
}

fn paris(m: f64) -> GrowthLaw {
    GrowthLaw::Paris {
        c: 1e-11,
        m,
        compression: Compression::Clip,
    }
}

/// `int da / (C (beta ds sqrt(pi a))^m)`.
fn closed_form(c: f64, m: f64, beta: f64, ds: f64, ai: f64, af: f64) -> f64 {
    let k = c * (beta * ds * PI.sqrt()).powf(m);
    if m == 2.0 {
        (af / ai).ln() / k
    } else {
        let e = 1.0 - 0.5 * m;
        (af.powf(e) - ai.powf(e)) / (k * e)
    }
}

fn load(count: f64) -> [LoadCycle; 1] {
    [LoadCycle {
        max: 100.0,
        min: 0.0,
        count,
    }]
}

#[test]
fn paris_life_matches_closed_form() {
    for (m, beta) in [(2.0, 1.0), (3.0, 1.0), (4.0, 1.12)] {
        let exact = closed_form(1e-11, m, beta, 100.0, 0.001, 0.01);
        let g = Geometry::Constant(beta);
        let q = life_constant_amplitude(paris(m), &g, 100.0, 0.0, 0.001, 0.01, 1e-8).unwrap();
        close(q.cycles.unwrap(), exact, 1e-6);
        let options = GrowthOptions {
            max_step_fraction: 0.005,
            ..Default::default()
        };
        let r = grow(paris(m), &g, &load(1e12), 0.001, 0.01, options).unwrap();
        assert_eq!(r.end, End::FinalLength);
        close(r.cycles, exact, 1e-4);
    }
    // Hand value for m = 3: 2 (0.001^-0.5 - 0.01^-0.5) / (1e-11 100^3 pi^1.5).
    close(
        closed_form(1e-11, 3.0, 1.0, 100.0, 0.001, 0.01),
        776_636.0,
        1e-5,
    );
}

#[test]
fn step_size_convergence_is_second_order() {
    let exact = closed_form(1e-11, 3.0, 1.0, 100.0, 0.001, 0.01);
    let error = |f: f64| {
        let o = GrowthOptions {
            max_step_fraction: f,
            ..Default::default()
        };
        let r = grow(
            paris(3.0),
            &Geometry::Constant(1.0),
            &load(1e12),
            0.001,
            0.01,
            o,
        )
        .unwrap();
        (r.cycles / exact - 1.0).abs()
    };
    let (e1, e2, e3) = (error(0.08), error(0.04), error(0.02));
    assert!(e2 < 0.35 * e1 && e3 < 0.35 * e2, "{e1} {e2} {e3}");
    assert!(e3 < 2e-3);
}

#[test]
fn block_spectrum_and_cycle_by_cycle_agree() {
    let g = Geometry::CentreCrack {
        width: 0.2,
        formula: CentreWidth::Secant,
    };
    let law = GrowthLaw::Paris {
        c: 1e-9,
        m: 3.0,
        compression: Compression::Clip,
    };
    let one = life_constant_amplitude(law, &g, 100.0, 0.0, 0.002, 0.02, 1e-8)
        .unwrap()
        .cycles
        .unwrap();
    let blocks = grow(law, &g, &load(100.0), 0.002, 0.02, GrowthOptions::default()).unwrap();
    close(blocks.cycles, one, 1e-4);
    close(blocks.blocks, one / 100.0, 1e-4);
    let o = GrowthOptions {
        cycle_by_cycle: true,
        ..Default::default()
    };
    let each = grow(law, &g, &load(100.0), 0.002, 0.02, o).unwrap();
    close(each.cycles, one, 1e-4);
    // Two identical entries are one entry of the summed count.
    let two = [load(40.0)[0], load(60.0)[0]];
    let r = grow(law, &g, &two, 0.002, 0.02, GrowthOptions::default()).unwrap();
    close(r.cycles, one, 1e-4);
}

#[test]
fn walker_equals_paris_at_zero_ratio() {
    let w = GrowthLaw::Walker {
        c: 1e-11,
        m: 3.0,
        gamma: 0.6,
        compression: Compression::Clip,
    };
    assert_eq!(
        w.rate(20.0, 0.0, 0.01).unwrap().da_dn,
        paris(3.0).rate(20.0, 0.0, 0.01).unwrap().da_dn
    );
    // R = 0.5: effective range dK / 0.5^0.4.
    let r = w.rate(20.0, 10.0, 0.01).unwrap();
    close(r.delta_k_effective, 10.0 * 2f64.powf(0.4), 1e-12);
    // Compression clipped or kept.
    assert_eq!(paris(3.0).rate(20.0, -20.0, 0.0).unwrap().delta_k, 20.0);
    let keep = GrowthLaw::Paris {
        c: 1e-11,
        m: 3.0,
        compression: Compression::Keep,
    };
    assert_eq!(keep.rate(20.0, -20.0, 0.0).unwrap().delta_k, 40.0);
    assert_eq!(keep.rate(-1.0, -20.0, 0.0).unwrap().da_dn, Some(0.0));
}

#[test]
fn forman_rate_diverges_at_kc() {
    let f = GrowthLaw::Forman {
        c: 1e-10,
        n: 3.0,
        kc: 60.0,
        compression: Compression::Clip,
    };
    let at = |k: f64| f.rate(k, 0.1 * k, 0.01).unwrap();
    let r = at(30.0);
    close(
        r.da_dn.unwrap(),
        1e-10 * 27f64.powi(3) / (0.9 * 60.0 - 27.0),
        1e-12,
    );
    let mut previous = 0.0;
    for k in [59.0, 59.99, 59.9999, 59.999_999] {
        let rate = at(k).da_dn.unwrap();
        assert!(rate > previous * 50.0);
        previous = rate;
    }
    assert!(previous > 1.0);
    assert_eq!(at(60.0).da_dn, None);
}

fn nasgro(p: f64, q: f64, threshold: Threshold, closure: Closure) -> GrowthLaw {
    GrowthLaw::Nasgro {
        c: 1e-11,
        n: 3.0,
        p,
        q,
        kc: 60.0,
        threshold,
        closure,
    }
}

#[test]
fn nasgro_reduces_to_paris() {
    let plain = nasgro(0.0, 0.0, Threshold::None, Closure::None);
    for (hi, lo) in [(20.0, 0.0), (30.0, 15.0), (10.0, -5.0)] {
        let keep = GrowthLaw::Paris {
            c: 1e-11,
            m: 3.0,
            compression: Compression::Keep,
        };
        close(
            plain.rate(hi, lo, 0.01).unwrap().da_dn.unwrap(),
            keep.rate(hi, lo, 0.01).unwrap().da_dn.unwrap(),
            1e-12,
        );
    }
    let a = life_constant_amplitude(
        plain,
        &Geometry::Constant(1.0),
        100.0,
        0.0,
        0.001,
        0.01,
        1e-8,
    )
    .unwrap();
    close(
        a.cycles.unwrap(),
        closed_form(1e-11, 3.0, 1.0, 100.0, 0.001, 0.01),
        1e-6,
    );
}

/// Statements of the NASGRO 2.0 paper: with Smax/flow = 1 and alpha = 5.845
/// f = R; and f -> 1 as R -> 1.
#[test]
fn newman_closure_properties() {
    let c = Closure::Newman {
        alpha: 5.845,
        smax_over_flow: 1.0,
    };
    for r in [0.0, 0.3, 0.8] {
        close(c.opening(r).unwrap() + 1.0, r + 1.0, 1e-4);
    }
    let [a0, a1, a2, a3] = newman_coefficients(2.0, 0.3).unwrap();
    close(a0 + a1 + a2 + a3, 1.0, 1e-12);
    // Hand value: A0 = (0.825 - 0.68 + 0.2) sqrt(cos(0.15 pi)).
    close(a0, 0.345 * (0.15 * PI).cos().sqrt(), 1e-12);
    close(a1, (0.415 - 0.142) * 0.3, 1e-12);
    let n = Closure::Newman {
        alpha: 2.0,
        smax_over_flow: 0.3,
    };
    close(n.opening(-1.0).unwrap(), a0 - a1, 1e-12);
    assert_eq!(n.opening(-5.0).unwrap(), n.opening(-2.0).unwrap());
    let k = Closure::Coefficients { a0, a1, a2, a3 };
    assert_eq!(k.opening(0.4).unwrap(), n.opening(0.4).unwrap());
}

#[test]
fn nasgro_threshold_and_toughness_terms() {
    let t = Threshold::Nasgro2 {
        dk0: 5.0,
        a0: 1e-4,
        r_cut: 0.7,
    };
    let law = nasgro(0.5, 1.0, t, Closure::None);
    let r = law.rate(20.0, 0.0, 0.01).unwrap();
    close(r.threshold, 5.0 * (0.01f64 / 0.0101).sqrt(), 1e-12);
    close(
        r.da_dn.unwrap(),
        1e-11 * 8000.0 * (1.0 - r.threshold / 20.0).sqrt() / (1.0 - 20.0 / 60.0),
        1e-12,
    );
    assert_eq!(law.rate(4.0, 0.0, 0.01).unwrap().da_dn, Some(0.0));
    assert_eq!(law.rate(60.0, 0.0, 0.01).unwrap().da_dn, None);
    // Held above the cut-off ratio.
    let hi = law.rate(50.0, 40.0, 0.01).unwrap().threshold;
    let cut = law.rate(50.0, 35.0, 0.01).unwrap().threshold;
    close(hi, cut, 1e-12);
    // Below threshold nothing grows.
    let n = grow(
        law,
        &Geometry::Constant(1.0),
        &load(10.0),
        1e-4,
        0.01,
        GrowthOptions::default(),
    );
    let below = [LoadCycle {
        max: 10.0,
        min: 0.0,
        count: 10.0,
    }];
    assert!(n.is_ok());
    let s = grow(
        law,
        &Geometry::Constant(1.0),
        &below,
        0.001,
        0.01,
        GrowthOptions::default(),
    )
    .unwrap();
    assert_eq!(s.end, End::NoGrowth);
    let q = life_constant_amplitude(law, &Geometry::Constant(1.0), 10.0, 0.0, 0.001, 0.01, 1e-6)
        .unwrap();
    assert_eq!(q.cycles, None);
}

#[test]
fn fracture_ends_growth_at_the_critical_length() {
    let law = GrowthLaw::Forman {
        c: 1e-10,
        n: 3.0,
        kc: 30.0,
        compression: Compression::Clip,
    };
    let g = Geometry::Constant(1.0);
    let critical = (30.0f64 / 100.0).powi(2) / PI;
    let q = life_constant_amplitude(law, &g, 100.0, 0.0, 0.001, 0.1, 1e-8).unwrap();
    assert!(q.critical);
    close(q.final_length, critical, 1e-9);
    let o = GrowthOptions {
        max_step_fraction: 0.002,
        ..Default::default()
    };
    let r = grow(law, &g, &load(1e12), 0.001, 0.1, o).unwrap();
    assert_eq!(r.end, End::Fracture);
    close(r.final_length, critical, 1e-6);
    close(r.cycles, q.cycles.unwrap(), 1e-3);
    // A user toughness stops a Paris integration the same way.
    let o = GrowthOptions {
        toughness: Some(30.0),
        ..Default::default()
    };
    let p = grow(paris(3.0), &g, &load(1e12), 0.001, 0.1, o).unwrap();
    assert_eq!(p.end, End::Fracture);
    close(p.final_length, critical, 1e-6);
}

#[test]
fn wheeler_retardation() {
    let g = Geometry::Constant(1.0);
    let w = Wheeler {
        exponent: 1.5,
        yield_strength: 400.0,
        zone_coefficient: 1.0 / (2.0 * PI),
    };
    let with = GrowthOptions {
        retardation: Some(w),
        ..Default::default()
    };
    let law = GrowthLaw::Paris {
        c: 1e-9,
        m: 3.0,
        compression: Compression::Clip,
    };
    // Constant amplitude is not retarded.
    let base = grow(law, &g, &load(1e9), 0.002, 0.004, GrowthOptions::default()).unwrap();
    let same = grow(law, &g, &load(1e9), 0.002, 0.004, with).unwrap();
    close(same.cycles, base.cycles, 1e-3);
    // An overload slows what follows it.
    let spectrum = [
        LoadCycle {
            max: 180.0,
            min: 0.0,
            count: 1.0,
        },
        LoadCycle {
            max: 100.0,
            min: 0.0,
            count: 2000.0,
        },
    ];
    let free = grow(law, &g, &spectrum, 0.002, 0.004, GrowthOptions::default()).unwrap();
    let slowed = grow(law, &g, &spectrum, 0.002, 0.004, with).unwrap();
    assert!(
        slowed.cycles > 1.2 * free.cycles,
        "{} {}",
        slowed.cycles,
        free.cycles
    );
    // Zero exponent switches it off.
    let off = GrowthOptions {
        retardation: Some(Wheeler { exponent: 0.0, ..w }),
        ..Default::default()
    };
    close(
        grow(law, &g, &spectrum, 0.002, 0.004, off).unwrap().cycles,
        free.cycles,
        1e-3,
    );
}

#[test]
fn inspection_interval_from_history() {
    let g = Geometry::Constant(1.0);
    let r = grow(
        paris(3.0),
        &g,
        &load(1e12),
        0.001,
        0.01,
        GrowthOptions::default(),
    )
    .unwrap();
    let i = inspection_interval(&r, 0.002, 0.008, 3.0).unwrap();
    let life = closed_form(1e-11, 3.0, 1.0, 100.0, 0.002, 0.008);
    close(i.crack_growth_life, life, 1e-3);
    close(i.interval, life / 3.0, 1e-3);
    assert!(inspection_interval(&r, 0.002, 0.02, 3.0).is_err());
}

#[test]
fn invalid_input_is_reported() {
    let g = Geometry::Constant(1.0);
    let e = grow(paris(3.0), &g, &[], 0.001, 0.01, GrowthOptions::default()).unwrap_err();
    assert!(e.to_string().contains("empty"));
    let e = grow(
        paris(-1.0),
        &g,
        &load(1.0),
        0.001,
        0.01,
        GrowthOptions::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("Paris m"));
    assert!(grow(
        paris(3.0),
        &g,
        &load(1.0),
        0.01,
        0.001,
        GrowthOptions::default()
    )
    .is_err());
}
