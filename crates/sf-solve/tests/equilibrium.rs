//! "Applied load versus reactions" on every static fixture, and on the load
//! kinds the fixtures do not hold, with each solver that is installed.

mod common;
use common::*;
use sf_model::*;

/// The imbalance of every static set, printed for the record.
fn check(label: &str, solver: &str, model: &Model, analysis: &Analysis) -> Option<String> {
    let config = config(solver)?;
    let mut analysis = analysis.clone();
    analysis.solver = solver.into();
    analysis.outputs.constraint_forces = true;
    let outcome = solve(&config, model, &analysis, cross_settings());
    assert!(outcome.status.ok, "{label} {solver}: {:?}", outcome.status);
    let text: Vec<String> = outcome
        .results
        .sets
        .iter()
        .filter(|s| s.kind == ResultKind::Static)
        .filter_map(|s| s.provenance.as_ref())
        .map(|p| p.equilibrium.clone())
        .collect();
    assert!(!text.is_empty(), "{label} {solver}: no static set");
    let flagged: Vec<&String> = outcome
        .reader_warnings
        .iter()
        .filter(|w| w.starts_with("EQUILIBRIUM"))
        .collect();
    let text = text.join(" | ");
    println!("{label} {solver}: {text}");
    assert!(flagged.is_empty(), "{label} {solver}: {flagged:?} {text}");
    assert!(!text.starts_with("not checked"), "{label} {solver}: {text}");
    Some(text)
}

#[test]
fn every_static_fixture_is_in_equilibrium() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut folders: Vec<_> = std::fs::read_dir(&root)
        .expect("fixtures")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    for folder in folders {
        // Folders of other kinds hold no deck named after themselves.
        let Some(name) = folder.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let decks: Vec<String> = std::fs::read_dir(&folder)
            .expect("folder")
            .filter_map(|e| e.ok().and_then(|e| e.file_name().into_string().ok()))
            .filter_map(|f| f.strip_suffix(".bdf").map(String::from))
            .collect();
        for deck in decks {
            let (model, analysis) = fixture(name, &deck);
            if analysis.kind != AnalysisKind::Static {
                continue;
            }
            for solver in ["mystran", "calculix"] {
                check(&deck, solver, &model, &analysis);
            }
        }
    }
}

#[test]
fn every_load_kind_balances() {
    for quadratic in [false, true] {
        for kind in ["force on a support", "gravity", "pressure"] {
            let mut model = block(2, 1, 1);
            let held = model.constraint_sets[&1].spcs[0].node;
            let loads = match kind {
                "force on a support" => vec![Load::Force {
                    node: held,
                    cs: 0,
                    vector: [0.0, 0.0, 100.0],
                }],
                "gravity" => vec![Load::Gravity {
                    cs: 0,
                    accel: [0.0, 0.0, -9810.0],
                }],
                _ => model
                    .elements
                    .values()
                    .map(|e| Load::Pressure {
                        element: e.id,
                        pressure: 1.0,
                        face: Some((e.nodes[0], e.nodes[2])),
                        direction: None,
                    })
                    .collect(),
            };
            let set = LoadSet {
                id: 1,
                title: String::new(),
                loads,
            };
            model.load_sets.insert(1, set);
            if quadratic {
                sf_mesh::refine::to_quadratic(&mut model, None, &Default::default())
                    .expect("quadratic");
                let spcs = model
                    .nodes
                    .values()
                    .filter(|n| n.xyz[0] == 0.0)
                    .map(|n| Spc {
                        node: n.id,
                        dofs: Dofs::TRANSLATIONS,
                        value: 0.0,
                    })
                    .collect();
                if let Some(set) = model.constraint_sets.get_mut(&1) {
                    set.spcs = spcs;
                }
            }
            let label = format!("block, {kind}, quadratic={quadratic}");
            let analysis = analysis("calculix", AnalysisKind::Static);
            check(&label, "calculix", &model, &analysis);
            // MYSTRAN solves linear solids only here and reads no solid pressure.
            if !quadratic && kind != "pressure" {
                check(&label, "mystran", &model, &analysis);
            }
        }
    }
}

/// The CQUAD4 corner option reaches MYSTRAN and its corner values come back.
#[test]
fn mystran_corner_stresses_arrive_when_asked_for() {
    let Some(config) = config("mystran") else {
        return;
    };
    let (model, mut analysis) = fixture("plate_cantilever", "plate_cantilever_static");
    analysis.solver = "mystran".into();
    let name = "Plate Top VonMises Stress";
    for (choice, corners) in [("CENTER", false), ("CORNER", true)] {
        let mut settings = cross_settings();
        settings
            .solution
            .elements
            .insert("mystran:Quad4".into(), choice.into());
        let outcome = solve(&config, &model, &analysis, settings);
        assert!(outcome.status.ok, "{:?}", outcome.status);
        let set = &outcome.results.sets[0];
        assert!(set.vector(name).is_some());
        let found = set.vector(&sf_model::results::names::corner(name, 1));
        assert_eq!(found.is_some(), corners, "{choice}");
    }
}
