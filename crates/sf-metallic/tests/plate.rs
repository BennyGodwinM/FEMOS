mod common;
use common::{close, minimum, Plate, CL, FREE, SS};
use sf_metallic::material::*;
use sf_metallic::plate::*;
use std::f64::consts::PI;

const E_SS: Edge = Edge::SimplySupported;
const E_C: Edge = Edge::Clamped;
const E_F: Edge = Edge::Free;

fn k(a: f64, edges: [Edge; 2], nu: f64) -> f64 {
    compression_coefficient(a, 1.0, edges, nu).unwrap().k
}

#[test]
fn compression_simply_supported_series_and_cusps() {
    for m in 1..=8 {
        let r = compression_coefficient(f64::from(m), 1.0, [E_SS; 2], 0.3).unwrap();
        close(r.k, 4.0, 1e-12);
        assert_eq!(r.half_waves, m);
    }
    // Cusps at a/b = sqrt(m (m+1)), k = (sqrt((m+1)/m) + sqrt(m/(m+1)))^2.
    for m in 1..=5 {
        let mf = f64::from(m);
        let r = (mf * (mf + 1.0)).sqrt();
        let cusp = ((r / mf) + (mf / r)).powi(2);
        close(k(r, [E_SS; 2], 0.3), cusp, 1e-12);
        assert!(k(r * 1.001, [E_SS; 2], 0.3) < cusp && k(r * 0.999, [E_SS; 2], 0.3) < cusp);
    }
    close(k(2f64.sqrt(), [E_SS; 2], 0.3), 4.5, 1e-12);
    for a in [0.6, 1.0, 1.7, 2.45] {
        close(
            k(a, [E_SS; 2], 0.3),
            Plate::isotropic(a, 1.0, [SS, SS], 0.3).k(),
            1e-6,
        );
    }
}

#[test]
fn compression_other_edges_match_ritz() {
    let cases = [
        ([E_SS, E_C], [SS, CL]),
        ([E_C, E_C], [CL, CL]),
        ([E_SS, E_F], [SS, FREE]),
        ([E_C, E_F], [CL, FREE]),
        ([E_F, E_F], [FREE, FREE]),
        ([E_F, E_C], [FREE, CL]),
    ];
    let mut worst: f64 = 0.0;
    for (edges, ritz) in cases {
        for a in [0.7, 1.0, 2.0, 3.0] {
            for nu in [0.0, 0.3] {
                let got = k(a, edges, nu);
                let want = Plate::isotropic(a, 1.0, ritz, nu).k();
                worst = worst.max((got / want - 1.0).abs());
                close(got, want, 2e-4);
            }
        }
    }
    println!("compression Levy vs Ritz, worst relative difference {worst:.2e}");
}

/// Long-plate values printed by Timoshenko and Gere.
#[test]
fn compression_long_plate_published_values() {
    for (edges, value) in [([E_C, E_C], 6.97), ([E_SS, E_C], 5.42), ([E_C, E_F], 1.277)] {
        let min = (1..=80)
            .map(|i| k(2.0 + f64::from(i) * 0.1, edges, 0.3))
            .fold(f64::INFINITY, f64::min);
        println!("{edges:?}: long-plate k = {min:.4} (published {value})");
        close(min, value, 4e-3);
    }
    // One free edge: k = 0.425 + (b/a)^2 approximately, for nu = 0.3.
    for a in [2.0, 5.0, 20.0] {
        let got = k(a, [E_SS, E_F], 0.3);
        println!(
            "SS-free a/b {a}: k = {got:.4}, formula {:.4}",
            0.425 + 1.0 / (a * a)
        );
        close(got, 0.425 + 1.0 / (a * a), 0.02);
    }
}

#[test]
fn shear_formulas_against_ritz() {
    for (coef, edge, tol) in [
        (ShearCoefficients::simply_supported(), SS, 0.045),
        (ShearCoefficients::clamped(), CL, 0.05),
    ] {
        for a in [1.0, 1.5, 2.0, 3.0] {
            let mut p = Plate::isotropic(a, 1.0, [edge, edge], 0.3);
            p.x_edges = [edge, edge];
            p.load = [0.0, 0.0, 1.0];
            p.terms = [(7.0 + 3.0 * a) as usize, 9];
            let want = p.k();
            let got = coef.k(a, 1.0).unwrap();
            println!(
                "shear edge {edge} a/b {a}: formula {got:.3}, Ritz {want:.3}, diff {:+.2} %",
                100.0 * (got / want - 1.0)
            );
            close(got, want, tol);
            close(coef.k(1.0, a).unwrap(), got, 1e-15);
        }
    }
}

