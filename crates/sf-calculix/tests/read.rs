//! Reader tests on hand-written decks.

use sf_calculix::{read_inp, read_inp_file, write_inp, Error, Options};
use sf_model::*;

/// A small static deck in the style people write by hand.
const BRACKET: &str = "\
*Heading
 two shells and a beam
*node, nset = All
 1, 0, 0, 0
 2, 10, 0, 0
 3, 10, 10, 0
 4, 0, 10, 0
 5, 20, 0, 0
 6, 20, 10, 0
 7, 20, 10, 15.0D0
** a comment in the middle
*ELEMENT , Type=s4 ,ELSET=Plate
 1, 1, 2, 3, 4
 2, 2, 5,
    6, 3
*Element, TYPE=B31, elset=Stiff
 3, 6, 7
*NSET, NSET=Fixed, GENERATE
 1, 4, 3
*elset, elset=Everything
 plate, Stiff
*MATERIAL, NAME=Alu
*ELASTIC
 70000., .33, 20.
 68000., .33, 100.
*DENSITY
 2.7e-9
*EXPANSION, ZERO=20.
 2.3e-5
*SHELL SECTION, ELSET=Plate,
 MATERIAL=Alu, OFFSET=0.5
 2.0
*BEAM SECTION, ELSET=Stiff, MATERIAL=alu, SECTION=CIRC
 4., 4.
 1., 0., 0.
*BOUNDARY
 Fixed, 1, 6
 2, 3
*STEP
*STATIC
*CLOAD
 7, 1, 5.
 7, 1, 2.
*DLOAD
 Plate, P, 0.5
*NODE FILE
 U
*EL FILE
 S, E
*END STEP
*STEP, NLGEOM, INC=25
*STATIC
 0.1, 1.0
*BOUNDARY, OP=NEW
 Fixed, ENCASTRE
*CLOAD
 7, 5, 3.
*END STEP
*STEP
*FREQUENCY
 8
*END STEP
";

fn element_kinds(m: &Model) -> Vec<ElementKind> {
    m.elements.values().map(|e| e.kind).collect()
}

