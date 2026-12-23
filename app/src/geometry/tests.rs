use super::shot::{plate_with_hole, start, tension};
use super::*;
use crate::commands::{self, Command};
use crate::safeio::test_dir::TestDir;
use crate::settings::Settings;
use eframe::egui;
use sf_model::Load;

fn state() -> AppState {
    AppState::new(Settings::default(), None)
}

fn op(s: &mut AppState, op: Op) {
    commands::dispatch(s, Command::Geometry(Action::Run(Box::new(op))));
}

#[test]
fn geometry_and_its_mesh_are_saved_and_an_old_file_still_loads() {
    let dir = TestDir::new("geometry-save");
    let mut s = state();
    assert!(tension(&mut s, 1000.0, 10.0, 24).is_some());
    let path = dir.path("plate.sfm");
    crate::document::write_document(&s.doc.model, &Default::default(), &[], &path, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let back = crate::document::read_model(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.geometry, s.doc.model.geometry);
    assert_eq!(back.elements, s.doc.model.elements);

    // A model without geometry is written as before, so old files are alike.
    let old = dir.path("old.sfm");
    crate::document::write_document(&crate::demo::model(), &Default::default(), &[], &old, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let text = String::from_utf8_lossy(&std::fs::read(&old).unwrap_or_default()).into_owned();
    assert!(!text.contains("\"geometry\""));
    let read = crate::document::read_model(&old).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(read, crate::demo::model());
}

#[test]
fn each_operation_is_one_undo_step() {
    let mut s = state();
    start(&mut s, "undo", 1.0);
    let plate = plate_with_hole(&mut s, 40.0, 20.0, 4.0);
    assert!(plate.is_some());
    let before = s.doc.model.clone();
    let surfaces = vec![1];
    let options = Options {
        size: 2.0,
        ..s.settings.geometry.mesh
    };
    op(&mut s, Op::MeshSurface { surfaces, options });
    assert!(!s.doc.model.elements.is_empty());
    let meshed = s.doc.model.clone();
    assert_eq!(s.doc.undo().as_deref(), Some("Mesh Surface"));
    assert_eq!(s.doc.model, before);
    assert!(s.doc.redo().is_some());
    assert_eq!(s.doc.model, meshed);
    // A refused operation changes nothing and takes no step.
    let revision = s.doc.revision();
    op(&mut s, Op::Line { a: 1, b: 1 });
    op(
        &mut s,
        Op::Delete {
            on: On::Point,
            ids: vec![1],
        },
    );
    assert_eq!(s.doc.revision(), revision);
    assert!(s.geometry.message.is_some());
}

#[test]
fn a_load_on_a_curve_reaches_the_nodes() {
    let mut s = state();
    let p = tension(&mut s, 1000.0, 10.0, 24).unwrap_or_else(|| panic!("no plate"));
    let (expanded, notes) = s.doc.model.expand_geometry();
    assert!(notes.is_empty(), "{notes:?}");
    let right = &s.doc.model.geometry.mesh.curves[&p.right].nodes;
    let mut total = 0.0;
    for l in &expanded.load_sets[&1].loads {
        let Load::Force { node, vector, .. } = l else {
            panic!("{l:?}");
        };
        assert!(right.contains(node));
        total += vector[0];
    }
    assert!((total - 1000.0).abs() < 1e-9);
    assert_eq!(expanded.load_sets[&1].loads.len(), right.len());
    assert!(s.doc.model.load_sets[&1].loads.is_empty());
}

#[test]
fn delete_and_move_take_the_mesh_with_them() {
    let mut s = state();
    assert!(tension(&mut s, 1000.0, 10.0, 24).is_some());
    let at = |s: &AppState| s.doc.model.nodes.values().next().map(|n| n.xyz);
    let first = at(&s);
    op(
        &mut s,
        Op::Transform {
            on: On::Surface,
            ids: vec![1],
            transform: Transform::Move([0.0, 0.0, 5.0]),
            copy: false,
        },
    );
    assert_eq!(at(&s).map(|p| p[2]), first.map(|p| p[2] + 5.0));
    assert!(s.doc.model.nodes.values().all(|n| n.xyz[2] == 5.0));
    // Deleting the surface through the common Delete command.
    s.doc.selection.set(EntityRef::new(Kind::Surface, 1));
    commands::dispatch(&mut s, Command::DeleteSelected);
    assert!(s.doc.model.geometry.surfaces.is_empty());
    assert!(s.doc.model.elements.is_empty());
}

#[test]
fn every_form_draws_and_every_scenario_builds() {
    for name in shot::SCENARIOS
        .iter()
        .filter(|n| !["solved-hole", "solid-solved"].contains(*n))
    {
        let mut s = state();
        shot::scenario(&mut s, name);
        let errors: Vec<_> = s
            .log
            .entries
            .iter()
            .filter(|e| e.level == crate::log::Level::Error)
            .map(|e| e.text.clone())
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
        assert!(!s.doc.model.geometry.is_empty());
    }
    let mut s = state();
    shot::scenario(&mut s, "mesh-free");
    let ctx = egui::Context::default();
    for kind in FormKind::ALL {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            form::show(ui, &mut s, kind);
        });
        out.textures_delta.clear();
        // With nothing picked, each form either runs or says what is missing.
        let _ = form::operation(&s, kind, &s.geometry.form);
        assert!(!kind.key().is_empty());
    }
}

