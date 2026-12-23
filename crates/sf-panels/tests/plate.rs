use sf_panels::plate::*;
use sf_panels::ritz::*;
use sf_panels::PanelError;
use std::f64::consts::PI;

const D: f64 = 1000.0;
const NU: f64 = 0.3;

fn iso(a: f64, b: f64) -> Plate {
    Plate {
        a,
        b,
        stiffness: Stiffness::isotropic(D, NU),
    }
}

fn k_of(n: f64, b: f64) -> f64 {
    n * b * b / (PI * PI * D)
}

fn opts(tx: usize, ty: usize) -> RitzOptions {
    RitzOptions {
        terms_x: tx,
        terms_y: ty,
        convergence_points: 1,
    }
}

fn load(nx: f64, ny: f64, nxy: f64) -> PanelLoads {
    PanelLoads { nx, ny, nxy }
}

fn factor(p: &Plate, e: &Edges, l: PanelLoads, o: RitzOptions) -> f64 {
    buckling(p, e, &l, &o).unwrap().load_factor.unwrap()
}

#[test]
fn isotropic_compression_coefficient_is_four_at_integer_aspect() {
    for a in 1..=6 {
        let r = uniaxial_compression(&iso(a as f64 * 100.0, 100.0)).unwrap();
        assert!((r.coefficient - 4.0).abs() < 1e-12);
        assert_eq!(r.m, a);
        assert!((k_of(r.nx_cr, 100.0) - 4.0).abs() < 1e-12);
    }
    let long = long_plate_compression(&Stiffness::isotropic(D, NU), 100.0).unwrap();
    assert!((long.coefficient - 4.0).abs() < 1e-12);
    assert!((long.half_wavelength - 100.0).abs() < 1e-12);
}

#[test]
fn closed_form_compression_matches_brute_force_and_ritz() {
    let p = Plate {
        a: 730.0,
        b: 210.0,
        stiffness: Stiffness::orthotropic(9000.0, 800.0, 2500.0, 1100.0),
    };
    let r = uniaxial_compression(&p).unwrap();
    let d = p.stiffness;
    let brute = (1..200)
        .map(|m| {
            let x = m as f64 * p.b / p.a;
            PI * PI / (p.b * p.b) * (d.d11 * x * x + 2.0 * (d.d12 + 2.0 * d.d66) + d.d22 / (x * x))
        })
        .fold(f64::INFINITY, f64::min);
    assert!((r.nx_cr / brute - 1.0).abs() < 1e-12);
    let ritz = factor(&p, &Edges::default(), load(1.0, 0.0, 0.0), opts(10, 4));
    assert!((ritz / r.nx_cr - 1.0).abs() < 1e-9, "{ritz} {}", r.nx_cr);
    // The long-plate value is a lower bound, reached at integer half-waves.
    let long = long_plate_compression(&d, p.b).unwrap();
    assert!(long.nx_cr <= r.nx_cr);
    let fit = Plate {
        a: 3.0 * long.half_wavelength,
        ..p
    };
    assert!((uniaxial_compression(&fit).unwrap().nx_cr / long.nx_cr - 1.0).abs() < 1e-12);
}

#[test]
fn biaxial_closed_form_matches_ritz_and_reduces_to_uniaxial() {
    let p = Plate {
        a: 500.0,
        b: 250.0,
        stiffness: Stiffness::orthotropic(9000.0, 800.0, 2500.0, 1100.0),
    };
    let u = biaxial_compression(&p, 1.0, 0.0, 50).unwrap();
    let c = uniaxial_compression(&p).unwrap();
    assert!((u.load_factor.unwrap() / c.nx_cr - 1.0).abs() < 1e-12);
    for (nx, ny) in [(1.0, 0.5), (1.0, -0.4), (0.0, 1.0), (-0.2, 1.0)] {
        let b = biaxial_compression(&p, nx, ny, 50).unwrap();
        let r = factor(&p, &Edges::default(), load(nx, ny, 0.0), opts(12, 8));
        assert!((r / b.load_factor.unwrap() - 1.0).abs() < 1e-9);
    }
    // Equal biaxial compression of an isotropic square plate: k = 2.
    let sq = biaxial_compression(&iso(1.0, 1.0), 1.0, 1.0, 20).unwrap();
    assert!((k_of(sq.load_factor.unwrap(), 1.0) - 2.0).abs() < 1e-12);
    let none = biaxial_compression(&p, -1.0, -1.0, 10).unwrap();
    assert!(none.load_factor.is_none());
}

