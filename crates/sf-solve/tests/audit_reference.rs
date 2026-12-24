//! Numerical re-derivation of the recalled reference values V1 to V6 of
//! `docs/guide/theory/audit.md`. No solver is run, and no test evaluates the
//! formula it checks: each one solves the underlying differential equation.
//! Inputs are those of the benchmarks. Units: N, mm, t, s, K, mW. Run with
//! `-- --nocapture` to see every value.
//!
//! This checks the mathematics of the values, not that the books named in the
//! audit list print them.

use std::f64::consts::PI;

const E: f64 = 210000.0;
const NU: f64 = 0.3;
const RHO: f64 = 7.85e-9;

fn report(name: &str, computed: f64, recalled: f64) {
    let line = format!(
        "AUDIT {name}: computed {computed:.9}, recalled {recalled:.9}, difference {:+.3e}\n",
        computed - recalled
    );
    let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
}

fn close(name: &str, computed: f64, recalled: f64, tolerance: f64) {
    report(name, computed, recalled);
    assert!(
        (computed - recalled).abs() <= tolerance,
        "{name}: computed {computed}, recalled {recalled}, tolerance {tolerance}"
    );
}

/// Classical fourth-order Runge-Kutta from 0 to `length` in `steps` steps.
fn rk4<const N: usize>(
    mut y: [f64; N],
    length: f64,
    steps: u32,
    rate: impl Fn(f64, &[f64; N]) -> [f64; N],
) -> [f64; N] {
    let h = length / f64::from(steps);
    let shifted = |y: &[f64; N], k: &[f64; N], a: f64| std::array::from_fn(|i| y[i] + a * k[i]);
    for n in 0..steps {
        let x = h * f64::from(n);
        let k1 = rate(x, &y);
        let k2 = rate(x + h / 2.0, &shifted(&y, &k1, h / 2.0));
        let k3 = rate(x + h / 2.0, &shifted(&y, &k2, h / 2.0));
        let k4 = rate(x + h, &shifted(&y, &k3, h));
        y = std::array::from_fn(|i| y[i] + h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]));
    }
    y
}

/// The lowest positive root of `f`: march up in `step` until the sign changes,
/// then bisect. `step` must be smaller than the first root.
fn first_root(step: f64, f: impl Fn(f64) -> f64) -> f64 {
    let (mut low, sign) = (step, f(step).signum());
    let mut high = 2.0 * step;
    let mut tries = 0;
    while f(high).signum() == sign {
        low = high;
        high += step;
        tries += 1;
        assert!(tries < 10_000, "no sign change up to {high}");
    }
    for _ in 0..60 {
        let mid = 0.5 * (low + high);
        if f(mid).signum() == sign {
            low = mid;
        } else {
            high = mid;
        }
    }
    0.5 * (low + high)
}

// ---------------------------------------------------------------- V1

#[derive(Clone, Copy)]
enum ShearColumn {
    /// The shear force is P resolved normal to the deflected axis.
    Engesser,
    /// The shear force is P resolved along the cross-section.
    Haringx,
}

/// Critical load of the `solid_block` column (fixed-free, shear-deformable),
/// shooting on the deflection `w` and the section rotation `psi`.
fn shear_column(theory: ShearColumn, length: f64, ei: f64, shear: f64) -> f64 {
    let euler_scale = ei / (length * length);
    first_root(0.2 * euler_scale, |p| {
        // Fixed end: w = 0, psi = 0. Tip deflection taken as 1.
        let end = rk4([0.0, 0.0], length, 1000, |_, &[w, psi]| {
            // Shear law: shear (w' - psi) = P w' (Engesser) or P psi (Haringx).
            let slope = match theory {
                ShearColumn::Engesser => shear * psi / (shear - p),
                ShearColumn::Haringx => psi * (1.0 + p / shear),
            };
            // Moment of the tip load about the cut: EI psi' = P (1 - w).
            [slope, p * (1.0 - w) / ei]
        });
        // The assumed tip deflection must come out again.
        end[0] - 1.0
    })
}

#[test]
fn v1_engesser_column() {
    // Block 100 x 20 x 20, as in fixtures/README.md.
    let (length, side) = (100.0_f64, 20.0_f64);
    let ei = E * side.powi(4) / 12.0;
    let shear = 5.0 / 6.0 * E / (2.0 * (1.0 + NU)) * side * side;
    let engesser = shear_column(ShearColumn::Engesser, length, ei, shear);
    let haringx = shear_column(ShearColumn::Haringx, length, ei, shear);

    let euler = PI * PI * ei / (4.0 * length * length);
    // RK4 and bisection are good to about 1e-11 relative; achieved: below 1e-5 N.
    close(
        "V1 Engesser formula (N)",
        engesser,
        euler / (1.0 + euler / shear),
        1e-9 * euler,
    );
    // The quoted figures are kN to one decimal.
    close("V1 Engesser (kN)", engesser / 1000.0, 673.6, 0.05);
    close("V1 Haringx (kN)", haringx / 1000.0, 674.0, 0.1);
    // The two theories are different: Haringx must not pass as Engesser.
    assert!(haringx - engesser > 400.0);
}

