//! The solver-weakness rules of `CheckRules`. The deck and pre-flight tests need
//! no solver; the last one runs CalculiX.

mod common;

use common::*;
use sf_model::{AnalysisKind, Model, ResultKind};
use sf_solve::*;

fn issues(solver: &str, model: &Model, kind: AnalysisKind, checks: CheckRules) -> Vec<String> {
    let chosen = Registry::builtin().get(solver).unwrap();
    let settings = JobSettings {
        checks,
        ..JobSettings::default()
    };
    preflight_with(
        chosen.as_ref(),
        model,
        &analysis(solver, kind),
        &SolverConfig::default(),
        &settings,
    )
    .into_iter()
    .map(|i| i.message)
    .collect()
}

fn warned(found: &[String], rule: &str) -> bool {
    found.iter().any(|m| m.contains(rule))
}

fn buckling(count: u32) -> AnalysisKind {
    AnalysisKind::Buckling { count }
}

#[test]
fn mystran_solid_buckling_is_warned_and_can_be_switched_off() {
    let solid = block(2, 1, 1);
    let rules = CheckRules::default();
    let found = issues("mystran", &solid, buckling(5), rules);
    assert!(warned(&found, MYSTRAN_SOLID_BUCKLING), "{found:?}");
    let off = CheckRules {
        mystran_solid_buckling: false,
        ..rules
    };
    let found = issues("mystran", &solid, buckling(5), off);
    assert!(!warned(&found, MYSTRAN_SOLID_BUCKLING));
    let found = issues("mystran", &solid, AnalysisKind::Static, rules);
    assert!(!warned(&found, MYSTRAN_SOLID_BUCKLING));
    let found = issues("calculix", &solid, buckling(5), rules);
    assert!(!warned(&found, MYSTRAN_SOLID_BUCKLING));
    let (plate, _) = fixture("plate_cantilever", "plate_cantilever_buckling");
    let found = issues("mystran", &plate, buckling(5), rules);
    assert!(!warned(&found, MYSTRAN_SOLID_BUCKLING));
}

#[test]
fn few_calculix_modes_are_raised_or_warned() {
    let model = block(2, 1, 1);
    let calculix = Registry::builtin().get("calculix").unwrap();
    let deck = |count: u32, checks: CheckRules| {
        let settings = JobSettings {
            checks,
            ..JobSettings::default()
        };
        let a = analysis("calculix", buckling(count));
        deck_for(calculix.as_ref(), &model, &a, &settings)
            .unwrap()
            .0
    };
    let asked_of_solver = |text: &str| -> u32 {
        let mut lines = text.lines().skip_while(|l| !l.starts_with("*BUCKLE"));
        let count = lines.nth(1).unwrap().split(',').next().unwrap();
        count.trim().parse().unwrap()
    };
    let rules = CheckRules::default();
    let off = CheckRules {
        calculix_request_min_modes: false,
        ..rules
    };
    let silent = CheckRules {
        calculix_few_buckling_modes: false,
        ..off
    };

    let raised = deck(1, rules);
    assert_eq!(asked_of_solver(&raised.text), CALCULIX_MIN_BUCKLING_MODES);
    assert!(warned(&raised.warnings, CALCULIX_FEW_BUCKLING_MODES));
    assert_eq!(asked_of_solver(&deck(1, off).text), 1);
    assert_eq!(asked_of_solver(&deck(9, rules).text), 9);
    let ten = CheckRules {
        calculix_min_buckling_modes: 10,
        ..rules
    };
    assert_eq!(asked_of_solver(&deck(9, ten).text), 10);

    let found = |count, checks| issues("calculix", &model, buckling(count), checks);
    assert!(!warned(&found(1, rules), CALCULIX_FEW_BUCKLING_MODES));
    assert!(warned(&found(1, off), CALCULIX_FEW_BUCKLING_MODES));
    assert!(!warned(&found(6, off), CALCULIX_FEW_BUCKLING_MODES));
    assert!(!warned(&found(1, silent), CALCULIX_FEW_BUCKLING_MODES));
}

/// The evidence for the default, held: one mode asked of this block comes back
/// far too high unless more are requested, and only one set is kept.
#[test]
fn requesting_more_modes_finds_the_lowest_factor() {
    let Some(config) = config("calculix") else {
        return;
    };
    let model = block(10, 2, 2);
    let run = |checks: CheckRules| {
        let settings = JobSettings {
            checks,
            ..cross_settings()
        };
        solve(
            &config,
            &model,
            &analysis("calculix", buckling(1)),
            settings,
        )
        .results
    };
    let off = CheckRules {
        calculix_request_min_modes: false,
        ..CheckRules::default()
    };
    let alone = run(off);
    let raised = run(CheckRules::default());
    for results in [&alone, &raised] {
        let factors = results
            .sets
            .iter()
            .filter(|s| matches!(s.kind, ResultKind::Buckling { .. }))
            .count();
        assert_eq!(factors, 1);
    }
    let (high, lowest) = (buckling_factor(&alone, 1), buckling_factor(&raised, 1));
    assert!(high > 1.5 * lowest, "one mode {high}, raised {lowest}");
    let options = |r: &sf_model::Results| r.sets[0].provenance.clone().unwrap().options;
    assert!(options(&raised).contains("requested"));
    assert!(!options(&alone).contains("requested"));
}
