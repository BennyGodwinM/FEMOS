use sf_joints::boltgroup::*;

/// Small deterministic generator, uniform in [-1, 1].
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// Resultant computed here, independently of the crate's own equilibrium values.
#[test]
fn random_patterns_are_in_equilibrium() {
    let mut r = Rng(12345);
    for case in 0..500 {
        let n = 3 + case % 10;
        let f: Vec<GroupFastener> = (0..n)
            .map(|_| GroupFastener {
                x: 100.0 * r.next(),
                y: 40.0 * r.next(),
                shear_weight: 1.5 + r.next(),
                tension_weight: 1.5 + r.next(),
            })
            .collect();
        let load = GroupLoad {
            force: [1e3 * r.next(), 1e3 * r.next(), 1e3 * r.next()],
            moment: [1e4 * r.next(), 1e4 * r.next(), 1e4 * r.next()],
            point: [200.0 * r.next(), 200.0 * r.next(), 20.0 * r.next()],
        };
        let g = solve_bolt_group(&f, &load).unwrap();
        let mut sum = [0.0; 6];
        for (p, s) in f.iter().zip(&g.shares) {
            let v = [s.shear[0], s.shear[1], s.tension];
            let a = [p.x - load.point[0], p.y - load.point[1], -load.point[2]];
            for i in 0..3 {
                sum[i] += v[i];
                sum[3 + i] += a[(i + 1) % 3] * v[(i + 2) % 3] - a[(i + 2) % 3] * v[(i + 1) % 3];
            }
        }
        for i in 0..3 {
            // Relative to the size of the loads carried.
            assert!(
                (sum[i] - load.force[i]).abs() < 1e-9 * 1e3,
                "case {case} F{i}"
            );
            assert!(
                (sum[3 + i] - load.moment[i]).abs() < 1e-9 * 3e5,
                "case {case} M{i}"
            );
            assert!(g.equilibrium.force_residual[i].abs() < 1e-6);
            assert!(g.equilibrium.moment_residual[i].abs() < 3e-4);
        }
    }
}

fn square() -> Vec<GroupFastener> {
    [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
        .iter()
        .map(|&(x, y)| GroupFastener::new(10.0 * x + 5.0, 10.0 * y - 3.0))
        .collect()
}

#[test]
fn pure_torque_on_four_bolts() {
    let t = 1000.0;
    let g = solve_bolt_group(
        &square(),
        &GroupLoad {
            moment: [0.0, 0.0, t],
            ..Default::default()
        },
    )
    .unwrap();
    let r = 200f64.sqrt();
    assert_eq!(g.shear_centroid, [5.0, -3.0]);
    assert!((g.polar_inertia - 800.0).abs() < 1e-9);
    for (p, s) in square().iter().zip(&g.shares) {
        assert!((s.shear_resultant - t / (4.0 * r)).abs() < 1e-9);
        let radial = (p.x - 5.0) * s.shear[0] + (p.y + 3.0) * s.shear[1];
        assert!(radial.abs() < 1e-9);
        let turn = (p.x - 5.0) * s.shear[1] - (p.y + 3.0) * s.shear[0];
        assert!(turn > 0.0);
    }
}

#[test]
fn eccentric_shear_and_bending_hand_case() {
    // Fz = 400 and Mx = 800 about the centroid of a 20 x 20 square:
    // T = 100 ± 800*10/400 = 100 ± 20.
    let load = GroupLoad {
        force: [0.0, 400.0, 400.0],
        moment: [800.0, 0.0, 0.0],
        point: [15.0, -3.0, 0.0],
    };
    let g = solve_bolt_group(&square(), &load).unwrap();
    // Offset 10 in x: torsion 400*10 = 4000; My = -10*400 = -4000 adds tension at +x.
    assert!((g.torsion - 4000.0).abs() < 1e-9);
    assert!((g.shares[0].tension - (100.0 + 20.0 + 100.0)).abs() < 1e-9);
    assert!((g.shares[2].tension - (100.0 - 20.0 - 100.0)).abs() < 1e-9);
    // Bolt 0: direct (0,100), torsional 4000/800 * (-10, 10).
    assert!(
        (g.shares[0].shear[0] + 50.0).abs() < 1e-9 && (g.shares[0].shear[1] - 150.0).abs() < 1e-9
    );
    assert_eq!(g.max_tension, 0);
}

#[test]
fn degenerate_patterns() {
    let line = [GroupFastener::new(0.0, 0.0), GroupFastener::new(10.0, 10.0)];
    // Bending normal to the line is reacted as a couple, about it is not.
    let ok = GroupLoad {
        moment: [100.0, -100.0, 0.0],
        point: [5.0, 5.0, 0.0],
        ..Default::default()
    };
    let g = solve_bolt_group(&line, &ok).unwrap();
    assert!((g.shares[1].tension - 10.0).abs() < 1e-9 && (g.shares[0].tension + 10.0).abs() < 1e-9);
    assert!(g.equilibrium.moment_residual.iter().all(|v| v.abs() < 1e-9));
    let bad = GroupLoad {
        moment: [100.0, 100.0, 0.0],
        ..ok
    };
    assert!(solve_bolt_group(&line, &bad).is_err());
    let one = [GroupFastener::new(1.0, 2.0)];
    let at = GroupLoad {
        force: [1.0, 2.0, 3.0],
        point: [1.0, 2.0, 0.0],
        ..Default::default()
    };
    assert_eq!(solve_bolt_group(&one, &at).unwrap().shares[0].tension, 3.0);
    let twist = GroupLoad {
        moment: [0.0, 0.0, 1.0],
        ..at
    };
    assert!(solve_bolt_group(&one, &twist).is_err());
    assert!(solve_bolt_group(&[], &at).is_err());
    let mut zero = one;
    zero[0].shear_weight = 0.0;
    assert!(solve_bolt_group(&zero, &at).is_err());
    let mut no_tension = square();
    no_tension.iter_mut().for_each(|p| p.tension_weight = 0.0);
    assert!(solve_bolt_group(&no_tension, &at).is_err());
}
