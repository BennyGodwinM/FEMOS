//! Writer tests: round trip, node order, options and refusals.

mod common;

use common::*;
use serde_json::Value;
use sf_calculix::*;
use sf_model::*;

/// Equality with numbers compared to 1e-9 (relative above 1).
fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            (x - y).abs() <= 1e-9 * x.abs().max(1.0)
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| close(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| close(v, w)))
        }
        _ => a == b,
    }
}

fn json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

fn assert_close<T: serde::Serialize + std::fmt::Debug>(want: &T, got: &T, what: &str) {
    assert!(
        close(&json(want), &json(got)),
        "{what}:\n want {want:?}\n  got {got:?}"
    );
}

/// Same items in any order.
fn assert_same<T: serde::Serialize + std::fmt::Debug>(want: &[T], got: &[T], what: &str) {
    assert_eq!(
        want.len(),
        got.len(),
        "{what}:\n want {want:#?}\n  got {got:#?}"
    );
    for w in want {
        assert!(
            got.iter().any(|g| close(&json(w), &json(g))),
            "{what}: missing {w:?}\n in {got:#?}"
        );
    }
}

/// (node, dof) -> value, including permanent constraints.
fn constraints(m: &Model, set: Id) -> Vec<(Id, u8, f64)> {
    let mut out = std::collections::BTreeMap::new();
    for n in m.nodes.values() {
        for d in (1..=6).filter(|&d| n.permanent_spc.has(d)) {
            out.insert((n.id, d), 0.0);
        }
    }
    for s in &m.constraint_sets[&set].spcs {
        for d in (1..=6).filter(|&d| s.dofs.has(d)) {
            out.insert((s.node, d), s.value);
        }
    }
    out.into_iter().map(|((n, d), v)| (n, d, v)).collect()
}

#[test]
fn round_trip_of_everything() {
    let m = everything();
    let analysis = &m.analyses[&1];
    let written = write_inp(&m, Some(analysis), &Options::default()).unwrap();
    // The translation-only rigid element is the single thing to report.
    assert_eq!(
        written.warnings,
        ["rigid elements tying only some dofs are written as *KINEMATIC couplings (1)"]
    );
    let read = read_inp(&written.text).unwrap_or_else(|e| panic!("{e}\n{}", written.text));
    let r = &read.model;
    assert!(r.passthrough.is_empty(), "{:?}", r.passthrough);
    assert_eq!(r.title, m.title);

    assert_eq!(
        r.nodes.keys().collect::<Vec<_>>(),
        m.nodes.keys().collect::<Vec<_>>()
    );
    let positions = m.node_positions();
    for (id, p) in r.node_positions() {
        for i in 0..3 {
            assert!((p[i] - positions[&id][i]).abs() < 1e-9, "node {id}");
        }
    }

    assert_eq!(
        r.elements.keys().collect::<Vec<_>>(),
        m.elements.keys().collect::<Vec<_>>()
    );
    for (id, e) in &m.elements {
        let g = &r.elements[id];
        assert_eq!((g.kind, &g.nodes), (e.kind, &e.nodes), "element {id}");
        match (&e.extra, &g.extra) {
            (ElementExtra::None, ElementExtra::Shell { z_offset, .. }) => {
                assert_eq!(*z_offset, 0.0)
            }
            (ElementExtra::None, _) => {}
            (want, got) => assert_close(want, got, &format!("extra of element {id}")),
        }
        assert_eq!(e.pid == 0, g.pid == 0, "element {id}");
        if e.pid != 0 {
            let mut want = m.properties[&e.pid].data.clone();
            let got = &r.properties[&g.pid].data;
            // Section constants are recomputed from the shape.
            if let (PropertyData::Bar { section, .. }, PropertyData::Bar { section: s, .. }) =
                (&mut want, got)
            {
                let PropertyData::Bar {
                    shape: Some(shape), ..
                } = got
                else {
                    panic!("shape lost")
                };
                let (w, h) = (shape.dims[0], shape.dims[1]);
                *section = s.clone();
                assert!((s.area - w * h).abs() < 1e-12);
                assert!((s.i1 - w * h.powi(3) / 12.0).abs() < 1e-12);
            }
            assert_close(&want, got, &format!("property of element {id}"));
        }
    }

    assert_eq!(r.materials.len(), m.materials.len());
    for (id, mat) in &m.materials {
        assert_eq!(r.materials[id].title, mat.title);
        assert_close(&mat.data, &r.materials[id].data, "material");
        assert_close(&mat.thermal, &r.materials[id].thermal, "thermal");
    }
    for n in m.nodes.values() {
        let got = r.nodes[&n.id].out_cs;
        assert_eq!(n.out_cs == 0, got == 0, "node {}", n.id);
        if n.out_cs != 0 {
            assert_eq!(got, n.out_cs);
            assert_eq!(r.coord_systems[&got].kind, m.coord_systems[&n.out_cs].kind);
        }
    }

    assert_eq!(r.analyses.len(), 1);
    let got = &r.analyses[&1];
    assert_eq!((&got.kind, got.outputs), (&analysis.kind, analysis.outputs));
    assert_eq!(got.subcases.len(), 2);
    for (want, sub) in analysis.subcases.iter().zip(&got.subcases) {
        assert_same(
            &constraints(&m, want.constraint_set.unwrap()),
            &constraints(r, sub.constraint_set.unwrap()),
            "constraints",
        );
        assert_same(
            &m.constraint_sets[&want.mpc_set.unwrap()].equations,
            &r.constraint_sets[&sub.mpc_set.unwrap()].equations,
            "equations",
        );
        assert_same(
            &m.load_sets[&1].loads,
            &r.load_sets[&sub.load_set.unwrap()].loads,
            "loads",
        );
    }
    let hot = got.subcases[1].temperature_set.unwrap();
    assert_same(
        &m.load_sets[&2].loads,
        &r.load_sets[&hot].loads,
        "temperatures",
    );

    let picked = r.groups.values().find(|g| g.title == "Picked").unwrap();
    assert_eq!(
        (&picked.nodes, &picked.elements),
        (&m.groups[&1].nodes, &m.groups[&1].elements)
    );

    // A second round trip changes nothing that matters.
    let again = write_inp(r, Some(got), &Options::default()).unwrap();
    let third = read_inp(&again.text).unwrap_or_else(|e| panic!("{e}\n{}", again.text));
    assert_eq!(third.model.elements, r.elements);
    assert_eq!(third.model.nodes, r.nodes);
}

