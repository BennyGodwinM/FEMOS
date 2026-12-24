//! Golden-file tests of the writer. `UPDATE_GOLDEN=1 cargo test -p sf-elmer`
//! rewrites the files of `tests/golden`; read the difference before keeping it.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use sf_model::*;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Everything the writer makes, as one text with a title line per file.
fn joined(w: &sf_elmer::Written) -> String {
    let mut out = format!("=== case.sif\n{}", w.sif);
    for (name, text) in &w.files {
        out.push_str(&format!("=== {name}\n{text}"));
    }
    for warning in &w.warnings {
        out.push_str(&format!("=== warning: {warning}\n"));
    }
    out
}

fn compare(name: &str, model: &Model, analysis: &Analysis) {
    let written = sf_elmer::write(model, analysis).unwrap();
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

fn solid_block() -> (Model, Analysis) {
    let path = root().join("fixtures/solid_block/solid_block.bdf");
    let model = sf_nastran::read_bdf_file(path).unwrap().model;
    let analysis = model.analyses.values().next().unwrap().clone();
    (model, analysis)
}

/// The 100 x 20 x 2 plate of the fixtures as one layer of 4 x 2 hexahedra,
/// clamped at x = 0, with a pressure on top, a tip force and gravity.
fn plate() -> (Model, Analysis) {
    let mut m = Model::default();
    let (nx, ny) = (4u32, 2u32);
    let id = |i: u32, j: u32, k: u32| 1 + i + (nx + 1) * (j + (ny + 1) * k);
    for k in 0..2 {
        for j in 0..=ny {
            for i in 0..=nx {
                let n = id(i, j, k);
                let xyz = [f64::from(i) * 25.0, f64::from(j) * 10.0, f64::from(k) * 2.0];
                m.nodes.insert(
                    n,
                    Node {
                        id: n,
                        xyz,
                        ..Node::default()
                    },
                );
            }
        }
    }
    let mut pressures = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let e = 1 + i + nx * j;
            let nodes = vec![
                id(i, j, 0),
                id(i + 1, j, 0),
                id(i + 1, j + 1, 0),
                id(i, j + 1, 0),
                id(i, j, 1),
                id(i + 1, j, 1),
                id(i + 1, j + 1, 1),
                id(i, j + 1, 1),
            ];
            pressures.push(Load::Pressure {
                element: e,
                pressure: 0.01,
                face: Some((nodes[4], nodes[6])),
                direction: None,
            });
            m.elements.insert(
                e,
                Element {
                    id: e,
                    kind: ElementKind::Hexa8,
                    pid: 1,
                    nodes,
                    extra: ElementExtra::None,
                },
            );
        }
    }
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: "SOLID".into(),
            data: PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        },
    );
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "ALUMINIUM".into(),
            data: MaterialData::Isotropic {
                e: Some(70000.0),
                g: None,
                nu: Some(0.33),
                rho: 2.7e-9,
                alpha: 0.0,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            thermal: Some(Thermal {
                conductivity: 167.0,
                specific_heat: 8.96e8,
            }),
            plastic: Vec::new(),
        },
    );
    let mut loads = pressures;
    loads.push(Load::Force {
        node: id(nx, 0, 1),
        cs: 0,
        vector: [0.0, 0.0, -10.0],
    });
    loads.push(Load::Gravity {
        cs: 0,
        accel: [0.0, 0.0, -9810.0],
    });
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads,
        },
    );
    let spcs = (0..=ny)
        .flat_map(|j| {
            (0..2).map(move |k| Spc {
                node: id(0, j, k),
                dofs: Dofs::ALL,
                value: 0.0,
            })
        })
        .collect();
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: String::new(),
            spcs,
            equations: Vec::new(),
        },
    );
    let analysis = Analysis {
        id: 1,
        solver: "elmer".into(),
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    (m, analysis)
}

#[test]
fn solid_block_statics() {
    let (model, analysis) = solid_block();
    compare("solid_block_static", &model, &analysis);
}

