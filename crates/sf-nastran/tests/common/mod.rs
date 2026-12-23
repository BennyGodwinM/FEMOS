//! A model using every card, and tolerant comparison.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sf_model::*;
use sf_nastran::section_properties;

/// Structural equality with relative tolerance on numbers.
pub fn assert_close(got: &Model, want: &Model, tolerance: f64) {
    let got = serde_json::to_value(got).unwrap();
    let want = serde_json::to_value(want).unwrap();
    walk(&got, &want, tolerance, "model");
}

fn walk(got: &Value, want: &Value, tol: f64, path: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!(
                (a - b).abs() <= tol * a.abs().max(b.abs()),
                "{path}: got {a}, want {b}"
            );
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: length\n got {got}\nwant {want}");
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                walk(a, b, tol, &format!("{path}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let ka: Vec<_> = a.keys().collect();
            let kb: Vec<_> = b.keys().collect();
            assert_eq!(ka, kb, "{path}: keys\n got {got}\nwant {want}");
            for (k, v) in a {
                walk(v, &b[k], tol, &format!("{path}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{path}"),
    }
}

fn dofs(s: &str) -> Dofs {
    Dofs::from_digits(s).unwrap()
}

fn element(m: &mut Model, id: Id, kind: ElementKind, pid: Id, nodes: &[Id], extra: ElementExtra) {
    m.elements.insert(
        id,
        Element {
            id,
            kind,
            pid,
            nodes: nodes.to_vec(),
            extra,
        },
    );
}

fn shell(angle: MaterialAngle, z: f64, t: Option<[f64; 4]>) -> ElementExtra {
    ElementExtra::Shell {
        material_angle: angle,
        z_offset: z,
        corner_thickness: t,
    }
}

fn line(orient: Orient) -> ElementExtra {
    ElementExtra::Line {
        orient,
        offset_a: [0.0; 3],
        offset_b: [0.0; 3],
        pins_a: Dofs::NONE,
        pins_b: Dofs::NONE,
    }
}

fn property(m: &mut Model, id: Id, title: &str, data: PropertyData) {
    m.properties.insert(
        id,
        Property {
            id,
            title: title.into(),
            data,
        },
    );
}

fn material(m: &mut Model, id: Id, title: &str, data: MaterialData, thermal: Option<Thermal>) {
    m.materials.insert(
        id,
        Material {
            id,
            title: title.into(),
            data,
            plastic: Vec::new(),
            thermal,
        },
    );
}

fn shape(kind: &str, dims: &[f64]) -> (BarSection, Option<SectionShape>) {
    (
        section_properties(kind, dims).unwrap(),
        Some(SectionShape {
            kind: kind.into(),
            dims: dims.to_vec(),
        }),
    )
}

/// Every entity the writer handles. `x` is an awkward number mixed into the
/// values so precision is exercised.
pub fn full_model(x: f64) -> Model {
    use ElementKind as K;
    let mut m = Model {
        solid_options: BTreeMap::from([(
            9,
            SolidOptions {
                integration: "2".into(),
                ..SolidOptions::default()
            },
        )]),
        title: "Every card: $ and = kept".into(),
        units: "N, mm, t, s".into(),
        ..Default::default()
    };

    for (id, kind, ref_cs, title) in [
        (1, CoordKind::Rectangular, 0, "skew"),
        (2, CoordKind::Cylindrical, 1, ""),
        (3, CoordKind::Spherical, 0, ""),
    ] {
        let cs = CoordSys {
            id,
            title: title.into(),
            kind,
            ref_cs,
            origin: [1.0, 2.0, x],
            z_point: [1.0, 2.0, 10.0 + x],
            xz_point: [11.0, 2.0, x],
        };
        m.coord_systems.insert(id, cs);
    }

    for i in 1..=40u32 {
        let k = f64::from(i);
        let node = Node {
            id: i,
            cs: if i == 5 { 2 } else { 0 },
            xyz: [k * 12.5, -k * x, k * 1.0e-3],
            out_cs: if i == 6 { 1 } else { 0 },
            permanent_spc: if i == 7 { dofs("456") } else { Dofs::NONE },
        };
        m.nodes.insert(i, node);
    }
    // An id too wide for a small field.
    m.nodes.insert(
        123_456_789,
        Node {
            id: 123_456_789,
            xyz: [1.0, 2.0, 3.0],
            ..Default::default()
        },
    );

    let seq = |a: u32, n: u32| (a..a + n).collect::<Vec<_>>();
    element(&mut m, 1, K::Rod, 1, &[1, 2], ElementExtra::None);
    element(
        &mut m,
        2,
        K::Bar,
        2,
        &[2, 3],
        ElementExtra::Line {
            orient: Orient::Vector([0.0, 1.0, x]),
            offset_a: [0.5, 0.0, -0.25],
            offset_b: [0.0, x, 0.0],
            pins_a: dofs("56"),
            pins_b: dofs("4"),
        },
    );
    element(&mut m, 3, K::Beam, 4, &[3, 4], line(Orient::Node(9)));
    element(
        &mut m,
        4,
        K::Bar,
        3,
        &[4, 5],
        line(Orient::Vector([1.0, 0.0, 0.0])),
    );
    element(
        &mut m,
        5,
        K::Beam,
        5,
        &[5, 6],
        line(Orient::Vector([0.0, 0.0, 1.0])),
    );
    element(
        &mut m,
        6,
        K::Beam,
        6,
        &[6, 7],
        line(Orient::Vector([0.0, 0.0, 1.0])),
    );
    element(
        &mut m,
        10,
        K::Spring,
        11,
        &[1, 2],
        ElementExtra::Spring {
            dof_a: 1,
            dof_b: 2,
            k: None,
            ge: 0.0,
            s: 0.0,
        },
    );
    element(
        &mut m,
        11,
        K::Spring,
        0,
        &[3, 4],
        ElementExtra::Spring {
            dof_a: 3,
            dof_b: 3,
            k: Some(1000.0 + x),
            ge: 0.02,
            s: 1.5,
        },
    );
    element(
        &mut m,
        12,
        K::Spring,
        0,
        &[5],
        ElementExtra::Spring {
            dof_a: 6,
            dof_b: 0,
            k: Some(50.0),
            ge: 0.0,
            s: 0.0,
        },
    );
    element(
        &mut m,
        13,
        K::Bush,
        12,
        &[7, 8],
        line(Orient::Vector([0.0, 1.0, 0.0])),
    );
    element(
        &mut m,
        14,
        K::Bush,
        12,
        &[9],
        line(Orient::Vector([0.0; 3])),
    );
    element(&mut m, 15, K::Bush, 12, &[10, 11], line(Orient::Node(12)));
    element(
        &mut m,
        16,
        K::Mass,
        0,
        &[8],
        ElementExtra::Mass {
            cs: 1,
            mass: 2.5e-3,
            offset: [1.0, x, 0.0],
            inertia: [1.0, 0.0, 2.0, 0.0, x, 3.0],
        },
    );
    element(
        &mut m,
        20,
        K::Tria3,
        7,
        &[1, 2, 3],
        shell(MaterialAngle::Theta(30.0), 0.0, None),
    );
    element(
        &mut m,
        21,
        K::Quad4,
        7,
        &[1, 2, 3, 4],
        shell(MaterialAngle::Cs(1), x, Some([1.0, 0.0, 2.0, x.abs()])),
    );
    element(
        &mut m,
        22,
        K::Tria6,
        8,
        &seq(1, 6),
        shell(MaterialAngle::Theta(0.0), -0.5, Some([1.0, 1.5, 2.0, 0.0])),
    );
    element(
        &mut m,
        23,
        K::Quad8,
        7,
        &seq(1, 8),
        shell(MaterialAngle::Theta(-45.0), 0.25, None),
    );
    element(
        &mut m,
        24,
        K::Quad8,
        7,
        &seq(9, 8),
        shell(MaterialAngle::Theta(0.0), 0.0, Some([0.0; 4])),
    );
    element(&mut m, 25, K::Shear, 10, &[1, 2, 3, 4], ElementExtra::None);
    element(&mut m, 30, K::Tetra4, 9, &seq(1, 4), ElementExtra::None);
    element(&mut m, 31, K::Tetra10, 9, &seq(1, 10), ElementExtra::None);
    element(&mut m, 32, K::Penta6, 9, &seq(1, 6), ElementExtra::None);
    element(&mut m, 33, K::Penta15, 9, &seq(1, 15), ElementExtra::None);
    element(&mut m, 34, K::Hexa8, 9, &seq(1, 8), ElementExtra::None);
    element(&mut m, 35, K::Hexa20, 9, &seq(11, 20), ElementExtra::None);
    element(
        &mut m,
        40,
        K::Rigid,
        0,
        &seq(20, 12),
        ElementExtra::Rigid {
            dependent_dofs: dofs("123456"),
            alpha: 1.2e-5,
        },
    );
    element(
        &mut m,
        41,
        K::Rigid,
        0,
        &[32, 33],
        ElementExtra::Rigid {
            dependent_dofs: dofs("3"),
            alpha: 0.0,
        },
    );
    element(
        &mut m,
        42,
        K::Interp,
        0,
        &[30, 1, 2, 3, 4, 5, 6, 7, 8],
        ElementExtra::Interp {
            ref_dofs: dofs("123456"),
            terms: vec![
                InterpTerm {
                    weight: 1.0,
                    dofs: dofs("123"),
                    nodes: seq(1, 5),
                },
                InterpTerm {
                    weight: x,
                    dofs: dofs("3"),
                    nodes: seq(6, 3),
                },
            ],
        },
    );

    property(
        &mut m,
        1,
        "rod section",
        PropertyData::Rod {
            mid: 1,
            area: 100.0 + x,
            j: 1406.0,
            c: 0.5,
            nsm: 1e-6,
        },
    );
    let bar = BarSection {
        area: 400.0,
        i1: 13333.33,
        i2: x * 1000.0,
        i12: 12.5,
        j: 22496.0,
        nsm: 0.1,
        stress_points: [[10.0, 10.0], [-10.0, 10.0], [-10.0, -10.0], [10.0, x]],
    };
    property(
        &mut m,
        2,
        "bar",
        PropertyData::Bar {
            mid: 1,
            section: bar.clone(),
            k1: Some(0.85),
            k2: None,
            shape: None,
        },
    );
    let (mut section, lib) = shape("I", &[20.0, 10.0, 12.0, 1.0, 2.0, 1.5]);
    section.nsm = 0.25;
    property(
        &mut m,
        3,
        "I beam",
        PropertyData::Bar {
            mid: 1,
            section,
            k1: None,
            k2: None,
            shape: lib,
        },
    );
    let (section, lib) = shape("TUBE", &[10.0, 8.0]);
    property(
        &mut m,
        4,
        "",
        PropertyData::Beam {
            mid: 1,
            a: section,
            b: None,
            k1: None,
            k2: None,
            shape: lib,
        },
    );
    let far = BarSection {
        area: 200.0,
        i1: 1000.0,
        i2: 2000.0,
        nsm: 0.0,
        ..bar.clone()
    };
    property(
        &mut m,
        5,
        "tapered",
        PropertyData::Beam {
            mid: 1,
            a: bar.clone(),
            b: Some(far),
            k1: Some(1.0),
            k2: Some(0.5),
            shape: None,
        },
    );
    let plain = BarSection {
        area: 10.0,
        i1: 1.0,
        i2: 2.0,
        j: 3.0,
        ..Default::default()
    };
    property(
        &mut m,
        6,
        "",
        PropertyData::Beam {
            mid: 1,
            a: plain,
            b: None,
            k1: None,
            k2: Some(1.0),
            shape: None,
        },
    );
    let pshell = |mid, z1| PropertyData::Shell {
        mid,
        thickness: 4.0 + x,
        mid_bend: Some(1),
        bend_ratio: 1.0,
        mid_shear: Some(1),
        shear_ratio: 0.833333,
        nsm: 0.0,
        z1,
        z2: None,
        mid_coupling: None,
    };
    property(&mut m, 7, "plate", pshell(1, None));
    property(
        &mut m,
        8,
        "",
        PropertyData::Shell {
            mid: 1,
            thickness: 2.0,
            mid_bend: None,
            bend_ratio: 2.0,
            mid_shear: None,
            shear_ratio: 0.5,
            nsm: 1e-5,
            z1: Some(-1.0),
            z2: Some(1.0),
            mid_coupling: Some(4),
        },
    );
    property(
        &mut m,
        9,
        "solid",
        PropertyData::Solid {
            mid: 1,
            material_cs: Some(0),
        },
    );
    property(
        &mut m,
        90,
        "",
        PropertyData::Solid {
            mid: 4,
            material_cs: None,
        },
    );
    property(
        &mut m,
        10,
        "web",
        PropertyData::Shear {
            mid: 1,
            thickness: 1.5,
            nsm: 0.01,
        },
    );
    property(
        &mut m,
        11,
        "",
        PropertyData::Spring {
            k: 1.0e5,
            ge: 0.01,
            s: 0.0,
        },
    );
    property(
        &mut m,
        12,
        "bush",
        PropertyData::Bush {
            k: [1e5, 1e5, 1e5, 1e3, 0.0, x],
            b: [1.0, 0.0, 0.0, 0.0, 0.0, 2.0],
            ge: 0.03,
        },
    );
    property(
        &mut m,
        13,
        "",
        PropertyData::Bush {
            k: [1.0; 6],
            b: [0.0; 6],
            ge: 0.5,
        },
    );
    let ply = |mid, t, a, out| Ply {
        mid,
        thickness: t,
        angle: a,
        output: out,
    };
    property(
        &mut m,
        14,
        "layup",
        PropertyData::Laminate {
            plies: vec![
                ply(3, 0.125, 0.0, true),
                ply(3, 0.125, 45.0, false),
                ply(3, 0.25 + x / 100.0, -45.0, true),
            ],
            z0: Some(-0.25),
            nsm: 0.0,
            allowable_shear: 70.0,
            failure_theory: "TSAI".into(),
            tref: 20.0,
            ge: 0.0,
            layup: "SYM".into(),
        },
    );

    material(
        &mut m,
        1,
        "steel",
        MaterialData::Isotropic {
            e: Some(210000.0),
            g: None,
            nu: Some(0.3),
            rho: 7.85e-9,
            alpha: 1.2e-5,
            tref: 20.0,
            ge: 0.01,
            allowables: [250.0, 250.0, 145.0],
        },
        Some(Thermal {
            conductivity: 45.0,
            specific_heat: 4.6e8,
        }),
    );
    material(
        &mut m,
        2,
        "",
        MaterialData::Anisotropic2d {
            g: [1000.0 + x, 300.0, 0.0, 900.0, x, 350.0],
            rho: 2.7e-9,
            alpha: [1e-5, 2e-5, 0.0],
            tref: 0.0,
            ge: 0.0,
            allowables: [1.0, 2.0, 3.0],
        },
        None,
    );
    material(
        &mut m,
        3,
        "tape",
        MaterialData::Orthotropic2d {
            e1: 135000.0,
            e2: 10000.0,
            nu12: 0.3,
            g12: 5000.0,
            g1z: 5000.0,
            g2z: 3000.0 + x,
            rho: 1.6e-9,
            alpha: [-1e-7, 3e-5],
            tref: 180.0,
            allowables: [1500.0, 1200.0, 50.0, 200.0, 70.0],
            ge: 0.002,
        },
        None,
    );
    material(
        &mut m,
        4,
        "block",
        MaterialData::Orthotropic3d {
            e: [10000.0, 8000.0, 6000.0],
            nu: [0.3, 0.25, 0.15],
            g: [3000.0, 2500.0, 2000.0],
            rho: 5e-10,
            alpha: [1e-6, 2e-6, 3e-6],
            tref: 21.0,
            ge: 0.0,
        },
        None,
    );

    let loads = vec![
        Load::Force {
            node: 2,
            cs: 0,
            vector: [100.0, x, -5.0],
        },
        Load::Moment {
            node: 3,
            cs: 1,
            vector: [0.0, 0.0, 1.5e6],
        },
        Load::Pressure {
            element: 20,
            pressure: x,
            face: None,
            direction: None,
        },
        Load::Pressure {
            element: 34,
            pressure: 2.0,
            face: Some((1, 3)),
            direction: None,
        },
        Load::Pressure {
            element: 30,
            pressure: 2.0,
            face: Some((1, 4)),
            direction: Some((1, [0.0, 0.0, -1.0])),
        },
        Load::Pressure {
            element: 21,
            pressure: 3.0,
            face: None,
            direction: Some((0, [0.0, 1.0, 0.0])),
        },
        Load::Gravity {
            cs: 0,
            accel: [0.0, 0.0, -9810.0],
        },
        Load::EnforcedDisplacement {
            node: 4,
            dofs: dofs("3"),
            value: x,
        },
        Load::RotationalVelocity {
            node: 1,
            cs: 0,
            omega: 10.0,
            axis: [0.0, 0.0, 1.0],
        },
        Load::RotationalVelocity {
            node: 0,
            cs: 1,
            omega: x,
            axis: [1.0, 0.0, 0.0],
        },
    ];
    m.load_sets.insert(
        2,
        LoadSet {
            id: 2,
            title: "service".into(),
            loads,
        },
    );
    let thermal = vec![
        Load::NodalTemperature {
            node: 1,
            temperature: 100.0 + x,
        },
        Load::DefaultTemperature { temperature: 20.0 },
    ];
    m.load_sets.insert(
        3,
        LoadSet {
            id: 3,
            title: String::new(),
            loads: thermal,
        },
    );
    m.load_combinations.insert(
        100,
        LoadCombination {
            id: 100,
            title: "ultimate".into(),
            scale: 1.5,
            terms: vec![(1.0, 2), (x, 3), (0.5, 2), (0.25, 3)],
        },
    );

    let mut spcs = vec![
        Spc {
            node: 1,
            dofs: dofs("123456"),
            value: 0.0,
        },
        Spc {
            node: 9,
            dofs: dofs("123456"),
            value: 0.0,
        },
    ];
    spcs.extend((10..25).map(|n| Spc {
        node: n,
        dofs: dofs("123456"),
        value: 0.0,
    }));
    spcs.push(Spc {
        node: 2,
        dofs: dofs("13"),
        value: 0.0,
    });
    spcs.push(Spc {
        node: 3,
        dofs: dofs("2"),
        value: x,
    });
    let equations = vec![
        Equation {
            terms: vec![(1, 1, 1.0), (2, 1, -x)],
        },
        Equation {
            terms: vec![
                (3, 2, 1.0),
                (4, 2, -0.5),
                (5, 2, -0.25),
                (6, 2, -0.25),
                (7, 3, x),
            ],
        },
    ];
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "root".into(),
            spcs,
            equations,
        },
    );

    let set = |v: &[Id]| v.iter().copied().collect::<BTreeSet<_>>();
    m.groups.insert(
        1,
        Group {
            id: 1,
            title: "tip: end".into(),
            nodes: set(&[1, 2, 3, 4, 5, 9]),
            elements: set(&seq(20, 6)),
        },
    );
    m.groups.insert(
        2,
        Group {
            id: 2,
            title: String::new(),
            nodes: set(&(1..=40).step_by(2).collect::<Vec<_>>()),
            ..Default::default()
        },
    );

    m.passthrough.push(Passthrough {
        dialect: Dialect::Nastran,
        text: "PLOTEL,900,1,2".into(),
    });
    m.passthrough.push(Passthrough {
        dialect: Dialect::Nastran,
        text: "DMIG    KAAX    0       6       1       0".into(),
    });
    m.passthrough.push(Passthrough {
        dialect: Dialect::Nastran,
        text:
            "CTUBE   901     77      1       2                                       +T\n+T      3"
                .into(),
    });

    let analysis = Analysis {
        id: 1,
        title: "Static run".into(),
        solver: "mystran".into(),
        kind: AnalysisKind::Static,
        subcases: vec![
            Subcase {
                id: 1,
                title: "limit load".into(),
                load_set: Some(2),
                constraint_set: Some(1),
                mpc_set: Some(1),
                temperature_set: None,
            },
            Subcase {
                id: 7,
                title: String::new(),
                load_set: Some(100),
                constraint_set: Some(1),
                mpc_set: None,
                temperature_set: Some(3),
            },
        ],
        outputs: OutputRequests {
            displacement: true,
            constraint_forces: true,
            applied_loads: true,
            stress: true,
            strain: true,
            element_forces: true,
            strain_energy: true,
            grid_point_forces: true,
        },
        params: BTreeMap::from([
            ("POST".into(), "-1".into()),
            ("GRDPNT".into(), "0".into()),
            ("WTMASS".into(), "2.588-3".into()),
        ]),
        extra_lines: vec![
            "EXEC:DIAG 8".into(),
            "CASE:ECHO = UNSORT".into(),
            "CASE:MAXLINES = 1000".into(),
        ],
        solution: Default::default(),
        settings: Default::default(),
    };
    m.analyses.insert(1, analysis);
    m
}
