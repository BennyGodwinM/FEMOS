//! Golden-file tests of the writer. `UPDATE_GOLDEN=1 cargo test -p sf-aster`
//! rewrites the files of `tests/golden`; read the difference before keeping it.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use sf_model::*;

/// Everything the writer makes, as one text with a title line per file.
fn joined(w: &sf_aster::Written) -> String {
    let mut out = format!(
        "=== export\n{}=== study.comm\n{}=== study.mail\n{}",
        w.export, w.comm, w.mail
    );
    for warning in &w.warnings {
        out.push_str(&format!("=== warning: {warning}\n"));
    }
    out
}

fn fixture(case: &str, deck: &str) -> (Model, Analysis) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(case)
        .join(deck);
    let model = sf_nastran::read_bdf_file(path).unwrap().model;
    let analysis = model.analyses.values().next().unwrap().clone();
    (model, analysis)
}

fn compare(name: &str, model: &Model, analysis: &Analysis) {
    let written = sf_aster::write(model, analysis).unwrap();
    assert!(written.mail.lines().all(|l| l.len() <= 80), "{name}");
    let got = joined(&written);
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.txt"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(got, want, "{name}");
}

#[test]
fn shell_statics() {
    let (model, analysis) = fixture("plate_cantilever", "plate_cantilever_static.bdf");
    compare("shell_statics", &model, &analysis);
}

#[test]
fn shell_modes() {
    let (model, analysis) = fixture("plate_cantilever", "plate_cantilever_modes.bdf");
    compare("shell_modes", &model, &analysis);
}

#[test]
fn solid_statics_with_a_pressure_and_gravity() {
    let (mut model, analysis) = fixture("solid_block", "solid_block.bdf");
    let element = model.elements.values().next().unwrap().clone();
    let set = analysis.subcases[0].load_set.unwrap();
    let loads = &mut model.load_sets.get_mut(&set).unwrap().loads;
    loads.push(Load::Pressure {
        element: element.id,
        pressure: 2.0,
        face: Some((element.nodes[4], element.nodes[6])),
        direction: None,
    });
    loads.push(Load::Gravity {
        cs: 0,
        accel: [0.0, 0.0, -9810.0],
    });
    compare("solid_statics", &model, &analysis);
}

#[test]
fn solid_buckling() {
    let (model, analysis) = fixture("solid_block", "solid_block_buckling_v2.bdf");
    compare("solid_buckling", &model, &analysis);
}

#[test]
fn beam_statics() {
    let (model, analysis) = fixture("beam_cantilever", "beam_cantilever.bdf");
    compare("beam_statics", &model, &analysis);
}

/// Steady conduction through a row of two hexahedra: a held face and a film.
#[test]
fn solid_heat() {
    let (mut model, _) = fixture("solid_block", "solid_block.bdf");
    for m in model.materials.values_mut() {
        m.thermal = Some(Thermal {
            conductivity: 50.0,
            specific_heat: 500.0,
        });
    }
    let element = model.elements.values().next().unwrap().clone();
    model.load_sets.insert(
        900,
        LoadSet {
            id: 900,
            title: String::new(),
            loads: vec![
                Load::NodalTemperature {
                    node: element.nodes[0],
                    temperature: 100.0,
                },
                Load::Convection {
                    element: element.id,
                    face: Some((element.nodes[4], element.nodes[6])),
                    coefficient: 0.02,
                    ambient: 20.0,
                    bottom: false,
                    function: None,
                },
                Load::HeatGeneration {
                    element: element.id,
                    power: 1.5,
                },
            ],
        },
    );
    let analysis = Analysis {
        kind: AnalysisKind::SteadyHeat,
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(900),
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    compare("solid_heat", &model, &analysis);
}

#[test]
fn what_cannot_be_written_is_refused_with_a_reason() {
    let (model, mut analysis) = fixture("mixed", "mixed_static.bdf");
    let said = sf_aster::refusals(&model, &analysis);
    assert!(
        said.iter().any(|r| r.message.contains("rigid elements")),
        "{said:?}"
    );
    analysis.kind = AnalysisKind::Buckling { count: 1 };
    let (shell, _) = fixture("plate_cantilever", "plate_cantilever_static.bdf");
    let said = sf_aster::refusals(&shell, &analysis);
    assert!(
        said.iter().any(|r| r.message.contains("solid models only")),
        "{said:?}"
    );
    analysis.kind = AnalysisKind::Transient {
        time_step: 1.0,
        steps: 1,
        damping: 0.0,
    };
    assert_eq!(sf_aster::refusals(&shell, &analysis).len(), 1);
}

/// The user's lines go into the command file as they are, before `FIN()`.
#[test]
fn choices_and_user_lines_reach_the_files() {
    let (model, mut analysis) = fixture("plate_cantilever", "plate_cantilever_static.bdf");
    analysis.extra_lines = vec!["# mine   kept".to_string()];
    analysis.solution.equation_solver = Some("mult_front".to_string());
    analysis.solution.threads = Some(4);
    analysis
        .solution
        .elements
        .insert("code_aster:Quad4".into(), "DST".into());
    analysis
        .solution
        .extra
        .insert("time_limit".into(), "60".into());
    let w = sf_aster::write(&model, &analysis).unwrap();
    assert!(w.comm.contains("\n# mine   kept\n\nFIN()\n"));
    assert!(w.comm.contains("METHODE='MULT_FRONT'"));
    assert!(w.comm.contains("MODELISATION='DST'"));
    assert!(w
        .export
        .starts_with("P time_limit 60\nP ncpus 4\nF comm study.comm D 1\n"));
}
