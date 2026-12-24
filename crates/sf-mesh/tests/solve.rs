//! A model built only with sf-mesh operations solves: a cantilever plate
//! meshed between four corners, solved by MYSTRAN, against beam theory
//! (fixtures/README.md, plate_cantilever: 200 x 40 x 2, 10 x 2 quads, 10 N).

use sf_mesh::between::{mapped_surface, BetweenOptions};
use sf_mesh::{create, IdRules};
use sf_model::*;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[path = "../../sf-solve/tests/common/lock.rs"]
mod lock;

/// MYSTRAN under `FEMOS_SOLVERS` or the workspace `solvers` folder.
fn mystran() -> Option<PathBuf> {
    let dir = std::env::var_os("FEMOS_SOLVERS")
        .or_else(|| std::env::var_os("STRESSFIELD_SOLVERS"))
        .map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../solvers"),
            PathBuf::from,
        );
    let found = std::fs::read_dir(dir.join("mystran"))
        .ok()
        .and_then(|entries| {
            let mut paths = entries.flatten().map(|e| e.path());
            paths.find(|p| p.extension().is_some_and(|x| x == "exe"))
        });
    if found.is_none() {
        // Written past the test harness's capture, so a skip shows in the log.
        let note = format!("SKIPPED: no MYSTRAN under {}", dir.display());
        let _ = writeln!(std::io::stderr(), "{note}");
    }
    found
}

fn cantilever() -> Model {
    let mut m = Model {
        title: "Meshed cantilever".into(),
        ..Model::default()
    };
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "Steel".into(),
            data: MaterialData::Isotropic {
                e: Some(210000.0),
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
            title: "Plate 2".into(),
            data: PropertyData::Shell {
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
        },
    );
    let rules = IdRules::default();
    let mut corners = [0; 4];
    for (slot, xy) in corners
        .iter_mut()
        .zip([[0.0, 0.0], [200.0, 0.0], [200.0, 40.0], [0.0, 40.0]])
    {
        let made = create::node(&mut m, 0, [xy[0], xy[1], 0.0], 0, &rules).unwrap();
        *slot = made.created_nodes[0];
    }
    let opts = BetweenOptions {
        pid: 1,
        ..BetweenOptions::default()
    };
    mapped_surface(&mut m, corners, 10, 2, [1.0, 1.0], &opts).unwrap();

    let positions = m.node_positions();
    let at = |x: f64| {
        positions
            .iter()
            .filter(move |(_, p)| (p[0] - x).abs() < 1e-9)
    };
    let spcs = at(0.0)
        .map(|(&node, _)| Spc {
            node,
            dofs: Dofs::ALL,
            value: 0.0,
        })
        .collect();
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "Root".into(),
            spcs,
            equations: Vec::new(),
        },
    );
    // 10 N spread consistently over the two tip edges.
    let loads = at(200.0)
        .map(|(&node, p)| {
            let share = if (p[1] - 20.0).abs() < 1e-9 { 5.0 } else { 2.5 };
            Load::Force {
                node,
                cs: 0,
                vector: [0.0, 0.0, -share],
            }
        })
        .collect();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "Tip".into(),
            loads,
        },
    );
    m.analyses.insert(
        1,
        Analysis {
            id: 1,
            title: "Static".into(),
            solver: "mystran".into(),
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
        },
    );
    m
}

#[test]
fn a_meshed_cantilever_matches_beam_theory_in_mystran() {
    let model = cantilever();
    assert_eq!((model.nodes.len(), model.elements.len()), (33, 20));
    let Some(exe) = mystran() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("sf-mesh-solve-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let options = sf_nastran::Options {
        flavor: sf_nastran::Flavor::Mystran,
        ..Default::default()
    };
    let deck = sf_nastran::write_bdf(&model, model.analyses.get(&1), &options).unwrap();
    std::fs::write(dir.join("plate.bdf"), deck).unwrap();
    let _turn = lock::acquire();
    let run = Command::new(&exe)
        .arg("plate.bdf")
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("MYSTRAN terminated normally."), "{stdout}");
    let (results, _) = sf_f06::read_f06_file(dir.join("plate.F06"), Some(&model)).unwrap();
    let t3 = results.sets[0].vector(names::T3).unwrap();
    let tip = model
        .node_positions()
        .iter()
        .find(|(_, p)| p[0] == 200.0 && p[1] == 40.0)
        .map(|x| *x.0)
        .unwrap();
    let got = t3.get(tip).unwrap();
    // F L^3 / (3 E I) with I = 40 * 2^3 / 12.
    let theory = -10.0 * 200f64.powi(3) / (3.0 * 210000.0 * (40.0 * 8.0 / 12.0));
    let error = (got - theory) / theory * 100.0;
    println!("MYSTRAN tip T3 = {got:.6}, beam theory {theory:.6}, difference {error:.2}%");
    assert!(error.abs() < 5.0, "{error}%");
    std::fs::remove_dir_all(&dir).ok();
}
