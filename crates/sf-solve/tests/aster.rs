//! code_aster as the runner sees it. No executable is at hand, so nothing is run.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use sf_solve::{CodeAster, JobSettings, Solver, SolverConfig, ASTER_NOT_INSTALLED};

fn fixture(case: &str, deck: &str) -> (sf_model::Model, sf_model::Analysis) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(case)
        .join(deck);
    let model = sf_nastran::read_bdf_file(path).unwrap().model;
    let analysis = model.analyses.values().next().unwrap().clone();
    (model, analysis)
}

#[test]
fn says_how_to_install_it() {
    let config = SolverConfig {
        executable: Some(PathBuf::from("no-such-run_aster.bat")),
        ..SolverConfig::default()
    };
    let issues = CodeAster.check_environment(&config, &JobSettings::default());
    assert_eq!(issues.len(), 1);
    assert!(issues[0].message.contains(ASTER_NOT_INSTALLED));
}

#[test]
fn the_deck_is_the_export_and_names_the_other_two_files() {
    let (model, analysis) = fixture("plate_cantilever", "plate_cantilever_static.bdf");
    let deck = CodeAster
        .write_deck(&model, &analysis, &JobSettings::default())
        .unwrap();
    for (name, _) in &deck.files {
        assert!(deck.text.contains(&format!(" {name} D ")), "{name}");
    }
    assert!(CodeAster
        .check(&model, &analysis, &JobSettings::default())
        .is_empty());
}
