//! Runs written decks through CalculiX when the bundled `ccx` is present
//! (skipped with a message otherwise), to check the conventions against the solver.

mod common;

#[path = "../../sf-solve/tests/common/lock.rs"]
mod lock;

use common::*;
use sf_calculix::*;
use sf_model::*;
use std::io::Write;
use std::path::{Path, PathBuf};

/// `ccx` under `FEMOS_SOLVERS` or the workspace `solvers` folder.
fn ccx() -> Option<PathBuf> {
    let dir = std::env::var_os("FEMOS_SOLVERS")
        .or_else(|| std::env::var_os("STRESSFIELD_SOLVERS"))
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../solvers"),
            PathBuf::from,
        );
    let p = dir.join("calculix/ccx_i4_static.exe");
    if p.exists() {
        return Some(p);
    }
    // Written past the test harness's capture, so a skip shows in the log.
    let note = format!("SKIPPED: no CalculiX under {}", dir.display());
    let _ = writeln!(std::io::stderr(), "{note}");
    None
}

/// Solves a deck and returns the DAT file.
fn solve(ccx: &Path, name: &str, deck: &str) -> String {
    let dir = std::env::temp_dir().join(format!("sf_calculix_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("job.inp"), deck).unwrap();
    let _turn = lock::acquire();
    let out = std::process::Command::new(ccx)
        .arg("job")
        .current_dir(&dir)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success() && !log.contains("*ERROR"),
        "{name}:\n{log}\n{deck}"
    );
    let dat = std::fs::read_to_string(dir.join("job.dat")).unwrap_or_default();
    std::fs::remove_dir_all(&dir).unwrap();
    dat
}

/// Displacement of `node` in the first displacement table.
fn displacement(dat: &str, node: Id) -> [f64; 3] {
    let line = dat
        .lines()
        .skip_while(|l| !l.contains("displacements"))
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|f| f.len() == 4 && f[0] == node.to_string())
        .unwrap_or_else(|| panic!("node {node} not in\n{dat}"));
    std::array::from_fn(|i| line[i + 1].parse().unwrap())
}

#[test]
fn ccx_accepts_the_full_deck() {
    let Some(ccx) = ccx() else { return };
    let mut m = everything();
    // The shared model is loosely held; a solvable one needs no rigid body modes.
    let held: Vec<(Id, Dofs)> = m
        .elements
        .values()
        .filter(|e| e.id <= 13)
        .flat_map(|e| e.nodes.iter().take(4))
        .chain(&[5000, 5020])
        .map(|&n| match n {
            1105 | 1106 => (n, Dofs::NONE.with(2).with(3)),
            1102 => (n, Dofs::NONE.with(2).with(3)),
            5000 => (n, Dofs::ALL),
            _ => (n, Dofs::TRANSLATIONS),
        })
        .chain([(5021, Dofs::NONE.with(3))])
        .collect();
    // The averaging element needs independent nodes that have stiffness.
    if let Some(e) = m.elements.get_mut(&26) {
        let nodes = vec![1204, 1205, 1206];
        e.nodes = [vec![5010], nodes.clone()].concat();
        let term = InterpTerm {
            weight: 1.0,
            dofs: Dofs::TRANSLATIONS,
            nodes,
        };
        e.extra = ElementExtra::Interp {
            ref_dofs: Dofs::TRANSLATIONS,
            terms: vec![term],
        };
    }
    for n in [5011, 5012, 5013] {
        m.nodes.remove(&n);
    }
    for set in m.constraint_sets.values_mut() {
        set.spcs.extend(held.iter().map(|&(node, dofs)| Spc {
            node,
            dofs,
            value: 0.0,
        }));
    }
    let opts = Options {
        print_dat: true,
        ..Options::default()
    };
    let w = write_inp(&m, Some(&m.analyses[&1]), &opts).unwrap();
    let dat = solve(&ccx, "everything", &w.text);
    assert_eq!(
        dat.matches("displacements").count(),
        2,
        "both steps solve:\n{dat}"
    );
}

