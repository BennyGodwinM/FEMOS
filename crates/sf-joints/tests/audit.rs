//! Formula audit, rows F1, F2, B1 and B2 of `docs/guide/theory/audit.md`.
//! Each test states its row, method and tolerance. (B3 is the project's own
//! choice and has no external value to pin.)

use sf_joints::bonded::*;
use sf_joints::fastener::*;
use sf_joints::hole::*;
use sf_joints::Factors;

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-300), "{a} != {b}");
}

/// F1. Method: the default check of `FastenerAllowables::new` against
/// `Rs^2 + Rt^2` (NASA/TM-2012-217454 eqs 3, 4) on two load pairs with unequal
/// ratios. Tolerance 1e-12 relative.
#[test]
fn f1_default_interaction_is_quadratic() {
    let allow = FastenerAllowables::new(1000.0, 2000.0);
    for (rs, rt) in [(0.3_f64, 0.9_f64), (0.8, 0.4)] {
        let loads = FastenerLoads {
            shear: [1000.0 * rs, 0.0],
            tension: 2000.0 * rt,
        };
        let r = check_fastener(&loads, &allow, Factors::default()).unwrap();
        close(r.interaction, rs * rs + rt * rt, 1e-12);
        close(r.strength_ratio.unwrap(), 1.0 / rs.hypot(rt), 1e-12);
    }
}

/// F2. The crate holds no angle: the caller passes it. Method: for the angle
/// quoted by the secondary source (40 degrees) the plane length must be the
/// distance, parallel to the load, from the point of the hole edge at that
/// angle to the plate edge. Tolerance 1e-12 relative.
#[test]
fn f2_shear_out_plane_starts_on_the_hole_at_the_given_angle() {
    let (e, d, t, p) = (9.6, 4.8, 2.0, 1000.0);
    let angle = 40.0_f64.to_radians();
    let start = 0.5 * d * angle.cos();
    let r = shear_out(
        p,
        e,
        d,
        t,
        ShearOutLength::Angle(40.0),
        300.0,
        Factors::default(),
    )
    .unwrap();
    close(r.area, 2.0 * (e - start) * t, 1e-12);
    close(r.stress, p / (2.0 * (e - start) * t), 1e-12);
}

/// Adhesive shear of the shear-lag equations, integrated directly: state
/// `(slip, N1)` with `N1' = -tau`, `slip' = N2/C2 - N1/C1 + mismatch`,
/// `N2 = q - N1`, `tau = k slip`, `N1(-h) = q`, `N1(h) = 0`. RK4 from `-h`;
/// the problem is linear so the start slip follows from two shots.
fn shear_lag(k: f64, c1: f64, c2: f64, q: f64, mismatch: f64, h: f64, n: usize) -> Vec<[f64; 2]> {
    let f = |y: [f64; 2]| [(q - y[1]) / c2 - y[1] / c1 + mismatch, -k * y[0]];
    let shoot = |slip: f64| {
        let dx = 2.0 * h / n as f64;
        let mut y = [slip, q];
        let mut out = vec![y];
        for _ in 0..n {
            let add = |a: [f64; 2], s: f64| [y[0] + s * a[0], y[1] + s * a[1]];
            let k1 = f(y);
            let k2 = f(add(k1, 0.5 * dx));
            let k3 = f(add(k2, 0.5 * dx));
            let k4 = f(add(k3, dx));
            for j in 0..2 {
                y[j] += dx / 6.0 * (k1[j] + 2.0 * k2[j] + 2.0 * k3[j] + k4[j]);
            }
            out.push(y);
        }
        out
    };
    let (e0, e1) = (shoot(0.0)[n][1], shoot(1e-3)[n][1]);
    shoot(-e0 * 1e-3 / (e1 - e0))
}

