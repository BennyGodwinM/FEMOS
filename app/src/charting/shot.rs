//! `--show study:<name>`: small solved cases for the pictures of the analysis
//! types. They need the CalculiX of `--solvers` or of the `solvers` folder.

use crate::panes::analysis_manager::Tab;
use crate::state::AppState;
use sf_model::results::names;
use sf_model::*;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

pub const SCENARIOS: [&str; 8] = [
    "types",
    "nonlinear",
    "function",
    "transient",
    "frequency",
    "temperature",
    "large",
    "plastic",
];

/// A cantilever strip of `nx` x `ny` hexahedra, one through the thickness,
/// held at x = 0. Node `i, j, k` is `k (nx+1)(ny+1) + j (nx+1) + i + 1`.
fn strip(nx: u32, ny: u32, length: f64, width: f64, thick: f64) -> Model {
    let mut m = Model::default();
    let id = |i: u32, j: u32, k: u32| k * (nx + 1) * (ny + 1) + j * (nx + 1) + i + 1;
    for k in 0..2 {
        for j in 0..=ny {
            for i in 0..=nx {
                let at = id(i, j, k);
                let xyz = [
                    length * f64::from(i) / f64::from(nx),
                    width * f64::from(j) / f64::from(ny),
                    thick * f64::from(k),
                ];
                m.nodes.insert(
                    at,
                    Node {
                        id: at,
                        xyz,
                        ..Node::default()
                    },
                );
            }
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let e = j * nx + i + 1;
            let face = |k| {
                [
                    id(i, j, k),
                    id(i + 1, j, k),
                    id(i + 1, j + 1, k),
                    id(i, j + 1, k),
                ]
            };
            m.elements.insert(
                e,
                Element {
                    id: e,
                    kind: ElementKind::Hexa8,
                    pid: 1,
                    nodes: [face(0), face(1)].concat(),
                    extra: ElementExtra::None,
                },
            );
        }
    }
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
                alpha: 1.2e-5,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: Some(Thermal {
                conductivity: 45.0,
                specific_heat: 4.6e8,
            }),
        },
    );
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: "Strip".into(),
            data: PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        },
    );
    let spcs = (0..2)
        .flat_map(|k| (0..=ny).map(move |j| id(0, j, k)))
        .map(|node| Spc {
            node,
            dofs: Dofs::TRANSLATIONS,
            value: 0.0,
        })
        .collect();
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "Root".into(),
            spcs,
            ..ConstraintSet::default()
        },
    );
    m
}

/// The nodes of the free end.
fn tip(m: &Model) -> Vec<Id> {
    let end = m.nodes.values().fold(0.0f64, |x, n| x.max(n.xyz[0]));
    m.nodes
        .values()
        .filter(|n| n.xyz[0] >= end)
        .map(|n| n.id)
        .collect()
}

fn tip_load(m: &mut Model, total: f64) {
    let nodes = tip(m);
    let each = total / nodes.len().max(1) as f64;
    let loads = nodes
        .into_iter()
        .map(|node| Load::Force {
            node,
            cs: 0,
            vector: [0.0, 0.0, each],
        })
        .collect();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "Tip load".into(),
            loads,
        },
    );
}

fn study(title: &str, kind: AnalysisKind) -> Analysis {
    Analysis {
        id: 1,
        title: title.into(),
        solver: "calculix".into(),
        kind,
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    }
}

/// Runs the analysis here and now and returns its results.
fn solve(s: &AppState, model: &Model, analysis: &Analysis) -> Result<Results, String> {
    let mut dirs = s.solve.solver_dirs.clone();
    dirs.push(PathBuf::from("solvers"));
    let config = sf_solve::SolverConfig {
        key: analysis.solver.clone(),
        search_dirs: dirs,
        search_standard: false,
        timeout_seconds: Some(300.0),
        ..Default::default()
    };
    let folder = std::env::temp_dir().join(format!("sf_study_{}", std::process::id()));
    let mut settings = sf_solve::JobSettings {
        folder: folder.clone(),
        ..Default::default()
    };
    settings.calculix.hexa8 = sf_calculix::Hexa8Type::C3D8I;
    let mut job = sf_solve::Job::new(
        &s.solve.registry,
        model.clone(),
        analysis.clone(),
        config,
        settings,
    )
    .map_err(|e| e.to_string())?;
    let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
    if std::env::var_os("SF_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(folder);
    }
    if !outcome.status.ok {
        return Err(outcome.status.errors.join("; "));
    }
    Ok(outcome.results)
}