#[test]
fn hand_written_static_deck() {
    let r = read_inp(BRACKET).unwrap();
    let m = &r.model;
    assert_eq!(m.title, "two shells and a beam");
    assert_eq!(m.nodes.len(), 7);
    assert_eq!(m.nodes[&7].xyz, [20.0, 10.0, 15.0]);
    assert_eq!(
        element_kinds(m),
        [ElementKind::Quad4, ElementKind::Quad4, ElementKind::Bar]
    );
    assert_eq!(m.elements[&2].nodes, [2, 5, 6, 3]);

    let group = |name: &str| {
        m.groups
            .values()
            .find(|g| g.title.eq_ignore_ascii_case(name))
            .unwrap()
    };
    assert_eq!(
        group("Fixed").nodes.iter().copied().collect::<Vec<_>>(),
        [1, 4]
    );
    assert_eq!(group("Everything").elements.len(), 3);
    assert_eq!(group("All").nodes.len(), 7);

    let alu = &m.materials[&1];
    assert_eq!(alu.title, "Alu");
    assert!(
        matches!(alu.data, MaterialData::Isotropic { e: Some(e), nu: Some(nu), rho, alpha, tref, .. }
        if e == 70000.0 && nu == 0.33 && rho == 2.7e-9 && alpha == 2.3e-5 && tref == 20.0)
    );
    assert!(
        r.warnings.iter().any(|w| w.contains("temperature")),
        "{:?}",
        r.warnings
    );

    // Offset 0.5 in CalculiX moves the mid surface against the normal.
    assert!(
        matches!(m.elements[&1].extra, ElementExtra::Shell { z_offset, .. } if z_offset == -1.0)
    );
    assert!(
        matches!(m.properties[&m.elements[&1].pid].data, PropertyData::Shell { thickness, .. } if thickness == 2.0)
    );
    let PropertyData::Bar { section, shape, .. } = &m.properties[&m.elements[&3].pid].data else {
        panic!()
    };
    assert!((section.area - std::f64::consts::PI * 4.0).abs() < 1e-12);
    assert!((section.j - std::f64::consts::PI * 8.0).abs() < 1e-12);
    assert_eq!(
        shape.as_ref().unwrap(),
        &SectionShape {
            kind: "ROD".into(),
            dims: vec![2.0]
        }
    );
    assert!(
        matches!(&m.elements[&3].extra, ElementExtra::Line { orient: Orient::Vector(v), .. } if *v == [1.0, 0.0, 0.0])
    );

    let kinds: Vec<&AnalysisKind> = m.analyses.values().map(|a| &a.kind).collect();
    assert_eq!(kinds.len(), 3);
    assert_eq!(*kinds[0], AnalysisKind::Static);
    assert_eq!(
        *kinds[1],
        AnalysisKind::NonlinearStatic {
            large_displacement: true,
            initial_increment: 0.1,
            max_increments: 25
        }
    );
    assert_eq!(
        *kinds[2],
        AnalysisKind::Modes {
            count: 8,
            f_min: None,
            f_max: None,
            method: String::new()
        }
    );
    let a = &m.analyses[&1];
    assert_eq!(a.solver, "calculix");
    assert!(
        a.outputs.displacement
            && a.outputs.stress
            && a.outputs.strain
            && !a.outputs.constraint_forces
    );

    let first = &a.subcases[0];
    let loads = &m.load_sets[&first.load_set.unwrap()].loads;
    // Repeated loads within a step add up.
    assert!(loads.contains(&Load::Force {
        node: 7,
        cs: 0,
        vector: [7.0, 0.0, 0.0]
    }));
    assert!(loads.contains(&Load::Pressure {
        element: 1,
        pressure: 0.5,
        face: None,
        direction: None
    }));
    let spcs = &m.constraint_sets[&first.constraint_set.unwrap()].spcs;
    assert_eq!(spcs.len(), 3);
    assert_eq!(
        spcs[1],
        Spc {
            node: 2,
            dofs: Dofs::NONE.with(3),
            value: 0.0
        }
    );

    // Step 2: loads persist and are extended, the boundary is replaced.
    let second = &m.analyses[&2].subcases[0];
    let loads = &m.load_sets[&second.load_set.unwrap()].loads;
    assert!(loads.contains(&Load::Force {
        node: 7,
        cs: 0,
        vector: [7.0, 0.0, 0.0]
    }));
    assert!(loads.contains(&Load::Moment {
        node: 7,
        cs: 0,
        vector: [0.0, 3.0, 0.0]
    }));
    assert_eq!(
        m.constraint_sets[&second.constraint_set.unwrap()]
            .spcs
            .len(),
        2
    );
}

/// Solids, springs, a mass, constraints and local systems.
const ASSEMBLY: &str = "\
*NODE
1, 0,0,0
2, 1,0,0
3, 1,1,0
4, 0,1,0
5, 0,0,1
6, 1,0,1
7, 1,1,1
8, 0,1,1
9, 0.5,0.5,2
10, 0.5,0.5,2
11, 3,0,0
12, 3,0,0
13, 0.5,0.5,0.5
*ELEMENT, TYPE=C3D8I, ELSET=BLOCK
1, 1,2,3,4,5,6,7,8
*ELEMENT, TYPE=SPRINGA, ELSET=AXIAL
2, 11, 12
*ELEMENT, TYPE=SPRING2, ELSET=PAIR
3, 11, 12
*ELEMENT, TYPE=SPRING1, ELSET=GROUND
4, 11
*ELEMENT, TYPE=MASS, ELSET=LUMP
5, 9
*ELEMENT, TYPE=DCOUP3D, ELSET=AVG
6, 13
*NSET, NSET=TOP
5, 6, 7, 8
*ORIENTATION, NAME=SKEW, SYSTEM=RECTANGULAR
1,1,0, -1,1,0
*MATERIAL, NAME=ORTHO
*ELASTIC, TYPE=ENGINEERING CONSTANTS
100000., 10000., 9000., 0.3, 0.2, 0.4, 5000., 4000.,
3000.
*CONDUCTIVITY
50.
*SPECIFIC HEAT
900.
*PLASTIC
200., 0.
*SOLID SECTION, ELSET=BLOCK, MATERIAL=ORTHO, ORIENTATION=SKEW
*SPRING, ELSET=AXIAL