/// Positive pressure on a shell pushes along the normal; a positive Nastran
/// offset puts the mid surface on the normal side.
#[test]
fn shell_conventions_match_nastran() {
    let Some(ccx) = ccx() else { return };
    let mut m = Model::default();
    add_unit(&mut m, 1, ElementKind::Quad4, 1, 0.0);
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "A".into(),
            data: MaterialData::Isotropic {
                e: Some(1e6),
                g: None,
                nu: Some(0.0),
                rho: 0.0,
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
            title: String::new(),
            data: PropertyData::Shell {
                mid: 1,
                thickness: 0.1,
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
    m.elements.get_mut(&1).unwrap().extra = ElementExtra::Shell {
        material_angle: MaterialAngle::Theta(0.0),
        z_offset: 0.02,
        corner_thickness: None,
    };
    let clamp = |node| Spc {
        node,
        dofs: Dofs::ALL,
        value: 0.0,
    };
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs: vec![clamp(100), clamp(103)],
            ..ConstraintSet::default()
        },
    );
    let push = Load::Pressure {
        element: 1,
        pressure: 1.0,
        face: None,
        direction: None,
    };
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: vec![push],
        },
    );
    let sub = Subcase {
        id: 1,
        load_set: Some(1),
        constraint_set: Some(1),
        ..Subcase::default()
    };
    let mut a = Analysis {
        id: 1,
        title: String::new(),
        solver: "calculix".into(),
        kind: AnalysisKind::Static,
        subcases: vec![sub],
        outputs: OutputRequests::default(),
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
        settings: Default::default(),
    };
    let opts = Options {
        print_dat: true,
        ..Options::default()
    };
    let text = write_inp(&m, Some(&a), &opts).unwrap().text;
    assert!(
        displacement(&solve(&ccx, "pressure", &text), 101)[2] > 0.0,
        "{text}"
    );

    // Expanded 3D output shows where CalculiX put the material.
    a.extra_lines = vec!["*NODE FILE, OUTPUT=3D".into(), "U".into()];
    let text = write_inp(&m, Some(&a), &opts).unwrap().text;
    let dir = std::env::temp_dir().join(format!("sf_calculix_offset_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("job.inp"), &text).unwrap();
    let _turn = lock::acquire();
    std::process::Command::new(&ccx)
        .arg("job")
        .current_dir(&dir)
        .output()
        .unwrap();
    let frd = std::fs::read_to_string(dir.join("job.frd")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    // Node records are fixed width: " -1", 10 characters of id, 3 x 12.
    let z: Vec<f64> = frd
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("2C"))
        .skip(1)
        .take_while(|l| l.starts_with(" -1"))
        .map(|l| l[37..49].trim().parse().unwrap())
        .collect();
    let (low, high) = z
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(
        ((low + high) / 2.0 - 0.02).abs() < 1e-4,
        "mid surface at {}..{}\n{text}",
        low,
        high
    );
}

/// A pressure on each face of a unit brick squeezes it along that face's axis,
/// which checks the face numbering against the solver.
#[test]
fn solid_face_pressure_acts_on_the_named_face() {
    let Some(ccx) = ccx() else { return };
    // (corner and diagonal of the face, loaded corner, axis, sign of motion)
    let faces = [
        ((0, 2), 0, 2, 1.0),
        ((4, 6), 6, 2, -1.0),
        ((0, 5), 0, 1, 1.0),
        ((1, 6), 1, 0, -1.0),
        ((2, 7), 2, 1, -1.0),
        ((3, 4), 3, 0, 1.0),
    ];
    for (i, ((a, b), probe, axis, sign)) in faces.into_iter().enumerate() {
        let mut m = Model::default();
        let n = add_unit(&mut m, 1, ElementKind::Hexa8, 1, 0.0);
        m.materials.insert(
            1,
            Material {
                id: 1,
                title: "A".into(),
                data: MaterialData::Isotropic {
                    e: Some(1000.0),
                    g: None,
                    nu: Some(0.0),
                    rho: 0.0,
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
                title: String::new(),
                data: PropertyData::Solid {
                    mid: 1,
                    material_cs: None,
                },
            },
        );
        // Hold the opposite face in the loaded direction, plus rigid motion.
        let unit = unit_element(ElementKind::Hexa8);
        let held = if sign > 0.0 { 1.0 } else { 0.0 };
        let mut spcs: Vec<Spc> = (0..8)
            .filter(|&k| unit[k][axis] == held)
            .map(|k| Spc {
                node: n[k],
                dofs: Dofs::NONE.with(axis as u8 + 1),
                value: 0.0,
            })
            .collect();
        for other in (0..3).filter(|&d| d != axis) {
            spcs.extend((0..8).filter(|&k| unit[k][other] == 0.0).map(|k| Spc {
                node: n[k],
                dofs: Dofs::NONE.with(other as u8 + 1),
                value: 0.0,
            }));
        }
        m.constraint_sets.insert(
            1,
            ConstraintSet {
                id: 1,
                spcs,
                ..ConstraintSet::default()
            },
        );
        let load = Load::Pressure {
            element: 1,
            pressure: 1.0,
            face: Some((n[a], n[b])),
            direction: None,
        };
        m.load_sets.insert(
            1,
            LoadSet {
                id: 1,
                title: String::new(),
                loads: vec![load],
            },
        );
        let sub = Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        };
        let an = Analysis {
            id: 1,
            title: String::new(),
            solver: "calculix".into(),
            kind: AnalysisKind::Static,
            subcases: vec![sub],
            outputs: OutputRequests::default(),
            params: Default::default(),
            extra_lines: Vec::new(),
            solution: Default::default(),
            settings: Default::default(),
        };
        let text = write_inp(
            &m,
            Some(&an),
            &Options {
                print_dat: true,
                ..Options::default()
            },
        )
        .unwrap()
        .text;
        let u = displacement(&solve(&ccx, &format!("face{i}"), &text), n[probe]);
        assert!(
            (u[axis] - sign * 0.001).abs() < 1e-7,
            "face {i}: {u:?}\n{text}"
        );
    }
}

/// Every fixture deck, rewritten by this crate, gives the same displacements.
#[test]
fn rewritten_fixtures_solve_the_same() {
    let Some(ccx) = ccx() else { return };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for case in [
        "beam_cantilever/beam_cantilever",
        "plate_pressure/plate_pressure_s8r",
        "solid_block_tet/solid_block_tet",
        "mixed/mixed_static",
    ] {
        let path = root.join(format!("{case}.inp"));
        if !path.exists() {
            continue;
        }
        let original = std::fs::read_to_string(&path).unwrap();
        let m = read_inp_file(&path).unwrap().model;
        let opts = Options {
            print_dat: true,
            ..Options::default()
        };
        let opts = if case.contains("beam") {
            Options {
                bar: BarType::B31,
                ..opts
            }
        } else {
            opts
        };
        let rewritten = write_inp(&m, Some(&m.analyses[&1]), &opts).unwrap().text;
        let name = case.replace('/', "_");
        let a = solve(&ccx, &format!("{name}_a"), &original);
        let b = solve(&ccx, &format!("{name}_b"), &rewritten);
        let scale = m
            .nodes
            .keys()
            .map(|&n| displacement(&a, n))
            .flat_map(|u| u.map(f64::abs))
            .fold(0.0, f64::max);
        for &n in m.nodes.keys() {
            if case.contains("mixed") && n == 21 {
                // The rotation node of the original deck; unused after rewriting.
                continue;
            }
            let (x, y) = (displacement(&a, n), displacement(&b, n));
            for i in 0..3 {
                assert!(
                    (x[i] - y[i]).abs() <= 1e-5 * scale,
                    "{case} node {n}: {x:?} {y:?}\n{rewritten}"
                );
            }
        }
    }
}
