//! Each closed form is compared with a numerical solution built here from the
//! underlying mechanics.

use sf_joints::bonded::*;
use sf_joints::Factors;

/// Gaussian elimination of a banded system without pivoting. `a[i]` holds
/// columns `i-bw ..= i+bw`.
fn solve_banded(mut a: Vec<Vec<f64>>, mut b: Vec<f64>, bw: usize) -> Vec<f64> {
    let n = b.len();
    for k in 0..n {
        for i in k + 1..n.min(k + bw + 1) {
            let f = a[i][k + bw - i] / a[k][bw];
            for j in k..n.min(k + bw + 1) {
                a[i][j + bw - i] -= f * a[k][j + bw - k];
            }
            b[i] -= f * b[k];
        }
    }
    for k in (0..n).rev() {
        for j in k + 1..n.min(k + bw + 1) {
            b[k] -= a[k][j + bw - k] * b[j];
        }
        b[k] /= a[k][bw];
    }
    b
}

fn integrate(n: usize, a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    // Simpson rule, n even.
    let h = (b - a) / n as f64;
    let mut s = f(a) + f(b);
    for i in 1..n {
        s += f(a + i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    s * h / 3.0
}

fn lap(kind: LapKind, t1: f64, t2: f64) -> VolkersenInput {
    VolkersenInput {
        kind,
        adherend1: Adherend { e: 70_000.0, t: t1 },
        adherend2: Adherend { e: 70_000.0, t: t2 },
        shear_modulus: 1000.0,
        adhesive_thickness: 0.15,
        overlap: 25.0,
        load: 200.0,
        thermal: None,
    }
}

/// Spring chain: two bars of axial elements joined by shear springs at the
/// nodes. Returns the shear stress at each node.
fn spring_chain(i: &VolkersenInput, n: usize) -> Vec<f64> {
    let c1 = i.adherend1.e * i.adherend1.t;
    let (c2, q) = match i.kind {
        LapKind::Single => (i.adherend2.e * i.adherend2.t, i.load),
        LapKind::Double => (0.5 * i.adherend2.e * i.adherend2.t, 0.5 * i.load),
    };
    let h = i.overlap / n as f64;
    let ka = i.shear_modulus / i.adhesive_thickness;
    let th = i.thermal.unwrap_or_default();
    let (size, bw) = (2 * (n + 1), 3);
    let mut a = vec![vec![0.0; 2 * bw + 1]; size];
    let mut f = vec![0.0; size];
    let mut add = |r: usize, c: usize, v: f64| a[r][c + bw - r] += v;
    for e in 0..n {
        for (side, c, alpha) in [(0, c1, th.alpha1), (1, c2, th.alpha2)] {
            let (p, r) = (2 * e + side, 2 * (e + 1) + side);
            add(p, p, c / h);
            add(r, r, c / h);
            add(p, r, -c / h);
            add(r, p, -c / h);
            f[p] -= c * alpha * th.delta_t;
            f[r] += c * alpha * th.delta_t;
        }
    }
    for k in 0..=n {
        let s = ka * h * if k == 0 || k == n { 0.5 } else { 1.0 };
        let (p, r) = (2 * k, 2 * k + 1);
        add(p, p, s);
        add(r, r, s);
        add(p, r, -s);
        add(r, p, -s);
    }
    f[2 * n + 1] += q; // adherend 2 pulled at +L/2 (adherend 1 reacts at -L/2)
                       // Hold adherend 1 at x = -L/2 (removes the rigid-body translation).
    a[0] = vec![0.0; 2 * bw + 1];
    a[0][bw] = 1.0;
    for r in 1..=bw {
        a[r][bw - r] = 0.0;
    }
    f[0] = 0.0;
    let u = solve_banded(a, f, bw);
    (0..=n).map(|k| ka * (u[2 * k + 1] - u[2 * k])).collect()
}

#[test]
fn volkersen_integral_and_symmetry() {
    for (kind, t2) in [
        (LapKind::Single, 2.0),
        (LapKind::Single, 1.0),
        (LapKind::Double, 4.0),
        (LapKind::Double, 2.0),
    ] {
        let i = lap(kind, 2.0, t2);
        let v = volkersen(&i).unwrap();
        let total = integrate(2000, -12.5, 12.5, |x| v.tau(x));
        assert!(
            (total / v.bond_load - 1.0).abs() < 1e-8,
            "{total} {}",
            v.bond_load
        );
    }
    for i in [
        lap(LapKind::Single, 2.0, 2.0),
        lap(LapKind::Double, 2.0, 4.0),
    ] {
        let v = volkersen(&i).unwrap();
        for x in [0.0, 3.0, 7.7, 12.5] {
            assert!((v.tau(x) - v.tau(-x)).abs() < 1e-10 * v.peak);
        }
    }
    // Unbalanced: the peak is at the end where the softer adherend is loaded.
    let v = volkersen(&lap(LapKind::Single, 2.0, 1.0)).unwrap();
    assert_eq!(v.peak_x, 12.5);
}

#[test]
fn volkersen_matches_spring_chain() {
    let thermal = Some(Thermal {
        alpha1: 23e-6,
        alpha2: 9e-6,
        delta_t: -100.0,
    });
    for i in [
        lap(LapKind::Single, 2.0, 2.0),
        lap(LapKind::Single, 3.0, 1.0),
        lap(LapKind::Double, 1.5, 4.0),
        VolkersenInput {
            thermal,
            ..lap(LapKind::Single, 3.0, 1.5)
        },
    ] {
        let v = volkersen(&i).unwrap();
        let n = 1000;
        let fe = spring_chain(&i, n);
        let peak = fe
            .iter()
            .fold(0.0f64, |m, t| if t.abs() > m.abs() { *t } else { m });
        assert!((peak / v.peak - 1.0).abs() < 0.01, "peak {peak} {}", v.peak);
        for (k, t) in fe.iter().enumerate().step_by(50) {
            let x = -12.5 + 25.0 * k as f64 / n as f64;
            assert!(
                (t - v.tau(x)).abs() < 0.01 * v.peak.abs(),
                "x {x}: {t} {}",
                v.tau(x)
            );
        }
    }
}

/// Value worked outside the crate: ω = sqrt(Ga/ta · 2/(E t)) = 0.3086067,
/// peak = (ω P/2) / tanh(ω L/2) = 30.888211.
#[test]
fn volkersen_hand_value() {
    let v = volkersen(&lap(LapKind::Single, 2.0, 2.0)).unwrap();
    assert!((v.peak - 30.888210657126).abs() < 1e-9, "{}", v.peak);
}

#[test]
fn volkersen_long_overlap_does_not_overflow() {
    let v = volkersen(&VolkersenInput {
        overlap: 1e5,
        ..lap(LapKind::Single, 2.0, 2.0)
    })
    .unwrap();
    assert!((v.peak / (0.5 * v.omega * 200.0) - 1.0).abs() < 1e-12);
}

fn gr(load: f64) -> GolandReissnerInput {
    GolandReissnerInput {
        adherend: Adherend {
            e: 70_000.0,
            t: 2.0,
        },
        poisson: 0.33,
        shear_modulus: 1000.0,
        peel_modulus: 3000.0,
        adhesive_thickness: 0.15,
        overlap: 25.0,
        load,
    }
}

#[test]
fn goland_reissner_moment_factor_limits() {
    assert_eq!(goland_reissner(&gr(0.0)).unwrap().k, 1.0);
    assert!((goland_reissner(&gr(1e-8)).unwrap().k - 1.0).abs() < 1e-4);
    let mut last = 1.0 + 1e-15;
    for p in [0.0, 1.0, 10.0, 100.0, 1000.0, 1e4] {
        let k = goland_reissner(&gr(p)).unwrap().k;
        assert!(k < last, "{k} {last}");
        last = k;
    }
    // Large-load limit 1/(1 + 2 sqrt 2).
    let k = goland_reissner(&gr(1e9)).unwrap().k;
    assert!((k - 1.0 / (1.0 + 8f64.sqrt())).abs() < 1e-9);
}

/// Finite-difference beam-column of the whole deflected joint:
/// `D(x) w'' = P (w + z_neutral - z_load)`, `w = 0` at the far grips.
#[test]
fn goland_reissner_k_and_k_prime_match_beam_column() {
    for load in [20.0, 200.0, 600.0] {
        let i = gr(load);
        let r = goland_reissner(&i).unwrap();
        let (t, c, e, nu) = (2.0, 12.5, 70_000.0, 0.33);
        let d = e * t * t * t / (12.0 * (1.0 - nu * nu));
        // Outer lengths long compared with the decay length.
        let decay = (d / load).sqrt();
        let step = (decay / 400.0).min(c / 200.0);
        let m = (c / step).ceil() as usize;
        let h = c / m as f64;
        let mo = (14.0 * decay / h).ceil() as usize;
        let l = mo as f64 * h;
        let n = 2 * (mo + m);
        let z_load = |x: f64| t * (x + l + c) / (2.0 * (l + c));
        let mut a = vec![vec![0.0; 3]; n - 1];
        let mut b = vec![0.0; n - 1];
        for row in 0..n - 1 {
            let node = row + 1;
            let x = -(l + c) + node as f64 * h;
            // (curvature factor, neutral-axis height); averaged at the joints.
            let left = (load / d, 0.0);
            let mid = (load / (8.0 * d), 0.5 * t);
            let right = (load / d, t);
            let parts = if node < mo {
                [left, left]
            } else if node == mo {
                [left, mid]
            } else if node < mo + 2 * m {
                [mid, mid]
            } else if node == mo + 2 * m {
                [mid, right]
            } else {
                [right, right]
            };
            let q = 0.5 * (parts[0].0 + parts[1].0);
            let s = 0.5
                * (parts[0].0 * (parts[0].1 - z_load(x)) + parts[1].0 * (parts[1].1 - z_load(x)));
            a[row] = vec![1.0 / (h * h), -2.0 / (h * h) - q, 1.0 / (h * h)];
            b[row] = s;
        }
        let w = solve_banded(a, b, 1);
        let at = |node: usize| w[node - 1];
        let x0 = -c;
        // Moment on the outer-adherend side of the overlap end.
        let y0 = z_load(x0) - at(mo);
        let k = y0 / (0.5 * t);
        assert!((k / r.k - 1.0).abs() < 2e-3, "P {load}: k {k} {}", r.k);
        let y1 = z_load(x0 - h) - at(mo - 1);
        let y2 = z_load(x0 - 2.0 * h) - at(mo - 2);
        let v = load * (3.0 * y0 - 4.0 * y1 + y2) / (2.0 * h);
        assert!(
            (v / r.edge_shear_force - 1.0).abs() < 5e-3,
            "P {load}: V {v} {}",
            r.edge_shear_force
        );
    }
}

/// Two Euler beams (flexural rigidity E t^3/12) joined by peel springs, loaded
/// with the Goland-Reissner edge moment and force, solved by Hermite finite
/// elements.
#[test]
fn goland_reissner_peel_matches_beams_on_elastic_foundation() {
    for (load, overlap) in [(200.0, 25.0), (800.0, 12.0)] {
        let i = GolandReissnerInput {
            overlap,
            ..gr(load)
        };
        let r = goland_reissner(&i).unwrap();
        let ne = 240;
        let h = overlap / ne as f64;
        let d = 70_000.0 * 8.0 / 12.0;
        let kf = 3000.0 / 0.15;
        let ground = 1e-4 * kf; // holds the common (rigid-body) mode only
        let beam = [
            [12.0, 6.0 * h, -12.0, 6.0 * h],
            [6.0 * h, 4.0 * h * h, -6.0 * h, 2.0 * h * h],
            [-12.0, -6.0 * h, 12.0, -6.0 * h],
            [6.0 * h, 2.0 * h * h, -6.0 * h, 4.0 * h * h],
        ];
        let found = [
            [156.0, 22.0 * h, 54.0, -13.0 * h],
            [22.0 * h, 4.0 * h * h, 13.0 * h, -3.0 * h * h],
            [54.0, 13.0 * h, 156.0, -22.0 * h],
            [-13.0 * h, -3.0 * h * h, -22.0 * h, 4.0 * h * h],
        ];
        // Node DOFs: w1, θ1, w2, θ2.
        let (size, bw) = (4 * (ne + 1), 7);
        let mut a = vec![vec![0.0; 2 * bw + 1]; size];
        for e in 0..ne {
            let dof = |b: usize, j: usize| 4 * (e + j / 2) + 2 * b + j % 2;
            for p in 0..4 {
                for q in 0..4 {
                    let s = d / h.powi(3) * beam[p][q];
                    let f = found[p][q] * h / 420.0;
                    for b1 in 0..2 {
                        for b2 in 0..2 {
                            let v = if b1 == b2 {
                                s + (kf + ground) * f
                            } else {
                                -kf * f
                            };
                            let (row, col) = (dof(b1, p), dof(b2, q));
                            a[row][col + bw - row] += v;
                        }
                    }
                }
            }
        }
        let mut f = vec![0.0; size];
        let end = 4 * ne;
        f[end] += r.edge_shear_force; // upper beam, x = +c
        f[end + 1] += r.edge_moment;
        f[2] -= r.edge_shear_force; // lower beam, x = -c
        f[3] += r.edge_moment;
        let u = solve_banded(a, f, bw);
        for k in 0..=ne {
            let x = -0.5 * overlap + k as f64 * h;
            let fe = kf * (u[4 * k] - u[4 * k + 2]);
            assert!(
                (fe - r.peel(x)).abs() < 0.01 * r.peak_peel,
                "x {x}: {fe} {}",
                r.peel(x)
            );
        }
    }
}

#[test]
fn goland_reissner_shear_and_peel_resultants() {
    for load in [1.0, 100.0, 1000.0] {
        let r = goland_reissner(&gr(load)).unwrap();
        let s = integrate(4000, -12.5, 12.5, |x| r.shear(x));
        assert!((s / load - 1.0).abs() < 1e-8, "{s}");
        // Peel resultant equals the edge transverse force (not zero).
        let n = integrate(4000, -12.5, 12.5, |x| r.peel(x));
        assert!(
            (n / r.edge_shear_force - 1.0).abs() < 1e-7,
            "{n} {}",
            r.edge_shear_force
        );
        // The moment-driven part alone is self-equilibrated.
        let m = GolandReissner { k_prime: 0.0, ..r };
        let z = integrate(4000, -12.5, 12.5, |x| m.peel(x));
        assert!(z.abs() < 1e-8 * m.peel(12.5) * 25.0, "{z}");
        assert!(r.peak_peel > 0.0);
        assert!((r.shear(3.0) - r.shear(-3.0)).abs() < 1e-12 * r.peak_shear);
    }
}

/// Finite differences of `τ'' = (β/t)² (τ - τ0)` with end slopes taken from the
/// adherend face strains `P (1 + 3k)/(E t)` and `τ0` set by `∫τ = P`.
#[test]
fn goland_reissner_shear_matches_finite_differences() {
    let r = goland_reissner(&gr(300.0)).unwrap();
    let (n, c) = (2000, 12.5);
    let h = 2.0 * c / n as f64;
    let w2 = 8.0 * 1000.0 / (70_000.0 * 0.15 * 2.0);
    let slope = 1000.0 / 0.15 * 300.0 * (1.0 + 3.0 * r.k) / (70_000.0 * 2.0);
    let mut a = vec![vec![0.0; 3]; n + 1];
    let mut b = vec![0.0; n + 1];
    for k in 0..=n {
        let diag = -2.0 / (h * h) - w2;
        a[k] = vec![1.0 / (h * h), diag, 1.0 / (h * h)];
        if k == 0 {
            a[k] = vec![0.0, diag, 2.0 / (h * h)];
            b[k] = -2.0 * slope / h;
        }
        if k == n {
            a[k] = vec![2.0 / (h * h), diag, 0.0];
            b[k] = -2.0 * slope / h;
        }
    }
    let u = solve_banded(a, b, 1);
    let total: f64 = (0..=n)
        .map(|k| u[k] * h * if k == 0 || k == n { 0.5 } else { 1.0 })
        .sum();
    let offset = (300.0 - total) / (2.0 * c);
    for k in (0..=n).step_by(100) {
        let x = -c + k as f64 * h;
        assert!(
            (u[k] + offset - r.shear(x)).abs() < 1e-3 * r.peak_shear,
            "x {x}"
        );
    }
}

fn hs(plastic: f64, overlap: f64, inner_t: f64) -> HartSmithInput {
    HartSmithInput {
        outer: Adherend {
            e: 70_000.0,
            t: 2.0,
        },
        inner: Adherend {
            e: 70_000.0,
            t: inner_t,
        },
        shear_modulus: 1000.0,
        adhesive_thickness: 0.15,
        shear_strength: 30.0,
        plastic_strain: plastic,
        overlap,
    }
}

#[test]
fn hart_smith_elastic_case_is_volkersen() {
    for (l, ti) in [
        (5.0, 4.0),
        (25.0, 4.0),
        (25.0, 2.0),
        (25.0, 8.0),
        (200.0, 3.0),
    ] {
        let r = hart_smith(&hs(0.0, l, ti)).unwrap();
        let v = volkersen(&VolkersenInput {
            kind: LapKind::Double,
            adherend1: Adherend {
                e: 70_000.0,
                t: 2.0,
            },
            adherend2: Adherend { e: 70_000.0, t: ti },
            shear_modulus: 1000.0,
            adhesive_thickness: 0.15,
            overlap: l,
            load: r.strength,
            thermal: None,
        })
        .unwrap();
        assert!(
            (v.peak / 30.0 - 1.0).abs() < 1e-9,
            "L {l} ti {ti}: {}",
            v.peak
        );
        assert!((r.strength / r.elastic_strength - 1.0).abs() < 1e-9);
    }
}

/// Shooting solution of the elastic-plastic shear-lag equation at the returned
/// load: the largest adhesive strain must equal `γe + γp`.
#[test]
fn hart_smith_matches_nonlinear_integration() {
    let mut states = Vec::new();
    for (gp, l, ti) in [
        (0.1, 40.0, 4.0),
        (0.1, 40.0, 2.0),
        (0.02, 25.0, 6.0),
        (0.3, 8.0, 4.0),
        (0.005, 25.0, 4.0),
        (0.01, 30.0, 8.0),
        (0.5, 60.0, 3.0),
    ] {
        let i = hs(gp, l, ti);
        let r = hart_smith(&i).unwrap();
        states.push(r.state);
        let (co, ci) = (70_000.0 * 2.0, 35_000.0 * ti);
        let q = 0.5 * r.strength;
        let (c1, c2) = if ci < co { (co, ci) } else { (ci, co) };
        let ge = 30.0 / 1000.0;
        let de = 0.15 * ge;
        let lam = 1.0 / c1 + 1.0 / c2;
        let tau = |d: f64| 30.0 * (d / de).clamp(-1.0, 1.0);
        let n = 20_000;
        let h = l / n as f64;
        let run = |d0: f64| {
            let (mut d, mut s, mut max) = (d0, -q / c1, d0);
            for _ in 0..n {
                let k1 = (s, lam * tau(d));
                let k2 = (s + 0.5 * h * k1.1, lam * tau(d + 0.5 * h * k1.0));
                let k3 = (s + 0.5 * h * k2.1, lam * tau(d + 0.5 * h * k2.0));
                let k4 = (s + h * k3.1, lam * tau(d + h * k3.0));
                d += h / 6.0 * (k1.0 + 2.0 * k2.0 + 2.0 * k3.0 + k4.0);
                s += h / 6.0 * (k1.1 + 2.0 * k2.1 + 2.0 * k3.1 + k4.1);
                max = max.max(d);
            }
            (s, max)
        };
        if r.state == YieldState::FullOverlap {
            assert!((r.strength / (2.0 * 30.0 * l) - 1.0).abs() < 1e-12);
            continue;
        }
        // End slope grows with the starting slip; bisect on it.
        let (mut lo, mut hi) = (-de, de * (2.0 + gp / ge));
        for _ in 0..100 {
            let mid = 0.5 * (lo + hi);
            if run(mid).0 > q / c2 {
                hi = mid
            } else {
                lo = mid
            }
        }
        let max = run(0.5 * (lo + hi)).1;
        let want = de * (1.0 + gp / ge);
        assert!(
            (max / want - 1.0).abs() < 1e-3,
            "gp {gp} L {l} ti {ti} {:?}: {max} {want}",
            r.state
        );
    }
    for s in [
        YieldState::OneEnd,
        YieldState::BothEnds,
        YieldState::FullOverlap,
    ] {
        assert!(states.contains(&s), "{s:?} not exercised: {states:?}");
    }
}

#[test]
fn hart_smith_monotonic_and_plateau() {
    for ti in [4.0, 2.0, 7.0] {
        let mut last = 0.0;
        for k in 0..60 {
            let p = hart_smith(&hs(0.005 * k as f64, 30.0, ti))
                .unwrap()
                .strength;
            assert!(p >= last - 1e-9, "gp step {k}: {p} < {last}");
            last = p;
        }
        for gp in [0.0, 0.05, 0.3] {
            let a = hart_smith(&hs(gp, 300.0, ti)).unwrap();
            let b = hart_smith(&hs(gp, 3000.0, ti)).unwrap();
            assert!((a.strength / b.strength - 1.0).abs() < 1e-9);
            assert!((b.strength / b.long_overlap_strength - 1.0).abs() < 1e-9);
        }
    }
    // Hart-Smith balanced plateau: P = sqrt(8 Ei ti ta τp (γe/2 + γp)).
    let r = hart_smith(&hs(0.1, 500.0, 4.0)).unwrap();
    let want = (8.0f64 * 70_000.0 * 4.0 * 0.15 * 30.0 * (0.015 + 0.1)).sqrt();
    assert!(
        (r.strength / want - 1.0).abs() < 1e-9,
        "{} {want}",
        r.strength
    );
}

#[test]
fn margins_and_invalid_input() {
    let mut a = BondAllowables::new(40.0, 20.0);
    a.adherend_ilt = Some(30.0);
    let f = Factors {
        safety: 1.0,
        fitting: 2.0,
    };
    let c = check_bond(10.0, 5.0, &a, f).unwrap();
    assert!((c.shear_margin.unwrap() - 1.0).abs() < 1e-12);
    assert!((c.peel_margin.unwrap() - 1.0).abs() < 1e-12);
    assert!((c.ilt_margin.unwrap() - 2.0).abs() < 1e-12);
    assert!((c.interaction_margin.unwrap() - (2f64.sqrt() - 1.0)).abs() < 1e-12);
    assert_eq!(c.ils_margin, None);
    let s = check_adherend(100.0, 150.0, 500.0, f).unwrap();
    assert!(s.margin.unwrap().abs() < 1e-12);

    let l = lap(LapKind::Single, 2.0, 2.0);
    assert!(volkersen(&VolkersenInput {
        adhesive_thickness: 0.0,
        ..l
    })
    .is_err());
    assert!(volkersen(&VolkersenInput {
        shear_modulus: -1.0,
        ..l
    })
    .is_err());
    assert!(volkersen(&lap(LapKind::Single, 0.0, 2.0)).is_err());
    assert!(goland_reissner(&GolandReissnerInput {
        overlap: 0.0,
        ..gr(1.0)
    })
    .is_err());
    assert!(goland_reissner(&gr(-1.0)).is_err());
    assert!(hart_smith(&hs(-0.1, 25.0, 4.0)).is_err());
    assert!(hart_smith(&hs(0.1, 25.0, 0.0)).is_err());
}
