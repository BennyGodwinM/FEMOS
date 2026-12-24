//! Formula audit, rows M1 to M20 of the audit list (`docs/guide/theory/audit.md`).
//! Each test is named after its row and states how the value was obtained and
//! the tolerance. M5 (Koiter) has no test: no source for it was read and it was
//! not derived. M13 (fitting factor 1.15) is not a number in the code (the
//! factor defaults to 1.0); M11 is the project's own choice.

mod common;
use common::{close, gauss, jacobi, minimum, Plate, CL};
use sf_metallic::bending::{bending_strength, Section};
use sf_metallic::column::*;
use sf_metallic::crippling::*;
use sf_metallic::material::*;
use sf_metallic::plate::*;
use sf_metallic::shell::*;
use sf_metallic::strength::*;
use std::f64::consts::PI;

/// M1. Batdorf, NACA TR 874, figure 3: `Z = L^2 sqrt(1-mu^2)/(r t)` and for
/// large `Z` the axial coefficient `k = s t L^2/(pi^2 D) = 4 sqrt(3) Z/pi^2`.
/// The limit is evaluated through the code's own `Z` against the Donnell mode
/// minimisation; it holds only with the `sqrt(1-nu^2)`. Tolerance 0.5 %.
#[test]
fn m1_batdorf_z() {
    let (b, r, t, e, nu) = (1000.0, 500.0, 1.0, 70_000.0, 0.3);
    let p = CurvedPanel {
        a: b,
        b,
        radius: r,
        thickness: t,
        e,
        nu,
    };
    let got =
        curved_compression(&p, CurvedCompression::DonnellLinear(Knockdown::Factor(1.0))).unwrap();
    close(got.batdorf_z, b * b * 0.91f64.sqrt() / (r * t), 1e-12);
    let d = e * t * t * t / (12.0 * (1.0 - nu * nu));
    let k = got.curved_stress * t * b * b / (PI * PI * d);
    close(k, 4.0 * 3f64.sqrt() * got.batdorf_z / (PI * PI), 5e-3);
}

/// M2. NACA TN 3784 eqs 68-71: an extruded cruciform (four flanges `b x t`)
/// fails at `0.81 (scr/scy)^0.20 scy` with `scr = 0.388 E (t/b)^2`, which the
/// report rewrites as `0.670 [(g t^2/A)(E/scy)^(1/2)]^0.40` with `g = 4`.
/// Tolerance 0.2 % (the report's rounding of 0.670).
#[test]
fn m2_gerard_straight_edges() {
    let (e, fcy, t) = (72_000.0, 450.0, 2.0);
    for b in [20.0, 30.0, 45.0] {
        let section = GerardSection {
            g: 4.0,
            thickness: t,
            area: 4.0 * b * t,
        };
        let got = gerard(&section, GerardCoefficients::straight_edges(), e, fcy, 10.0).unwrap();
        let scr: f64 = 0.388 * e * (t / b) * (t / b);
        close(got.ratio, 0.81 * (scr / fcy).powf(0.20), 2e-3);
    }
}

/// M3. A long flange (one edge simply supported, one free) buckles at
/// `k -> 6(1-nu)/pi^2`, so the von Karman constant `sqrt(k pi^2/(12(1-nu^2)))`
/// tends to `1/sqrt(2(1+nu)) = 0.620` at `nu = 0.3`. Checked with the plate
/// solution at `a/b = 50`; tolerance 0.2 %.
#[test]
fn m3_one_edge_free_width_constant() {
    let nu = 0.3;
    let edges = [Edge::SimplySupported, Edge::Free];
    let k = compression_coefficient(50.0, 1.0, edges, nu).unwrap().k;
    let c = (k * PI * PI / (12.0 * (1.0 - nu * nu))).sqrt();
    close(c, 1.0 / (2.0 * (1.0 + nu)).sqrt(), 2e-3);
    close(c, 0.62, 2e-3);
}

