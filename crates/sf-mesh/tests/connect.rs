//! Connections, measuring, mass properties and projection against hand
//! numbers, and a two-plate lap joint joined with every connection type and
//! solved by MYSTRAN and CalculiX.

use sf_mesh::between::{mapped_surface, BetweenOptions};
use sf_mesh::connect::{self, FastenerAt, FastenerSpec, MakeOptions, Sides};
use sf_mesh::place::{self, Onto};
use sf_mesh::{create, measure, IdRules};
use sf_model::assembly::ConnectionKind;
use sf_model::*;
use sf_solve::{find_executable, Job, JobSettings, Registry, SolverConfig};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[path = "../../sf-solve/tests/common/lock.rs"]
mod lock;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

fn material() -> Material {
    Material {
        id: 1,
        title: "Aluminium".into(),
        data: MaterialData::Isotropic {
            e: Some(70000.0),
            g: None,
            nu: Some(0.3),
            rho: 2.0,
            alpha: 0.0,
            tref: 0.0,
            ge: 0.0,
            allowables: [0.0; 3],
        },
        plastic: Vec::new(),
        thermal: None,
    }
}

fn shell(id: Id) -> Property {
    Property {
        id,
        title: format!("Plate {id}"),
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
    }
}

fn plate(m: &mut Model, pid: Id, x0: f64, x1: f64, z: f64, n: u32) {
    let rules = IdRules::default();
    let corners = [[x0, 0.0], [x1, 0.0], [x1, 20.0], [x0, 20.0]].map(|p| {
        create::node(m, 0, [p[0], p[1], z], 0, &rules)
            .unwrap()
            .created_nodes[0]
    });
    let opts = BetweenOptions {
        pid,
        ..BetweenOptions::default()
    };
    mapped_surface(m, corners, n, 2, [1.0, 1.0], &opts).unwrap();
}

/// Two 60 x 20 x 2 plates lapping over x = 40..60, their mid-surfaces 2 apart.
/// The left end of the first is fixed; 100 pulls the right end of the second.
fn lap() -> Model {
    let mut m = Model::default();
    m.materials.insert(1, material());
    m.properties.insert(1, shell(1));
    m.properties.insert(2, shell(2));
    plate(&mut m, 1, 0.0, 60.0, 0.0, 6);
    plate(&mut m, 2, 40.0, 100.0, 2.0, 6);
    let positions = m.node_positions();
    let at = |x: f64| -> Vec<Id> {
        positions
            .iter()
            .filter(|(_, p)| (p[0] - x).abs() < 1e-9)
            .map(|(&i, _)| i)
            .collect()
    };
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "Root".into(),
            spcs: at(0.0)
                .into_iter()
                .map(|node| Spc {
                    node,
                    dofs: Dofs::ALL,
                    value: 0.0,
                })
                .collect(),
            equations: Vec::new(),
        },
    );
    let tip = at(100.0);
    assert_eq!(tip.len(), 3);
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "Pull".into(),
            loads: tip
                .into_iter()
                .zip([25.0, 50.0, 25.0])
                .map(|(node, f)| Load::Force {
                    node,
                    cs: 0,
                    vector: [f, 0.0, 0.0],
                })
                .collect(),
        },
    );
    m.analyses.insert(
        1,
        Analysis {
            id: 1,
            title: "Static".into(),
            solver: "mystran".into(),
            subcases: vec![Subcase {
                id: 1,
                load_set: Some(1),
                constraint_set: Some(1),
                ..Subcase::default()
            }],
            ..Analysis::default()
        },
    );
    m
}

fn options(kind: ConnectionKind) -> MakeOptions {
    MakeOptions {
        title: kind.label().into(),
        // No rotational stiffness: a torsion spring between two shell nodes has
        // nothing to resist the shells' free drilling rotation.
        stiffness: [1e5, 1e5, 1e5, 0.0, 0.0, 0.0],
        tolerance: 2.5,
        rules: IdRules::default(),
    }
}

fn joined(kind: ConnectionKind) -> Model {
    let mut m = lap();
    if kind == ConnectionKind::Fastener {
        for x in [45.0, 55.0] {
            let spec = FastenerSpec {
                at: FastenerAt::Point {
                    point: [x, 10.0, 1.0],
                    plates: [1, 2],
                },
                diameter: 5.0,
                spider_radius: 11.5,
                stiffness: [1e5, 1e4, 1e4, 1e5, 1e5, 1e5],
                title: "Fastener".into(),
                rules: IdRules::default(),
            };
            connect::create_fastener(&mut m, &spec).unwrap();
        }
    } else {
        let contacts = connect::detect(&m, &Sides::Properties, 2.5).unwrap();
        assert_eq!(contacts.len(), 1);
        connect::create(&mut m, kind, &contacts[0].ties, &options(kind)).unwrap();
    }
    m
}

