mod common;
use common::close;
use sf_metallic::column::*;
use sf_metallic::material::RambergOsgood;
use std::f64::consts::PI;

fn col(slenderness: f64) -> Column {
    Column {
        length: slenderness,
        radius_of_gyration: 1.0,
        fixity: 1.0,
    }
}

#[test]
fn johnson_meets_euler_in_value_and_slope() {
    let (e, f) = (72_000.0, 400.0);
    let t = johnson_euler(&col(50.0), e, f)
        .unwrap()
        .transition_slenderness;
    close(t, PI * (2.0 * e / f).sqrt(), 1e-14);
    let at = |l: f64| johnson_euler(&col(l), e, f).unwrap();
    let r = at(t);
    close(r.johnson_stress, r.euler_stress, 1e-12);
    close(r.stress, f / 2.0, 1e-12);
    let h = 1e-4;
    let left = (at(t - 1e-9).stress - at(t - h).stress) / (h - 1e-9);
    let right = (at(t + h).stress - at(t + 1e-9).stress) / (h - 1e-9);
    close(left, right, 1e-5);
    assert_eq!(at(t * 0.9).regime, ColumnRegime::Johnson);
    assert_eq!(at(t * 1.1).regime, ColumnRegime::Euler);
}

/// Hand value: E = 72000, Fco = 400, L = 600, c = 2, rho = 12.
/// L'/rho = 600/sqrt(2)/12 = 35.355, squared 1250;
/// F = 400 - 400^2 * 1250 / (4 pi^2 * 72000) = 400 - 70.362 = 329.638.
#[test]
fn johnson_hand_value() {
    let c = Column {
        length: 600.0,
        radius_of_gyration: 12.0,
        fixity: 2.0,
    };
    let r = johnson_euler(&c, 72_000.0, 400.0).unwrap();
    close(r.slenderness * r.slenderness, 1250.0, 1e-12);
    close(r.stress, 329.638, 1e-5);
}

#[test]
fn engesser_limits() {
    let m = RambergOsgood::new(72_000.0, 450.0, 15.0).unwrap();
    for l in [150.0, 300.0] {
        let r = engesser(&col(l), &m).unwrap();
        close(r.stress, r.euler_stress, 1e-3);
    }
    let mut last = f64::INFINITY;
    for l in [1.0, 5.0, 10.0, 20.0, 30.0, 40.0, 50.0, 80.0, 120.0] {
        let r = engesser(&col(l), &m).unwrap();
        // On the curve: the tangent-modulus equation holds.
        close(
            r.stress,
            PI * PI * m.tangent_modulus(r.stress).unwrap() / (l * l),
            1e-9,
        );
        assert!(r.stress < r.euler_stress * (1.0 + 1e-12) && r.stress < last);
        last = r.stress;
    }
    // Short columns follow the curve's knee instead of the Euler hyperbola.
    let short = engesser(&col(10.0), &m).unwrap();
    assert!(
        short.stress > 450.0 && short.stress < 650.0,
        "{}",
        short.stress
    );
    assert!(short.tangent_modulus < 0.1 * m.e);
    println!(
        "Engesser at 10: {:.1}, Et/E {:.3}; Euler {:.0}",
        short.stress,
        short.tangent_modulus / m.e,
        short.euler_stress
    );
}

fn section() -> OpenSection {
    OpenSection {
        area: 300.0,
        ix: 4.0e5,
        iy: 1.2e5,
        j: 250.0,
        cw: 4.0e7,
        x0: -18.0,
        y0: 0.0,
        length_x: 800.0,
        length_y: 800.0,
        length_torsion: 800.0,
    }
}

