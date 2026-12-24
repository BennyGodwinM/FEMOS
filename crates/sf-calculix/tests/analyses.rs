//! The deck text of the analysis types.

mod common;

use common::*;
use sf_calculix::*;
use sf_model::*;

fn analysis(kind: AnalysisKind, subcases: Vec<Subcase>) -> Analysis {
    Analysis {
        id: 1,
        kind,
        subcases,
        ..Analysis::default()
    }
}

fn deck(edit: impl Fn(&mut Model, &mut Analysis), kind: AnalysisKind) -> String {
    let mut m = everything();
    let subcases = m.analyses[&1].subcases.clone();
    let mut a = analysis(kind, subcases);
    edit(&mut m, &mut a);
    write_inp(&m, Some(&a), &Options::default()).unwrap().text
}

fn has(text: &str, wanted: &[&str]) {
    for w in wanted {
        assert!(text.contains(w), "missing {w:?} in\n{text}");
    }
}

fn transient() -> AnalysisKind {
    AnalysisKind::Transient {
        time_step: 0.5,
        steps: 4,
        damping: 0.02,
    }
}

#[test]
fn nonlinear_increments_controls_and_plasticity() {
    let text = deck(
        |m, a| {
            if let Some(material) = m.materials.values_mut().next() {
                material.plastic = vec![[250.0, 0.0], [300.0, 0.1]];
            }
            a.settings.step_time = Some(2.0);
            a.settings.min_increment = Some(1e-4);
            a.settings.max_increment = Some(0.5);
            a.settings.residual_tolerance = Some(0.01);
            a.settings.output_every = Some(3);
        },
        AnalysisKind::NonlinearStatic {
            large_displacement: true,
            initial_increment: 0.25,
            max_increments: 50,
        },
    );
    has(
        &text,
        &[
            "*PLASTIC\n250., 0.\n300., 0.1\n",
            "*STEP, INC=50, NLGEOM\n",
            "*STATIC\n0.25, 2., 0.0001, 0.5\n",
            "*CONTROLS, PARAMETERS=FIELD\n",
            "FREQUENCY=3",
            "PEEQ",
        ],
    );
}

#[test]
fn transient_modal_and_direct() {
    let function = |m: &mut Model, a: &mut Analysis| {
        m.functions.insert(
            5,
            Function {
                id: 5,
                title: "ramp".into(),
                domain: FunctionDomain::Time,
                points: vec![[0.0, 0.0], [1.0, 1.0]],
                ..Function::default()
            },
        );
        if let Some(set) = a.subcases[0].load_set {
            a.settings.load_functions.insert(set, 5);
        }
    };
    let modal = deck(function, transient());
    has(
        &modal,
        &[
            "*AMPLITUDE, NAME=SF_F5",
            "*FREQUENCY, STORAGE=YES\n20\n",
            "*MODAL DYNAMIC\n0.5, 2.\n",
            "*MODAL DAMPING",
        ],
    );
    let direct = deck(
        |_, a| {
            a.settings.method = DynamicMethod::Direct;
            a.settings.rayleigh = Some([1.5, 0.0]);
        },
        transient(),
    );
    has(
        &direct,
        &["*DYNAMIC, DIRECT\n0.5, 2.\n", "*DAMPING, ALPHA=1.5"],
    );
    assert!(!direct.contains("*FREQUENCY, STORAGE"), "{direct}");
}

#[test]
fn frequency_response_and_prestressed_modes() {
    let response = deck(
        |_, a| {
            a.settings.modes = Some(7);
            a.settings.frequency_bias = Some(2.0);
        },
        AnalysisKind::FrequencyResponse {
            f_start: 10.0,
            f_end: 20.0,
            steps: 5,
            damping: 0.02,
        },
    );
    has(
        &response,
        &[
            "*FREQUENCY, STORAGE=YES\n7\n",
            "*STEADY STATE DYNAMICS\n10., 20., 5, 2.\n",
        ],
    );
    let modes = deck(
        |_, a| a.settings.prestressed = true,
        AnalysisKind::Modes {
            count: 4,
            f_min: None,
            f_max: None,
            method: String::new(),
        },
    );
    has(&modes, &["*STATIC", "*STEP, PERTURBATION\n*FREQUENCY\n4\n"]);
}

#[test]
fn heat_loads_and_transient_heat() {
    let text = deck(
        |m, a| {
            let solid = m
                .elements
                .values()
                .find(|e| e.kind == ElementKind::Hexa8)
                .map(|e| (e.id, e.nodes[0], e.nodes[2], e.nodes[0]));
            let (element, first, opposite, node) = solid.unwrap();
            let face = Some((first, opposite));
            let loads = vec![
                Load::HeatSource { node, power: 5.0 },
                Load::HeatFlux {
                    element,
                    face,
                    flux: 2.0,
                    bottom: false,
                },
                Load::Convection {
                    element,
                    face,
                    coefficient: 0.25,
                    ambient: 30.0,
                    bottom: false,
                    function: None,
                },
            ];
            m.load_sets.insert(
                99,
                LoadSet {
                    id: 99,
                    title: String::new(),
                    loads,
                },
            );
            a.subcases.truncate(1);
            a.subcases[0].load_set = Some(99);
            a.settings.initial_temperature = Some(20.0);
        },
        AnalysisKind::TransientHeat {
            time_step: 2.0,
            steps: 3,
        },
    );
    has(
        &text,
        &[
            "*CONDUCTIVITY",
            "*SPECIFIC HEAT",
            "*INITIAL CONDITIONS, TYPE=TEMPERATURE",
            "*HEAT TRANSFER, DIRECT\n2., 6.\n",
            "*CFLUX",
            "*DFLUX",
            "*FILM",
            ", 30., 0.25",
        ],
    );
}
