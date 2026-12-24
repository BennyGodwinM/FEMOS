//! Dynamic and heat definitions written to a CalculiX deck come back as the
//! same analyses, loads and functions, and write the same deck again.

use sf_calculix::{read_inp, write_inp, Options};
use sf_model::*;

/// Four nodes and a shell, a brick beside it.
fn base() -> Model {
    let mut m = Model::default();
    let points = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, 0.0, 5.0],
        [10.0, 0.0, 5.0],
        [10.0, 10.0, 5.0],
        [0.0, 10.0, 5.0],
    ];
    for (i, xyz) in points.into_iter().enumerate() {
        let id = i as u32 + 1;
        m.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
    }
    let element = |id, kind, pid, nodes: Vec<u32>, extra| Element {
        id,
        kind,
        pid,
        nodes,
        extra,
    };
    m.elements.insert(
        1,
        element(
            1,
            ElementKind::Quad4,
            1,
            vec![1, 2, 3, 4],
            ElementExtra::Shell {
                material_angle: MaterialAngle::Theta(0.0),
                z_offset: 0.0,
                corner_thickness: None,
            },
        ),
    );
    m.elements.insert(
        2,
        element(
            2,
            ElementKind::Hexa8,
            2,
            (1..=8).collect(),
            ElementExtra::None,
        ),
    );
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "STEEL".into(),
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
            title: String::new(),
            data: PropertyData::Shell {
                mid: 1,
                thickness: 1.0,
                mid_bend: Some(1),
                bend_ratio: 1.0,
                mid_shear: Some(1),
                shear_ratio: 5.0 / 6.0,
                nsm: 0.0,
                z1: None,
                z2: None,
                mid_coupling: None,
            },
        },
    );
    m.properties.insert(
        2,
        Property {
            id: 2,
            title: String::new(),
            data: PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        },
    );
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs: vec![Spc {
                node: 1,
                dofs: Dofs(0b111),
                value: 0.0,
            }],
            ..ConstraintSet::default()
        },
    );
    m
}

fn function(m: &mut Model, id: Id, domain: FunctionDomain) {
    m.functions.insert(
        id,
        Function {
            id,
            title: String::new(),
            domain,
            points: vec![[0.0, 0.0], [0.5, 1.0], [1.0, 0.25]],
            ..Function::default()
        },
    );
}

