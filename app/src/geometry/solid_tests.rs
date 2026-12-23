//! Solids through the application: import, mesh, edit, and a solve on both
//! solvers against the closed form of a bar in tension.

use super::shot::{face_of, hold_and_pull, import, mesh_solid, solid_material, start};
use super::*;
use crate::commands::{self, Command};
use crate::safeio::test_dir::TestDir;
use crate::settings::Settings;
use sf_model::{ElementKind, Load};

fn state() -> AppState {
    AppState::new(Settings::default(), None)
}

fn op(s: &mut AppState, op: Op) {
    commands::dispatch(s, Command::Geometry(Action::Run(Box::new(op))));
}

fn errors(s: &AppState) -> Vec<String> {
    s.log
        .entries
        .iter()
        .filter(|e| e.level == crate::log::Level::Error)
        .map(|e| e.text.clone())
        .collect()
}

#[test]
fn import_mesh_load_move_and_delete_a_solid() {
    let mut s = state();
    start(&mut s, "solid", 1.0);
    assert!(import(&mut s, "step/box.stp"), "{:?}", errors(&s));
    solid_material(&mut s);
    mesh_solid(&mut s, 5.0);
    assert!(errors(&s).is_empty(), "{:?}", errors(&s));
    let m = &s.doc.model;
    assert!(m.elements.values().all(|e| e.kind == ElementKind::Tetra10));
    let far = face_of(&s, |p| p[0]).unwrap_or_else(|| panic!("no face"));
    let near = face_of(&s, |p| -p[0]).unwrap_or_else(|| panic!("no face"));
    hold_and_pull(&mut s, near, far, [1000.0, 0.0, 0.0], &["mystran"]);
    op(
        &mut s,
        Op::Load {
            set: 1,
            on: On::Surface,
            ids: vec![far],
            kind: GeoLoadKind::Pressure(2.0),
        },
    );
    let (expanded, notes) = s.doc.model.expand_geometry();
    assert!(notes.is_empty(), "{notes:?}");
    let loads = &expanded.load_sets[&1].loads;
    let force: f64 = loads
        .iter()
        .filter_map(|l| match l {
            Load::Force { vector, .. } => Some(vector[0]),
            _ => None,
        })
        .sum();
    assert!((force - 1000.0).abs() < 1e-9, "{force}");
    let pressed = loads
        .iter()
        .filter(|l| matches!(l, Load::Pressure { face: Some(_), .. }))
        .count();
    assert_eq!(
        pressed,
        s.doc.model.geometry.mesh.surfaces[&far].faces.len()
    );
    assert!(!expanded.constraint_sets[&1].spcs.is_empty());

    // Moving the solid takes every node along.
    let low = |s: &AppState| {
        s.doc
            .model
            .nodes
            .values()
            .map(|n| n.xyz[2])
            .fold(f64::INFINITY, f64::min)
    };
    op(
        &mut s,
        Op::Transform {
            on: On::Solid,
            ids: vec![1],
            transform: Transform::Move([0.0, 0.0, 7.0]),
            copy: false,
        },
    );
    assert!((low(&s) - 7.0).abs() < 1e-9);
    // One undo step for the mesh, and Delete takes everything.
    let meshed = s.doc.model.clone();
    s.doc.selection.set(EntityRef::new(Kind::Solid, 1));
    commands::dispatch(&mut s, Command::DeleteSelected);
    let g = &s.doc.model.geometry;
    assert!(g.solids.is_empty() && g.surfaces.is_empty() && g.points.is_empty());
    assert!(s.doc.model.elements.is_empty() && s.doc.model.nodes.is_empty());
    assert!(s.doc.undo().is_some());
    assert_eq!(s.doc.model, meshed);
    // Described for the tree, table and editor.
    let said = describe(&s.doc.model, EntityRef::new(Kind::Solid, 1));
    assert!(
        said.iter().any(|x| x.0 == "Volume" && x.1 == "20000"),
        "{said:?}"
    );
}