#[test]
fn bending_constants_against_ritz() {
    for (value, edge, xe) in [
        (BENDING_K_SIMPLY_SUPPORTED, SS, SS),
        (BENDING_K_CLAMPED, CL, SS),
    ] {
        let at = |a: f64| {
            let mut p = Plate::isotropic(a, 1.0, [edge, edge], 0.3);
            p.x_edges = [xe, xe];
            p.load = [0.0, 1.0, 0.0];
            p.terms = [6, 10];
            p.k()
        };
        let min = minimum(0.35, 0.9, at);
        println!("bending edge {edge}: constant {value}, Ritz long-plate minimum {min:.3}");
        close(value, min, 0.005);
        // The constant is a lower bound at any length.
        for a in [0.4, 1.0, 1.5, 2.0] {
            assert!(value <= at(a) * 1.005, "a/b {a}: {}", at(a));
        }
    }
}

/// Ratios of applied to alone-critical load at combined buckling.
fn combined_ratios(a: f64, load: [f64; 3]) -> [f64; 3] {
    let mut p = Plate::isotropic(a, 1.0, [SS, SS], 0.3);
    p.terms = [(7.0 + 3.0 * a) as usize, 9];
    let alone: Vec<f64> = (0..3)
        .map(|i| {
            p.load = [0.0; 3];
            p.load[i] = 1.0;
            p.factor()
        })
        .collect();
    // Load each component as a fraction of its own critical value.
    p.load = [0, 1, 2].map(|i| load[i] * alone[i]);
    let f = p.factor();
    load.map(|r| r * f)
}

#[test]
fn interaction_forms_against_ritz() {
    let cases: [(&str, [f64; 3], PlateInteraction); 4] = [
        (
            "compression + shear",
            [1.0, 0.0, 1.0],
            PlateInteraction::default(),
        ),
        (
            "compression + bending",
            [1.0, 1.0, 0.0],
            PlateInteraction::default(),
        ),
        (
            "bending + shear",
            [0.0, 1.0, 1.0],
            PlateInteraction::bending_shear(),
        ),
        ("all three", [1.0, 1.0, 1.0], PlateInteraction::default()),
    ];
    for (name, mix, exps) in cases {
        for a in [1.0, 2.0] {
            for weight in [[0.4, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 0.4, 0.6]] {
                let load = [0, 1, 2].map(|i| mix[i] * weight[i]);
                let [rc, rb, rs] = combined_ratios(a, load);
                let formula = combined(rc, rb, rs, exps).unwrap();
                let sr = formula.strength_ratio.unwrap();
                // sr = 1 means the formula passes through the numerical point;
                // sr < 1 means it is conservative.
                println!("{name} a/b {a} R = ({rc:.3}, {rb:.3}, {rs:.3}): SR {sr:.4}");
                assert!((0.90..=1.05).contains(&sr), "{name}: {sr}");
            }
        }
    }
}

#[test]
fn interaction_strength_ratio_lands_on_curve() {
    let e = PlateInteraction::default();
    let r = combined(0.3, 0.4, 0.5, e).unwrap();
    let s = r.strength_ratio.unwrap();
    close(
        s * 0.3 + (s * 0.4_f64).powf(1.75) + (s * 0.5_f64).powi(2),
        1.0,
        1e-12,
    );
    close(r.margin.unwrap(), s - 1.0, 1e-15);
    close(
        combined(0.0, 0.0, 0.5, e).unwrap().strength_ratio.unwrap(),
        2.0,
        1e-12,
    );
    assert!(combined(0.0, 0.0, 0.0, e).unwrap().strength_ratio.is_none());
    assert!(combined(-0.1, 0.0, 0.0, e).is_err());
}

fn alum() -> RambergOsgood {
    RambergOsgood::new(72_000.0, 400.0, 15.0).unwrap()
}