fn analysis(kind: AnalysisKind, settings: AnalysisSettings) -> Analysis {
    Analysis {
        id: 1,
        title: "a".into(),
        solver: "calculix".into(),
        kind,
        subcases: vec![Subcase {
            id: 1,
            title: "STEP 1".into(),
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        settings,
        ..Analysis::default()
    }
}

fn set(m: &mut Model, id: Id, loads: Vec<Load>) {
    m.load_sets.insert(
        id,
        LoadSet {
            id,
            title: String::new(),
            loads,
        },
    );
}

/// Writes, reads and writes again; the two decks must be the same. Returns the
/// analysis read and the model.
fn round(m: &Model, a: &Analysis) -> (Model, Analysis) {
    let opts = Options::default();
    let first = write_inp(m, Some(a), &opts).unwrap().text;
    let read = read_inp(&first).unwrap().model;
    assert_eq!(read.analyses.len(), 1, "{:?}\n{first}", read.analyses);
    let back = read.analyses.values().next().unwrap().clone();
    let second = write_inp(&read, Some(&back), &opts).unwrap().text;
    assert_eq!(second, first, "warnings {:?}", read.passthrough);
    (read, back)
}

fn force() -> Load {
    Load::Force {
        node: 3,
        cs: 0,
        vector: [0.0, 0.0, 2.0],
    }
}

#[test]
fn modal_frequency_response_and_its_function() {
    let mut m = base();
    set(&mut m, 1, vec![force()]);
    function(&mut m, 3, FunctionDomain::Frequency);
    let mut settings = AnalysisSettings {
        modes: Some(6),
        frequency_bias: Some(2.0),
        ..AnalysisSettings::default()
    };
    settings.load_functions.insert(1, 3);
    let kind = AnalysisKind::FrequencyResponse {
        f_start: 1.0,
        f_end: 500.0,
        steps: 7,
        damping: 0.03,
    };
    let a = analysis(kind, settings);
    let (read, back) = round(&m, &a);
    assert_eq!(back.kind, a.kind);
    assert_eq!(back.settings, a.settings);
    assert_eq!(read.functions[&3], m.functions[&3]);
    assert!(read.passthrough.is_empty(), "{:?}", read.passthrough);
}

#[test]
fn transient_modal_with_damping_table_and_direct_with_rayleigh() {
    let mut m = base();
    set(&mut m, 1, vec![force()]);
    function(&mut m, 2, FunctionDomain::Time);
    let mut settings = AnalysisSettings {
        modes: Some(8),
        damping_table: vec![
            ModalDamping {
                first_mode: 1,
                last_mode: 2,
                ratio: 0.01,
            },
            ModalDamping {
                first_mode: 3,
                last_mode: 8,
                ratio: 0.04,
            },
        ],
        output_every: Some(4),
        ..AnalysisSettings::default()
    };
    settings.load_functions.insert(1, 2);
    let kind = AnalysisKind::Transient {
        time_step: 0.001,
        steps: 1000,
        damping: 0.0,
    };
    let a = analysis(kind.clone(), settings);
    let (_, back) = round(&m, &a);
    assert_eq!(back.kind, a.kind);
    assert_eq!(back.settings, a.settings);

    let direct = AnalysisSettings {
        method: DynamicMethod::Direct,
        rayleigh: Some([2.0, 1e-5]),
        initial_velocity: Some([0.0, 0.0, 3.0]),
        ..AnalysisSettings::default()
    };
    let a = analysis(kind, direct);
    let (read, back) = round(&m, &a);
    assert_eq!(back.settings, a.settings);
    assert!(read.passthrough.is_empty(), "{:?}", read.passthrough);
}

#[test]
fn heat_loads_radiation_and_temperatures() {
    let mut m = base();
    m.constraint_sets.get_mut(&1).unwrap().spcs = vec![Spc {
        node: 1,
        dofs: Dofs(1),
        value: 100.0,
    }];
    set(
        &mut m,
        1,
        vec![
            Load::HeatSource {
                node: 3,
                power: 4.0,
            },
            Load::HeatFlux {
                element: 1,
                face: None,
                flux: 1.5,
                bottom: false,
            },
            Load::HeatGeneration {
                element: 2,
                power: 0.25,
            },
            Load::Convection {
                element: 1,
                face: None,
                coefficient: 0.05,
                ambient: 20.0,
                bottom: true,
                function: None,
            },
            Load::Radiation {
                element: 2,
                face: Some((5, 7)),
                emissivity: 0.8,
                ambient: 25.0,
                bottom: false,
            },
        ],
    );
    let settings = AnalysisSettings {
        stefan_boltzmann: Some(5.670374419e-11),
        absolute_zero: Some(-273.15),
        ..AnalysisSettings::default()
    };
    let a = analysis(AnalysisKind::SteadyHeat, settings);
    let (read, back) = round(&m, &a);
    assert_eq!(back.settings, a.settings);
    let loads = &read.load_sets[&back.subcases[0].load_set.unwrap()].loads;
    assert_eq!(loads.len(), 5, "{loads:?}");
    for load in &m.load_sets[&1].loads {
        let found = loads.iter().any(|l| match (l, load) {
            // The pair read back may name the face from another corner.
            (Load::Radiation { emissivity: a, .. }, Load::Radiation { emissivity: b, .. }) => {
                a == b
            }
            _ => l == load,
        });
        assert!(found, "{load:?} not in {loads:?}");
    }
    assert!(read.passthrough.is_empty(), "{:?}", read.passthrough);
}

#[test]
fn transient_heat_with_a_temperature_and_flux_against_time() {
    let mut m = base();
    function(&mut m, 1, FunctionDomain::Time);
    set(
        &mut m,
        1,
        vec![Load::HeatFlux {
            element: 1,
            face: None,
            flux: 2.0,
            bottom: false,
        }],
    );
    set(
        &mut m,
        2,
        vec![Load::NodalTemperature {
            node: 2,
            temperature: 50.0,
        }],
    );
    m.load_combinations.insert(
        3,
        LoadCombination {
            id: 3,
            title: String::new(),
            scale: 1.0,
            terms: vec![(1.0, 1), (1.0, 2)],
        },
    );
    let mut settings = AnalysisSettings::default();
    settings.load_functions.insert(2, 1);
    let kind = AnalysisKind::TransientHeat {
        time_step: 2.0,
        steps: 50,
    };
    let mut a = analysis(kind.clone(), settings);
    a.subcases[0].load_set = Some(3);
    let opts = Options::default();
    let first = write_inp(&m, Some(&a), &opts).unwrap().text;
    let read = read_inp(&first).unwrap().model;
    let back = read.analyses.values().next().unwrap();
    assert_eq!(back.kind, kind);
    assert_eq!(back.settings.load_functions.len(), 1);
    assert_eq!(read.functions[&1].points, m.functions[&1].points);
    let second = write_inp(&read, Some(back), &opts).unwrap().text;
    assert_eq!(second, first);
}

#[test]
fn an_unused_amplitude_and_an_explicit_step_stay_as_text() {
    let deck = "*NODE\n1, 0., 0., 0.\n*AMPLITUDE, NAME=SPARE\n0., 0., 1., 1.\n*STEP\n*DYNAMIC, EXPLICIT\n1e-6, 1e-3\n*END STEP\n";
    let read = read_inp(deck).unwrap().model;
    assert!(read.functions.is_empty());
    let kept: String = read.passthrough.iter().map(|p| p.text.as_str()).collect();
    assert!(
        kept.contains("NAME=SPARE") && kept.contains("*DYNAMIC, EXPLICIT"),
        "{kept}"
    );
}