100.
*SPRING, ELSET=PAIR
1, 2
200.
*SPRING, ELSET=GROUND
3
300.
*MASS, ELSET=LUMP
2.5
*RIGID BODY, NSET=TOP, REF NODE=9, ROT NODE=10
*DISTRIBUTING COUPLING, ELSET=AVG
1, 1.
2, 1.
3, 2.
*TRANSFORM, NSET=TOP, TYPE=C
0,0,0, 0,0,1
*EQUATION
2
2, 1, 1.0, 3, 1, -1.0
*AMPLITUDE, NAME=A1
0., 0., 1., 1.
*STEP
*STATIC
*BOUNDARY
1, 1, 3
10, 1, 3
2, 2, 2, 0.01
*CLOAD
10, 3, 4.
*DLOAD
BLOCK, P2, 1.5
BLOCK, GRAV, 9.81, 0., 0., -2.
BLOCK, CENTRIF, 39.478417604357434, 0.,0.,0., 0.,0.,1.
*TEMPERATURE
TOP, 80.
*END STEP
";

#[test]
fn hand_written_assembly_deck() {
    let r = read_inp(ASSEMBLY).unwrap();
    let m = &r.model;
    assert_eq!(m.elements[&1].kind, ElementKind::Hexa8);
    let spring = |id: Id| {
        (
            m.elements[&id].extra.clone(),
            m.properties[&m.elements[&id].pid].data.clone(),
        )
    };
    for (id, a, b, stiffness) in [(2, 0, 0, 100.0), (3, 1, 2, 200.0), (4, 3, 0, 300.0)] {
        let (extra, prop) = spring(id);
        assert_eq!(
            extra,
            ElementExtra::Spring {
                dof_a: a,
                dof_b: b,
                k: None,
                ge: 0.0,
                s: 0.0
            }
        );
        assert_eq!(
            prop,
            PropertyData::Spring {
                k: stiffness,
                ge: 0.0,
                s: 0.0
            }
        );
    }
    assert!(matches!(m.elements[&5].extra, ElementExtra::Mass { mass, .. } if mass == 2.5));

    let interp = &m.elements[&6];
    assert_eq!(interp.kind, ElementKind::Interp);
    assert_eq!(interp.nodes, [13, 1, 2, 3]);
    let ElementExtra::Interp { terms, .. } = &interp.extra else {
        panic!()
    };
    assert_eq!((terms.len(), terms[1].weight), (2, 2.0));

    // The rigid body gets the next free element id.
    let rigid = &m.elements[&7];
    assert_eq!(rigid.kind, ElementKind::Rigid);
    assert_eq!(rigid.nodes, [9, 5, 6, 7, 8]);

    let MaterialData::Orthotropic3d { e, nu, g, .. } = m.materials[&1].data else {
        panic!()
    };
    assert_eq!(e, [100000.0, 10000.0, 9000.0]);
    assert_eq!(nu[0], 0.3);
    assert_eq!(nu[1], 0.4);
    assert!((nu[2] - 0.2 * 9000.0 / 100000.0).abs() < 1e-15);
    assert_eq!(g, [5000.0, 3000.0, 4000.0]);
    assert_eq!(
        m.materials[&1].thermal,
        Some(Thermal {
            conductivity: 50.0,
            specific_heat: 900.0
        })
    );

    let PropertyData::Solid {
        material_cs: Some(cs),
        ..
    } = m.properties[&m.elements[&1].pid].data
    else {
        panic!()
    };
    assert_eq!(m.coord_systems[&cs].kind, CoordKind::Rectangular);
    let cylinder = m.nodes[&5].out_cs;
    assert_eq!(m.coord_systems[&cylinder].kind, CoordKind::Cylindrical);
    assert_eq!(m.nodes[&1].out_cs, 0);

    let sub = &m.analyses[&1].subcases[0];
    let set = &m.constraint_sets[&sub.constraint_set.unwrap()];
    assert_eq!(sub.mpc_set, sub.constraint_set);
    assert_eq!(
        set.equations,
        [Equation {
            terms: vec![(2, 1, 1.0), (3, 1, -1.0)]
        }]
    );
    // Dofs 1-3 of the rotation node are the rotations of the reference node.
    assert!(set.spcs.contains(&Spc {
        node: 9,
        dofs: Dofs::ROTATIONS,
        value: 0.0
    }));
    assert!(set.spcs.contains(&Spc {
        node: 2,
        dofs: Dofs::NONE.with(2),
        value: 0.01
    }));

    let loads = &m.load_sets[&sub.load_set.unwrap()].loads;
    assert!(loads.contains(&Load::Moment {
        node: 9,
        cs: 0,
        vector: [0.0, 0.0, 4.0]
    }));
    // P2 is the face 5-8-7-6, named by a corner and its diagonal.
    assert!(loads.contains(&Load::Pressure {
        element: 1,
        pressure: 1.5,
        face: Some((5, 7)),
        direction: None
    }));
    assert!(loads.contains(&Load::Gravity {
        cs: 0,
        accel: [0.0, 0.0, -9.81]
    }));
    assert!(loads.iter().any(|l| matches!(l, Load::RotationalVelocity { node: 0, omega, .. } if (omega - 1.0).abs() < 1e-12)));
    let temps = &m.load_sets[&sub.temperature_set.unwrap()].loads;
    assert_eq!(temps.len(), 4);

    for keyword in ["*AMPLITUDE", "*PLASTIC"] {
        assert!(
            r.warnings.iter().any(|w| w.starts_with(keyword)),
            "{:?}",
            r.warnings
        );
    }
    let text = write_inp(m, Some(&m.analyses[&1]), &Options::default())
        .unwrap()
        .text;
    let plastic = text.find("*PLASTIC").unwrap();
    assert!(
        plastic > text.find("*MATERIAL, NAME=ORTHO").unwrap()
            && plastic < text.find("*SOLID SECTION").unwrap()
    );
    assert!(text.contains("*AMPLITUDE, NAME=A1\n0., 0., 1., 1."));
}

