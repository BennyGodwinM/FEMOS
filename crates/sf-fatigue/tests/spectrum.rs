use sf_fatigue::spectrum::*;

const E1049: [f64; 9] = [-2.0, 1.0, -3.0, 5.0, -1.0, 3.0, -4.0, 4.0, -2.0];

/// ASTM E1049 three-point rainflow, stepped by hand. Points A..I are the
/// sequence; S is the starting point; X is the newest range, Y the one before.
///
/// read A,B,C: X=|BC|=4, Y=|AB|=3, X>=Y, Y holds S  -> half A-B (3); S=B
/// read D:     X=|CD|=8, Y=|BC|=4, Y holds S        -> half B-C (4); S=C
/// read E,F:   X<Y each time (6<8, 4<6)
/// read G:     X=|FG|=7, Y=|EF|=4                    -> full E-F (4)
///             then X=|DG|=9, Y=|CD|=8, Y holds S    -> half C-D (8); S=D
/// read H,I:   X<Y each time (8<9, 6<8)
/// residue:    half D-G (9), half G-H (8), half H-I (6)
///
/// Totals: 3:0.5, 4:1.5 (0.5 + 1), 6:0.5, 8:1.0, 9:0.5.
#[test]
fn rainflow_e1049_worked_example() {
    for method in [RainflowMethod::ThreePoint, RainflowMethod::FourPoint] {
        let r = rainflow(&E1049, method).unwrap();
        for (range, count) in [(3.0, 0.5), (4.0, 1.5), (6.0, 0.5), (8.0, 1.0), (9.0, 0.5)] {
            assert_eq!(r.count_of_range(range, 1e-12), count, "{method:?} {range}");
        }
        let total: f64 = r.cycles.iter().map(|c| c.count).sum();
        assert_eq!(total, 4.0);
        let full = r.cycles.iter().find(|c| c.count == 1.0).unwrap();
        assert_eq!((full.range, full.mean), (4.0, 1.0));
    }
}

fn pseudo_random(n: usize) -> Vec<f64> {
    let mut x = 12345u64;
    (0..n)
        .map(|_| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((x >> 33) % 41) as f64 - 20.0
        })
        .collect()
}

/// Every excursion of the history is traversed by exactly one half cycle:
/// sum of 2 * count * range equals the path length.
#[test]
fn rainflow_conserves_the_path_length() {
    for history in [E1049.to_vec(), pseudo_random(500)] {
        let path: f64 = turning_points(&history)
            .unwrap()
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .sum();
        for method in [RainflowMethod::ThreePoint, RainflowMethod::FourPoint] {
            let r = rainflow(&history, method).unwrap();
            let counted: f64 = r.cycles.iter().map(|c| 2.0 * c.count * c.range).sum();
            assert!((counted - path).abs() < 1e-9, "{method:?} {counted} {path}");
        }
    }
}

#[test]
fn rainflow_is_invariant_to_a_constant_offset() {
    let history = pseudo_random(300);
    let shifted: Vec<f64> = history.iter().map(|x| x + 1000.0).collect();
    for method in [RainflowMethod::ThreePoint, RainflowMethod::FourPoint] {
        let a = rainflow(&history, method).unwrap().cycles;
        let b = rainflow(&shifted, method).unwrap().cycles;
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!((x.range, x.count), (y.range, y.count));
            assert!((y.mean - x.mean - 1000.0).abs() < 1e-9);
        }
    }
}

#[test]
fn repeating_history_gives_only_full_cycles() {
    let r = rainflow(&E1049, RainflowMethod::Repeating).unwrap();
    assert!(r.cycles.iter().all(|c| c.count == 1.0));
    // Largest cycle spans the whole history.
    let largest = r.cycles.iter().map(|c| c.range).fold(0.0, f64::max);
    assert_eq!(largest, 9.0);
}

#[test]
fn turning_points_and_gate() {
    let t = turning_points(&[0.0, 1.0, 2.0, 2.0, 1.0, 1.5, 3.0]).unwrap();
    assert_eq!(t, vec![0.0, 2.0, 1.0, 3.0]);
    let g = gate_filter(&[0.0, 10.0, 9.0, 9.5, 0.0, 10.0], 2.0).unwrap();
    assert_eq!(g, vec![0.0, 10.0, 0.0, 10.0]);
    assert!(turning_points(&[f64::NAN]).is_err());
}

/// Forward: 2-4 is counted inside 5-1; backwards from the end: 1-5.
#[test]
fn range_pair_counts() {
    let r = range_pair(&[0.0, 5.0, 2.0, 4.0, 1.0]).unwrap();
    let got: Vec<(f64, f64)> = r.cycles.iter().map(|c| (c.range, c.mean)).collect();
    assert_eq!(got, vec![(2.0, 3.0), (4.0, 3.0)]);
    assert_eq!(r.residue, vec![0.0]);
}
#[test]
fn level_crossing_counts() {
    let h = [0.0, 3.0, -3.0, 2.0, 0.0];
    let levels = [-2.0, 0.0, 1.0, 2.5];
    let c = level_crossings(&h, &levels, 0.0, CrossingRule::AwayFromReference).unwrap();
    let counts: Vec<f64> = c.iter().map(|l| l.count).collect();
    // -2: one falling; 0: rising at the start and from -3; 1: two rising; 2.5: one.
    assert_eq!(counts, vec![1.0, 2.0, 2.0, 1.0]);
}

#[test]
fn spectrum_operations_and_exceedance() {
    let s = [
        LoadCycle {
            max: 10.0,
            min: 0.0,
            count: 2.0,
        },
        LoadCycle {
            max: 6.0,
            min: 4.0,
            count: 100.0,
        },
    ];
    let scaled = scale(&s, -2.0, 0.0).unwrap();
    assert_eq!((scaled[0].max, scaled[0].min), (0.0, -20.0));
    let t = truncate(&s, 3.0).unwrap();
    assert_eq!((t.kept.len(), t.removed_count), (1, 100.0));
    let c = clip(&s, 1.0, 8.0).unwrap();
    assert_eq!((c[0].max, c[0].min), (8.0, 1.0));
    assert_eq!(repeat(&s, 3.0).unwrap()[1].count, 300.0);
    let e = exceedance(&s, ExceedanceOf::Maximum).unwrap();
    assert_eq!((e[0].level, e[0].cumulative), (10.0, 2.0));
    assert_eq!((e[1].level, e[1].cumulative), (6.0, 102.0));
}
