//! A model that uses everything the writer supports.

#![allow(dead_code)]

use sf_model::*;

pub const HEX_MIDS: [(usize, usize); 12] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 0),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
    (4, 5),
    (5, 6),
    (6, 7),
    (7, 4),
];
pub const PENTA_MIDS: [(usize, usize); 9] = [
    (0, 1),
    (1, 2),
    (2, 0),
    (0, 3),
    (1, 4),
    (2, 5),
    (3, 4),
    (4, 5),
    (5, 3),
];
pub const TET_MIDS: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];

/// Node coordinates of a unit element in Nastran order.
pub fn unit_element(kind: ElementKind) -> Vec<V3> {
    use ElementKind::*;
    let hex: Vec<V3> = vec![
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [1., 1., 1.],
        [0., 1., 1.],
    ];
    let penta: Vec<V3> = vec![
        [0., 0., 0.],
        [1., 0., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [0., 1., 1.],
    ];
    let tet: Vec<V3> = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let with_mids = |corners: Vec<V3>, mids: &[(usize, usize)]| {
        let mut all = corners.clone();
        for &(a, b) in mids {
            all.push(std::array::from_fn(|i| {
                (corners[a][i] + corners[b][i]) / 2.0
            }));
        }
        all
    };
    match kind {
        Rod | Bar => vec![[0., 0., 0.], [1., 0., 0.]],
        Tria3 => vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        Quad4 => hex[..4].to_vec(),
        Tria6 => with_mids(
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            &[(0, 1), (1, 2), (2, 0)],
        ),
        Quad8 => with_mids(hex[..4].to_vec(), &[(0, 1), (1, 2), (2, 3), (3, 0)]),
        Tetra4 => tet,
        Tetra10 => with_mids(tet, &TET_MIDS),
        Penta6 => penta,
        Penta15 => with_mids(penta, &PENTA_MIDS),
        Hexa8 => hex,
        Hexa20 => with_mids(hex, &HEX_MIDS),
        _ => Vec::new(),
    }
}

/// Adds an element of `kind` on its own new nodes, shifted to `x`.
pub fn add_unit(m: &mut Model, id: Id, kind: ElementKind, pid: Id, x: f64) -> Vec<Id> {
    let first = id * 100;
    let mut nodes = Vec::new();
    for (i, p) in unit_element(kind).into_iter().enumerate() {
        let n = first + i as Id;
        m.nodes.insert(
            n,
            Node {
                id: n,
                xyz: [p[0] + x, p[1], p[2]],
                ..Node::default()
            },
        );
        nodes.push(n);
    }
    m.elements.insert(
        id,
        Element {
            id,
            kind,
            pid,
            nodes: nodes.clone(),
            extra: ElementExtra::None,
        },
    );
    nodes
}

fn shell_extra(angle: f64, z_offset: f64) -> ElementExtra {
    ElementExtra::Shell {
        material_angle: MaterialAngle::Theta(angle),
        z_offset,
        corner_thickness: None,
    }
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

fn property(m: &mut Model, id: Id, data: PropertyData) {
    m.properties.insert(
        id,
        Property {
            id,
            title: String::new(),
            data,
        },
    );
}

fn shell(mid: Id, thickness: f64) -> PropertyData {
    PropertyData::Shell {
        mid,
        thickness,
        mid_bend: Some(mid),
        bend_ratio: 1.0,
        mid_shear: Some(mid),
        shear_ratio: 0.833333,
        nsm: 0.0,
        z1: None,
        z2: None,
        mid_coupling: None,
    }
}

/// Every supported element kind, load and constraint, with two static subcases.
pub fn everything() -> Model {
    use ElementKind::*;
    let mut m = Model {
        title: "everything".into(),
        ..Model::default()
    };
    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: String::new(),
            kind: CoordKind::Rectangular,
            ref_cs: 0,
            origin: [0.0; 3],
            z_point: [0., 0., 1.],
            xz_point: [1., 1., 0.],
        },
    );
    m.coord_systems.insert(
        2,
        CoordSys {
            id: 2,
            title: String::new(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [0., -5., 0.],
            z_point: [0., -5., 1.],
            xz_point: [1., -5., 0.],
        },
    );
    let iso = MaterialData::Isotropic {
        e: Some(210000.0),
        g: None,
        nu: Some(0.3),
        rho: 7.85e-9,
        alpha: 1.2e-5,
        tref: 20.0,
        ge: 0.0,
        allowables: [0.0; 3],
    };
    material(
        &mut m,
        1,
        "STEEL",
        iso,
        Some(Thermal {
            conductivity: 45.0,
            specific_heat: 4.6e8,
        }),
    );
    let ortho = MaterialData::Orthotropic3d {
        e: [135000.0, 10000.0, 10000.0],
        nu: [0.27, 0.4, 0.02],
        g: [5000.0, 3500.0, 5000.0],
        rho: 1.6e-9,
        alpha: [1e-6, 3e-5, 3e-5],
        tref: 20.0,
        ge: 0.0,
    };
    material(&mut m, 2, "CFRP", ortho, None);

    let area = 40.0 * 20.0;
    property(
        &mut m,
        1,
        PropertyData::Rod {
            mid: 1,
            area: 0.01,
            j: 0.0,
            c: 0.0,
            nsm: 0.0,
        },
    );
    let section = BarSection {
        area,
        i1: 20.0 * 40f64.powi(3) / 12.0,
        i2: 40.0 * 20f64.powi(3) / 12.0,
        ..BarSection::default()
    };
    let shape = Some(SectionShape {
        kind: "BAR".into(),
        dims: vec![0.2, 0.1],
    });
    property(
        &mut m,
        2,
        PropertyData::Bar {
            mid: 1,
            section,
            k1: None,
            k2: None,
            shape,
        },
    );
    property(&mut m, 3, shell(1, 0.05));
    let ply = |angle, thickness| Ply {
        mid: 2,
        thickness,
        angle,
        output: true,
    };
    property(
        &mut m,
        4,
        PropertyData::Laminate {
            plies: vec![ply(0.0, 0.02), ply(45.0, 0.03), ply(90.0, 0.02)],
            z0: None,
            nsm: 0.0,
            allowable_shear: 0.0,
            failure_theory: String::new(),
            tref: 0.0,
            ge: 0.0,
            layup: String::new(),
        },
    );
    property(
        &mut m,
        5,
        PropertyData::Solid {
            mid: 1,
            material_cs: None,
        },
    );
    property(
        &mut m,
        6,
        PropertyData::Solid {
            mid: 2,
            material_cs: Some(1),
        },
    );
    property(
        &mut m,
        7,
        PropertyData::Spring {
            k: 1000.0,
            ge: 0.0,
            s: 0.0,
        },
    );
    property(&mut m, 8, shell(2, 0.04));

    let kinds = [
        (Rod, 1),
        (Bar, 2),
        (Tria3, 3),
        (Quad4, 3),
        (Tria6, 4),
        (Quad8, 4),
        (Tetra4, 5),
        (Tetra10, 5),
        (Penta6, 5),
        (Penta15, 5),
        (Hexa8, 6),
        (Hexa20, 5),
    ];
    for (i, (kind, pid)) in kinds.into_iter().enumerate() {
        add_unit(&mut m, i as Id + 1, kind, pid, 3.0 * i as f64);
    }
    if let Some(e) = m.elements.get_mut(&2) {
        e.extra = ElementExtra::Line {
            orient: Orient::Vector([0.0, 0.6, 0.8]),
            offset_a: [0.0; 3],
            offset_b: [0.0; 3],
            pins_a: Dofs::NONE,
            pins_b: Dofs::NONE,
        };
    }
    for (id, angle, z) in [
        (3, 0.0, 0.0),
        (4, 0.0, 0.0125),
        (5, 0.0, 0.0),
        (6, 0.0, 0.0),
    ] {
        if let Some(e) = m.elements.get_mut(&id) {
            e.extra = shell_extra(angle, z);
        }
    }
    // An orthotropic single-layer shell keeps its material angle.
    add_unit(&mut m, 13, Quad4, 8, 36.0);
    if let Some(e) = m.elements.get_mut(&13) {
        e.extra = shell_extra(30.0, 0.0);
    }

    let mut extra_node = |id: Id, xyz: V3| {
        m.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
    };
    extra_node(5000, [0.5, 0.5, 5.0]);
    extra_node(5001, [0.0, 0.0, 6.0]);
    extra_node(5002, [1.0, 0.0, 6.0]);
    extra_node(5003, [0.0, 1.0, 6.0]);
    extra_node(5010, [0.3, 0.3, -3.0]);
    extra_node(5011, [0.0, 0.0, -4.0]);
    extra_node(5012, [1.0, 0.0, -4.0]);
    extra_node(5013, [0.0, 1.0, -4.0]);
    extra_node(5020, [10.0, 0.0, 8.0]);
    extra_node(5021, [11.0, 0.0, 8.0]);
    extra_node(5030, [20.0, 0.0, 8.0]);
    extra_node(5040, [0.0, 0.0, 9.0]);
    extra_node(5041, [1.0, 0.0, 9.0]);

    let mut element = |id: Id, kind, pid, nodes: Vec<Id>, extra| {
        m.elements.insert(
            id,
            Element {
                id,
                kind,
                pid,
                nodes,
                extra,
            },
        );
    };
    let spring = |dof_a, dof_b| ElementExtra::Spring {
        dof_a,
        dof_b,
        k: None,
        ge: 0.0,
        s: 0.0,
    };
    element(20, Spring, 7, vec![5020, 5021], spring(0, 0));
    element(21, Spring, 7, vec![5020, 5021], spring(2, 2));
    element(22, Spring, 7, vec![5030], spring(3, 0));
    element(
        23,
        Mass,
        0,
        vec![5000],
        ElementExtra::Mass {
            cs: 0,
            mass: 0.002,
            offset: [0.0; 3],
            inertia: [0.0; 6],
        },
    );
    let rigid = |dofs| ElementExtra::Rigid {
        dependent_dofs: dofs,
        alpha: 0.0,
    };
    element(24, Rigid, 0, vec![5000, 5001, 5002, 5003], rigid(Dofs::ALL));
    element(25, Rigid, 0, vec![5040, 5041], rigid(Dofs::TRANSLATIONS));
    let term = |weight, nodes| InterpTerm {
        weight,
        dofs: Dofs::TRANSLATIONS,
        nodes,
    };
    element(
        26,
        Interp,
        0,
        vec![5010, 5011, 5012, 5013],
        ElementExtra::Interp {
            ref_dofs: Dofs::TRANSLATIONS,
            terms: vec![term(1.0, vec![5011, 5012]), term(2.5, vec![5013])],
        },
    );

    // Local systems on the tetrahedron's and the rod's nodes.
    for (id, cs) in [(700, 1), (701, 1), (101, 2)] {
        if let Some(n) = m.nodes.get_mut(&id) {
            n.out_cs = cs;
        }
    }
    if let Some(n) = m.nodes.get_mut(&5030) {
        n.permanent_spc = Dofs::NONE.with(1).with(2);
    }

    let n = |e: Id, i: Id| e * 100 + i;
    let mut loads = vec![
        Load::Force {
            node: n(7, 1),
            cs: 1,
            vector: [1.0, 2.0, 3.0],
        },
        Load::Force {
            node: n(1, 1),
            cs: 2,
            vector: [4.0, 0.0, 0.0],
        },
        Load::Moment {
            node: n(2, 1),
            cs: 0,
            vector: [0.0, 0.0, 2.0],
        },
        Load::Moment {
            node: 5000,
            cs: 0,
            vector: [0.0, 1.5, 0.0],
        },
        Load::Gravity {
            cs: 0,
            accel: [0.0, 0.0, -9810.0],
        },
        Load::RotationalVelocity {
            node: 0,
            cs: 0,
            omega: 2.0,
            axis: [0.0, 0.0, 1.0],
        },
    ];
    for element in [3, 4, 5, 6] {
        loads.push(Load::Pressure {
            element,
            pressure: 0.01 * f64::from(element),
            face: None,
            direction: None,
        });
    }
    // One face of every solid: (element, corner, diagonal or off-face corner).
    for (element, a, b) in [
        (7, 0, Some(3)),
        (8, 1, Some(0)),
        (9, 0, None),
        (10, 0, Some(4)),
        (11, 4, Some(6)),
        (12, 1, Some(6)),
    ] {
        let face = Some((n(element, a), b.map_or(0, |b| n(element, b))));
        loads.push(Load::Pressure {
            element,
            pressure: 0.5,
            face,
            direction: None,
        });
    }
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "mechanical".into(),
            loads,
        },
    );
    let temps = vec![
        Load::DefaultTemperature { temperature: 50.0 },
        Load::NodalTemperature {
            node: n(11, 0),
            temperature: 120.0,
        },
    ];
    m.load_sets.insert(
        2,
        LoadSet {
            id: 2,
            title: "hot".into(),
            loads: temps,
        },
    );

    let mut spcs = Vec::new();
    for e in m.elements.values().filter(|e| e.id <= 13) {
        spcs.push(Spc {
            node: e.nodes[0],
            dofs: Dofs::TRANSLATIONS,
            value: 0.0,
        });
    }
    spcs.push(Spc {
        node: n(1, 1),
        dofs: Dofs::NONE.with(2),
        value: 0.001,
    });
    spcs.push(Spc {
        node: n(2, 0),
        dofs: Dofs::ROTATIONS,
        value: 0.0,
    });
    spcs.push(Spc {
        node: 5040,
        dofs: Dofs::ALL,
        value: 0.0,
    });
    let equations = vec![Equation {
        terms: vec![(n(11, 6), 1, 1.0), (n(11, 5), 1, -0.5), (n(11, 2), 1, -0.5)],
    }];
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "a".into(),
            spcs: spcs.clone(),
            equations,
        },
    );
    spcs.push(Spc {
        node: 5000,
        dofs: Dofs::ALL,
        value: 0.0,
    });
    m.constraint_sets.insert(
        2,
        ConstraintSet {
            id: 2,
            title: "b".into(),
            spcs,
            equations: Vec::new(),
        },
    );

    let group = Group {
        id: 1,
        title: "Picked".into(),
        nodes: [n(1, 0), n(3, 1)].into(),
        elements: [1, 3, 11].into(),
    };
    m.groups.insert(1, group);

    let subcases = vec![
        Subcase {
            id: 1,
            title: "first".into(),
            load_set: Some(1),
            constraint_set: Some(1),
            mpc_set: Some(1),
            temperature_set: None,
        },
        Subcase {
            id: 2,
            title: "second".into(),
            load_set: Some(1),
            constraint_set: Some(2),
            mpc_set: Some(1),
            temperature_set: Some(2),
        },
    ];
    let outputs = OutputRequests {
        displacement: true,
        constraint_forces: true,
        applied_loads: false,
        stress: true,
        strain: true,
        element_forces: false,
        strain_energy: true,
        grid_point_forces: false,
    };
    let analysis = Analysis {
        id: 1,
        title: "static".into(),
        solver: "calculix".into(),
        kind: AnalysisKind::Static,
        subcases,
        outputs,
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
        settings: Default::default(),
    };
    m.analyses.insert(1, analysis);
    m
}
