mod common;
use common::close;
use sf_metallic::material::*;

fn curves() -> [RambergOsgood; 3] {
    [
        RambergOsgood::new(72_000.0, 450.0, 12.0).unwrap(),
        RambergOsgood::new(200_000.0, 1000.0, 40.0).unwrap(),
        RambergOsgood::new(70_000.0, 200.0, 1.0).unwrap(),
    ]
}

#[test]
fn round_trip() {
    let mut worst: f64 = 0.0;
    for c in curves() {
        for i in -30..=30 {
            let s = c.yield_stress * f64::from(i) / 22.0;
            let back = c.stress(c.strain(s).unwrap()).unwrap();
            worst = worst.max((back - s).abs() / c.yield_stress);
        }
    }
    println!("round-trip worst error / yield = {worst:.2e}");
    assert!(worst < 1e-12);
}

#[test]
fn tangent_and_secant_moduli_match_numerical_derivative() {
    let mut worst: f64 = 0.0;
    for c in curves() {
        for f in [0.1, 0.5, 0.9, 1.0, 1.2] {
            let s = f * c.yield_stress;
            let h = 1e-5 * s;
            let num = 2.0 * h / (c.strain(s + h).unwrap() - c.strain(s - h).unwrap());
            let et = c.tangent_modulus(s).unwrap();
            worst = worst.max((et / num - 1.0).abs());
            close(
                c.secant_modulus(s).unwrap(),
                s / c.strain(s).unwrap(),
                1e-14,
            );
        }
    }
    println!("tangent modulus vs central difference: {worst:.2e}");
    assert!(worst < 1e-6);
}

#[test]
fn offset_yield_and_ultimate_points() {
    for c in curves() {
        let p = c.point(c.yield_stress).unwrap();
        close(p.plastic_strain, c.offset, 1e-14);
        close(p.strain - c.yield_stress / c.e, 0.002, 1e-12);
    }
    let c = RambergOsgood::from_yield_and_ultimate(72_000.0, 450.0, 0.002, 520.0, 0.09).unwrap();
    close(c.strain(520.0).unwrap(), 0.09, 1e-12);
    close(c.strain(450.0).unwrap(), 450.0 / 72_000.0 + 0.002, 1e-14);
}

#[test]
fn poisson_transition_limits() {
    let c = curves()[0];
    close(c.poisson_ratio(0.0, 0.33, 0.5).unwrap(), 0.33, 1e-12);
    let far = c.poisson_ratio(700.0, 0.33, 0.5).unwrap();
    assert!(far > 0.49 && far < 0.5);
    let s = 450.0;
    let want = 0.5 - 0.17 * c.secant_modulus(s).unwrap() / c.e;
    close(c.poisson_ratio(s, 0.33, 0.5).unwrap(), want, 1e-14);
}

#[test]
fn stress_moment_matches_quadrature() {
    for c in curves() {
        for eps in [0.001, 0.008, 0.05] {
            let rule = common::gauss(20);
            let h = eps / 200.0;
            let num: f64 = (0..200)
                .flat_map(|i| {
                    rule.iter()
                        .map(move |&(x, w)| ((f64::from(i) + x) * h, w * h))
                })
                .map(|(e, w)| w * c.stress(e).unwrap() * e)
                .sum();
            close(c.stress_moment(eps).unwrap(), num, 1e-9);
        }
    }
}

#[test]
fn invalid_material_input() {
    assert!(RambergOsgood::new(-1.0, 400.0, 10.0).is_err());
    assert!(RambergOsgood::new(7e4, 400.0, 0.5).is_err());
    assert!(RambergOsgood::from_yield_and_ultimate(7e4, 400.0, 0.002, 300.0, 0.1).is_err());
    assert!(RambergOsgood::from_yield_and_ultimate(7e4, 400.0, 0.002, 500.0, 0.008).is_err());
    assert!(curves()[0].stress(f64::NAN).is_err());
}