/// M4. Secondary source (MDPI Metals 13, 1336, eq 5):
/// `rho = (1 - 0.22/l)/l` for `l = sqrt(f/fcr) > 0.673`. Checks the constant
/// 0.22 well inside that range only. Tolerance 1e-12.
#[test]
fn m4_winter_constant() {
    for l in [1.5, 2.0, 3.0] {
        let got = effective_width(
            EffectiveWidth::Winter { a: 0.22 },
            100.0,
            1.0,
            70_000.0,
            l * l,
            1.0,
        )
        .unwrap();
        close(got.ratio, (1.0 - 0.22 / l) / l, 1e-12);
    }
}

/// M4. The same source gives the full width only for `l <= 0.673`, the root of
/// `(1 - 0.22/l)/l = 1`. The curve must join the full width there without a
/// step, and be below it between 0.673 and 1 although the stress is below the
/// buckling stress (`l = 1` gives 0.78, not 1).
#[test]
fn m4_winter_joins_the_full_width_without_a_step() {
    let ratio = |a: f64, l: f64| {
        effective_width(EffectiveWidth::Winter { a }, 100.0, 1.0, 7e4, l * l, 1.0)
            .unwrap()
            .ratio
    };
    let limit = 0.5 + 0.03f64.sqrt();
    close(limit, 0.673, 1e-3);
    close(ratio(0.22, 0.3), 1.0, 1e-12);
    close(ratio(0.22, limit - 1e-9), 1.0, 1e-12);
    close(ratio(0.22, limit + 1e-9), 1.0, 1e-8);
    close(ratio(0.22, 0.8), (1.0 - 0.22 / 0.8) / 0.8, 1e-12);
    close(ratio(0.22, 1.0), 0.78, 1e-12);
    // Never above the full width, never rising with the stress.
    let mut last = 1.0;
    for i in 1..400 {
        let r = ratio(0.22, 0.01 * f64::from(i));
        assert!(
            r <= last + 1e-12 && r <= 1.0,
            "step at l = {}",
            0.01 * f64::from(i)
        );
        last = r;
    }
    // a = 0 is von Karman's 1/l; a = 0.25 joins at l = 0.5.
    close(ratio(0.0, 2.0), 0.5, 1e-12);
    close(ratio(0.0, 0.99), 1.0, 1e-12);
    close(ratio(0.25, 0.5 + 1e-9), 1.0, 1e-8);
    // Above 0.25 the curve never reaches the full width: refused.
    assert!(effective_width(EffectiveWidth::Winter { a: 0.3 }, 100.0, 1.0, 7e4, 4.0, 1.0).is_err());
}

/// M6. NACA TM 833 (Marguerre) eq 7.9: `bm/b = cube root(e*/e1)`. Exact.
#[test]
fn m6_marguerre_cube_root() {
    for (x, want) in [(0.125, 0.5), (0.027, 0.3), (0.729, 0.9)] {
        let got = effective_width(EffectiveWidth::Marguerre, 100.0, 1.0, 7e4, 1.0, x).unwrap();
        close(got.ratio, want, 1e-12);
    }
}

/// Shear coefficient of an infinitely long, simply supported strip of width 1
/// at wave number `l` along it: Galerkin in `sin(n pi y)`. With the phase
/// `i^n` the shear operator is real and symmetric.
fn strip_shear_k(l: f64, terms: usize) -> f64 {
    let stiff = |n: usize| ((n as f64 * PI).powi(2) + l * l).powi(2) / 2.0;
    let mut a = vec![vec![0.0; terms]; terms];
    for (i, row) in a.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            let (m, n) = (i + 1, j + 1);
            if (m + n) % 2 == 1 {
                let (mf, nf) = (m as f64, n as f64);
                let sign = if ((n as i64 - m as i64 + 1) / 2) % 2 == 0 {
                    1.0
                } else {
                    -1.0
                };
                *v = sign * 2.0 * l * (2.0 * mf * nf / (mf * mf - nf * nf))
                    / (stiff(m) * stiff(n)).sqrt();
            }
        }
    }
    let mu = jacobi(a).into_iter().fold(f64::NEG_INFINITY, f64::max);
    1.0 / (mu * PI * PI)
}

