//! Closed-form and cross-solver benchmarks through the whole chain: deck
//! written, solver run, results read back.

mod common;

use common::*;
use sf_model::results::names;

fn check(name: &str) {
    let mystran = config("mystran");
    let calculix = config("calculix");
    if mystran.is_none() && calculix.is_none() {
        return;
    }
    for case in cases().iter().filter(|c| c.name == name) {
        let row = run_case(case, mystran.as_ref(), calculix.as_ref());
        assert!(
            row.pass,
            "{name} {}: closed form {}, MYSTRAN {:?}, CalculiX {:?}",
            row.quantity, row.closed, row.mystran, row.calculix
        );
    }
}

#[test]
fn beam_cantilever() {
    check("beam_cantilever");
}

/// Statics, modes and buckling.
#[test]
fn plate_cantilever() {
    check("plate_cantilever");
}

/// CalculiX on promoted shells, against closed form.
#[test]
fn plate_pressure() {
    check("plate_pressure");
}

#[test]
fn solid_block() {
    check("solid_block");
}

#[test]
fn solid_block_tet() {
    check("solid_block_tet");
}

/// The mixed frame has no closed form and the solvers disagree on it; on
/// MYSTRAN its reactions must still carry its weight (fixtures README).
#[test]
fn mixed_weight_on_mystran() {
    let Some(mystran) = config("mystran") else {
        return;
    };
    let (model, analysis) = fixture("mixed", "mixed_static");
    let outcome = solve(&mystran, &model, &analysis, Default::default());
    let total: f64 = outcome.results.sets[0]
        .vector(names::CF3)
        .map_or(0.0, |v| v.values.iter().sum());
    assert!((total - 118.36).abs() < 0.05, "reactions {total}");
}

/// The evidence for promoting shells by default, held: on every quantity the
/// quadratic solve is at least as near the reference.
#[test]
fn quadratic_shells_are_never_further_from_the_reference() {
    let Some(calculix) = config("calculix") else {
        return;
    };
    for r in shell_rows(&calculix) {
        assert!(
            r.not_worse(),
            "{} {}: reference {}, linear {}, quadratic {}",
            r.name,
            r.quantity,
            r.reference,
            r.linear,
            r.quadratic
        );
    }
}

/// The v2 column again, this time imported from the CalculiX deck, so that the
/// other reader is in the chain too: both writers, both solvers, both result
/// readers.
#[test]
fn solid_column_imported_from_calculix() {
    let path = root().join("fixtures/solid_block/solid_block_buckling_v2.inp");
    let model = sf_calculix::read_inp_file(&path).unwrap().model;
    let analysis = model.analyses.values().next().unwrap().clone();
    for (key, low, high) in [("mystran", 668.0, 704.0), ("calculix", 670.0, 682.0)] {
        let Some(config) = config(key) else { continue };
        let outcome = solve(&config, &model, &analysis, cross_settings());
        let factor = buckling_factor(&outcome.results, 1);
        assert!(factor > low && factor < high, "{key}: {factor}");
    }
}
