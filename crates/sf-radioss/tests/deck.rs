//! The deck of a small model, against a kept copy: a change of a card shows up
//! here before it reaches a solver. `UPDATE_GOLDEN=1 cargo test -p sf-radioss`
//! rewrites the copy. The cards themselves are proven by the runs of
//! `crates/sf-solve/tests/radioss_benchmarks.rs`.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use sf_model::*;

/// One brick and one 4-node tetrahedron on its top, with every kind of load
/// and setting the translator writes.
fn model() -> (Model, Analysis) {
    let mut m = Model {
        title: "one brick, one tetrahedron".into(),
        ..Model::default()
    };
    m.materials.insert(
        3,
        Material {
            id: 3,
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
            thermal: None,
        },
    );
    m.properties.insert(
        5,
        Property {
            id: 5,
            title: "block".into(),
            data: PropertyData::Solid {
                mid: 3,
                material_cs: None,
            },
        },
    );
    let corners = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.0, 0.0, 2.0],
    ];
    for (id, xyz) in (1..).zip(corners) {
        m.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
    }
    for (id, kind, nodes) in [
        (1, ElementKind::Hexa8, (1..=8).collect::<Vec<Id>>()),
        (2, ElementKind::Tetra4, vec![5, 6, 8, 9]),
    ] {
        m.elements.insert(
            id,
            Element {
                id,
                kind,
                pid: 5,
                nodes,
                extra: ElementExtra::None,
            },
        );
    }
    let spc = |node, dofs: &[u8]| Spc {
        node,
        dofs: dofs.iter().fold(Dofs::NONE, |d, &k| d.with(k)),
        value: 0.0,
    };
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs: vec![
                spc(1, &[1, 2, 3]),
                spc(2, &[2, 3]),
                spc(3, &[3]),
                spc(4, &[1, 3]),
            ],
            ..ConstraintSet::default()
        },
    );
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "loads".into(),
            loads: vec![
                Load::Force {
                    node: 9,
                    cs: 0,
                    vector: [0.0, 2.5, -4.0],
                },
                Load::Pressure {
                    element: 1,
                    pressure: 12.0,
                    face: Some((2, 7)),
                    direction: None,
                },
                Load::Gravity {
                    cs: 0,
                    accel: [0.0, 0.0, -9810.0],
                },
            ],
        },
    );
    m.functions.insert(
        4,
        Function {
            id: 4,
            title: "ramp".into(),
            domain: FunctionDomain::Time,
            points: vec![[1e-5, 0.0], [2e-5, 1.0]],
            ..Function::default()
        },
    );
    let mut a = Analysis {
        id: 1,
        title: "explicit".into(),
        solver: "openradioss".into(),
        kind: AnalysisKind::Transient {
            time_step: 1e-5,
            steps: 4,
            damping: 0.0,
        },
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    a.settings.load_functions.insert(1, 4);
    a.settings.initial_velocity = Some([0.0, 0.0, -100.0]);
    a.settings.rayleigh = Some([50.0, 0.0]);
    a.outputs.stress = true;
    (m, a)
}

#[test]
fn the_deck_is_the_kept_one() {
    let (m, a) = model();
    let written = sf_radioss::write(&m, &a).unwrap();
    assert!(written.warnings.is_empty(), "{:?}", written.warnings);
    assert_eq!(written.states, 5);
    let text = format!(
        "==== {}\n{}==== {}\n{}",
        sf_radioss::STARTER_FILE,
        written.starter,
        sf_radioss::ENGINE_FILE,
        written.engine
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/brick_and_tetrahedron.txt");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        text, kept,
        "run with UPDATE_GOLDEN=1 if the change is meant"
    );
    // No line is longer than the format's 100 characters.
    assert!(text.lines().all(|l| l.len() <= 100));
}

#[test]
fn what_cannot_be_written_is_refused_with_its_reason() {
    let (m, a) = model();
    let refused =
        |m: &Model, a: &Analysis| -> String { sf_radioss::write(m, a).unwrap_err().to_string() };
    let mut other = a.clone();
    other.kind = AnalysisKind::Static;
    assert!(refused(&m, &other).contains("direct transient"));
    let mut other = a.clone();
    other.kind = AnalysisKind::Transient {
        time_step: 0.0,
        steps: 4,
        damping: 0.0,
    };
    assert!(refused(&m, &other).contains("positive"));
    let mut shell = m.clone();
    shell.elements.get_mut(&2).unwrap().kind = ElementKind::Tria3;
    assert!(refused(&shell, &a).contains("not a shell property"));
    let mut massless = m.clone();
    if let MaterialData::Isotropic { rho, .. } = &mut massless.materials.get_mut(&3).unwrap().data {
        *rho = 0.0;
    }
    assert!(refused(&massless, &a).contains("density"));
    let mut moved = m.clone();
    moved.constraint_sets.get_mut(&1).unwrap().spcs[0].value = 0.1;
    assert!(refused(&moved, &a).contains("prescribed"));
    let mut moment = m.clone();
    moment
        .load_sets
        .get_mut(&1)
        .unwrap()
        .loads
        .push(Load::Moment {
            node: 9,
            cs: 0,
            vector: [1.0, 0.0, 0.0],
        });
    assert!(refused(&moment, &a).contains("on no shell"));
    let mut other = a.clone();
    other.settings.load_functions.insert(1, 99);
    assert!(refused(&m, &other).contains("function 99"));
    // An empty model is refused, not a panic.
    assert!(sf_radioss::write(&Model::default(), &a).is_err());
}

