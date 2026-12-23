mod common;
use common::{close, Plate, SS};
use sf_metallic::material::*;
use sf_metallic::shell::*;
use std::f64::consts::PI;

#[test]
fn classical_cylinder_coefficient() {
    let r = cylinder_axial(72_000.0, 0.3, 500.0, 1.0, Knockdown::Factor(1.0), None).unwrap();
    close(r.coefficient, 0.605, 1e-3);
    close(r.stress, 0.605_227 * 72_000.0 * 1.0 / 500.0, 1e-5);
}

#[test]
fn knockdown_and_plasticity() {
    // R/t = 256: phi = 1, gamma = 1 - 0.901 (1 - 1/e).
    let g = Knockdown::Sp8007Axial.value(256.0).unwrap();
    close(g, 1.0 - 0.901 * (1.0 - (-1.0f64).exp()), 1e-14);
    close(
        Knockdown::Sp8007Bending.value(256.0).unwrap(),
        0.537_920,
        1e-5,
    );
    assert!(Knockdown::Sp8007Axial.value(2000.0).is_err());
    assert!(Knockdown::Factor(1.2).value(100.0).is_err());
    let m = RambergOsgood::new(72_000.0, 400.0, 15.0).unwrap();
    let p = Plasticity::new(m, PlasticityReduction::CylinderCompression);
    let r = cylinder_axial(72_000.0, 0.33, 50.0, 1.0, Knockdown::Factor(1.0), Some(&p)).unwrap();
    assert!(r.stress < r.classical_stress);
    close(
        r.stress,
        p.factor(r.stress, 0.33).unwrap().eta * r.classical_stress,
        1e-9,
    );
}

fn panel(radius: f64) -> CurvedPanel {
    CurvedPanel {
        a: 300.0,
        b: 150.0,
        radius,
        thickness: 1.0,
        e: 72_000.0,
        nu: 0.3,
    }
}

fn unit(p: &CurvedPanel) -> f64 {
    PI * PI * p.e / (12.0 * (1.0 - p.nu * p.nu)) * (p.thickness / p.b).powi(2)
}

#[test]
fn curved_compression_limits() {
    let g = CurvedCompression::DonnellLinear(Knockdown::Factor(1.0));
    let flat = curved_compression(&panel(1e12), g).unwrap();
    close(flat.stress, 4.0 * unit(&panel(1.0)), 1e-6);
    // Large curvature tends to the classical cylinder value.
    let p = CurvedPanel {
        a: 600.0,
        b: 400.0,
        ..panel(200.0)
    };
    let r = curved_compression(&p, g).unwrap();
    assert!(r.batdorf_z > 500.0);
    let classical = p.e * p.thickness / (p.radius * (3.0f64 * 0.91).sqrt());
    close(r.curved_stress, classical, 0.01);
    let f = curved_compression(
        &p,
        CurvedCompression::FlatOrCylinder(Knockdown::Factor(0.5)),
    )
    .unwrap();
    close(f.stress, 0.5 * classical, 1e-12);
}

#[test]
fn curved_shear_flat_limit_and_curvature() {
    let one = Knockdown::Factor(1.0);
    let flat = curved_shear(&panel(1e12), one, 10).unwrap();
    let mut ritz = Plate::isotropic(300.0, 150.0, [SS, SS], 0.3);
    ritz.load = [0.0, 0.0, 1.0];
    ritz.terms = [13, 9];
    let want = ritz.k();
    let got = flat.stress / unit(&panel(1.0));
    println!("flat shear k: Galerkin {got:.4}, Ritz {want:.4}");
    close(got, want, 2e-3);
    let mut last = flat.stress;
    for radius in [3000.0, 1000.0, 500.0] {
        let r = curved_shear(&panel(radius), one, 10).unwrap();
        let fine = curved_shear(&panel(radius), one, 14).unwrap();
        println!(
            "Z {:.0}: tau/flat {:.3}, 10 vs 14 terms {:.2e}",
            r.batdorf_z,
            r.stress / r.flat_stress,
            r.stress / fine.stress - 1.0
        );
        close(r.stress, fine.stress, 0.01);
        assert!(r.stress > last);
        last = r.stress;
    }
    assert!(curved_shear(&panel(500.0), one, 1).is_err());
}