/// The Stowell plate factors against buckling of the deformation-theory plate
/// (incompressible, `D11 = 1/4 + 3/4 Et/Es`, `D12 = 1/2`, `D22 = 1`,
/// `D66 = 1/4`), solved numerically.
#[test]
fn plasticity_plate_forms_against_orthotropic_solution() {
    let cases = [
        (
            PlasticityReduction::LongPlateSimplySupported,
            [SS, SS],
            1e-3,
            (0.5, 1.3),
        ),
        (
            PlasticityReduction::LongPlateClamped,
            [CL, CL],
            0.01,
            (0.35, 0.95),
        ),
        (
            PlasticityReduction::LongFlangeClamped,
            [CL, FREE],
            0.06,
            (0.8, 2.6),
        ),
    ];
    // The last entry is the range of one half-wave length holding the minimum.
    for (reduction, edges, tol, range) in cases {
        for ratio in [0.1, 0.3, 0.6, 1.0] {
            let solve = |c1: f64| {
                let at = |a: f64| {
                    let mut p = Plate::isotropic(a, 1.0, edges, 0.5);
                    p.d = [c1, 0.5, 1.0, 0.25];
                    p.terms = [6, 8];
                    p.k()
                };
                minimum(range.0, range.1, at)
            };
            let numeric = solve(0.25 + 0.75 * ratio) / solve(1.0);
            let root = (1.0 + 3.0 * ratio).sqrt();
            let formula = match reduction {
                PlasticityReduction::LongPlateSimplySupported => 0.500 + 0.250 * root,
                PlasticityReduction::LongPlateClamped => 0.352 + 0.324 * root,
                _ => 0.330 + 0.335 * root,
            };
            println!("{reduction:?} Et/Es {ratio}: formula {formula:.4}, numeric {numeric:.4}");
            close(formula, numeric, tol);
        }
    }
}

#[test]
fn plasticity_factors_and_plate_stress() {
    use PlasticityReduction as R;
    let all = [
        R::Elastic,
        R::TangentRatio,
        R::SecantRatio,
        R::SqrtTangentRatio,
        R::LongFlangeSimplySupported,
        R::LongFlangeClamped,
        R::LongPlateSimplySupported,
        R::LongPlateClamped,
        R::ShortPlateColumn,
        R::SquarePlateColumn,
        R::Shear,
        R::CylinderCompression,
    ];
    let mat = PlateMaterial {
        e: 72_000.0,
        nu: 0.33,
    };
    for red in all {
        let p = Plasticity::new(alum(), red);
        close(p.factor(0.0, 0.33).unwrap().eta, 1.0, 1e-9);
        // The solved stress satisfies s = eta(s) * elastic.
        let r = buckling_stress(4.0, 40.0, 1.6, mat, Some(&p), None).unwrap();
        close(
            r.stress,
            p.factor(r.stress, 0.33).unwrap().eta * r.elastic_stress,
            1e-9,
        );
        assert!(r.stress <= r.elastic_stress * (1.0 + 1e-9));
        let s = shear_buckling_stress(5.34, 40.0, 1.6, mat, Some(&p), None).unwrap();
        let eta = p.factor(3f64.sqrt() * s.stress, 0.33).unwrap().eta;
        close(s.stress, eta * s.elastic_stress, 1e-9);
    }
    // Hand value: 4 pi^2 72000 / (12 (1 - 0.33^2)) (1.6/80)^2.
    let r = buckling_stress(4.0, 80.0, 1.6, mat, None, None).unwrap();
    close(
        r.stress,
        4.0 * PI * PI * 72_000.0 / (12.0 * 0.8911) * 0.0004,
        1e-12,
    );
    close(r.stress, 106.3279, 1e-4);
    let c = buckling_stress(4.0, 20.0, 1.6, mat, None, Some(300.0)).unwrap();
    assert!(c.cutoff_applied && c.stress == 300.0);
}

#[test]
fn plate_invalid_input() {
    assert!(compression_coefficient(0.0, 1.0, [E_SS; 2], 0.3).is_err());
    assert!(compression_coefficient(1.0, 1.0, [E_SS; 2], 0.7).is_err());
    assert!(compression_coefficient(1000.0, 1.0, [E_SS; 2], 0.3).is_err());
    let mat = PlateMaterial {
        e: 72_000.0,
        nu: 0.3,
    };
    let e = buckling_stress(4.0, 10.0, 0.0, mat, None, None).unwrap_err();
    assert!(e.to_string().contains("thickness"));
}