/// Six times the signed volume of the tetrahedron.
fn volume(a: V3, b: V3, c: V3, d: V3) -> f64 {
    let s = |p: V3| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let (u, v, w) = (s(b), s(c), s(d));
    u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0])
        + u[2] * (v[0] * w[1] - v[1] * w[0])
}

/// Each solid written out in Abaqus order by hand: bottom corners, top
/// corners, bottom mids, top mids, vertical mids.
#[test]
fn solid_node_order_is_converted() {
    use ElementKind::*;
    const HEX: &str = "1,0,0,0\n2,1,0,0\n3,1,1,0\n4,0,1,0\n5,0,0,1\n6,1,0,1\n7,1,1,1\n8,0,1,1\n\
        9,.5,0,0\n10,1,.5,0\n11,.5,1,0\n12,0,.5,0\n13,.5,0,1\n14,1,.5,1\n15,.5,1,1\n16,0,.5,1\n\
        17,0,0,.5\n18,1,0,.5\n19,1,1,.5\n20,0,1,.5\n";
    const PENTA: &str = "1,0,0,0\n2,1,0,0\n3,0,1,0\n4,0,0,1\n5,1,0,1\n6,0,1,1\n\
        7,.5,0,0\n8,.5,.5,0\n9,0,.5,0\n10,.5,0,1\n11,.5,.5,1\n12,0,.5,1\n13,0,0,.5\n14,1,0,.5\n15,0,1,.5\n";
    const TET: &str = "1,0,0,0\n2,1,0,0\n3,0,1,0\n4,0,0,1\n\
        5,.5,0,0\n6,.5,.5,0\n7,0,.5,0\n8,0,0,.5\n9,.5,0,.5\n10,0,.5,.5\n";
    let cases = [
        (Tetra4, "C3D4", TET, 4),
        (Tetra10, "C3D10", TET, 10),
        (Penta6, "C3D6", PENTA, 6),
        (Penta15, "C3D15", PENTA, 15),
        (Hexa8, "C3D8", HEX, 8),
        (Hexa20, "C3D20R", HEX, 20),
    ];
    for (kind, name, nodes, count) in cases {
        let used: String = nodes
            .lines()
            .take(count)
            .map(|l| format!("{l}\n"))
            .collect();
        let ids: Vec<String> = (1..=count).map(|i| i.to_string()).collect();
        // Break long element lines as Abaqus decks do.
        let connectivity = ids
            .chunks(8)
            .map(|c| c.join(","))
            .collect::<Vec<_>>()
            .join(",\n");
        let deck = format!("*NODE\n{used}*ELEMENT, TYPE={name}, ELSET=E\n1,{connectivity}\n");
        let m = read_inp(&deck).unwrap().model;
        let e = &m.elements[&1];
        assert_eq!(e.kind, kind);
        let got: Vec<V3> = e.nodes.iter().map(|n| m.nodes[n].xyz).collect();
        assert_eq!(got, unit_element(kind), "{name}: Nastran order");

        let corners: &[[usize; 4]] = match kind {
            Tetra4 | Tetra10 => &[[0, 1, 2, 3]],
            Penta6 | Penta15 => &[[0, 1, 2, 3], [4, 3, 5, 1]],
            _ => &[[0, 1, 3, 4], [6, 5, 7, 2]],
        };
        for [a, b, c, d] in corners {
            assert!(
                volume(got[*a], got[*b], got[*c], got[*d]) > 0.0,
                "{name}: volume"
            );
        }

        // Writing restores the Abaqus order.
        let text = write_inp(&m, None, &Options::default()).unwrap().text;
        let body = text.split("*ELEMENT").nth(1).unwrap();
        let fields: Vec<usize> = body
            .lines()
            .skip(1)
            .take_while(|l| !l.starts_with('*'))
            .flat_map(|l| l.split(','))
            .filter_map(|f| f.trim().parse().ok())
            .collect();
        assert_eq!(
            fields[1..],
            (1..=count).collect::<Vec<_>>()[..],
            "{name}: {body}"
        );
    }
}