#[test]
fn unknown_keywords_are_kept_and_written_back() {
    let deck = "*NODE\n1,0,0,0\n*Surface Interaction, name=S\n*FRICTION\n0.2\n*FRICTION\n0.3\n\
                *STEP\n*STATIC\n*CONTROLS, RESET\n*END STEP\n";
    let r = read_inp(deck).unwrap();
    assert_eq!(r.model.passthrough.len(), 4);
    assert!(r
        .model
        .passthrough
        .iter()
        .all(|p| p.dialect == Dialect::CalculiX));
    assert!(r
        .warnings
        .contains(&"*FRICTION: not understood, 2 block(s) kept as passthrough".to_string()));
    let w = write_inp(&r.model, Some(&r.model.analyses[&1]), &Options::default()).unwrap();
    assert!(w.text.contains("*Surface Interaction, name=S"));
    let step = w.text.find("*STEP").unwrap();
    assert!(w.text.find("*CONTROLS, RESET").unwrap() > step);
    assert!(w.text.find("*FRICTION").unwrap() < step);
    let again = read_inp(&w.text).unwrap();
    assert_eq!(again.model.passthrough, r.model.passthrough);
}

#[test]
fn unsupported_element_types_stay_in_the_deck() {
    let deck = "*NODE\n1,0,0\n2,1,0\n3,0,1\n*ELEMENT, TYPE=CPS3, ELSET=FLAT\n1,1,2,3\n\
                *MATERIAL, NAME=A\n*ELASTIC\n1,0\n*SOLID SECTION, ELSET=FLAT, MATERIAL=A\n1.\n";
    let r = read_inp(deck).unwrap();
    assert!(r.model.elements.is_empty());
    assert_eq!(r.model.passthrough.len(), 2);
    assert!(r.warnings.iter().any(|w| w.contains("CPS3")));
    let w = write_inp(&r.model, None, &Options::default()).unwrap();
    assert!(w.text.contains("*ELEMENT, TYPE=CPS3, ELSET=FLAT\n1,1,2,3"));
    assert!(w.text.contains("*SOLID SECTION, ELSET=FLAT"));
}