#[test]
fn ritz_shear_square_and_long_plate() {
    let e = Edges::default();
    let sq = buckling(&iso(1.0, 1.0), &e, &load(0.0, 0.0, 1.0), &opts(14, 14)).unwrap();
    let k_sq = k_of(sq.load_factor.unwrap(), 1.0);
    println!("square shear k = {k_sq:.5}");
    assert!((k_sq / 9.34 - 1.0).abs() < 0.01);
    // a/b = 10 approaches the infinite strip value 5.35.
    let k_long = k_of(
        factor(&iso(10.0, 1.0), &e, load(0.0, 0.0, 1.0), opts(40, 6)),
        1.0,
    );
    println!("a/b = 10 shear k = {k_long:.5}");
    assert!((k_long / 5.35 - 1.0).abs() < 0.01);
    // Sign of the shear does not matter without D16.
    let neg = factor(&iso(1.0, 1.0), &e, load(0.0, 0.0, -1.0), opts(14, 14));
    assert!((neg / sq.load_factor.unwrap() - 1.0).abs() < 1e-9);
}

#[test]
fn ritz_converges_from_above() {
    let r = buckling(
        &iso(1.0, 1.0),
        &Edges::default(),
        &load(0.0, 0.0, 1.0),
        &RitzOptions {
            terms_x: 12,
            terms_y: 12,
            convergence_points: 5,
        },
    )
    .unwrap();
    let v: Vec<f64> = r
        .convergence
        .iter()
        .map(|p| k_of(p.load_factor.unwrap(), 1.0))
        .collect();
    println!("shear convergence {v:?}");
    assert_eq!(v.len(), 5);
    assert!(v.windows(2).all(|w| w[1] <= w[0] + 1e-9));
    assert!(r.relative_change.unwrap() < 1e-3);
    assert_eq!(r.mode.len(), 144);
}

/// Exact Levy solution for both unloaded edges clamped (symmetric mode):
/// `alpha tanh(alpha b/2) + beta tan(beta b/2) = 0`, `b = 1`.
fn levy_clamped_k(half_wave: f64) -> f64 {
    let l = PI / half_wave;
    let f = |k: f64| {
        let q = l * k.sqrt() * PI;
        let al = (l * l + q).sqrt();
        let be = (q - l * l).sqrt();
        al * (al / 2.0).tanh() * (be / 2.0).cos() + be * (be / 2.0).sin()
    };
    first_root(f, (l / PI).powi(2) + 1e-6)
}

/// Exact Levy solution for a flange: `y = 0` simply supported, `y = 1` free.
fn levy_flange_k(half_wave: f64, nu: f64) -> f64 {
    let l = PI / half_wave;
    let f = |k: f64| {
        let q = l * k.sqrt() * PI;
        let al = (l * l + q).sqrt();
        let be = (q - l * l).sqrt();
        be * (al * al - nu * l * l).powi(2) * al.tanh() * be.cos()
            - al * (be * be + nu * l * l).powi(2) * be.sin()
    };
    first_root(f, (l / PI).powi(2) + 1e-6)
}

fn first_root(f: impl Fn(f64) -> f64, start: f64) -> f64 {
    let mut x0 = start;
    while f(x0).signum() == f(x0 + 1e-3).signum() {
        x0 += 1e-3;
        assert!(x0 < 100.0);
    }
    let mut x1 = x0 + 1e-3;
    for _ in 0..60 {
        let m = 0.5 * (x0 + x1);
        if f(m).signum() == f(x0).signum() {
            x0 = m;
        } else {
            x1 = m;
        }
    }
    x0
}

#[test]
fn clamped_long_plate_compression() {
    // Minimum of the exact solution over the half-wavelength.
    let exact = (500..900)
        .map(|i| levy_clamped_k(i as f64 * 1e-3))
        .fold(f64::INFINITY, f64::min);
    println!("Levy clamped unloaded edges k = {exact:.5}");
    assert!((exact / 6.97 - 1.0).abs() < 0.002);
    // Loaded edges simply supported, unloaded clamped, three half-waves.
    let unloaded = Edges {
        y0: Edge::Clamped,
        y1: Edge::Clamped,
        ..Edges::default()
    };
    let k = k_of(
        factor(
            &iso(1.98, 1.0),
            &unloaded,
            load(1.0, 0.0, 0.0),
            opts(10, 12),
        ),
        1.0,
    );
    println!("Ritz SS-C-SS-C a/b = 1.98 k = {k:.5}");
    assert!((k / 6.97 - 1.0).abs() < 0.01);
    assert!((k / levy_clamped_k(0.66) - 1.0).abs() < 1e-4);
    // All four edges clamped, long plate: above the infinite value, close to it.
    let all = k_of(
        factor(
            &iso(8.0, 1.0),
            &Edges::all(Edge::Clamped),
            load(1.0, 0.0, 0.0),
            opts(24, 8),
        ),
        1.0,
    );
    println!("all clamped a/b = 8 k = {all:.5}");
    assert!(all > 6.97 && all / 6.97 < 1.03);
    // Square, all clamped: published value 10.07.
    let sq = k_of(
        factor(
            &iso(1.0, 1.0),
            &Edges::all(Edge::Clamped),
            load(1.0, 0.0, 0.0),
            opts(10, 10),
        ),
        1.0,
    );
    println!("all clamped square k = {sq:.5}");
    assert!((sq / 10.07 - 1.0).abs() < 0.005);
}