#[test]
fn options_choose_types_and_precision() {
    let mut m = Model::default();
    add_unit(&mut m, 1, ElementKind::Quad4, 0, 0.0);
    add_unit(&mut m, 2, ElementKind::Hexa8, 0, 3.0);
    add_unit(&mut m, 3, ElementKind::Bar, 0, 6.0);
    m.nodes.get_mut(&300).unwrap().xyz = [1.0 / 3.0, 1.234567890123e-7, -9.876543210987654e22];
    let opts = Options {
        quad4: Quad4Type::S4R,
        hexa8: Hexa8Type::C3D8I,
        bar: BarType::B32R,
        ..Options::default()
    };
    let text = write_inp(&m, None, &opts).unwrap().text;
    for ty in ["TYPE=S4R", "TYPE=C3D8I", "TYPE=B32R", "NSET=SF_MID"] {
        assert!(text.contains(ty), "{ty}");
    }
    for line in text.lines().filter(|l| !l.starts_with('*')) {
        assert!(line.split(',').all(|f| f.trim().len() <= 20), "{line}");
    }
    let r = read_inp(&text).unwrap().model;
    for i in 0..3 {
        let (a, b) = (m.nodes[&300].xyz[i], r.nodes[&300].xyz[i]);
        assert!(((a - b) / a).abs() < 1e-12);
    }
    assert_eq!(
        r.nodes.len(),
        m.nodes.len(),
        "generated mid nodes are dropped again"
    );
    let short = write_inp(
        &m,
        None,
        &Options {
            precision: Some(3),
            ..opts
        },
    )
    .unwrap()
    .text;
    assert!(short.contains("3.33e-1, 1.23e-7, -9.88e22"), "{short}");
}

fn analysis(kind: AnalysisKind, subcases: Vec<Subcase>) -> Analysis {
    Analysis {
        id: 1,
        title: String::new(),
        solver: "calculix".into(),
        kind,
        subcases,
        outputs: OutputRequests::default(),
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
    }
}

#[test]
fn step_kinds_and_extra_lines() {
    let m = everything();
    let subs = m.analyses[&1].subcases.clone();
    for kind in [
        AnalysisKind::FrequencyResponse {
            f_start: 1.0,
            f_end: 2.0,
            steps: 3,
            damping: 0.0,
        },
        AnalysisKind::Transient {
            time_step: 1.0,
            steps: 1,
            damping: 0.0,
        },
    ] {
        let e =
            write_inp(&m, Some(&analysis(kind, subs.clone())), &Options::default()).unwrap_err();
        assert!(
            matches!(&e, Error::Unsupported(s) if s.contains("FrequencyResponse") || s.contains("Transient")),
            "{e}"
        );
    }
    let cases = [
        (
            AnalysisKind::Modes {
                count: 6,
                f_min: Some(1.0),
                f_max: Some(500.0),
                method: String::new(),
            },
            "*FREQUENCY\n6, 1., 500.\n",
        ),
        (AnalysisKind::Buckling { count: 3 }, "*BUCKLE\n3\n"),
        (
            AnalysisKind::NonlinearStatic {
                large_displacement: true,
                initial_increment: 0.05,
                max_increments: 40,
            },
            "*STEP, INC=40, NLGEOM\n*STATIC\n0.05, 1.\n",
        ),
        (AnalysisKind::SteadyHeat, "*HEAT TRANSFER, STEADY STATE\n"),
    ];
    for (kind, expected) in cases {
        let mut a = analysis(kind.clone(), subs.clone());
        a.extra_lines = vec!["MODEL:*AMPLITUDE, NAME=Z".into(), "** my own line  ".into()];
        let text = write_inp(
            &m,
            Some(&a),
            &Options {
                print_dat: true,
                ..Options::default()
            },
        )
        .unwrap()
        .text;
        assert!(text.contains(expected), "{expected}\n{text}");
        assert!(text.find("*AMPLITUDE, NAME=Z").unwrap() < text.find("*STEP").unwrap());
        assert_eq!(text.matches("** my own line  \n").count(), 1);
        assert!(text.rfind("** my own line").unwrap() > text.rfind("*STEP").unwrap());
        assert!(text.contains("*NODE PRINT, NSET=SF_NALL"));
        let r = read_inp(&text).unwrap().model;
        assert_eq!(r.analyses[&1].kind, kind);
    }
}