/// Peak stress at the hole against the finite-width stress concentration
/// factor. Needs MYSTRAN (`STRESSFIELD_SOLVERS`, else `solvers/`).
#[test]
fn a_plate_with_a_hole_meshed_from_geometry_gives_the_expected_peak_stress() {
    let solvers = std::env::var_os(sf_solve::SOLVERS_ENV).map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../solvers"),
        std::path::PathBuf::from,
    );
    let registry = sf_solve::Registry::builtin();
    let found = registry.get("mystran").is_some_and(|x| {
        crate::solve::setup::locate(
            &Settings::default(),
            std::slice::from_ref(&solvers),
            x.def(),
        )
        .is_ok()
    });
    if !found {
        let note = format!("SKIPPED: no mystran executable under {}", solvers.display());
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{note}\n"));
        return;
    }
    let (force, width, diameter, thickness) = (10_000.0_f64, 100.0_f64, 20.0_f64, 2.0_f64);
    // Heywood's fit for a central hole in a finite-width strip, on the net
    // section (recalled): Kt = 2 + (1 - d/W)^3.
    let kt = 2.0 + (1.0 - diameter / width).powi(3);
    let expected = kt * force / ((width - diameter) * thickness);

    let dir = TestDir::new("geometry-scf");
    let mut s = state();
    s.solve.solver_dirs = vec![solvers];
    s.settings.analysis.scratch_folder = dir.path("jobs").to_string_lossy().into_owned();
    assert!(tension(&mut s, force, 5.0, 96).is_some());
    assert!(
        crate::solve::run_blocking(&mut s, &[crate::solve::Which::One(1)]),
        "{:?}",
        s.log.entries.iter().map(|e| &e.text).collect::<Vec<_>>()
    );
    let set = &s.doc.results.sets[0];
    let names: Vec<&str> = set.vectors.iter().map(|v| v.name.as_str()).collect();
    let peak = set
        .vectors
        .iter()
        .filter(|v| v.name.contains("VonMises"))
        .flat_map(|v| v.values.iter().copied())
        .fold(0.0, f64::max);
    println!(
        "peak von Mises {peak:.2}, expected {expected:.2} (Kt_net {kt:.3}), {:.1} % off",
        (peak / expected - 1.0) * 100.0
    );
    assert!(peak > 0.0, "no von Mises stress among {names:?}");
    assert!((peak / expected - 1.0).abs() < 0.10, "{peak} {expected}");
}