#[test]
fn plate_statics_and_modes() {
    let (model, mut analysis) = plate();
    compare("plate_static", &model, &analysis);
    analysis.kind = AnalysisKind::Modes {
        count: 6,
        f_min: None,
        f_max: None,
        method: String::new(),
    };
    compare("plate_modes", &model, &analysis);
}

#[test]
fn plate_heat_conduction() {
    let (mut model, mut analysis) = plate();
    let loads = &mut model.load_sets.get_mut(&1).unwrap().loads;
    let top = model.elements[&4].nodes.clone();
    *loads = vec![
        Load::HeatFlux {
            element: 1,
            face: Some((1, 7)),
            flux: 5.0,
            bottom: false,
        },
        Load::Convection {
            element: 4,
            face: Some((top[4], top[6])),
            coefficient: 0.025,
            ambient: 20.0,
            bottom: false,
            function: None,
        },
        Load::HeatSource {
            node: 3,
            power: 100.0,
        },
        Load::NodalTemperature {
            node: 1,
            temperature: 100.0,
        },
    ];
    analysis.kind = AnalysisKind::SteadyHeat;
    analysis.subcases[0].constraint_set = None;
    compare("plate_heat_steady", &model, &analysis);
    analysis.kind = AnalysisKind::TransientHeat {
        time_step: 0.5,
        steps: 10,
    };
    analysis.settings.initial_temperature = Some(20.0);
    compare("plate_heat_transient", &model, &analysis);
}

#[test]
fn what_cannot_be_written_is_refused() {
    let (model, analysis) = plate();
    let refused = |m: &Model, a: &Analysis, word: &str| {
        let found = sf_elmer::refusals(m, a);
        assert!(
            found.iter().any(|r| r.message.contains(word)),
            "{word}: {found:?}"
        );
    };
    let mut shell = model.clone();
    shell.elements.get_mut(&1).unwrap().kind = ElementKind::Quad4;
    refused(&shell, &analysis, "shells are not translated");

    let mut moment = model.clone();
    moment
        .load_sets
        .get_mut(&1)
        .unwrap()
        .loads
        .push(Load::Moment {
            node: 5,
            cs: 0,
            vector: [1.0, 0.0, 0.0],
        });
    refused(&moment, &analysis, "no rotations");

    let mut two = analysis.clone();
    two.subcases.push(two.subcases[0].clone());
    refused(&model, &two, "one subcase");

    let mut buckling = analysis.clone();
    buckling.kind = AnalysisKind::Buckling { count: 1 };
    refused(&model, &buckling, "statics");

    let mut cold = model.clone();
    cold.load_sets.get_mut(&1).unwrap().loads = vec![Load::DefaultTemperature { temperature: 1.0 }];
    refused(&cold, &analysis, "thermal stress");
}

/// A pressure pushes into the solid: on the top face the traction is down.
#[test]
fn pressure_points_into_the_solid() {
    let (model, analysis) = plate();
    let written = sf_elmer::write(&model, &analysis).unwrap();
    assert!(
        written.sif.contains("Force 3 = Real -0.01"),
        "{}",
        written.sif
    );
}

#[test]
fn wedge_midside_order_follows_elmer() {
    let (mut model, analysis) = plate();
    model.elements.clear();
    model.load_sets.get_mut(&1).unwrap().loads.clear();
    for n in 1..=15u32 {
        model.nodes.insert(
            n,
            Node {
                id: n,
                xyz: [f64::from(n), f64::from(n * n), 0.0],
                ..Node::default()
            },
        );
    }
    model.elements.insert(
        1,
        Element {
            id: 1,
            kind: ElementKind::Penta15,
            pid: 1,
            nodes: (1..=15).collect(),
            extra: ElementExtra::None,
        },
    );
    model.constraint_sets.get_mut(&1).unwrap().spcs.clear();
    let written = sf_elmer::write(&model, &analysis).unwrap();
    let elements = &written.files[2].1;
    assert_eq!(elements, "1 1 715 1 2 3 4 5 6 7 8 9 13 14 15 10 11 12\n");
}