/// M7. The long simply supported plate in shear, converged series (12 and 24
/// terms agree), minimised over the wave length: `k = 5.336`. The code's 5.34
/// is within 0.1 % of it; 5.35 is 0.26 % high. Tolerance on the code 0.1 %.
#[test]
fn m7_shear_constant_simply_supported() {
    let k = |terms| minimum(1.0, 4.0, |l| strip_shear_k(l, terms));
    let exact = k(24);
    println!("long SS plate, shear k = {exact:.5}");
    close(k(12), exact, 1e-4);
    close(exact, 5.336, 2e-4);
    close(ShearCoefficients::simply_supported().constant, exact, 1e-3);
}

/// M8. `8.98 + 5.60 (short/long)^2` against a Rayleigh-Ritz solution of the
/// clamped plate. It is a fit: 0.5 % at the square plate, 1.5 % to `a/b = 3`.
#[test]
fn m8_shear_clamped_aspect_term() {
    for (a, tol) in [(1.0, 5e-3), (1.5, 5e-3), (2.0, 1.5e-2), (3.0, 1e-2)] {
        let mut plate = Plate::isotropic(a, 1.0, [CL, CL], 0.3);
        plate.x_edges = [CL, CL];
        plate.load = [0.0, 0.0, 1.0];
        plate.terms = [(6.0 + 3.0 * a) as usize, 9];
        let ritz = plate.k();
        let got = ShearCoefficients::clamped().k(a, 1.0).unwrap();
        println!("clamped shear a/b {a}: formula {got:.3}, Ritz {ritz:.3}");
        close(got, ritz, tol);
    }
}

/// M9. In-plane bending, unloaded edges clamped: Rayleigh-Ritz minimised over
/// the half-wave length gives 39.56. Tolerance 0.15 %.
#[test]
fn m9_bending_clamped() {
    let ritz = minimum(0.3, 0.7, |a| {
        let mut plate = Plate::isotropic(a, 1.0, [CL, CL], 0.3);
        plate.load = [0.0, 1.0, 0.0];
        plate.k()
    });
    println!("clamped bending k = {ritz:.3}");
    close(BENDING_K_CLAMPED, ritz, 1.5e-3);
}

/// M10. NASA TM X-73305 (Astronautic Structures Manual vol. 1), section B4.8,
/// eqs 10, 12, 13: `Rs^2 + Rc <= 1`, `Rs^2 + Rb^2 <= 1`,
/// `Rb^1.75 + Rc <= 1`. Points on those curves. Tolerance 1e-12.
#[test]
fn m10_plate_interaction_exponents() {
    let d = PlateInteraction::default();
    for r in [0.3, 0.6, 0.9f64] {
        let v = |rc, rb, rs, e| combined(rc, rb, rs, e).unwrap().value;
        close(v(1.0 - r.powf(1.75), r, 0.0, d), 1.0, 1e-12);
        close(v(1.0 - r * r, 0.0, r, d), 1.0, 1e-12);
        let s = (1.0 - r * r).sqrt();
        close(v(0.0, r, s, PlateInteraction::bending_shear()), 1.0, 1e-12);
    }
}

/// M12. Stresses at one point. Direct stresses add, so `Ra + Rb = 1` reaches
/// the allowable `F`. With `Fs = F/2` (Tresca) or `F/sqrt(3)` (von Mises),
/// `R^2 + Rs^2 = 1` is exactly an equivalent stress of `F`. Tolerance 1e-9.
#[test]
fn m12_section_interactions() {
    let f = 400.0;
    for r in [0.2, 0.6, 0.95f64] {
        let s = (1.0 - r * r).sqrt();
        let tresca = invariants(&StressState::plane(r * f, 0.0, s * f / 2.0)).unwrap();
        let mises = invariants(&StressState::plane(r * f, 0.0, s * f / 3f64.sqrt())).unwrap();
        close(tresca.tresca, f, 1e-9);
        close(mises.von_mises, f, 1e-9);
        close(tension_shear(r, s).unwrap().value, 1.0, 1e-9);
        close(bending_shear(r, s).unwrap().value, 1.0, 1e-9);
        let sum = invariants(&StressState::plane(r * f + (1.0 - r) * f, 0.0, 0.0)).unwrap();
        close(sum.von_mises, f, 1e-9);
        close(axial_bending(r, 1.0 - r).unwrap().value, 1.0, 1e-9);
    }
}