#[test]
fn errors_carry_line_and_keyword() {
    let check = |deck: &str, line: usize, keyword: &str| match read_inp(deck) {
        Err(Error::Parse {
            line: l,
            keyword: k,
            ..
        }) => assert_eq!((l, k.as_str()), (line, keyword), "{deck}"),
        other => panic!("{deck}: {other:?}"),
    };
    check("*NODE\n1,0,0,0\n2,x,0,0\n", 3, "NODE");
    check("** c\n*ELEMENT, TYPE=C3D8\n1,1,2,3\n", 3, "ELEMENT");
    check(
        "*NODE\n1,0,0,0\n*STEP\n*STATIC\n*CLOAD\nNOPE,1,1.\n*END STEP\n",
        6,
        "CLOAD",
    );
    check("*ELEMENT\n", 1, "ELEMENT");
    check("*NSET, NSET=A, GENERATE\n5, 1\n", 2, "NSET");
    check(
        "*ELSET, ELSET=E\n1\n*SOLID SECTION, ELSET=OTHER, MATERIAL=M\n",
        3,
        "SOLID SECTION",
    );
}

#[test]
fn includes_are_resolved() {
    let dir = std::env::temp_dir().join(format!("sf_calculix_include_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("mesh")).unwrap();
    std::fs::write(
        dir.join("main.inp"),
        "*HEADING\nx\n*Include, input=mesh/nodes.inp\n*NSET,NSET=A\n1,2\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("mesh/nodes.inp"),
        "*NODE\n1,0,0,0\n*INCLUDE, INPUT=more.inp\n",
    )
    .unwrap();
    std::fs::write(dir.join("mesh/more.inp"), "2,1,0,0\n").unwrap();
    let r = read_inp_file(dir.join("main.inp")).unwrap();
    assert_eq!(r.model.nodes.len(), 2);
    assert_eq!(r.model.groups[&1].nodes.len(), 2);

    std::fs::write(dir.join("mesh/more.inp"), "2,bad,0,0\n").unwrap();
    let e = read_inp_file(dir.join("main.inp")).unwrap_err();
    assert!(
        matches!(&e, Error::Parse { file: Some(f), line: 1, .. } if f == "more.inp"),
        "{e}"
    );

    std::fs::write(dir.join("mesh/more.inp"), "*INCLUDE, INPUT=more.inp\n").unwrap();
    assert!(matches!(
        read_inp_file(dir.join("main.inp")),
        Err(Error::Io { .. })
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_fixture_deck_reads_and_writes() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("inp"))
            {
                out.push(path);
            }
        }
    }
    let mut decks = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"),
        &mut decks,
    );
    for path in decks {
        let r = read_inp_file(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            !r.model.nodes.is_empty() && !r.model.elements.is_empty(),
            "{}",
            path.display()
        );
        assert!(
            r.model.passthrough.is_empty(),
            "{}: {:?}",
            path.display(),
            r.model.passthrough
        );
        assert!(!r.model.analyses.is_empty(), "{}", path.display());
        for a in r.model.analyses.values() {
            let w = write_inp(&r.model, Some(a), &Options::default()).unwrap();
            let again =
                read_inp(&w.text).unwrap_or_else(|e| panic!("{}: {e}\n{}", path.display(), w.text));
            assert_eq!(
                again.model.elements.len(),
                r.model.elements.len(),
                "{}",
                path.display()
            );
            assert_eq!(
                again.model.nodes.len(),
                r.model.nodes.len(),
                "{}",
                path.display()
            );
        }
    }
}