fn case(name: &str) -> (Model, Analysis) {
    match name {
        "large" => {
            let mut m = strip(40, 2, 200.0, 20.0, 2.0);
            tip_load(&mut m, -60.0);
            let kind = AnalysisKind::NonlinearStatic {
                large_displacement: true,
                initial_increment: 0.1,
                max_increments: 100,
            };
            (m, study("Large deflection", kind))
        }
        "plastic" => {
            let mut m = strip(40, 4, 100.0, 20.0, 4.0);
            if let Some(material) = m.materials.get_mut(&1) {
                material.plastic = vec![[250.0, 0.0], [350.0, 0.1]];
            }
            // Past yield at the integration points, one element through the
            // thickness.
            tip_load(&mut m, -290.0);
            let kind = AnalysisKind::NonlinearStatic {
                large_displacement: true,
                initial_increment: 0.1,
                max_increments: 100,
            };
            (m, study("Yield at the root", kind))
        }
        "transient" => {
            let mut m = strip(20, 2, 200.0, 20.0, 4.0);
            tip_load(&mut m, -20.0);
            let kind = AnalysisKind::Transient {
                time_step: 2.0e-4,
                steps: 300,
                damping: 0.03,
            };
            (m, study("Step load", kind))
        }
        "frequency" => {
            let mut m = strip(20, 2, 200.0, 20.0, 4.0);
            tip_load(&mut m, -1.0);
            let kind = AnalysisKind::FrequencyResponse {
                f_start: 20.0,
                f_end: 700.0,
                steps: 40,
                damping: 0.02,
            };
            let mut a = study("Sweep", kind);
            a.settings.modes = Some(6);
            (m, a)
        }
        // A plate held hot at one end, cooled by a film on one face.
        "temperature" => {
            let mut m = strip(30, 10, 120.0, 40.0, 4.0);
            let mut loads: Vec<Load> = m
                .nodes
                .values()
                .filter(|n| n.xyz[0] == 0.0)
                .map(|n| Load::NodalTemperature {
                    node: n.id,
                    temperature: 100.0,
                })
                .collect();
            loads.extend(m.elements.values().filter_map(|e| {
                Some(Load::Convection {
                    element: e.id,
                    face: Some((*e.nodes.get(4)?, *e.nodes.get(6)?)),
                    coefficient: 0.05,
                    ambient: 20.0,
                    bottom: false,
                    function: None,
                })
            }));
            m.load_sets.insert(
                1,
                LoadSet {
                    id: 1,
                    title: "Heat".into(),
                    loads,
                },
            );
            m.constraint_sets.clear();
            let mut a = study("Cooling fin", AnalysisKind::SteadyHeat);
            a.subcases[0].constraint_set = None;
            (m, a)
        }
        _ => {
            let mut m = strip(10, 2, 100.0, 20.0, 4.0);
            tip_load(&mut m, -100.0);
            m.functions.insert(
                1,
                Function {
                    id: 1,
                    title: "Half sine pulse".into(),
                    domain: FunctionDomain::Time,
                    points: (0..=12)
                        .map(|i| {
                            let t = f64::from(i) * 0.001;
                            let v = (std::f64::consts::PI * f64::from(i) / 12.0).sin();
                            [t, if i == 12 { 0.0 } else { v }]
                        })
                        .collect(),
                    ..Function::default()
                },
            );
            let kind = AnalysisKind::NonlinearStatic {
                large_displacement: true,
                initial_increment: 0.1,
                max_increments: 100,
            };
            (m, study("Press the tip", kind))
        }
    }
}

pub fn scenario(s: &mut AppState, name: &str) {
    let (model, analysis) = case(name);
    s.doc.results = Results::default();
    let loaded = model.clone();
    s.doc.edit("Study case", None, move |m| *m = loaded);
    let stored = analysis.clone();
    s.doc.edit("Study analysis", None, move |m| {
        m.analyses.insert(stored.id, stored);
    });
    match name {
        "types" | "nonlinear" | "function" => {
            s.solve.pane.open = true;
            s.solve.pane.selected = Some(analysis.id);
            s.solve.pane.tab = if name == "function" {
                Tab::Functions
            } else {
                Tab::Setup
            };
            s.solve.pane.show_types = name == "types";
            return;
        }
        _ => {}
    }
    let results = match solve(s, &model, &analysis) {
        Ok(r) => r,
        Err(e) => {
            s.log.error(format!("--show study:{name}: {e}"));
            return;
        }
    };
    // Only the sets of this case: the example model brings its own.
    s.doc.results = Results::default();
    let last = results.sets.len();
    s.doc.add_results(results);
    let end = tip(&model).first().copied().unwrap_or(1);
    match name {
        "transient" | "frequency" => {
            s.solve.chart.open = true;
            s.solve.chart.vector = names::T3.into();
            s.solve.chart.ids = end.to_string();
        }
        _ => {}
    }
    let shown = u32::try_from(last).unwrap_or(1);
    s.doc.active.output_set = Some(shown);
    let vector = match name {
        "temperature" => names::TEMPERATURE,
        "plastic" => names::PLASTIC_STRAIN,
        _ => names::T_TOTAL,
    };
    if let Some(v) = s.viewport_mut() {
        v.display.output_set = Some(shown);
        v.display.contour = !matches!(name, "transient" | "frequency");
        v.display.vector = Some(vector.into());
        v.display.deform = matches!(name, "large" | "plastic");
        if name == "large" {
            v.display.deform_scale = crate::gfx::geometry::DeformScale::Factor(1.0);
        }
    }
    s.settings
        .layout
        .activate(crate::settings::Pane::PostProcessing);
}