/// B1. Method: RK4 shooting integration of the axial equilibrium and
/// compatibility equations for unequal adherends, single and double lap, with
/// and without thermal mismatch; compare the distribution and the peak with
/// `volkersen`, and check that the shear integrates to the bond load.
/// Tolerance 1e-7 of the peak.
#[test]
fn b1_volkersen_matches_the_integrated_shear_lag_equations() {
    let (g, ta, l, load) = (900.0, 0.2, 20.0, 300.0);
    let outer = Adherend {
        e: 72_000.0,
        t: 1.5,
    };
    let inner = Adherend {
        e: 110_000.0,
        t: 4.0,
    };
    let thermal = Thermal {
        alpha1: 23e-6,
        alpha2: 9e-6,
        delta_t: -100.0,
    };
    for kind in [LapKind::Single, LapKind::Double] {
        for th in [None, Some(thermal)] {
            let v = volkersen(&VolkersenInput {
                kind,
                adherend1: outer,
                adherend2: inner,
                shear_modulus: g,
                adhesive_thickness: ta,
                overlap: l,
                load,
                thermal: th,
            })
            .unwrap();
            let c1 = outer.e * outer.t;
            let (c2, q) = match kind {
                LapKind::Single => (inner.e * inner.t, load),
                LapKind::Double => (0.5 * inner.e * inner.t, 0.5 * load),
            };
            let mismatch = th.map_or(0.0, |t| (t.alpha2 - t.alpha1) * t.delta_t);
            let n = 4000;
            let y = shear_lag(g / ta, c1, c2, q, mismatch, 0.5 * l, n);
            let x = |i: usize| -0.5 * l + l * i as f64 / n as f64;
            let peak = y.iter().map(|y| (g / ta * y[0]).abs()).fold(0.0, f64::max);
            let mut sum = 0.0;
            for (i, y) in y.iter().enumerate() {
                let tau = v.tau(x(i));
                assert!((tau - g / ta * y[0]).abs() <= 1e-7 * peak, "x = {}", x(i));
                let w = if i == 0 || i == n {
                    1.0
                } else if i % 2 == 1 {
                    4.0
                } else {
                    2.0
                };
                sum += w * tau;
            }
            close(v.peak.abs(), peak, 1e-7);
            close(sum * l / n as f64 / 3.0, q, 1e-9);
        }
    }
}

fn hs_input(outer_t: f64, inner_t: f64, plastic: f64, overlap: f64) -> HartSmithInput {
    HartSmithInput {
        outer: Adherend {
            e: 72_000.0,
            t: outer_t,
        },
        inner: Adherend {
            e: 72_000.0,
            t: inner_t,
        },
        shear_modulus: 450.0,
        adhesive_thickness: 0.15,
        shear_strength: 36.0,
        plastic_strain: plastic,
        overlap,
    }
}

/// B2. Method: `long_overlap_strength` against Hart-Smith, NASA CR-112235,
/// eq. 22 (balanced, `P = 4 sqrt(E t) sqrt(tp eta (ge/2 + gp))`,
/// `E t = Eo to = Ei ti/2`) and eqs 8, 54, 55 (unbalanced: the lesser of
/// `2 tp/lambda sqrt(1 + 2 gp/ge) (1 + ETR)`), and the finite-overlap solution
/// of a very long joint. Tolerance 1e-12 (formulas), 1e-9 (long joint).
#[test]
fn b2_long_overlap_strength_is_hart_smith_cr112235() {
    let balanced = hs_input(1.6, 3.2, 0.5, 60.0);
    let r = hart_smith(&balanced).unwrap();
    let (tp, eta, gp) = (36.0, 0.15, 0.5);
    let ge = tp / 450.0;
    let et = 72_000.0 * 1.6;
    let eq22 = 4.0 * f64::sqrt(et) * f64::sqrt(tp * eta * (0.5 * ge + gp));
    close(r.long_overlap_strength, eq22, 1e-12);

    for (to, ti) in [(1.0, 4.0), (3.0, 2.0)] {
        let r = hart_smith(&hs_input(to, ti, 0.5, 400.0)).unwrap();
        let (eo, ei) = (72_000.0 * to, 72_000.0 * ti);
        let lambda = (450.0 / eta * (1.0 / eo + 2.0 / ei)).sqrt();
        let eq = |etr: f64| 2.0 * tp / lambda * (1.0 + 2.0 * gp / ge).sqrt() * (1.0 + etr);
        let lesser = eq(ei / (2.0 * eo)).min(eq(2.0 * eo / ei));
        close(r.long_overlap_strength, lesser, 1e-12);
        close(r.strength, lesser, 1e-9);
    }
}