#[test]
fn one_free_edge_matches_exact_levy_solution() {
    let e = Edges {
        y1: Edge::Free,
        ..Edges::default()
    };
    for a in [1.0, 3.0] {
        let exact = levy_flange_k(a, NU);
        let k = k_of(
            factor(&iso(a, 1.0), &e, load(1.0, 0.0, 0.0), opts(6, 10)),
            1.0,
        );
        println!("flange a/b = {a}: Ritz {k:.6}, Levy {exact:.6}");
        assert!((k / exact - 1.0).abs() < 1e-4);
    }
}

#[test]
fn combined_loads_recover_pure_cases_and_scale() {
    let p = Plate {
        a: 400.0,
        b: 200.0,
        stiffness: Stiffness::orthotropic(9000.0, 800.0, 2500.0, 1100.0),
    };
    let e = Edges::default();
    let o = opts(10, 8);
    let nx = factor(&p, &e, load(1.0, 0.0, 0.0), o);
    assert!((nx / uniaxial_compression(&p).unwrap().nx_cr - 1.0).abs() < 1e-9);
    let ny = factor(&p, &e, load(0.0, 1.0, 0.0), o);
    let ny_c = biaxial_compression(&p, 0.0, 1.0, 40).unwrap();
    assert!((ny / ny_c.load_factor.unwrap() - 1.0).abs() < 1e-9);
    let tau = factor(&p, &e, load(0.0, 0.0, 1.0), o);
    // Linear scaling of the factor with the load level.
    let c = factor(&p, &e, load(30.0, 10.0, 20.0), o);
    let c3 = factor(&p, &e, load(90.0, 30.0, 60.0), o);
    assert!((c3 * 3.0 / c - 1.0).abs() < 1e-9);
    // Interaction: the combined case is weaker than either alone.
    let both = factor(&p, &e, load(nx, 0.0, tau), o);
    assert!(both < 1.0 && both > 0.4, "{both}");
    // Tension on its own cannot buckle the plate.
    let t = buckling(&p, &e, &load(-1.0, -1.0, 0.0), &o).unwrap();
    assert!(t.load_factor.is_none() && t.critical.is_none());
}

#[test]
fn bending_twisting_coupling_lowers_compression_and_splits_shear_sign() {
    let mut s = Stiffness::orthotropic(1000.0, 500.0, 1000.0, 550.0);
    let base = Plate {
        a: 1.0,
        b: 1.0,
        stiffness: s,
    };
    s.d16 = 250.0;
    s.d26 = 250.0;
    let coupled = Plate {
        stiffness: s,
        ..base
    };
    let e = Edges::default();
    let o = opts(10, 10);
    let c0 = factor(&base, &e, load(1.0, 0.0, 0.0), o);
    let c1 = factor(&coupled, &e, load(1.0, 0.0, 0.0), o);
    assert!(c1 < c0);
    let plus = factor(&coupled, &e, load(0.0, 0.0, 1.0), o);
    let minus = factor(&coupled, &e, load(0.0, 0.0, -1.0), o);
    assert!((plus / minus - 1.0).abs() > 0.1);
    // Mirroring y flips D16, D26 and Nxy together.
    s.d16 = -250.0;
    s.d26 = -250.0;
    let mirrored = Plate {
        stiffness: s,
        ..base
    };
    let m = factor(&mirrored, &e, load(0.0, 0.0, -1.0), o);
    assert!((m / plus - 1.0).abs() < 1e-9);
    // Equal biaxial compression is also weakened by the coupling.
    let eq = factor(&coupled, &e, load(1.0, 1.0, 0.0), o);
    assert!(eq < factor(&base, &e, load(1.0, 1.0, 0.0), o));
    let a = anisotropy(&coupled.stiffness, DEFAULT_ANISOTROPY_THRESHOLD).unwrap();
    assert!(a.significant && (a.gamma - 0.25).abs() < 1e-12 && (a.delta - 0.25).abs() < 1e-12);
    let a0 = anisotropy(&base.stiffness, DEFAULT_ANISOTROPY_THRESHOLD).unwrap();
    assert!(!a0.significant && a0.gamma == 0.0);
    assert!(uniaxial_compression(&coupled).is_err());
}