#[test]
fn the_lap_is_found_within_the_tolerance_only() {
    let m = lap();
    assert!(connect::detect(&m, &Sides::Properties, 1.9)
        .unwrap()
        .is_empty());
    let c = connect::detect(&m, &Sides::Properties, 2.0).unwrap();
    // x = 40, 50, 60 by y = 0, 10, 20.
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].ties.len(), 9);
    for t in &c[0].ties {
        close(t.distance, 2.0);
        close(t.weights.iter().map(|w| w.1).sum(), 1.0);
    }
    assert!(connect::detect(&m, &Sides::Properties, f64::NAN).is_err());
}

#[test]
fn deleting_a_connection_restores_the_parts() {
    for kind in ConnectionKind::ALL {
        let before = lap();
        let mut m = joined(kind);
        assert_ne!(m, before, "{}", kind.label());
        for id in m.connections.keys().copied().collect::<Vec<_>>() {
            connect::delete(&mut m, id).unwrap();
        }
        assert_eq!(m, before, "{}", kind.label());
    }
}

fn config(key: &str) -> Option<SolverConfig> {
    let dir = sf_solve::solvers_env().0.map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../solvers"),
        PathBuf::from,
    );
    let config = SolverConfig {
        key: key.to_string(),
        search_dirs: vec![dir],
        search_standard: false,
        timeout_seconds: Some(lock::timeout_seconds()),
        ..SolverConfig::default()
    };
    let solver = Registry::builtin().get(key)?;
    if find_executable(solver.def(), &config).is_err() {
        eprintln!("SKIPPED: no {key}");
        return None;
    }
    Some(config)
}

