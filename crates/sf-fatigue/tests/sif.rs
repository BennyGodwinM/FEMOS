use sf_fatigue::sif::*;
use sf_fatigue::surface_crack::*;
use std::f64::consts::PI;

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs(), "{a} != {b}");
}

const CENTRE: [CentreWidth; 5] = [
    CentreWidth::Secant,
    CentreWidth::Tada,
    CentreWidth::Isida,
    CentreWidth::Koiter,
    CentreWidth::IrwinTangent,
];

#[test]
fn centre_crack_in_infinite_plate() {
    let k = stress_intensity(&Geometry::Constant(1.0), 0.01, 100.0).unwrap();
    close(k.k, 100.0 * (PI * 0.01).sqrt(), 1e-14);
}

#[test]
fn centre_width_factors_tend_to_one_and_agree() {
    for f in CENTRE {
        close(centre_factor(1e-9, 1.0, f).unwrap(), 1.0, 1e-7);
    }
    // 2a/W up to 0.5: secant, Tada, Isida and Koiter within 1.5 %.
    for i in 1..=50 {
        let a = 0.005 * f64::from(i);
        let tada = centre_factor(a, 1.0, CentreWidth::Tada).unwrap();
        for f in [CentreWidth::Secant, CentreWidth::Isida, CentreWidth::Koiter] {
            close(centre_factor(a, 1.0, f).unwrap(), tada, 0.015);
        }
        // Irwin's tangent formula is cruder.
        close(
            centre_factor(a, 1.0, CentreWidth::IrwinTangent).unwrap(),
            tada,
            0.06,
        );
    }
    close(
        centre_factor(0.25, 1.0, CentreWidth::Secant).unwrap(),
        2f64.powf(0.25),
        1e-14,
    );
    assert!(centre_factor(0.5, 1.0, CentreWidth::Secant).is_err());
}

#[test]
fn edge_crack_factors() {
    close(
        single_edge_factor(0.0, 1.0, SingleEdge::Polynomial).unwrap(),
        1.122,
        1e-12,
    );
    // At l = 0.5:
    //   1.122 - 0.231*0.5 + 10.550*0.25 - 21.710*0.125 + 30.382*0.0625
    //   = 1.122 - 0.1155 + 2.6375 - 2.71375 + 1.898875 = 2.829125
    close(
        single_edge_factor(0.5, 1.0, SingleEdge::Polynomial).unwrap(),
        2.829125,
        1e-12,
    );
    close(
        single_edge_factor(0.0, 1.0, SingleEdge::Tada).unwrap(),
        1.122,
        1e-12,
    );
    for i in 0..=60 {
        let a = 0.01 * f64::from(i);
        let p = single_edge_factor(a, 1.0, SingleEdge::Polynomial).unwrap();
        let t = single_edge_factor(a, 1.0, SingleEdge::Tada).unwrap();
        close(p, t, 0.015);
    }
    for f in [DoubleEdge::Polynomial, DoubleEdge::Tangent] {
        close(double_edge_factor(0.0, 1.0, f).unwrap(), 1.122, 1e-12);
    }
    for i in 0..=49 {
        let a = 0.01 * f64::from(i);
        let p = double_edge_factor(a, 1.0, DoubleEdge::Polynomial).unwrap();
        let t = double_edge_factor(a, 1.0, DoubleEdge::Tangent).unwrap();
        close(p, t, 0.02);
    }
}

#[test]
fn cracked_hole_limits() {
    // Short crack: an edge crack in a stress of 3 S. Long crack: a centre
    // crack of total length l + 2r (one) or 2(l + r) (two).
    close(
        hole_factor(0.0, 1.0, HoleCracks::One).unwrap(),
        3.0 * 1.122,
        0.01,
    );
    close(
        hole_factor(0.0, 1.0, HoleCracks::Two).unwrap(),
        3.0 * 1.122,
        0.02,
    );
    close(
        hole_factor(1e4, 1.0, HoleCracks::One).unwrap(),
        0.5f64.sqrt(),
        0.05,
    );
    close(hole_factor(1e4, 1.0, HoleCracks::Two).unwrap(), 1.0, 0.06);
    for i in 0..100 {
        let l = 0.05 * f64::from(i);
        assert!(
            hole_factor(l, 1.0, HoleCracks::Two).unwrap()
                > hole_factor(l, 1.0, HoleCracks::One).unwrap()
        );
    }
}

#[test]
fn table_and_compounding() {
    let t = Geometry::Table(vec![[1.0, 1.0], [2.0, 2.0]]);
    assert_eq!(t.beta(1.5).unwrap(), 1.5);
    assert!(t.beta(2.5).is_err());
    let c = Geometry::Compound(vec![t, Geometry::Constant(1.1)]);
    close(c.beta(2.0).unwrap(), 2.2, 1e-14);
}

fn plate(a: f64, c: f64, t: f64, b: f64) -> PartCrack {
    PartCrack {
        a,
        c,
        thickness: t,
        b,
        tension: 1.0,
        bending: 0.0,
    }
}

/// TM-85793 eq. 45: a corner crack with a/c = 1 and a/t -> 1 gives
/// K = 1.11 S sqrt(pi c) fw at phi = 0.
#[test]
fn newman_raju_corner_crack_matches_reports_check_case() {
    let p = plate(1.0, 1.0, 1.0 + 1e-9, 1000.0);
    let r = corner_crack(p, 0.0).unwrap();
    close(r.k / (PI.sqrt() * r.f_w), 1.11, 0.005);
}

/// A long shallow surface crack approaches the single edge crack in a strip.
#[test]
fn newman_raju_surface_crack_approaches_edge_crack() {
    for at in [0.01, 0.25, 0.5] {
        let r = surface_crack(plate(at, 1e4, 1.0, 1e9), 90.0).unwrap();
        let k_edge = single_edge_factor(at, 1.0, SingleEdge::Tada).unwrap() * (PI * at).sqrt();
        // The report states 5 % for its equations.
        close(r.k, k_edge, 0.05);
    }
}

#[test]
fn newman_raju_hand_value_and_continuity() {
    // a/c = 1, a/t -> 0, phi = 90: M1 = 1.04, Q = 2.464, g = f_phi = 1.
    let r = surface_crack(plate(1e-6, 1e-6, 1.0, 1.0), 90.0).unwrap();
    close(r.f, 1.04, 1e-6);
    close(r.q, 2.464, 1e-12);
    // The a/c <= 1 and a/c > 1 branches meet at a/c = 1 (to a few percent).
    for phi in [0.0, 45.0, 90.0] {
        let mut p = plate(0.5, 0.5, 1.0, 10.0);
        p.bending = 1.0;
        let mut q = p;
        q.a = 0.5 * (1.0 + 1e-9);
        for f in [surface_crack, corner_crack] {
            close(f(q, phi).unwrap().k, f(p, phi).unwrap().k, 0.03);
        }
    }
    assert!(surface_crack(plate(1.0, 1.0, 1.0, 10.0), 90.0).is_err());
    assert!(corner_crack(plate(0.1, 1.0, 1.0, 10.0), 45.0).is_err());
    assert!(corner_crack(plate(0.5, 0.5, 1.0, 10.0), 120.0).is_err());
}