/// Galerkin check of the D16/D26 terms that does not use the crate's assembly:
/// minimise the Rayleigh quotient of a two-term sine field integrated by the
/// midpoint rule.
#[test]
fn coupling_terms_match_direct_energy_integration() {
    let s = Stiffness {
        d11: 1000.0,
        d12: 300.0,
        d22: 700.0,
        d66: 350.0,
        d16: 180.0,
        d26: 90.0,
    };
    // w = c1 sin(pi x) sin(pi y) + c2 sin(2 pi x) sin(2 pi y).
    let n = 200;
    let mut k = [[0.0; 2]; 2];
    let mut g = [[0.0; 2]; 2];
    for i in 0..n {
        for j in 0..n {
            let (x, y) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
            let f = |m: f64| {
                let p = m * PI;
                let (sx, cx) = (p * x).sin_cos();
                let (sy, cy) = (p * y).sin_cos();
                [
                    -p * p * sx * sy,
                    -p * p * sx * sy,
                    p * p * cx * cy,
                    p * cx * sy,
                    p * sx * cy,
                ]
            };
            let v = [f(1.0), f(2.0)];
            for r in 0..2 {
                for c in 0..2 {
                    let (a, b) = (v[r], v[c]);
                    let e = s.d11 * a[0] * b[0]
                        + s.d22 * a[1] * b[1]
                        + s.d12 * (a[0] * b[1] + a[1] * b[0])
                        + 4.0 * s.d66 * a[2] * b[2]
                        + 2.0 * s.d16 * (a[0] * b[2] + a[2] * b[0])
                        + 2.0 * s.d26 * (a[1] * b[2] + a[2] * b[1]);
                    k[r][c] += e / (n * n) as f64;
                    // Nx = 1, Ny = 0.5, Nxy = 2.
                    let w = a[3] * b[3] + 0.5 * a[4] * b[4] - 2.0 * (a[3] * b[4] + a[4] * b[3]);
                    g[r][c] += w / (n * n) as f64;
                }
            }
        }
    }
    // det(K - l G) = 0
    let qa = g[0][0] * g[1][1] - g[0][1] * g[0][1];
    let qb = -(k[0][0] * g[1][1] + k[1][1] * g[0][0] - 2.0 * k[0][1] * g[0][1]);
    let qc = k[0][0] * k[1][1] - k[0][1] * k[0][1];
    let disc = (qb * qb - 4.0 * qa * qc).sqrt();
    let l = [(-qb + disc) / (2.0 * qa), (-qb - disc) / (2.0 * qa)]
        .into_iter()
        .filter(|l| *l > 0.0)
        .fold(f64::INFINITY, f64::min);
    // The two sine functions above span the diagonal terms of a 2 x 2 Ritz
    // space, so the full 2 x 2 solution is not above this value.
    let p = Plate {
        a: 1.0,
        b: 1.0,
        stiffness: s,
    };
    let r = factor(&p, &Edges::default(), load(1.0, 0.5, 2.0), opts(2, 2));
    // The midpoint rule carries an O(h^2) error in the coupling terms.
    assert!(r <= l * (1.0 + 1e-4), "{r} {l}");
    // Its converged value is below the two-term estimate and above half of it.
    let full = factor(&p, &Edges::default(), load(1.0, 0.5, 2.0), opts(12, 12));
    assert!(full < r && full > 0.5 * l);
}

#[test]
fn transverse_shear_correction_vanishes_for_rigid_shear() {
    let c = transverse_shear_correction(100.0, 400.0).unwrap();
    assert!((c.n_corrected - 80.0).abs() < 1e-12 && (c.knockdown - 0.8).abs() < 1e-12);
    assert!((transverse_shear_correction(100.0, 1e15).unwrap().knockdown - 1.0).abs() < 1e-12);
    assert_eq!(
        transverse_shear_correction(100.0, f64::INFINITY)
            .unwrap()
            .n_corrected,
        100.0
    );
}

#[test]
fn invalid_input_is_reported() {
    let mut p = iso(1.0, 1.0);
    p.b = 0.0;
    assert!(matches!(
        uniaxial_compression(&p),
        Err(PanelError::Input { .. })
    ));
    let mut s = Stiffness::isotropic(D, NU);
    s.d16 = 900.0;
    assert!(s.validate().is_err());
    assert!(buckling(
        &iso(1.0, 1.0),
        &Edges::default(),
        &load(f64::NAN, 0.0, 0.0),
        &RitzOptions::default()
    )
    .is_err());
    assert!(buckling(
        &iso(1.0, 1.0),
        &Edges::default(),
        &load(1.0, 0.0, 0.0),
        &opts(0, 3)
    )
    .is_err());
    // All edges free: rigid body motion.
    let e = Edges::all(Edge::Free);
    assert!(buckling(&iso(1.0, 1.0), &e, &load(1.0, 0.0, 0.0), &opts(4, 4)).is_err());
    assert!(biaxial_compression(&iso(100.0, 1.0), 1.0, 0.0, 5).is_err());
    let msg = uniaxial_compression(&p).unwrap_err().to_string();
    assert!(msg.contains("plate width"), "{msg}");
}
