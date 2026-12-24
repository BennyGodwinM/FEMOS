//! Runs of the bundled Gmsh, and of the bundled solvers on what it meshed.
//! They skip, saying so, when a program is absent. Numbers are printed:
//! `cargo test -p sf-gmsh --test real -- --nocapture`.

mod common;

#[path = "../../sf-solve/tests/common/lock.rs"]
mod lock;

use std::sync::atomic::AtomicBool;

use sf_gmsh::{
    apply_cad, constrain_group, load_group, mesh_model, run_cad_import, run_cad_mesh, CadMade,
    CadMesh, CadShape, FaceLoad, GeoJob, HealOptions, Options, RunSettings,
};
use sf_model::{
    Analysis, AnalysisKind, Id, Material, MaterialData, Model, OutputRequests, Property,
    PropertyData, Subcase,
};
use sf_solve::{find_executable, Job, JobSettings, Registry, SolverConfig};

const E: f64 = 210_000.0;

fn run() -> RunSettings {
    // A hang fails the test rather than holding it up.
    RunSettings {
        timeout: Some(std::time::Duration::from_secs(900)),
    }
}

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

fn steel(model: &mut Model, data: PropertyData) {
    model.materials.insert(
        1,
        Material {
            id: 1,
            title: "Steel".into(),
            data: MaterialData::Isotropic {
                e: Some(E),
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
    model.properties.insert(
        1,
        Property {
            id: 1,
            title: "Part".into(),
            data,
        },
    );
}

/// The 200 x 100 plate with a hole of radius 10, from `sf_geom`.
fn plate() -> (Model, Vec<Id>) {
    let mut m = Model::default();
    let g = &mut m.geometry;
    let outline = g
        .add_rectangle([0.; 3], [200., 0., 0.], [0., 100., 0.], false, 1e-6)
        .unwrap();
    let hole = g.add_circle([100., 50., 0.], [0., 0., 1.], 10.).unwrap();
    let mut curves = outline.curves;
    curves.push(hole);
    let s = g.add_planar_surface(&curves, 1e-6).unwrap();
    (m, vec![s])
}

#[test]
fn plate_with_a_hole_beside_the_built_in_mesher() {
    let Some(gmsh) = common::gmsh() else { return };
    for quads in [true, false] {
        let (model, surfaces) = plate();
        let job = GeoJob {
            surfaces: surfaces.clone(),
            size: 5.0,
            quads,
            ..GeoJob::default()
        };
        let mut ours = model.clone();
        let report = mesh_model(
            &mut ours,
            &job,
            &Options::default(),
            &gmsh,
            &common::job(if quads { "quads" } else { "tris" }),
            "Gmsh",
            &never(),
            &mut |_| {},
        )
        .unwrap();
        let mut theirs = model.clone();
        let built_in = sf_automesh::mesh_surfaces(
            &mut theirs,
            &surfaces,
            &sf_automesh::Options {
                size: 5.0,
                quads,
                ..sf_automesh::Options::default()
            },
        )
        .unwrap();
        println!("quads={quads}");
        println!("  Gmsh:     {}", report.summary());
        println!("            {}", report.quality_text());
        println!("  Built-in: {}", built_in.summary());
        println!("            {}", built_in.quality_text());
        assert_eq!(report.inverted, 0);
        assert!(report.elements.len() > 500);
        assert!(!ours.geometry.mesh.surfaces[&surfaces[0]]
            .elements
            .is_empty());
        // The hole's nodes lie on the hole.
        let hole = ours.geometry.curves.keys().copied().max().unwrap();
        for n in &ours.geometry.mesh.curves[&hole].nodes {
            let p = ours.node_positions()[n];
            assert!(((p[0] - 100.).hypot(p[1] - 50.) - 10.).abs() < 1e-6);
        }
    }
}

#[test]
fn box_with_parabolic_tetrahedra() {
    let Some(gmsh) = common::gmsh() else { return };
    let mut m = Model::default();
    let solid = m.geometry.add_box([0.; 3], [100., 20., 10.], 1e-6).unwrap();
    let shell = m.geometry.solids[&solid].surfaces.clone();
    let job = GeoJob {
        volumes: vec![(solid, shell.clone())],
        size: 4.0,
        quads: false,
        ..GeoJob::default()
    };
    let options = Options {
        parabolic: true,
        ..Options::default()
    };
    let report = mesh_model(
        &mut m,
        &job,
        &options,
        &gmsh,
        &common::job("tet10"),
        "Gmsh",
        &never(),
        &mut |_| {},
    )
    .unwrap();
    println!("box: {} | {}", report.summary(), report.quality_text());
    assert_eq!(report.inverted, 0);
    assert_eq!(report.counts.len(), 1, "{:?}", report.counts);
    assert!(m.elements.values().all(|e| e.nodes.len() == 10));
    let mass: f64 = m
        .elements
        .values()
        .map(|e| {
            let p: Vec<_> = e.nodes.iter().map(|n| m.nodes[n].xyz).collect();
            let d = |a: usize| [0, 1, 2].map(|k| p[a][k] - p[0][k]);
            let (u, v, w) = (d(1), d(2), d(3));
            (u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0])
                + u[2] * (v[0] * w[1] - v[1] * w[0]))
                / 6.0
        })
        .sum();
    assert!((mass - 20_000.0).abs() < 1e-6, "volume {mass}");
    // A load on a geometry surface follows the solid mesh.
    m.geometry.loads.push(sf_geom_load(shell[0]));
    m.load_sets.insert(
        1,
        sf_model::LoadSet {
            id: 1,
            ..Default::default()
        },
    );
    let (loaded, notes) = m.expand_geometry();
    let total: f64 = loaded.load_sets[&1]
        .loads
        .iter()
        .filter_map(|l| match l {
            sf_model::Load::Force { vector, .. } => Some(vector[2]),
            _ => None,
        })
        .sum();
    assert!((total - 100.0).abs() < 1e-6, "{total} {notes:?}");
    // Every face of the box has its solid faces, and the solid its elements.
    for s in &shell {
        assert!(!m.geometry.mesh.surfaces[s].faces.is_empty(), "surface {s}");
    }
    assert_eq!(
        m.geometry.mesh.solids[&solid].elements.len(),
        report.elements.len()
    );
}

/// The face of the shape lying in the plane `x[axis] = at`.
fn face_at(shape: &CadShape, axis: usize, at: f64) -> i64 {
    *shape
        .surfaces
        .iter()
        .find(|(_, s)| (s.bbox[0][axis] - at).abs() < 1e-3 && (s.bbox[1][axis] - at).abs() < 1e-3)
        .expect("a face there")
        .0
}

fn import(gmsh: &std::path::Path, name: &str, folder: &str) -> CadShape {
    // Through a folder with a space and an accent, as a user's might be.
    let from = common::job(&format!("{folder}-source"));
    let file = from.join(format!("{name} é.step"));
    std::fs::copy(
        common::workspace().join(format!("fixtures/step-gmsh/{name}.step")),
        &file,
    )
    .unwrap();
    run_cad_import(
        gmsh,
        &file,
        &HealOptions::default(),
        &common::job(&format!("{folder}-import")),
        run(),
        &never(),
        &mut |_| {},
    )
    .unwrap()
}

fn meshed(gmsh: &std::path::Path, shape: &CadShape, size: f64, folder: &str) -> (Model, CadMade) {
    let request = CadMesh {
        size,
        pid: 1,
        ..CadMesh::default()
    };
    let options = Options {
        parabolic: true,
        ..Options::default()
    };
    let (msh, _) = run_cad_mesh(
        gmsh,
        shape,
        &request,
        &options,
        &common::job(&format!("{folder}-mesh")),
        run(),
        &never(),
        &mut |_| {},
    )
    .unwrap();
    let mut m = Model::default();
    steel(
        &mut m,
        PropertyData::Solid {
            mid: 1,
            material_cs: None,
        },
    );
    let (made, report) = apply_cad(&mut m, shape, &msh, &request, &options, "Gmsh").unwrap();
    println!("{folder}: {} | {}", report.summary(), report.quality_text());
    assert_eq!(report.inverted, 0);
    (m, made)
}

fn solver(key: &str) -> Option<SolverConfig> {
    let config = SolverConfig {
        key: key.to_string(),
        search_dirs: vec![common::workspace().join("solvers")],
        search_standard: false,
        timeout_seconds: Some(lock::timeout_seconds()),
        ..SolverConfig::default()
    };
    match find_executable(Registry::builtin().get(key)?.def(), &config) {
        Ok(_) => Some(config),
        Err(_) => {
            eprintln!("SKIPPED: no {key}");
            None
        }
    }
}

/// Mean x (or z) displacement of the nodes of a group, and the largest
/// translation anywhere.
fn solve(model: &Model, key: &str, group: Id, axis: usize) -> Option<(f64, f64)> {
    let config = solver(key)?;
    let analysis = Analysis {
        id: 1,
        title: "tension".into(),
        solver: key.into(),
        kind: AnalysisKind::Static,
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        outputs: OutputRequests::default(),
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
        settings: Default::default(),
    };
    let settings = JobSettings {
        folder: common::job(&format!("solve-{key}-{group}")),
        ..JobSettings::default()
    };
    let mut job = Job::new(
        &Registry::builtin(),
        model.clone(),
        analysis,
        config,
        settings,
    )
    .unwrap();
    let turn = lock::acquire();
    let outcome = job.run(&mut |_| {}, &never());
    drop(turn);
    assert!(
        outcome.status.ok,
        "{key}: {:?} ({})",
        outcome.status.errors,
        lock::limit_note()
    );
    let set = &outcome.results.sets[0];
    let nodes = &model.groups[&group].nodes;
    let mean = nodes
        .iter()
        .map(|&n| set.translation(n).unwrap()[axis])
        .sum::<f64>()
        / nodes.len() as f64;
    let largest = model
        .nodes
        .keys()
        .filter_map(|&n| set.translation(n))
        .map(|d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt())
        .fold(0.0, f64::max);
    Some((mean, largest))
}

fn percent(a: f64, b: f64) -> f64 {
    (a / b - 1.0) * 100.0
}

/// STEP import, mesh, fixed face, loaded face, both solvers. `exact` is the
/// end displacement the bar in tension must give.
#[allow(clippy::too_many_arguments)]
fn end_to_end(
    name: &str,
    size: f64,
    fixed: (usize, f64),
    loaded: (usize, f64),
    force: [f64; 3],
    axis: usize,
    exact: Option<f64>,
) {
    let Some(gmsh) = common::gmsh() else { return };
    let shape = import(&gmsh, name, name);
    println!("{name}: {}", shape.summary());
    assert_eq!(shape.volumes.len(), 1);
    let (mut m, made) = meshed(&gmsh, &shape, size, name);
    let held = made.surfaces[&face_at(&shape, fixed.0, fixed.1)];
    let end = made.surfaces[&face_at(&shape, loaded.0, loaded.1)];
    assert!(constrain_group(&mut m, held, 1, 0b111, 0.0).unwrap() > 0);
    assert!(load_group(&mut m, end, 1, FaceLoad::TotalForce(force)).unwrap() > 0);
    let results: Vec<(&str, (f64, f64))> = ["mystran", "calculix"]
        .into_iter()
        .filter_map(|k| Some((k, solve(&m, k, end, axis)?)))
        .collect();
    for (key, (mean, largest)) in &results {
        match exact {
            Some(x) => println!(
                "  {key}: end {mean:.6} mm, F L/(E A) {x:.6}, {:+.2} %",
                percent(*mean, x)
            ),
            None => println!("  {key}: loaded face {mean:.6} mm, largest {largest:.6} mm"),
        }
        if let Some(x) = exact {
            assert!(percent(*mean, x).abs() < 2.0, "{key}");
        }
    }
    if let [(_, a), (_, b)] = results.as_slice() {
        println!("  MYSTRAN against CalculiX: {:+.3} %", percent(a.0, b.0));
        assert!(percent(a.0, b.0).abs() < 2.0);
    }
}

#[test]
fn step_bar_in_tension() {
    let exact = 10_000.0 * 100.0 / (E * 200.0);
    end_to_end(
        "bar",
        5.0,
        (0, 0.0),
        (0, 100.0),
        [10_000.0, 0., 0.],
        0,
        Some(exact),
    );
}

#[test]
fn step_box_with_hole() {
    end_to_end(
        "box-with-hole",
        3.0,
        (0, 0.0),
        (0, 100.0),
        [10_000.0, 0., 0.],
        0,
        None,
    );
}

#[test]
fn step_filleted_bracket() {
    // Foot clamped on its far end, the top of the upright pushed sideways.
    end_to_end(
        "filleted-bracket",
        3.0,
        (0, 60.0),
        (2, 40.0),
        [500.0, 0., 0.],
        0,
        None,
    );
}

/// Curved sweep patches must not hang Gmsh: a solid cylinder, sized from
/// curvature.
#[test]
fn cylinder_with_tetrahedra() {
    let Some(gmsh) = common::gmsh() else { return };
    let mut m = Model::default();
    let solid = m
        .geometry
        .add_cylinder([0.; 3], [0., 0., 1.], 10.0, 30.0, 1e-6)
        .unwrap();
    let job = GeoJob {
        volumes: vec![(solid, m.geometry.solids[&solid].surfaces.clone())],
        size: 4.0,
        quads: false,
        ..GeoJob::default()
    };
    let report = mesh_model(
        &mut m,
        &job,
        &Options::default(),
        &gmsh,
        &common::job("cylinder"),
        "Gmsh",
        &never(),
        &mut |_| {},
    )
    .unwrap();
    println!("cylinder: {} | {}", report.summary(), report.quality_text());
    assert_eq!(report.inverted, 0);
}

fn sf_geom_load(surface: Id) -> sf_model::sf_geom::GeoLoad {
    sf_model::sf_geom::GeoLoad {
        id: 1,
        set: 1,
        target: sf_model::sf_geom::Target::Surface(surface),
        kind: sf_model::sf_geom::GeoLoadKind::ForceTotal([0.0, 0.0, 100.0]),
    }
}