/// M14. The Johnson parabola is the one through `Fco` at zero length that
/// touches the Euler curve: the gap `Euler - Johnson` has a minimum of zero,
/// at the transition slenderness. NASA TM-108399 eqs 24, 25. Tolerance 1e-9.
#[test]
fn m14_johnson_euler_tangency() {
    let (e, fco) = (72_000.0, 400.0);
    let at = |l: f64| {
        let column = Column {
            length: l,
            radius_of_gyration: 1.0,
            fixity: 1.0,
        };
        johnson_euler(&column, e, fco).unwrap()
    };
    let gap = |l: f64| at(l).euler_stress - at(l).johnson_stress;
    let transition = at(10.0).transition_slenderness;
    close(at(1e-6).johnson_stress, fco, 1e-12);
    assert!(minimum(20.0, 200.0, gap).abs() < 1e-9 * fco);
    assert!(gap(transition).abs() < 1e-9 * fco);
    assert!(gap(0.99 * transition) > 0.0 && gap(1.01 * transition) > 0.0);
}

/// M15. The coupled equations of a pin-ended column with warping-free ends,
/// `E Iy u'' + P(u + y0 phi) = 0`, `E Ix v'' + P(v - x0 phi) = 0`,
/// `E Cw phi'''' - (GJ - P r0^2) phi'' + P(y0 u'' - x0 v'') = 0`, discretised
/// by central differences (200 intervals) and solved for the lowest load by
/// inverse iteration. Tolerance 1e-4.
#[test]
fn m15_flexural_torsional() {
    let (e, g, l) = (72_000.0, 27_000.0, 900.0);
    let s = OpenSection {
        area: 300.0,
        ix: 2.0e5,
        iy: 6.0e4,
        j: 400.0,
        cw: 8.0e7,
        x0: 14.0,
        y0: -9.0,
        length_x: l,
        length_y: l,
        length_torsion: l,
    };
    let r2 = s.x0 * s.x0 + s.y0 * s.y0 + (s.ix + s.iy) / s.area;
    let (ea, gj) = (e * s.area, g * s.j);
    let n = 199;
    let h = l / (n + 1) as f64;
    // Solve (diag * (-D2) + shift) x = rhs (tridiagonal).
    let solve = |diag: f64, shift: f64, rhs: &[f64]| {
        let (off, main) = (-diag / (h * h), 2.0 * diag / (h * h) + shift);
        let mut c = vec![0.0; n];
        let mut x = rhs.to_vec();
        let mut piv = main;
        x[0] /= piv;
        for i in 1..n {
            c[i - 1] = off / piv;
            piv = main - off * c[i - 1];
            x[i] = (x[i] - off * x[i - 1]) / piv;
        }
        for i in (0..n - 1).rev() {
            x[i] -= c[i] * x[i + 1];
        }
        x
    };
    let start: Vec<f64> = (1..=n)
        .map(|i| (i as f64 * h) * (l - i as f64 * h))
        .collect();
    let (mut u, mut v, mut phi) = (start.clone(), start.clone(), start);
    let mut load = 0.0;
    for _ in 0..400 {
        let mix = |f: &dyn Fn(usize) -> f64| (0..n).map(f).collect::<Vec<f64>>();
        let ru = mix(&|i| s.area * (u[i] + s.y0 * phi[i]));
        let rv = mix(&|i| s.area * (v[i] - s.x0 * phi[i]));
        let rp = mix(&|i| s.area * (r2 * phi[i] + s.y0 * u[i] - s.x0 * v[i]));
        let nu = solve(ea * s.iy, 0.0, &ru);
        let nv = solve(ea * s.ix, 0.0, &rv);
        let np = solve(e * s.cw * s.area, gj * s.area, &rp);
        let norm = |a: &[f64], b: &[f64], c: &[f64]| {
            a.iter()
                .chain(b)
                .chain(c)
                .map(|x| x * x)
                .sum::<f64>()
                .sqrt()
        };
        let growth = norm(&nu, &nv, &np) / norm(&u, &v, &phi);
        load = 1.0 / growth;
        u = nu.iter().map(|x| x / growth).collect();
        v = nv.iter().map(|x| x / growth).collect();
        phi = np.iter().map(|x| x / growth).collect();
    }
    let got = flexural_torsional(&s, e, g).unwrap();
    // `load` is the axial force; the code returns a stress.
    close(got.critical, load / s.area, 1e-4);
    assert!(got.critical < got.flexural_x.min(got.flexural_y).min(got.torsional));
}