/// One quadrilateral and one triangle, clamped on an edge, with a moment and
/// a pressure: the cards that only shells have.
#[test]
fn the_shell_deck_is_the_kept_one() {
    let (mut m, mut a) = model();
    a.outputs.strain = true;
    m.elements.clear();
    m.load_sets.get_mut(&1).unwrap().loads = vec![
        Load::Moment {
            node: 3,
            cs: 0,
            vector: [0.0, 7.0, 0.0],
        },
        Load::Pressure {
            element: 2,
            pressure: 0.5,
            face: None,
            direction: None,
        },
    ];
    m.constraint_sets.get_mut(&1).unwrap().spcs = vec![
        Spc {
            node: 1,
            dofs: (1..=6).fold(Dofs::NONE, |d, k| d.with(k)),
            value: 0.0,
        },
        Spc {
            node: 4,
            dofs: Dofs::NONE.with(3).with(4),
            value: 0.0,
        },
    ];
    m.properties.insert(
        5,
        Property {
            id: 5,
            title: "plate".into(),
            data: PropertyData::Shell {
                mid: 3,
                thickness: 0.25,
                mid_bend: Some(3),
                bend_ratio: 1.0,
                mid_shear: Some(3),
                shear_ratio: 5.0 / 6.0,
                nsm: 0.0,
                z1: None,
                z2: None,
                mid_coupling: None,
            },
        },
    );
    for (id, kind, nodes) in [
        (1, ElementKind::Quad4, vec![1, 2, 3, 4]),
        (2, ElementKind::Tria3, vec![5, 6, 7]),
    ] {
        m.elements.insert(
            id,
            Element {
                id,
                kind,
                pid: 5,
                nodes,
                extra: ElementExtra::None,
            },
        );
    }
    let written = sf_radioss::write(&m, &a).unwrap();
    assert!(written.warnings.is_empty(), "{:?}", written.warnings);
    for line in [
        "/ANIM/VECT/DROT",
        "/ANIM/SHELL/TENS/STRESS/UPPER",
        "/ANIM/SHELL/TENS/STRESS/LOWER",
        "/ANIM/BRICK/TENS/STRAIN",
        "/ANIM/SHELL/TENS/STRAIN/UPPER",
        "/ANIM/SHELL/TENS/STRAIN/LOWER",
    ] {
        assert!(written.engine.lines().any(|l| l == line), "{line}");
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/plate.txt");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &written.starter).unwrap();
    }
    let kept = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        written.starter, kept,
        "run with UPDATE_GOLDEN=1 if the change is meant"
    );

    // What a shell may not have.
    a.outputs.stress = false;
    let mut thick = m.clone();
    if let PropertyData::Shell { bend_ratio, .. } = &mut thick.properties.get_mut(&5).unwrap().data
    {
        *bend_ratio = 2.0;
    }
    assert!(sf_radioss::write(&thick, &a)
        .unwrap_err()
        .to_string()
        .contains("plain plate"));
    let mut offset = m.clone();
    offset.elements.get_mut(&1).unwrap().extra = ElementExtra::Shell {
        material_angle: MaterialAngle::Theta(0.0),
        z_offset: 0.1,
        corner_thickness: None,
    };
    assert!(sf_radioss::write(&offset, &a)
        .unwrap_err()
        .to_string()
        .contains("offsets"));
    let mut curved = m.clone();
    curved.elements.get_mut(&2).unwrap().kind = ElementKind::Tria6;
    assert!(sf_radioss::write(&curved, &a)
        .unwrap_err()
        .to_string()
        .contains("3- and 4-node"));
}

/// Plasticity is written only when the analysis asks for it: a tabulated
/// material with its yield curve, held at its last stress.
#[test]
fn yield_curves_are_written_when_the_analysis_asks() {
    let (mut m, mut a) = model();
    m.materials.get_mut(&3).unwrap().plastic = vec![[250.0, 0.0], [400.0, 0.1]];
    let off = sf_radioss::write(&m, &a).unwrap();
    assert!(off.starter.contains("/MAT/LAW1/3\n"));
    assert!(off.warnings.iter().any(|w| w.contains("plasticity is off")));
    assert!(!off.engine.contains("EPSP"));

    a.settings.plasticity = true;
    let on = sf_radioss::write(&m, &a).unwrap();
    assert!(!on.warnings.iter().any(|w| w.contains("plasticity")));
    assert!(on.engine.lines().any(|l| l == "/ANIM/ELEM/EPSP"));
    let from = on.starter.find("/MAT/LAW36/3\n").unwrap();
    let to = on.starter[from..].find("/PROP").unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/yield_curve.txt");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &on.starter[from..from + to]).unwrap();
    }
    let kept = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        &on.starter[from..from + to],
        kept,
        "run with UPDATE_GOLDEN=1 if the change is meant"
    );

    // A material without a curve stays elastic; a bad curve is refused.
    let mut plain = m.clone();
    plain.materials.get_mut(&3).unwrap().plastic.clear();
    assert!(sf_radioss::write(&plain, &a)
        .unwrap()
        .starter
        .contains("/MAT/LAW1/3\n"));
    for bad in [
        vec![[250.0, 0.01], [400.0, 0.1]],
        vec![[250.0, 0.0], [400.0, 0.0]],
        vec![[0.0, 0.0], [400.0, 0.1]],
    ] {
        let mut wrong = m.clone();
        wrong.materials.get_mut(&3).unwrap().plastic = bad;
        assert!(sf_radioss::write(&wrong, &a)
            .unwrap_err()
            .to_string()
            .contains("yield curve"));
    }
}