#[test]
fn flexural_torsional_buckling() {
    let (e, g) = (72_000.0, 27_000.0);
    // Singly symmetric closed form (x axis of symmetry couples x bending and twist).
    let r = flexural_torsional(&section(), e, g).unwrap();
    let h = 1.0 - 18.0 * 18.0 / r.r0_squared;
    let s = r.flexural_x + r.torsional;
    let ft = s / (2.0 * h) * (1.0 - (1.0 - 4.0 * r.flexural_x * r.torsional * h / (s * s)).sqrt());
    close(r.critical, ft.min(r.flexural_y), 1e-10);
    assert!(r.critical < r.flexural_x.min(r.torsional));
    // Doubly symmetric: the three modes are independent.
    let d = flexural_torsional(
        &OpenSection {
            x0: 0.0,
            ..section()
        },
        e,
        g,
    )
    .unwrap();
    close(
        d.critical,
        d.flexural_x.min(d.flexural_y).min(d.torsional),
        1e-10,
    );
    // Unsymmetric: lowest root of the cubic.
    let u = OpenSection {
        y0: 11.0,
        ..section()
    };
    let r = flexural_torsional(&u, e, g).unwrap();
    let cubic = |f: f64| {
        (f - r.flexural_x) * (f - r.flexural_y) * (f - r.torsional)
            - f * f * (f - r.flexural_y) * u.x0 * u.x0 / r.r0_squared
            - f * f * (f - r.flexural_x) * u.y0 * u.y0 / r.r0_squared
    };
    assert!(cubic(r.critical * (1.0 - 1e-8)) * cubic(r.critical * (1.0 + 1e-8)) < 0.0);
    for i in 1..1000 {
        assert!(cubic(r.critical * f64::from(i) / 1000.0) < 0.0);
    }
    // Torsional hand value.
    close(
        r.torsional,
        (g * 250.0 + PI * PI * e * 4.0e7 / 640_000.0) / (300.0 * r.r0_squared),
        1e-13,
    );
    assert!(flexural_torsional(
        &OpenSection {
            j: 0.0,
            ..section()
        },
        e,
        g
    )
    .is_err());
}

/// Central differences for `E I w'' + P w = -M0(x)`, `w(0) = w(L) = 0`;
/// returns the mid-span total moment `M0 + P w`.
fn fd_moment(ei: f64, l: f64, p: f64, m0: &dyn Fn(f64) -> f64, n: usize) -> f64 {
    let h = l / n as f64;
    let diag = -2.0 * ei / (h * h) + p;
    let off = ei / (h * h);
    let mut c = vec![0.0; n];
    let mut d = vec![0.0; n];
    for i in 1..n {
        let den = diag - off * c[i - 1];
        c[i] = off / den;
        d[i] = (-m0(h * i as f64) - off * d[i - 1]) / den;
    }
    let mut w = vec![0.0; n + 1];
    for i in (1..n).rev() {
        w[i] = d[i] - c[i] * w[i + 1];
    }
    m0(l / 2.0) + p * w[n / 2]
}

#[test]
fn beam_column_against_finite_differences() {
    let data = BeamColumnData {
        length: 1000.0,
        area: 400.0,
        i: 2.0e5,
        c: 20.0,
        e: 72_000.0,
    };
    let ei = data.e * data.i;
    let pe = PI * PI * ei / 1.0e6;
    let l = data.length;
    for frac in [0.0, 0.2, 0.5, 0.8] {
        let p = frac * pe;
        let uniform = |x: f64| 0.3 * x * (l - x) / 2.0;
        let central = |x: f64| 250.0 * x.min(l - x) / 2.0;
        let ends = |_: f64| 5.0e4;
        let ecc = |_: f64| p * 3.0;
        let cases: [(LateralLoad, &dyn Fn(f64) -> f64); 4] = [
            (LateralLoad::Uniform(0.3), &uniform),
            (LateralLoad::Central(250.0), &central),
            (LateralLoad::EndMoments(5.0e4), &ends),
            (LateralLoad::Eccentric(3.0), &ecc),
        ];
        for (load, m0) in cases {
            let r = beam_column(&data, p, load).unwrap();
            let fd = fd_moment(ei, l, p, m0, 4000);
            println!(
                "P/Pe {frac} {load:?}: exact vs FD {:.1e}, M0/(1-P/Pe) error {:+.2} %",
                (r.max_moment - fd).abs() / fd.abs().max(1.0),
                100.0 * (r.approximate_moment - r.max_moment) / r.max_moment.max(1.0)
            );
            assert!((r.max_moment - fd).abs() <= 1e-5 * fd.abs());
            close(
                r.max_stress,
                p / data.area + r.max_moment * data.c / data.i,
                1e-13,
            );
        }
    }
    assert!(beam_column(&data, pe, LateralLoad::Uniform(1.0)).is_err());
}

#[test]
fn column_invalid_input() {
    assert!(johnson_euler(&col(0.0), 7e4, 400.0).is_err());
    assert!(johnson_euler(&col(10.0), 7e4, -1.0).is_err());
    let c = Column {
        fixity: 0.0,
        ..col(10.0)
    };
    assert!(c.slenderness().is_err());
}
