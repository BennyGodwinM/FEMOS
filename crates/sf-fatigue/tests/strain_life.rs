use sf_fatigue::strain_life::*;

const CURVE: CyclicCurve = CyclicCurve {
    e: 200_000.0,
    k: 1200.0,
    n: 0.2,
};
const SL: StrainLife = StrainLife {
    sf: 900.0,
    b: -0.1,
    ef: 0.5,
    c: -0.6,
};

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-12), "{a} != {b}");
}

#[test]
fn ramberg_osgood_round_trip() {
    for s in [-600.0, -10.0, 0.0, 250.0, 800.0] {
        close(CURVE.stress(CURVE.strain(s).unwrap()).unwrap(), s, 1e-10);
    }
}

#[test]
fn neuber_solution_lies_on_the_curve_and_the_hyperbola() {
    for s in [10.0, 150.0, 400.0, -300.0] {
        let p = CURVE.notch(NotchRule::Neuber, 3.0, s).unwrap();
        close(p.stress * p.strain, (3.0 * s).powi(2) / CURVE.e, 1e-10);
        close(p.strain, CURVE.strain(p.stress).unwrap(), 1e-12);
        assert_eq!(p.stress.signum(), s.signum());
    }
}

#[test]
fn glinka_solution_balances_strain_energy_and_is_below_neuber() {
    let n = CURVE.notch(NotchRule::Neuber, 3.0, 300.0).unwrap();
    let g = CURVE.notch(NotchRule::Glinka, 3.0, 300.0).unwrap();
    let w = g.stress.powi(2) / (2.0 * CURVE.e)
        + g.stress / (CURVE.n + 1.0) * (g.stress / CURVE.k).powf(1.0 / CURVE.n);
    close(w, 900.0f64.powi(2) / (2.0 * CURVE.e), 1e-10);
    close(g.strain, CURVE.strain(g.stress).unwrap(), 1e-12);
    assert!(g.strain < n.strain);
}

#[test]
fn symmetric_cycle_gives_a_closed_symmetric_loop() {
    for rule in [NotchRule::Neuber, NotchRule::Glinka] {
        let t = track(CURVE, rule, 2.5, &[300.0, -300.0, 300.0]).unwrap();
        let (a, b, c) = (
            t.reversals[0].local,
            t.reversals[1].local,
            t.reversals[2].local,
        );
        close(b.stress, -a.stress, 1e-10);
        close(b.strain, -a.strain, 1e-10);
        close(c.stress, a.stress, 1e-10);
        close(c.strain, a.strain, 1e-10);
        assert_eq!(t.loops.len(), 1);
        assert_eq!(t.loops[0].count, 1.0);
        assert!(t.loops[0].mean_stress.abs() < 1e-9);
        close(t.loops[0].strain_amplitude, a.strain, 1e-10);
    }
}

#[test]
fn material_memory_returns_to_the_outer_loop() {
    // Inner loop 100 <-> -50 inside 300 <-> -300.
    let t = track(
        CURVE,
        NotchRule::Neuber,
        2.5,
        &[300.0, -300.0, 100.0, -50.0, 300.0],
    )
    .unwrap();
    assert_eq!(t.loops.len(), 2);
    assert!(t.loops.iter().all(|l| l.count == 1.0));
    let (first, last) = (t.reversals[0].local, t.reversals[4].local);
    close(last.stress, first.stress, 1e-10);
    close(last.strain, first.strain, 1e-10);
    // Passing the mirror of the first reversal rejoins the initial curve.
    let t = track(CURVE, NotchRule::Neuber, 2.5, &[100.0, -300.0]).unwrap();
    let virgin = CURVE.notch(NotchRule::Neuber, 2.5, -300.0).unwrap();
    close(t.reversals[1].local.strain, virgin.strain, 1e-12);
}

#[test]
fn elastic_limit_reproduces_basquin() {
    let strain = 2e-4;
    let life = SL
        .life(CURVE.e, strain, 0.0, 0.0, StrainMeanStress::None)
        .unwrap();
    let basquin = (strain * CURVE.e / SL.sf).powf(1.0 / SL.b);
    // The remaining plastic strain is 2e-5 of the total, 2e-4 of the life.
    close(life.reversals.unwrap(), basquin, 5e-4);
    // Through the notch analysis with a tiny load.
    let r = block_life(
        CURVE,
        SL,
        NotchRule::Neuber,
        1.0,
        &[40.0, -40.0],
        StrainMeanStress::None,
        1.0,
        1.0,
    )
    .unwrap();
    let cycles = 0.5 * (40.0f64 / SL.sf).powf(1.0 / SL.b);
    // The notch solution keeps a little plasticity, hence the wider band.
    close(r.miner.blocks_to_failure.unwrap(), cycles, 2e-3);
}

#[test]
fn life_solutions_satisfy_their_equations() {
    let (ea, sm, smax) = (0.005, 100.0, 500.0);
    for form in [
        StrainMeanStress::None,
        StrainMeanStress::Morrow,
        StrainMeanStress::ModifiedMorrow,
        StrainMeanStress::Swt,
    ] {
        let x = SL
            .life(CURVE.e, ea, sm, smax, form)
            .unwrap()
            .reversals
            .unwrap();
        let (el, pl) = (x.powf(SL.b), x.powf(SL.c));
        let k = (SL.sf - sm) / SL.sf;
        match form {
            StrainMeanStress::None => close(SL.sf / CURVE.e * el + SL.ef * pl, ea, 1e-10),
            StrainMeanStress::Morrow => close((SL.sf - sm) / CURVE.e * el + SL.ef * pl, ea, 1e-10),
            StrainMeanStress::ModifiedMorrow => close(
                (SL.sf - sm) / CURVE.e * el + SL.ef * k.powf(SL.c / SL.b) * pl,
                ea,
                1e-10,
            ),
            StrainMeanStress::Swt => close(
                SL.sf * SL.sf / CURVE.e * el * el + SL.sf * SL.ef * el * pl,
                smax * ea,
                1e-10,
            ),
        }
    }
    let t = SL.transition_reversals(CURVE.e).unwrap();
    let (e, p) = SL.strain_parts(CURVE.e, t).unwrap();
    close(e, p, 1e-10);
    assert!(SL
        .life(CURVE.e, 0.005, 1000.0, 1000.0, StrainMeanStress::Morrow)
        .is_err());
    let harmless = SL
        .life(CURVE.e, 0.005, -500.0, -1.0, StrainMeanStress::Swt)
        .unwrap();
    assert_eq!(harmless.cycles, None);
}