#[test]
fn solids_made_by_the_commands_close() {
    let mut s = state();
    super::shot::scenario(&mut s, "solid-extrude");
    assert!(errors(&s).is_empty(), "{:?}", errors(&s));
    let g = &s.doc.model.geometry;
    assert_eq!(g.solids.len(), 3);
    for &id in g.solids.keys() {
        assert!(g.check_solid(id).is_ok_and(|m| m.is_empty()));
    }
}

/// A 100 x 10 x 20 bar imported from STEP, meshed with ten-node tetrahedra,
/// pulled and solved: the end moves F L / (E A). Needs the solvers
/// (`STRESSFIELD_SOLVERS`, else `solvers/`).
#[test]
fn an_imported_bar_stretches_as_the_closed_form_says() {
    let solvers = std::env::var_os(sf_solve::SOLVERS_ENV).map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../solvers"),
        std::path::PathBuf::from,
    );
    let registry = sf_solve::Registry::builtin();
    let found: Vec<&str> = ["mystran", "calculix"]
        .into_iter()
        .filter(|name| {
            registry.get(name).is_some_and(|x| {
                crate::solve::setup::locate(
                    &Settings::default(),
                    std::slice::from_ref(&solvers),
                    x.def(),
                )
                .is_ok()
            })
        })
        .collect();
    let say = |text: String| {
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{text}\n"));
    };
    if found.is_empty() {
        say(format!(
            "SKIPPED: no solver executable under {}",
            solvers.display()
        ));
        return;
    }
    let dir = TestDir::new("solid-bar");
    let mut s = state();
    s.solve.solver_dirs = vec![solvers];
    s.settings.analysis.scratch_folder = dir.path("jobs").to_string_lossy().into_owned();
    start(&mut s, "bar", 1.0);
    assert!(import(&mut s, "step/box.stp"), "{:?}", errors(&s));
    solid_material(&mut s);
    mesh_solid(&mut s, 4.0);
    let far = face_of(&s, |p| p[0]).unwrap_or_else(|| panic!("no face"));
    let near = face_of(&s, |p| -p[0]).unwrap_or_else(|| panic!("no face"));
    let force = 10_000.0;
    hold_and_pull(&mut s, near, far, [force, 0.0, 0.0], &found);
    let expected = force * 100.0 / (71_000.0 * 200.0);
    // Nodes of the pulled end.
    let end: std::collections::BTreeSet<Id> = s
        .doc
        .model
        .nodes
        .values()
        .filter(|n| (n.xyz[0] - 100.0).abs() < 1e-9)
        .map(|n| n.id)
        .collect();
    let mut answers = Vec::new();
    for (name, id) in found.iter().zip(1..) {
        assert!(
            crate::solve::run_blocking(&mut s, &[crate::solve::Which::One(id)]),
            "{name}: {:?}",
            s.log.entries.iter().map(|e| &e.text).collect::<Vec<_>>()
        );
        let set = s
            .doc
            .results
            .sets
            .last()
            .unwrap_or_else(|| panic!("{name}: no results"));
        let vector = set
            .vectors
            .iter()
            .find(|v| v.name.contains("T1"))
            .unwrap_or_else(|| {
                let names: Vec<&str> = set.vectors.iter().map(|v| v.name.as_str()).collect();
                panic!("{name}: no T1 among {names:?}")
            });
        let values: Vec<f64> = vector
            .ids
            .iter()
            .zip(&vector.values)
            .filter(|(n, _)| end.contains(n))
            .map(|(_, &v)| v)
            .collect();
        assert!(!values.is_empty());
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        say(format!(
            "{name}: end displacement {mean:.6}, F L / (E A) = {expected:.6} ({:+.2} %), {} nodes, {} tetrahedra",
            (mean / expected - 1.0) * 100.0,
            s.doc.model.nodes.len(),
            s.doc.model.elements.len()
        ));
        assert!((mean / expected - 1.0).abs() < 0.015, "{name}: {mean}");
        answers.push(mean);
    }
    if let [a, b] = answers[..] {
        say(format!(
            "MYSTRAN and CalculiX differ by {:.3} %",
            (a / b - 1.0).abs() * 100.0
        ));
        assert!((a / b - 1.0).abs() < 0.01);
    }
}