#[test]
fn heat_temperatures_become_dof_11() {
    let mut m = everything();
    m.load_sets.insert(
        3,
        LoadSet {
            id: 3,
            title: String::new(),
            loads: vec![Load::NodalTemperature {
                node: 100,
                temperature: 75.0,
            }],
        },
    );
    m.constraint_sets.insert(
        3,
        ConstraintSet {
            id: 3,
            spcs: vec![Spc {
                node: 101,
                dofs: Dofs::NONE.with(1),
                value: 10.0,
            }],
            ..ConstraintSet::default()
        },
    );
    let sub = Subcase {
        id: 1,
        constraint_set: Some(3),
        temperature_set: Some(3),
        ..Subcase::default()
    };
    let a = analysis(AnalysisKind::SteadyHeat, vec![sub]);
    let text = write_inp(&m, Some(&a), &Options::default()).unwrap().text;
    assert!(
        text.contains("100, 11, 11, 75.\n101, 11, 11, 10.\n"),
        "{text}"
    );
    assert!(text.contains("*NODE FILE\nNT, RFL\n"));
    let r = read_inp(&text).unwrap().model;
    let sub = &r.analyses[&1].subcases[0];
    let spcs = &r.constraint_sets[&sub.constraint_set.unwrap()].spcs;
    assert!(spcs.contains(&Spc {
        node: 100,
        dofs: Dofs::NONE.with(1),
        value: 75.0
    }));
}

#[test]
fn what_cannot_be_expressed_is_reported() {
    let mut m = Model::default();
    let n = add_unit(&mut m, 1, ElementKind::Quad4, 1, 0.0);
    m.elements.insert(
        2,
        Element {
            id: 2,
            kind: ElementKind::Bush,
            pid: 0,
            nodes: vec![n[0], n[1]],
            extra: ElementExtra::None,
        },
    );
    m.elements.insert(
        3,
        Element {
            id: 3,
            kind: ElementKind::Shear,
            pid: 0,
            nodes: n.clone(),
            extra: ElementExtra::None,
        },
    );
    m.elements.get_mut(&1).unwrap().extra = ElementExtra::Shell {
        material_angle: MaterialAngle::Theta(0.0),
        z_offset: 0.0,
        corner_thickness: Some([1.0; 4]),
    };
    add_unit(&mut m, 4, ElementKind::Bar, 2, 3.0);
    let section = BarSection {
        area: 10.0,
        i1: 20.0,
        i2: 5.0,
        ..BarSection::default()
    };
    m.properties.insert(
        2,
        Property {
            id: 2,
            title: String::new(),
            data: PropertyData::Bar {
                mid: 9,
                section,
                k1: None,
                k2: None,
                shape: None,
            },
        },
    );
    m.passthrough.push(Passthrough {
        dialect: Dialect::Nastran,
        text: "PARAM,X,1".into(),
    });
    let w = write_inp(&m, None, &Options::default()).unwrap();
    for needle in [
        "CBUSH",
        "shear panel",
        "per-corner",
        "rectangle matching",
        "material 9 is missing",
        "another solver",
        "without a section",
    ] {
        assert!(
            w.warnings.iter().any(|s| s.contains(needle)),
            "{needle}: {:#?}",
            w.warnings
        );
    }
    // Area and I1/I2 are matched.
    let r = read_inp(
        &w.text
            .replace("*ELEMENT, TYPE=S4", "*MATERIAL, NAME=M9\n*ELEMENT, TYPE=S4"),
    )
    .unwrap()
    .model;
    let PropertyData::Bar { section, .. } = &r.properties[&r.elements[&4].pid].data else {
        panic!()
    };
    assert!((section.area - 10.0).abs() < 1e-9);
    assert!((section.i1 / section.i2 - 4.0).abs() < 1e-9);
}