/// M16. `E I w'' + P w = -P ecc` integrated by Runge-Kutta shooting with
/// `w(0) = w(L) = 0`; the mid-span moment is the secant formula. Tolerance
/// 1e-9.
#[test]
fn m16_secant_beam_column() {
    let d = BeamColumnData {
        length: 1000.0,
        area: 500.0,
        i: 4.0e5,
        c: 30.0,
        e: 72_000.0,
    };
    let ecc = 5.0;
    for ratio in [0.2, 0.6, 0.9] {
        let p = ratio * PI * PI * d.e * d.i / (d.length * d.length);
        let run = |slope: f64| {
            let n = 2000;
            let h = d.length / n as f64;
            let f = |w: f64, q: f64| (q, -(p * ecc + p * w) / (d.e * d.i));
            let (mut w, mut q, mut mid) = (0.0, slope, 0.0);
            for step in 1..=n {
                let a = f(w, q);
                let b = f(w + 0.5 * h * a.0, q + 0.5 * h * a.1);
                let c = f(w + 0.5 * h * b.0, q + 0.5 * h * b.1);
                let z = f(w + h * c.0, q + h * c.1);
                w += h / 6.0 * (a.0 + 2.0 * b.0 + 2.0 * c.0 + z.0);
                q += h / 6.0 * (a.1 + 2.0 * b.1 + 2.0 * c.1 + z.1);
                if step == n / 2 {
                    mid = w;
                }
            }
            (w, mid)
        };
        let (end0, mid0) = run(0.0);
        let (end1, mid1) = run(1.0);
        let mid = mid0 - end0 / (end1 - end0) * (mid1 - mid0);
        let moment = p * (ecc + mid);
        let got = beam_column(&d, p, LateralLoad::Eccentric(ecc)).unwrap();
        close(got.max_moment, moment, 1e-9);
        close(got.max_stress, p / d.area + moment * d.c / d.i, 1e-9);
    }
}

/// M17. NASA TM X-73305 section B4.5, eqs 4.5.0-1, -2:
/// `Fb = fmax + (k-1) f0`, `k = 2Qc/I`. Derivation: the moment of the block
/// `f0 + (fm - f0) y/c` over an I section, by quadrature over flanges and web,
/// times `c/I`. Tolerance 1e-10.
#[test]
fn m17_cozzone() {
    let (b, h, tf, tw) = (60.0, 100.0, 10.0, 4.0);
    let section = Section::i_beam(b, h, tf, tw).unwrap();
    let curve = RambergOsgood::new(72_000.0, 450.0, 15.0).unwrap();
    let got = bending_strength(&curve, &section, 0.03).unwrap();
    let z = got.cozzone;
    let c = h / 2.0;
    let pts = gauss(8);
    let part = |lo: f64, hi: f64, width: f64| -> f64 {
        pts.iter()
            .map(|&(x, w)| {
                let y = lo + (hi - lo) * x;
                w * (hi - lo) * width * (z.f0 + (z.fm - z.f0) * y / c) * y
            })
            .sum()
    };
    let moment = 2.0 * (part(0.0, c - tf, tw) + part(c - tf, c, b));
    close(got.moment, moment, 1e-10);
    close(z.fb, moment * c / section.i, 1e-10);
}

/// M18. NACA TN 902 eq 21: the offset yield strength is where
/// `strain - s/E = 0.002`. Exact.
#[test]
fn m18_offset() {
    let (e, fy) = (72_000.0, 450.0);
    let curve = RambergOsgood::new(e, fy, 12.0).unwrap();
    close(curve.strain(fy).unwrap() - fy / e, 0.002, 1e-12);
}

