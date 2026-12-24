//! The application's side of Gmsh. The tests that run it skip, saying so, when
//! `solvers/gmsh` is empty.

use super::*;
use crate::commands::{self, Command};
use crate::settings::Settings;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn state() -> AppState {
    let mut s = AppState::new(Settings::default(), None);
    s.settings.analysis.scratch_folder = std::env::temp_dir()
        .join(format!("app gmsh é {}", std::process::id()))
        .display()
        .to_string();
    s
}

/// A state that finds the bundled Gmsh, or `None` with a note.
fn with_gmsh() -> Option<AppState> {
    let mut s = state();
    s.solve.solver_dirs = vec![root().join("solvers")];
    if !in_use(&s) {
        eprintln!("SKIPPED: no Gmsh under solvers");
        return None;
    }
    Some(s)
}

fn square(s: &mut AppState) -> u32 {
    let mut m = s.doc.model.clone();
    let made = m
        .geometry
        .add_rectangle([0.; 3], [10., 0., 0.], [0., 10., 0.], true, 1e-6)
        .unwrap();
    s.doc.edit("Square", None, |x| *x = m);
    made.surfaces[0]
}

fn mesh_op(s: &AppState, surface: u32) -> geometry::Action {
    let mut options = s.settings.geometry.mesh;
    options.size = 2.0;
    geometry::Action::Run(Box::new(Op::MeshSurface {
        surfaces: vec![surface],
        options,
    }))
}

/// Each version question has a folder of its own: tests that asked at once shared
/// one, and one of them got no version.
#[test]
fn version_questions_do_not_share_a_folder() {
    assert_ne!(super::version_folder(), super::version_folder());
}

#[test]
fn without_gmsh_the_built_in_mesher_is_used() {
    let mut s = state();
    s.settings.gmsh.executable = "no such folder/gmsh.exe".into();
    assert_eq!(s.settings.gmsh.engine, Engine::Gmsh, "Gmsh is the default");
    assert!(!in_use(&s));
    let surface = square(&mut s);
    let op = mesh_op(&s, surface);
    commands::dispatch(&mut s, Command::Geometry(op));
    assert!(!s.doc.model.elements.is_empty());
    assert!(s
        .doc
        .model
        .groups
        .values()
        .all(|g| !g.title.contains("Gmsh")));
}

#[test]
fn surfaces_are_meshed_by_gmsh_when_it_is_there_and_recorded() {
    let Some(mut s) = with_gmsh() else { return };
    let surface = square(&mut s);
    let op = mesh_op(&s, surface);
    commands::dispatch(&mut s, Command::Geometry(op.clone()));
    assert_eq!(s.doc.model.elements.len(), 25, "{:?}", s.geometry.message);
    let record = s.doc.model.groups.values().next().unwrap();
    assert!(
        record.title.starts_with("Mesh by Gmsh 5."),
        "{}",
        record.title
    );
    // Meshing again replaces, and the built-in choice is honoured.
    commands::dispatch(&mut s, Command::Geometry(op.clone()));
    assert_eq!(s.doc.model.elements.len(), 25);
    s.settings.gmsh.engine = Engine::BuiltIn;
    commands::dispatch(&mut s, Command::Geometry(op));
    assert!(!s.doc.model.elements.is_empty());
}

#[test]
fn a_new_program_is_asked_about_and_a_refusal_runs_nothing() {
    let mut s = state();
    let program = std::env::temp_dir().join(format!("gmsh-ask-{}.exe", std::process::id()));
    std::fs::write(&program, b"not a program").unwrap();
    s.settings.gmsh.executable = program.display().to_string();
    let surface = square(&mut s);
    let op = mesh_op(&s, surface);
    commands::dispatch(&mut s, Command::Geometry(op));
    assert!(s.gmsh.ask.is_some() && s.gmsh.job.is_none());
    commands::dispatch(&mut s, Command::Gmsh(Action::Allow(false)));
    assert!(s.gmsh.ask.is_none() && s.gmsh.job.is_none());
    assert!(s.doc.model.elements.is_empty());
    assert!(s.settings.analysis.trusted.is_empty());
    let _ = std::fs::remove_file(program);
}

#[test]
fn cad_is_imported_meshed_loaded_and_deleted() {
    let Some(mut s) = with_gmsh() else { return };
    let file = root().join("fixtures/step-gmsh/bar.step");
    commands::dispatch(&mut s, Command::Gmsh(Action::ImportFile(file)));
    let c = s.gmsh.cad.as_mut().expect("imported");
    assert_eq!((c.shape.volumes.len(), c.shape.surfaces.len()), (1, 6));
    let end = *c
        .shape
        .surfaces
        .iter()
        .find(|(_, f)| f.bbox[0][0] > 99.0)
        .unwrap()
        .0;
    c.selected = [(2, end)].into();
    s.settings.gmsh.cad_size = 5.0;
    cad::attach(&mut s, cad::What::Force([1000.0, 0.0, 0.0]));
    commands::dispatch(&mut s, Command::Gmsh(Action::MeshCad));
    let total = |s: &AppState| -> f64 {
        s.doc
            .model
            .load_sets
            .values()
            .flat_map(|l| &l.loads)
            .map(|l| match l {
                sf_model::Load::Force { vector, .. } => vector[0],
                _ => 0.0,
            })
            .sum()
    };
    let elements = s.doc.model.elements.len();
    assert!(elements > 100);
    assert!((total(&s) - 1000.0).abs() < 1e-6, "{}", total(&s));
    // Meshing again replaces the mesh and its loads.
    commands::dispatch(&mut s, Command::Gmsh(Action::MeshCad));
    assert_eq!(s.doc.model.elements.len(), elements);
    assert!((total(&s) - 1000.0).abs() < 1e-6, "{}", total(&s));
    commands::dispatch(&mut s, Command::Gmsh(Action::DeleteCadMesh));
    assert!(s.doc.model.elements.is_empty() && s.doc.model.nodes.is_empty());
    assert!(total(&s).abs() < 1e-9 && s.doc.model.groups.is_empty());
}

#[test]
fn a_result_for_a_model_that_has_changed_is_refused() {
    let Some(mut s) = with_gmsh() else { return };
    let surface = square(&mut s);
    let geometry::Action::Run(op) = mesh_op(&s, surface) else {
        return;
    };
    s.background = true;
    let task = geo_task(&s, &op).unwrap();
    start(&mut s, task);
    square(&mut s);
    while s.gmsh.job.is_some() {
        std::thread::sleep(Duration::from_millis(20));
        poll(&mut s);
    }
    assert!(s.doc.model.elements.is_empty());
}