// ---------------------------------------------------------------- V2

/// Tip deflection and shortening over the length of a cantilever with a dead
/// end load, `load` = P L^2 / (E I). Inextensible elastica of unit length.
fn elastica(load: f64) -> (f64, f64) {
    // State: slope, curvature, x, deflection. theta'' = -load cos(theta).
    let integrate = |curvature: f64| {
        rk4([0.0, curvature, 0.0, 0.0], 1.0, 2000, |_, y| {
            [y[1], -load * y[0].cos(), y[0].cos(), y[0].sin()]
        })
    };
    // Shoot on the root curvature until the tip is free of moment. It lies
    // between 0 and `load`, the value of small deflections.
    let (mut low, mut high) = (0.0, load);
    assert!(integrate(low)[1] < 0.0 && integrate(high)[1] > 0.0);
    for _ in 0..60 {
        let mid = 0.5 * (low + high);
        if integrate(mid)[1] < 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    let [_, _, x, deflection] = integrate(0.5 * (low + high));
    (deflection, 1.0 - x)
}

#[test]
fn v2_elastica_cantilever() {
    // P L^2 / (E I) = 1 and 3, as in `large_deflection_cantilever`.
    for (load, across, along) in [(1.0, 0.30172, 0.05643), (3.0, 0.60325, 0.25442)] {
        let (deflection, shortening) = elastica(load);
        // Half a unit of the fifth decimal, the precision quoted. Achieved:
        // at most 3.5e-6 (deflection at load 3).
        close(
            &format!("V2 deflection/L, load {load}"),
            deflection,
            across,
            5e-6,
        );
        close(
            &format!("V2 shortening/L, load {load}"),
            shortening,
            along,
            5e-6,
        );
    }
}

// ---------------------------------------------------------------- V3

/// One theta-scheme step (1 backward Euler, 0.5 Crank-Nicolson) of the wall.
/// `u[0]` is the held face, the last entry the insulated one. `r` is
/// alpha dt / dx^2.
fn conduct(u: &mut [f64], r: f64, theta: f64) {
    let n = u.len() - 1;
    let (a, b) = (theta * r, (1.0 - theta) * r);
    let mut upper = vec![0.0; n + 1];
    let mut rhs = vec![0.0; n + 1];
    rhs[0] = u[0];
    // Thomas algorithm. At the insulated face the mirror node doubles the
    // coupling to the neighbour inside.
    for i in 1..=n {
        let (below, right) = if i == n {
            (2.0, u[n - 1])
        } else {
            (1.0, u[i + 1])
        };
        let above = if i == n { 0.0 } else { 1.0 };
        let left = if i == n { 0.0 } else { u[i - 1] };
        let explicit = if i == n {
            u[n] + 2.0 * b * (right - u[n])
        } else {
            u[i] + b * (left - 2.0 * u[i] + right)
        };
        let pivot = 1.0 + 2.0 * a + below * a * upper[i - 1];
        upper[i] = -above * a / pivot;
        rhs[i] = (explicit + below * a * rhs[i - 1]) / pivot;
    }
    u[n] = rhs[n];
    for i in (1..n).rev() {
        u[i] = rhs[i] - upper[i] * u[i + 1];
    }
}

/// Insulated-face temperature at 100 s and 200 s on `cells` cells, with time
/// steps refined together with the cells.
fn wall(cells: u32) -> [f64; 2] {
    let (length, k, c, t1) = (100.0, 45.0, 4.6e8, 100.0);
    let steps = cells; // per 100 s
    let dx = length / f64::from(cells);
    let dt = 100.0 / f64::from(steps);
    let r = k / (RHO * c) * dt / (dx * dx);
    let mut u = vec![0.0; cells as usize + 1];
    u[0] = t1;
    // The face jumps at t = 0, which makes plain Crank-Nicolson ring. Two
    // backward Euler half steps first (Rannacher) keep second order.
    conduct(&mut u, r / 2.0, 1.0);
    conduct(&mut u, r / 2.0, 1.0);
    for _ in 1..steps {
        conduct(&mut u, r, 0.5);
    }
    let first = u[u.len() - 1];
    for _ in 0..steps {
        conduct(&mut u, r, 0.5);
    }
    [first, u[u.len() - 1]]
}

#[test]
fn v3_slab_transient_conduction() {
    let [coarse, middle, fine] = [400, 800, 1600].map(wall);
    for (i, (t, recalled)) in [(100, 9.0343), (200, 31.3290)].into_iter().enumerate() {
        // Richardson extrapolation of a second-order scheme.
        let value = (4.0 * fine[i] - middle[i]) / 3.0;
        let previous = (4.0 * middle[i] - coarse[i]) / 3.0;
        assert!((value - previous).abs() < 1e-6, "not converged at {t} s");
        // Half a unit of the fourth decimal. Achieved: at most 1.5e-5.
        close(&format!("V3 face at {t} s"), value, recalled, 5e-5);
    }
}

// ---------------------------------------------------------------- V4, V5

/// First frequency (Hz) of a pinned-pinned Euler-Bernoulli beam under an axial
/// tension, shooting on EI w'''' - T w'' = m omega^2 w.
fn pinned_frequency(length: f64, ei: f64, mass: f64, tension: f64) -> f64 {
    // Far below the first root: a tenth of the root of EI / (m L^4).
    let step = 0.1 * (ei / mass).sqrt() / (length * length);
    let omega = first_root(step, |omega| {
        // Two solutions that satisfy w = w'' = 0 at x = 0; a combination of
        // them does so at x = L when this determinant vanishes.
        let [a, b] = [[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]].map(|start| {
            rk4(start, length, 1000, |_, &[w, w1, w2, w3]| {
                [w1, w2, w3, (tension * w2 + mass * omega * omega * w) / ei]
            })
        });
        a[0] * b[2] - b[0] * a[2]
    });
    omega / (2.0 * PI)
}

/// The beam of `prestressed_modes_of_a_pinned_beam`: length 1000, square 10.
#[test]
fn v4_v5_pinned_beam_frequencies() {
    let (length, side) = (1000.0_f64, 10.0_f64);
    let inertia = side.powi(4) / 12.0;
    let (ei, mass) = (E * inertia, RHO * side * side);
    let euler = PI * PI * ei / (length * length);
    let recalled = PI / (2.0 * length * length) * (ei / mass).sqrt();

    // RK4 with 1000 steps is good to about 1e-11 relative. Achieved: below
    // 1e-9 Hz for both.
    let free = pinned_frequency(length, ei, mass, 0.0);
    close("V4 f1 (Hz)", free, recalled, 1e-8 * recalled);
    let tensioned = pinned_frequency(length, ei, mass, euler);
    close(
        "V5 f1 at tension = Euler load (Hz)",
        tensioned,
        recalled * 2.0f64.sqrt(),
        1e-8 * recalled,
    );
}

// ---------------------------------------------------------------- V6

/// Critical end load of the cantilever, shooting on the twist `phi`:
/// phi'' + (P (L - x))^2 / (E Iz G J) phi = 0, phi(0) = 0, phi'(L) = 0.
fn lateral_end_load(length: f64, stiffness: f64) -> f64 {
    first_root(0.5 * stiffness.sqrt() / (length * length), |p| {
        rk4([0.0, 1.0], length, 2000, |x, &[phi, rate]| {
            let moment = p * (length - x);
            [rate, -moment * moment / stiffness * phi]
        })[1]
    })
}

/// The same with a uniform bending moment (end moment).
fn lateral_end_moment(length: f64, stiffness: f64) -> f64 {
    first_root(0.2 * stiffness.sqrt() / length, |m| {
        rk4([0.0, 1.0], length, 2000, |_, &[phi, rate]| {
            [rate, -m * m / stiffness * phi]
        })[1]
    })
}

/// Saint-Venant torsion constant of a `b` x `h` rectangle, `b <= h`.
fn torsion_constant(b: f64, h: f64) -> f64 {
    let sum: f64 = (0..20)
        .map(|i| f64::from(2 * i + 1))
        .map(|n| (n * PI * h / (2.0 * b)).tanh() / n.powi(5))
        .sum();
    b.powi(3) * h / 3.0 * (1.0 - 192.0 / PI.powi(5) * b / h * sum)
}

#[test]
fn v6_lateral_torsional_coefficients() {
    // Unit length and unit E Iz G J leave the bare coefficients.
    // 4.013 is quoted to the third decimal. Achieved: 4.01260, 4.0e-4 below.
    close("V6 end load", lateral_end_load(1.0, 1.0), 4.013, 5e-4);
    // RK4 and bisection: achieved below 1e-12.
    close(
        "V6 end moment",
        lateral_end_moment(1.0, 1.0),
        PI / 2.0,
        1e-9,
    );
}

/// The "Textbook" column of the lateral-torsional table in BENCHMARKS.md:
/// length 100, height 20, width 4 or 20, factors on 100 N and on 1e5 N mm.
/// The table does not say which J it used; the Saint-Venant value fits.
#[test]
fn v6_lateral_torsional_benchmark_figures() {
    let (length, height) = (100.0, 20.0_f64);
    let g = E / (2.0 * (1.0 + NU));
    let stiffness = |b: f64| E * height * b.powi(3) / 12.0 * g * torsion_constant(b, height);
    let slender = stiffness(4.0);
    // Tolerances are half a unit of the last digit printed in the table.
    close(
        "V6 b=4 end load factor",
        lateral_end_load(length, slender) / 100.0,
        104.0,
        0.5,
    );
    close(
        "V6 b=4 end moment factor",
        lateral_end_moment(length, slender) / 1e5,
        4.08,
        0.005,
    );
    close(
        "V6 b=20 end moment factor",
        lateral_end_moment(length, stiffness(20.0)) / 1e5,
        354.0,
        0.5,
    );
}
