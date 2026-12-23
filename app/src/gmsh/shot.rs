//! `--show gmsh:<name>` pictures of what goes through Gmsh. Pass the folder
//! holding Gmsh with `--solvers`, which also counts as allowing it to run.

use super::cad::What;
use super::Action;
use crate::commands::{self, Command};
use crate::geometry::{Action as Geo, FormKind, Op};
use crate::state::AppState;
use sf_model::sf_geom::Geometry;
use sf_model::{
    names, Analysis, AnalysisKind, Id, Material, MaterialData, Model, OutputRequests, Property,
    PropertyData, Subcase,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const NAMES: [&str; 6] = [
    "mesh-hole",
    "import-step",
    "tetmesh",
    "solved",
    "options",
    "form",
];

pub fn known(name: &str) -> bool {
    NAMES.contains(&name)
}

fn command(s: &mut AppState, c: Command) {
    commands::dispatch(s, c);
}

fn view(s: &mut AppState, key: &str) {
    if let Some(v) = crate::gfx::config::View::from_key(key) {
        command(s, Command::Orient(v));
    }
}

/// Steel, with property 1 as given.
fn property(s: &mut AppState, data: PropertyData) {
    s.doc.edit("Material and Property", None, |m| {
        m.materials.insert(
            1,
            Material {
                id: 1,
                title: "Steel".into(),
                data: MaterialData::Isotropic {
                    e: Some(210_000.0),
                    g: None,
                    nu: Some(0.3),
                    rho: 7.85e-9,
                    alpha: 0.0,
                    tref: 0.0,
                    ge: 0.0,
                    allowables: [0.0; 3],
                },
                plastic: Vec::new(),
                thermal: None,
            },
        );
        m.properties.insert(
            1,
            Property {
                id: 1,
                title: "Steel part".into(),
                data,
            },
        );
    });
}

fn plate(g: &mut Geometry) -> Result<Id, sf_model::sf_geom::GeomError> {
    let outline = g.add_rectangle([0.; 3], [200., 0., 0.], [0., 100., 0.], false, 1e-6)?;
    let hole = g.add_circle([100., 50., 0.], [0., 0., 1.], 20.)?;
    let mut curves = outline.curves;
    curves.push(hole);
    g.add_planar_surface(&curves, 1e-6)
}

fn mesh_hole(s: &mut AppState) {
    property(
        s,
        PropertyData::Shell {
            mid: 1,
            thickness: 2.0,
            mid_bend: Some(1),
            bend_ratio: 1.0,
            mid_shear: Some(1),
            shear_ratio: 0.833333,
            nsm: 0.0,
            z1: None,
            z2: None,
            mid_coupling: None,
        },
    );
    let mut model: Model = s.doc.model.clone();
    let surface = match plate(&mut model.geometry) {
        Ok(id) => id,
        Err(e) => return s.log.error(format!("--show: {e}")),
    };
    s.doc.edit("Plate with a Hole", None, |m| *m = model);
    let mut options = s.settings.geometry.mesh;
    options.size = 5.0;
    options.quads = true;
    options.pid = 1;
    let op = Op::MeshSurface {
        surfaces: vec![surface],
        options,
    };
    command(s, Command::Geometry(Geo::Run(Box::new(op))));
    s.doc.selection.clear();
}

fn import(s: &mut AppState, name: &str) -> bool {
    let path = PathBuf::from("fixtures/step-gmsh").join(name);
    command(s, Command::Gmsh(Action::ImportFile(path)));
    if s.gmsh.cad.is_none() {
        s.log.error("--show: the CAD file was not imported.");
    }
    s.gmsh.cad.is_some()
}

/// The surface lying flat at `x[axis] = at`.
fn face(s: &AppState, axis: usize, at: f64) -> Option<i64> {
    s.gmsh.cad.as_ref().and_then(|c| {
        c.shape
            .surfaces
            .iter()
            .find(|(_, f)| {
                (f.bbox[0][axis] - at).abs() < 1e-3 && (f.bbox[1][axis] - at).abs() < 1e-3
            })
            .map(|f| *f.0)
    })
}

fn attach(s: &mut AppState, surface: Option<i64>, what: What) {
    let Some(tag) = surface else { return };
    if let Some(c) = s.gmsh.cad.as_mut() {
        c.selected = [(2, tag)].into();
    }
    super::cad::attach(s, what);
}

/// The bracket, meshed, held at the foot and pushed at the top.
fn bracket_mesh(s: &mut AppState) -> bool {
    property(
        s,
        PropertyData::Solid {
            mid: 1,
            material_cs: None,
        },
    );
    if !import(s, "filleted-bracket.step") {
        return false;
    }
    s.settings.gmsh.cad_property = 1;
    s.settings.gmsh.cad_size = 3.0;
    let (held, loaded) = (face(s, 0, 60.0), face(s, 2, 40.0));
    attach(s, held, What::Fixed(0b111));
    attach(s, loaded, What::Force([500.0, 0.0, 0.0]));
    command(s, Command::Gmsh(Action::MeshCad));
    if let Some(c) = s.gmsh.cad.as_mut() {
        c.selected.clear();
    }
    s.doc.selection.clear();
    s.gmsh.cad.as_ref().is_some_and(|c| c.made.is_some())
}

fn solve(s: &mut AppState) {
    let analysis = Analysis {
        id: 1,
        title: "Bracket".into(),
        solver: "mystran".into(),
        kind: AnalysisKind::Static,
        subcases: vec![Subcase {
            id: 1,
            load_set: s.doc.model.load_sets.keys().next().copied(),
            constraint_set: s.doc.model.constraint_sets.keys().next().copied(),
            ..Subcase::default()
        }],
        outputs: OutputRequests::default(),
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
        settings: Default::default(),
    };
    let config = crate::solve::setup::solver_config(&s.settings, &s.solve.solver_dirs, "mystran");
    let settings = sf_solve::JobSettings {
        folder: crate::solve::jobs_root(s),
        ..sf_solve::JobSettings::default()
    };
    let job = sf_solve::Job::new(
        &s.solve.registry,
        s.doc.model.clone(),
        analysis,
        config,
        settings,
    );
    let outcome = match job {
        Ok(mut job) => job.run(&mut |_| {}, &AtomicBool::new(false)),
        Err(e) => return s.log.error(format!("--show: {e}")),
    };
    if !outcome.status.ok {
        return s
            .log
            .error(format!("--show: {}", outcome.status.errors.join(" ")));
    }
    s.doc.results = outcome.results;
    s.doc.activate_defaults();
    if let Some(v) = s.viewport_mut() {
        v.display.output_set = Some(1);
        v.display.vector = Some(names::T_TOTAL.to_string());
        v.display.contour = true;
        v.display.deform = true;
        v.redraw();
    }
}

pub fn scenario(s: &mut AppState, name: &str) {
    let background = std::mem::replace(&mut s.background, false);
    // Each picture starts from an empty model, whatever was loaded.
    if name != "options" {
        s.set_document(crate::document::Document::default());
    }
    match name {
        "mesh-hole" => {
            mesh_hole(s);
            view(s, "top");
        }
        "import-step" => {
            if import(s, "filleted-bracket.step") {
                view(s, "iso");
                if let (Some(tag), true) = (face(s, 2, 40.0), s.gmsh.cad.is_some()) {
                    if let Some(c) = s.gmsh.cad.as_mut() {
                        c.selected = [(2, tag)].into();
                    }
                }
            }
        }
        "tetmesh" => {
            bracket_mesh(s);
            view(s, "iso");
        }
        "solved" => {
            if bracket_mesh(s) {
                solve(s);
            }
            // The picture is of the results, not of the CAD window.
            s.gmsh.cad = None;
            view(s, "front");
        }
        "options" => {
            let mut p = crate::dialogs::preferences::Preferences::new(&s.settings);
            p.tab = crate::dialogs::preferences::Tab::Meshing;
            s.prefs = Some(p);
        }
        "form" => {
            mesh_hole(s);
            view(s, "top");
            command(
                s,
                Command::Geometry(Geo::Open(FormKind::MeshSurface, false)),
            );
        }
        _ => {}
    }
    command(s, Command::Autoscale);
    s.background = background;
}
