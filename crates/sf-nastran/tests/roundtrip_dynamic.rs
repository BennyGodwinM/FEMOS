//! Dynamic and heat definitions written to a Nastran deck come back as the
//! same analyses, loads and functions; what the model cannot hold stays text.

use sf_model::*;
use sf_nastran::{read_bdf, write_bdf, Options};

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

fn force() -> Load {
    Load::Force {
        node: 3,
        cs: 0,
        vector: [0.0, 0.0, 2.0],
    }
}

/// Writes, reads and writes again. The second deck must be the first one.
fn round(m: &Model, a: &Analysis) -> (Model, Analysis) {
    let opts = Options {
        flavor: sf_nastran::Flavor::Msc,
        ..Options::default()
    };
    let first = write_bdf(m, Some(a), &opts).unwrap();
    let read = read_bdf(&first).unwrap().model;
    let back = read.analyses.values().next().unwrap().clone();
    let second = write_bdf(&read, Some(&back), &opts).unwrap();
    assert!(
        read.passthrough.is_empty(),
        "{:?}\n{first}",
        read.passthrough
    );
    assert_eq!(second, first);
    (read, back)
}

fn same_loads(m: &Model, set: Id, read: &Model, read_set: Option<Id>) {
    let loads = &read.load_sets[&read_set.unwrap()].loads;
    assert_eq!(loads.len(), m.load_sets[&set].loads.len(), "{loads:?}");
    for load in &m.load_sets[&set].loads {
        let found = loads.iter().any(|l| match (l, load) {
            (Load::Radiation { emissivity: a, .. }, Load::Radiation { emissivity: b, .. }) => {
                a == b
            }
            (Load::Convection { coefficient: a, .. }, Load::Convection { coefficient: b, .. }) => {
                a == b
            }
            _ => l == load,
        });
        assert!(found, "{load:?} not in {loads:?}");
    }
}

#[test]
fn modal_frequency_response_with_damping_and_two_functions() {
    let mut m = base();
    set(&mut m, 1, vec![force()]);
    set(
        &mut m,
        2,
        vec![Load::Moment {
            node: 2,
            cs: 0,
            vector: [1.0, 0.0, 0.0],
        }],
    );
    m.load_combinations.insert(
        3,
        LoadCombination {
            id: 3,
            title: String::new(),
            scale: 2.0,
            terms: vec![(1.0, 1), (0.5, 2)],
        },
    );
    function(&mut m, 3, FunctionDomain::Frequency);
    function(&mut m, 4, FunctionDomain::Frequency);
    let mut settings = AnalysisSettings {
        modes: Some(6),
        frequency_damping: Some(FrequencyDamping {
            function: 4,
            form: DampingForm::Q,
        }),
        structural_damping: Some(0.02),
        frequencies: vec![1.0, 2.5, 10.0],
        ..AnalysisSettings::default()
    };
    settings.load_functions.insert(1, 3);
    let kind = AnalysisKind::FrequencyResponse {
        f_start: 1.0,
        f_end: 10.0,
        steps: 3,
        damping: 0.0,
    };
    let mut a = analysis(kind.clone(), settings);
    a.subcases[0].load_set = Some(3);
    let (read, back) = round(&m, &a);
    assert_eq!(back.kind, kind);
    assert_eq!(back.settings, a.settings);
    assert_eq!(read.functions, m.functions);
    assert_eq!(
        read.load_combinations[&3].terms,
        m.load_combinations[&3].terms
    );
    same_loads(&m, 1, &read, Some(1));
    same_loads(&m, 2, &read, Some(2));
}

#[test]
fn transient_direct_with_rayleigh_and_a_step_load() {
    let mut m = base();
    set(&mut m, 1, vec![force()]);
    let settings = AnalysisSettings {
        method: DynamicMethod::Direct,
        rayleigh: Some([2.0, 1e-5]),
        output_every: Some(5),
        ..AnalysisSettings::default()
    };
    let kind = AnalysisKind::Transient {
        time_step: 0.001,
        steps: 200,
        damping: 0.0,
    };
    let a = analysis(kind.clone(), settings);
    let (read, back) = round(&m, &a);
    assert_eq!(back.kind, kind);
    assert_eq!(back.settings, a.settings);
    assert_eq!(back.subcases, a.subcases);
    same_loads(&m, 1, &read, back.subcases[0].load_set);

    let modal = AnalysisSettings {
        modes: Some(4),
        ..AnalysisSettings::default()
    };
    let kind = AnalysisKind::Transient {
        time_step: 0.001,
        steps: 200,
        damping: 0.05,
    };
    let (_, back) = round(&m, &analysis(kind.clone(), modal.clone()));
    assert_eq!((back.kind, back.settings), (kind, modal));
}

#[test]
fn steady_heat_with_surfaces_convection_and_radiation() {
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
        stefan_boltzmann: Some(5.67e-11),
        absolute_zero: Some(-273.15),
        ..AnalysisSettings::default()
    };
    let a = analysis(AnalysisKind::SteadyHeat, settings);
    let (read, back) = round(&m, &a);
    assert_eq!(back.kind, a.kind);
    assert_eq!(back.settings, a.settings);
    same_loads(&m, 1, &read, back.subcases[0].load_set);
    assert_eq!(read.nodes.len(), m.nodes.len());
    assert_eq!(read.constraint_sets[&1].spcs, m.constraint_sets[&1].spcs);
}

#[test]
fn transient_heat_with_a_flux_against_time() {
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
    let mut settings = AnalysisSettings {
        initial_temperature: Some(15.0),
        ..AnalysisSettings::default()
    };
    settings.load_functions.insert(1, 1);
    let kind = AnalysisKind::TransientHeat {
        time_step: 2.0,
        steps: 50,
    };
    let mut a = analysis(kind.clone(), settings);
    a.subcases[0].constraint_set = None;
    let (read, back) = round(&m, &a);
    assert_eq!(back.kind, kind);
    assert_eq!(back.settings, a.settings);
    assert_eq!(back.subcases, a.subcases);
    assert_eq!(read.functions[&1].points, m.functions[&1].points);
}

#[test]
fn cards_the_model_cannot_hold_stay_as_text() {
    let deck = "SOL 111\nCEND\nSUBCASE 1\n  DLOAD = 5\n  FREQUENCY = 2\n  METHOD = 1\nBEGIN BULK\nGRID,1,,0.,0.,0.\nEIGRL,1,,,5\nFREQ1,2,1.,1.,9\nRLOAD1,5,7,,3,1.\nDAREA,7,1,3,1.\nDPHASE,3,1,3,90.\nTLOAD2,9,7,,,0.,1.,10.\nENDDATA\n";
    let read = read_bdf(deck).unwrap();
    let kept: String = read
        .model
        .passthrough
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    for card in ["RLOAD1", "DAREA", "DPHASE", "TLOAD2"] {
        assert!(kept.contains(card), "{card}: {kept}");
    }
    assert!(!kept.contains("FREQ1") && !kept.contains("EIGRL"), "{kept}");
    let a = read.model.analyses.values().next().unwrap();
    assert!(
        a.extra_lines.iter().any(|l| l == "CASE:DLOAD = 5"),
        "{:?}",
        a.extra_lines
    );
    assert!(
        read.warnings
            .iter()
            .any(|w| w.to_string().contains("TLOAD2")),
        "{:?}",
        read.warnings
    );
}
