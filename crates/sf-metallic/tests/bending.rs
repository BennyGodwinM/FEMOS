mod common;
use common::{close, gauss};
use sf_metallic::bending::*;
use sf_metallic::material::*;
use std::f64::consts::PI;

#[test]
fn shape_factors_from_first_principles() {
    close(Section::rectangle(3.0, 7.0).unwrap().k, 1.5, 1e-14);
    close(Section::circle(10.0).unwrap().k, 16.0 / (3.0 * PI), 1e-14);
    close(Section::circle(10.0).unwrap().k, 1.698, 1e-3);
    // Thin tube tends to 4/pi.
    close(Section::tube(100.0, 99.99).unwrap().k, 4.0 / PI, 1e-3);
    // I section and tube against numerical integration of the widths.
    let width_i = |y: f64| if y > 40.0 { 60.0 } else { 4.0 };
    let width_t =
        |y: f64| 2.0 * ((2500.0 - y * y).max(0.0).sqrt() - (1600.0 - y * y).max(0.0).sqrt());
    let integ = |lo: f64, hi: f64, f: &dyn Fn(f64) -> f64| -> f64 {
        // Substitution y = hi - (hi-lo) u^2 removes the square-root end.
        gauss(60)
            .iter()
            .map(|&(u, w)| w * 2.0 * u * (hi - lo) * f(hi - (hi - lo) * u * u))
            .sum()
    };
    let s = Section::i_beam(60.0, 100.0, 10.0, 4.0).unwrap();
    for (p, got) in [(1, s.q), (2, s.i / 2.0)] {
        let f = |y: f64| width_i(y) * y.powi(p);
        close(got, integ(0.0, 40.0, &f) + integ(40.0, 50.0, &f), 1e-9);
    }
    let t = Section::tube(100.0, 80.0).unwrap();
    for (p, got) in [(1, t.q), (2, t.i / 2.0)] {
        let f = |y: f64| width_t(y) * y.powi(p);
        close(got, integ(0.0, 40.0, &f) + integ(40.0, 50.0, &f), 1e-6);
    }
    assert!(Section::tube(10.0, 10.0).is_err());
    assert!(Section::i_beam(10.0, 10.0, 6.0, 1.0).is_err());
}

#[test]
fn cozzone_limits() {
    let elastic = ElasticPlastic {
        e: 70_000.0,
        yield_stress: 300.0,
    };
    // Elastic: f0 = 0 and Fb = fm, so M = fm I / c.
    let s = Section::rectangle(2.0, 10.0).unwrap();
    let r = bending_strength(&elastic, &s, 0.002).unwrap();
    assert!(r.cozzone.f0.abs() < 1e-9);
    close(r.cozzone.fb, 140.0, 1e-12);
    close(r.moment, 140.0 * s.i / s.c, 1e-12);
    // Fully plastic: f0 = fy and M = fy * plastic modulus (2Q).
    for s in [
        s,
        Section::circle(8.0).unwrap(),
        Section::i_beam(60.0, 100.0, 10.0, 4.0).unwrap(),
    ] {
        let r = bending_strength(&elastic, &s, 1000.0 * 300.0 / 70_000.0).unwrap();
        close(r.cozzone.f0, 300.0, 1e-5);
        close(r.moment, 300.0 * 2.0 * s.q, 1e-5);
    }
    assert!(cozzone(&elastic, 0.9, 0.01).is_err());
}

/// `M = 2 integral(s(eps_m y/c) y w(y) dy)`.
fn fibre_moment(
    curve: &RambergOsgood,
    c: f64,
    eps: f64,
    pieces: &[(f64, f64)],
    w: &dyn Fn(f64) -> f64,
) -> f64 {
    pieces
        .iter()
        .map(|&(lo, hi)| {
            gauss(60)
                .iter()
                .map(|&(u, wt)| {
                    let y = hi - (hi - lo) * u * u;
                    2.0 * wt * 2.0 * u * (hi - lo) * curve.stress(eps * y / c).unwrap() * y * w(y)
                })
                .sum::<f64>()
        })
        .sum()
}

#[test]
fn cozzone_against_fibre_integration() {
    let curve =
        RambergOsgood::from_yield_and_ultimate(72_000.0, 450.0, 0.002, 520.0, 0.09).unwrap();
    let rect = Section::rectangle(1.0, 2.0).unwrap();
    let circle = Section::circle(2.0).unwrap();
    let tube = Section::tube(2.0, 1.8).unwrap();
    let ibeam = Section::i_beam(60.0, 100.0, 10.0, 4.0).unwrap();
    let w_rect = |_: f64| 1.0;
    let w_circle = |y: f64| 2.0 * (1.0 - y * y).max(0.0).sqrt();
    let w_tube = |y: f64| 2.0 * ((1.0 - y * y).max(0.0).sqrt() - (0.81 - y * y).max(0.0).sqrt());
    let w_i = |y: f64| if y > 40.0 { 60.0 } else { 4.0 };
    type Case<'a> = (
        &'a str,
        Section,
        Vec<(f64, f64)>,
        &'a dyn Fn(f64) -> f64,
        f64,
    );
    let cases: [Case; 4] = [
        ("rectangle", rect, vec![(0.0, 1.0)], &w_rect, 1e-5),
        ("solid circle", circle, vec![(0.0, 1.0)], &w_circle, 0.03),
        (
            "tube 2/1.8",
            tube,
            vec![(0.0, 0.9), (0.9, 1.0)],
            &w_tube,
            0.03,
        ),
        (
            "I section",
            ibeam,
            vec![(0.0, 40.0), (40.0, 50.0)],
            &w_i,
            0.04,
        ),
    ];
    for (name, s, pieces, w, tol) in cases {
        let mut worst: f64 = 0.0;
        for eps in [0.008, 0.02, 0.09] {
            let got = bending_strength(&curve, &s, eps).unwrap().moment;
            let want = fibre_moment(&curve, s.c, eps, &pieces, w);
            let d = got / want - 1.0;
            println!(
                "{name} eps {eps}: Cozzone/integration - 1 = {:+.4} %",
                100.0 * d
            );
            worst = worst.max(d.abs());
        }
        assert!(worst < tol, "{name}: {worst}");
    }
}