/// Incremental plane-stress stiffness `[C11, C12, C22]` of the incompressible
/// deformation theory (`ex = (sx - sy/2)/Es`, `Es` at the von Mises stress) at
/// the uniaxial stress `s`, by numerical differentiation.
fn tangent_stiffness(curve: &RambergOsgood, s: f64) -> [f64; 3] {
    let strain = |sx: f64, sy: f64| {
        let es = curve
            .secant_modulus((sx * sx + sy * sy - sx * sy).sqrt())
            .unwrap();
        [(sx - 0.5 * sy) / es, (sy - 0.5 * sx) / es]
    };
    let h = 1e-4 * s;
    let dx = [strain(s + h, 0.0), strain(s - h, 0.0)];
    let dy = [strain(s, h), strain(s, -h)];
    let d = |p: [[f64; 2]; 2], i: usize| (p[0][i] - p[1][i]) / (2.0 * h);
    let (s11, s21, s12, s22) = (d(dx, 0), d(dx, 1), d(dy, 0), d(dy, 1));
    let det = s11 * s22 - s12 * s21;
    [s22 / det, -s12 / det, s11 / det]
}

/// M19 and M20. From the incremental stiffness above (Poisson ratio 1/2):
/// a short wide plate bends cylindrically with `C11`, against `E/(1-1/4)`
/// elastic; a cylinder buckles axisymmetrically at the minimum over the wave
/// number of `D11 a^2 + t(C22 - C12^2/C11)/(R a)^2`. Both factors are also
/// NACA TN 3781 table 2 (M19) and NASA SP-8007 eq 11 (M20, at `nu = 1/2`).
/// Tolerance 1e-5 (numerical derivative).
#[test]
fn m19_m20_plasticity_factors_from_deformation_theory() {
    let curve = RambergOsgood::new(72_000.0, 450.0, 10.0).unwrap();
    let (t, r) = (1.0, 200.0);
    for s in [300.0, 450.0, 500.0] {
        let [c11, c12, c22] = tangent_stiffness(&curve, s);
        let eta = |reduction, nu| {
            let mut p = Plasticity::new(curve, reduction);
            p.plastic_poisson = 0.5;
            p.factor(s, nu).unwrap().eta
        };
        close(
            eta(PlasticityReduction::ShortPlateColumn, 0.5),
            c11 * 0.75 / curve.e,
            1e-5,
        );
        let n = |log_a: f64| {
            let a = log_a.exp();
            c11 * t * t * t / 12.0 * a * a + t * (c22 - c12 * c12 / c11) / (r * r * a * a)
        };
        let stress = minimum((0.001f64).ln(), 10f64.ln(), n) / t;
        let classical = curve.e * t / (r * (3.0 * 0.75f64).sqrt());
        close(
            eta(PlasticityReduction::CylinderCompression, 0.5),
            stress / classical,
            1e-5,
        );
        // With an elastic Poisson ratio of 0.3 the code is SP-8007 eq 11 times
        // sqrt((1 - 0.09)/(1 - nu^2)), nu the plastic-range value.
        let es = curve.secant_modulus(s).unwrap();
        let et = curve.tangent_modulus(s).unwrap();
        let nu = curve.poisson_ratio(s, 0.3, 0.5).unwrap();
        close(
            eta(PlasticityReduction::CylinderCompression, 0.3),
            (es * et).sqrt() / curve.e * (0.91 / (1.0 - nu * nu)).sqrt(),
            1e-12,
        );
        // The SP-8007 form is eq 11 itself, whatever the Poisson ratio, and
        // never the higher of the two.
        for nu_e in [0.3, 0.5] {
            close(
                eta(PlasticityReduction::CylinderCompressionSp8007, nu_e),
                (es * et).sqrt() / curve.e,
                1e-12,
            );
        }
        assert!(
            eta(PlasticityReduction::CylinderCompressionSp8007, 0.3)
                <= eta(PlasticityReduction::CylinderCompression, 0.3)
        );
    }
}