/// The sum of the root's reactions along x, and the largest tip movement.
fn solve(model: &Model, key: &str, config: &SolverConfig, tag: &str) -> (f64, f64) {
    let target = if key == "calculix" {
        connect::Target::CalculiX
    } else {
        connect::Target::Nastran
    };
    let prepared = connect::realise(model, target).map_or_else(|| model.clone(), |r| r.0);
    let folder =
        std::env::temp_dir().join(format!("sf-connect-{key}-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut analysis = prepared.analyses[&1].clone();
    analysis.solver = key.to_string();
    let settings = JobSettings {
        folder: folder.clone(),
        ..JobSettings::default()
    };
    let mut job = Job::new(
        &Registry::builtin(),
        prepared.clone(),
        analysis,
        config.clone(),
        settings,
    )
    .unwrap();
    let turn = lock::acquire();
    let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
    drop(turn);
    assert!(
        outcome.status.ok && !outcome.results.sets.is_empty(),
        "{key} {tag}: {:?} {:?} in {} ({})",
        outcome.end,
        outcome.status.errors,
        folder.display(),
        lock::limit_note()
    );
    let set = &outcome.results.sets[0];
    let reaction = set.vector(names::CF1).expect("reactions");
    let root: f64 = prepared.constraint_sets[&1]
        .spcs
        .iter()
        .filter_map(|s| reaction.get(s.node))
        .sum();
    let t1 = set.vector(names::T1).expect("displacements");
    let tip = t1.range().map_or(0.0, |r| r.1);
    if (root + 100.0).abs() < 0.5 {
        let _ = std::fs::remove_dir_all(&folder);
    }
    (root, tip)
}

#[test]
fn every_connection_carries_the_load_in_both_solvers() {
    for key in ["mystran", "calculix"] {
        let Some(config) = config(key) else { continue };
        for kind in ConnectionKind::ALL {
            let model = joined(kind);
            let tag = format!("{kind:?}");
            let (root, tip) = solve(&model, key, &config, &tag);
            eprintln!("{key} {tag}: root reaction {root:.4}, largest T1 {tip:.6}");
            assert!((root + 100.0).abs() < 0.5, "{key} {tag}: {root}");
            // 100 over two 60 long 40 mm2 strips stretches them about 0.0036;
            // an unconnected plate would fly off.
            assert!(tip > 0.0015 && tip < 0.5, "{key} {tag}: {tip}");
        }
    }
}

#[test]
fn measured_lengths_areas_and_angles() {
    let m = lap();
    let e = measure::extent(&m, None).unwrap();
    close(e.area, 2400.0);
    close(
        measure::point_line([3.0, 4.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0])
            .unwrap()
            .0,
        4.0,
    );
    let n = measure::plane_normal([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
    close(measure::point_plane([5.0, 5.0, -7.0], [0.0; 3], n).0, -7.0);
    close(
        measure::angle_at([1.0, 0.0, 0.0], [0.0; 3], [1.0, 1.0, 0.0]).unwrap(),
        45.0,
    );
    close(measure::angle_between_normals(&m, 1, 13).unwrap(), 0.0);
    assert!(measure::angle_at([0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]).is_err());
}

#[test]
fn mass_properties_of_two_point_masses_in_a_turned_system() {
    let mut m = Model::default();
    for (id, x) in [(1, 1.0), (2, 3.0)] {
        m.nodes.insert(
            id,
            Node {
                id,
                xyz: [x, 0.0, 0.0],
                ..Node::default()
            },
        );
        m.elements.insert(
            id,
            Element {
                id,
                kind: ElementKind::Mass,
                pid: 0,
                nodes: vec![id],
                extra: ElementExtra::Mass {
                    cs: 0,
                    mass: 2.0,
                    offset: [0.0; 3],
                    inertia: [0.0; 6],
                },
            },
        );
    }
    // Local x along basic y, so the masses lie on the local -y axis.
    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: "turned".into(),
            kind: CoordKind::Rectangular,
            ref_cs: 0,
            origin: [0.0; 3],
            z_point: [0.0, 0.0, 1.0],
            xz_point: [0.0, 1.0, 0.0],
        },
    );
    let p = measure::mass_properties(&m, None, 1).unwrap();
    close(p.mass, 4.0);
    close(p.cg_basic[0], 2.0);
    close(p.cg[1], -2.0);
    close(p.inertia_cg[0][0], 4.0);
    close(p.inertia_cg[1][1], 0.0);
    close(p.inertia_cg[2][2], 4.0);
    // About the origin: 2 * 1 + 2 * 9 = 20.
    close(p.inertia_origin[2][2], 20.0);
    let one = measure::mass_properties(&m, Some(&[2]), 0).unwrap();
    close(one.mass, 2.0);
    close(one.cg[0], 3.0);
    assert!(measure::mass_properties(&m, None, 9).is_err());
}

#[test]
fn a_unit_cube_has_unit_volume() {
    let mut m = Model::default();
    let corners = [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ];
    for (i, c) in corners.iter().enumerate() {
        let id = i as Id + 1;
        m.nodes.insert(
            id,
            Node {
                id,
                xyz: c.map(f64::from),
                ..Node::default()
            },
        );
    }
    m.elements.insert(
        1,
        Element {
            id: 1,
            kind: ElementKind::Hexa8,
            pid: 0,
            nodes: (1..=8).collect(),
            extra: ElementExtra::None,
        },
    );
    close(measure::extent(&m, None).unwrap().volume, 1.0);
}

#[test]
fn nodes_project_onto_planes_lines_and_faces_and_move_and_turn() {
    let mut m = lap();
    let id = create::node(&mut m, 0, [13.0, 7.0, 9.0], 0, &IdRules::default())
        .unwrap()
        .created_nodes[0];
    let at = |m: &Model| m.nodes[&id].xyz;
    let first_plate: Vec<Id> = (1..=12).collect();
    place::project(&mut m, &[id], &Onto::Faces(first_plate)).unwrap();
    for (got, want) in at(&m).iter().zip([13.0, 7.0, 0.0]) {
        close(*got, want);
    }
    place::project(
        &mut m,
        &[id],
        &Onto::Line {
            a: [0.0; 3],
            b: [1.0, 1.0, 0.0],
        },
    )
    .unwrap();
    close(at(&m)[0], 10.0);
    close(at(&m)[1], 10.0);
    place::move_to(&mut m, &[id], 0, [Some(2.0), None, Some(5.0)]).unwrap();
    for (got, want) in at(&m).iter().zip([2.0, 10.0, 5.0]) {
        close(*got, want);
    }
    place::project(
        &mut m,
        &[id],
        &Onto::Plane {
            point: [0.0, 0.0, 1.0],
            normal: [0.0, 0.0, 2.0],
        },
    )
    .unwrap();
    for (got, want) in at(&m).iter().zip([2.0, 10.0, 1.0]) {
        close(*got, want);
    }
    // Turning x onto y about the origin.
    place::rotate_to(&mut m, &[id], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
    close(at(&m)[0], -10.0);
    close(at(&m)[1], 2.0);
    let before = m.clone();
    assert!(place::move_to(&mut m, &[id, 9999], 0, [Some(0.0), None, None]).is_err());
    assert_eq!(m, before);
}
