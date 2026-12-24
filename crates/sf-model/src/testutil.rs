//! Models and helpers shared by the unit tests.

use crate::results::*;
use crate::types::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(crate) fn assert_close(a: V3, b: V3, tol: f64) {
    let scale = b.iter().fold(1.0_f64, |m, v| m.max(v.abs()));
    for k in 0..3 {
        assert!((a[k] - b[k]).abs() <= tol * scale, "{a:?} != {b:?}");
    }
}

pub(crate) fn sys(
    id: Id,
    kind: CoordKind,
    ref_cs: Id,
    origin: V3,
    z_point: V3,
    xz_point: V3,
) -> CoordSys {
    CoordSys {
        id,
        title: String::new(),
        kind,
        ref_cs,
        origin,
        z_point,
        xz_point,
    }
}

pub(crate) fn element(id: Id, kind: ElementKind, nodes: &[Id]) -> Element {
    Element {
        id,
        kind,
        pid: 0,
        nodes: nodes.to_vec(),
        extra: ElementExtra::None,
    }
}

pub(crate) fn property(id: Id, data: PropertyData) -> Property {
    Property {
        id,
        title: String::new(),
        data,
    }
}

pub(crate) fn isotropic(id: Id, rho: f64) -> Material {
    let data = MaterialData::Isotropic {
        e: Some(210e3),
        g: None,
        nu: Some(0.3),
        rho,
        alpha: 1.2e-5,
        tref: 20.0,
        ge: 0.01,
        allowables: [250.0, 200.0, 150.0],
    };
    Material {
        id,
        title: "steel".into(),
        data,
        plastic: Vec::new(),
        thermal: None,
    }
}

pub(crate) const SOLIDS: [ElementKind; 6] = [
    ElementKind::Tetra4,
    ElementKind::Tetra10,
    ElementKind::Penta6,
    ElementKind::Penta15,
    ElementKind::Hexa8,
    ElementKind::Hexa20,
];

/// Corner positions of the unit element of a kind.
fn unit_corners(kind: ElementKind) -> Vec<V3> {
    let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let triangle = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let layer =
        |face: &[[f64; 2]], z: f64| face.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>();
    match kind.corner_count() {
        4 => [layer(&triangle, 0.0), vec![[0.0, 0.0, 1.0]]].concat(),
        6 => [layer(&triangle, 0.0), layer(&triangle, 1.0)].concat(),
        _ => [layer(&square, 0.0), layer(&square, 1.0)].concat(),
    }
}

/// A unit solid with node ids from 1; midside nodes follow the face rings.
pub(crate) fn unit_solid(kind: ElementKind) -> (Element, BTreeMap<Id, V3>) {
    let count = kind.node_count().unwrap();
    let nodes: Vec<Id> = (1..=count as Id).collect();
    let mut pos: BTreeMap<Id, V3> = unit_corners(kind)
        .into_iter()
        .zip(1..)
        .map(|(p, id)| (id, p))
        .collect();
    for ring in kind.face_rings() {
        for i in (1..ring.len()).step_by(2) {
            if ring[i] < kind.corner_count() {
                continue;
            }
            let a = pos[&nodes[ring[i - 1]]];
            let b = pos[&nodes[ring[(i + 1) % ring.len()]]];
            pos.insert(
                nodes[ring[i]],
                [
                    0.5 * (a[0] + b[0]),
                    0.5 * (a[1] + b[1]),
                    0.5 * (a[2] + b[2]),
                ],
            );
        }
    }
    (element(1, kind, &nodes), pos)
}

/// A rectangular block of Hexa8 with property 1 and material 1.
pub(crate) fn block(n: [u32; 3], size: V3) -> Model {
    let mut m = Model::default();
    let id = |i: u32, j: u32, k: u32| 1 + i + (n[0] + 1) * (j + (n[1] + 1) * k);
    for k in 0..=n[2] {
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                let xyz = [
                    size[0] * f64::from(i) / f64::from(n[0]),
                    size[1] * f64::from(j) / f64::from(n[1]),
                    size[2] * f64::from(k) / f64::from(n[2]),
                ];
                m.nodes.insert(
                    id(i, j, k),
                    Node {
                        id: id(i, j, k),
                        xyz,
                        ..Node::default()
                    },
                );
            }
        }
    }
    let mut next = 1;
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                let mut e = element(
                    next,
                    ElementKind::Hexa8,
                    &[
                        id(i, j, k),
                        id(i + 1, j, k),
                        id(i + 1, j + 1, k),
                        id(i, j + 1, k),
                        id(i, j, k + 1),
                        id(i + 1, j, k + 1),
                        id(i + 1, j + 1, k + 1),
                        id(i, j + 1, k + 1),
                    ],
                );
                e.pid = 1;
                m.elements.insert(next, e);
                next += 1;
            }
        }
    }
    m.properties.insert(
        1,
        property(
            1,
            PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        ),
    );
    m.materials.insert(1, isotropic(1, 1.0));
    m
}

/// A flat plate of Quad4 in the x-y plane, thickness 0.1, property and material 1.
pub(crate) fn plate(n: [u32; 2], size: [f64; 2]) -> Model {
    let mut m = Model::default();
    let id = |i: u32, j: u32| 1 + i + (n[0] + 1) * j;
    for j in 0..=n[1] {
        for i in 0..=n[0] {
            let xyz = [
                size[0] * f64::from(i) / f64::from(n[0]),
                size[1] * f64::from(j) / f64::from(n[1]),
                0.0,
            ];
            m.nodes.insert(
                id(i, j),
                Node {
                    id: id(i, j),
                    xyz,
                    ..Node::default()
                },
            );
        }
    }
    let mut next = 1;
    for j in 0..n[1] {
        for i in 0..n[0] {
            let mut e = element(
                next,
                ElementKind::Quad4,
                &[id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)],
            );
            e.pid = 1;
            m.elements.insert(next, e);
            next += 1;
        }
    }
    let shell = PropertyData::Shell {
        mid: 1,
        thickness: 0.1,
        mid_bend: Some(1),
        bend_ratio: 1.0,
        mid_shear: Some(1),
        shear_ratio: 0.833333,
        nsm: 0.0,
        z1: None,
        z2: None,
        mid_coupling: None,
    };
    m.properties.insert(1, property(1, shell));
    m.materials.insert(1, isotropic(1, 1.0));
    m
}

/// A valid model using every variant of every enum in the model.
pub(crate) fn every_variant_model() -> Model {
    use ElementKind as K;
    let mut m = Model {
        title: "all \"variants\" é".into(),
        units: "N, mm, t, s".into(),
        ..Model::default()
    };
    m.coord_systems.insert(
        1,
        sys(
            1,
            CoordKind::Rectangular,
            0,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
        ),
    );
    m.coord_systems.insert(
        2,
        sys(
            2,
            CoordKind::Cylindrical,
            1,
            [-10.0, 0.0, 0.0],
            [-10.0, 0.0, 1.0],
            [-9.0, 0.0, 0.0],
        ),
    );
    m.coord_systems.insert(
        3,
        sys(
            3,
            CoordKind::Spherical,
            2,
            [1.0, 30.0, 0.0],
            [1.0, 30.0, 1.0],
            [2.0, 30.0, 0.0],
        ),
    );

    let line = |orient| ElementExtra::Line {
        orient,
        offset_a: [0.0, 0.1, 0.0],
        offset_b: [0.0, 0.1, 0.0],
        pins_a: Dofs(0b01_0000),
        pins_b: Dofs::NONE,
    };
    let shell = |material_angle, corner_thickness| ElementExtra::Shell {
        material_angle,
        z_offset: 0.05,
        corner_thickness,
    };

    // Every element gets its own nodes, so nothing is coincident or degenerate.
    let mut next_node: Id = 1;
    let mut add = |m: &mut Model, kind: K, pid: Id, extra: ElementExtra| {
        let id = m.elements.len() as Id + 1;
        let shift = f64::from(id) * 3.0;
        let points: Vec<V3> = match kind {
            K::Rod | K::Bar | K::Beam | K::Spring | K::Bush | K::Rigid => {
                vec![[0.0; 3], [1.0, 0.0, 0.0]]
            }
            K::Mass => vec![[0.0; 3]],
            K::Tria3 => vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            K::Quad4 | K::Shear => {
                vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]
            }
            K::Tria6 => vec![
                [0.0; 3],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.5, 0.0, 0.0],
                [0.5, 0.5, 0.0],
                [0.0, 0.5, 0.0],
            ],
            K::Quad8 => vec![
                [0.0; 3],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.5, 0.0, 0.0],
                [1.0, 0.5, 0.0],
                [0.5, 1.0, 0.0],
                [0.0, 0.5, 0.0],
            ],
            K::Interp => vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            _ => unit_solid(kind).1.into_values().collect(),
        };
        let mut nodes = Vec::new();
        for p in points {
            let xyz = [p[0] + shift, p[1], p[2]];
            m.nodes.insert(
                next_node,
                Node {
                    id: next_node,
                    xyz,
                    ..Node::default()
                },
            );
            nodes.push(next_node);
            next_node += 1;
        }
        let extra = match extra {
            ElementExtra::Interp {
                ref_dofs,
                mut terms,
            } => {
                terms[0].nodes = nodes[1..3].to_vec();
                terms[1].nodes = nodes[3..].to_vec();
                ElementExtra::Interp { ref_dofs, terms }
            }
            other => other,
        };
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
        id
    };

    let spring = |k| ElementExtra::Spring {
        dof_a: 1,
        dof_b: 2,
        k,
        ge: 0.1,
        s: 0.2,
    };
    add(&mut m, K::Rod, 1, ElementExtra::None);
    let bar = add(&mut m, K::Bar, 2, line(Orient::Vector([0.0, 0.0, 1.0])));
    let beam = add(&mut m, K::Beam, 3, line(Orient::Vector([0.0, 1.0, 0.0])));
    add(&mut m, K::Spring, 8, spring(None));
    add(&mut m, K::Spring, 0, spring(Some(100.0)));
    add(&mut m, K::Bush, 9, line(Orient::Vector([0.0, 1.0, 0.0])));
    add(
        &mut m,
        K::Mass,
        0,
        ElementExtra::Mass {
            cs: 2,
            mass: 1.5,
            offset: [0.1, 0.0, 0.0],
            inertia: [1.0, 0.1, 2.0, 0.2, 0.3, 3.0],
        },
    );
    add(&mut m, K::Tria3, 4, shell(MaterialAngle::Theta(45.0), None));
    let quad = add(
        &mut m,
        K::Quad4,
        4,
        shell(MaterialAngle::Cs(1), Some([0.1, 0.2, 0.2, 0.1])),
    );
    add(&mut m, K::Tria6, 5, shell(MaterialAngle::Theta(0.0), None));
    add(&mut m, K::Quad8, 5, ElementExtra::None);
    add(&mut m, K::Shear, 7, ElementExtra::None);
    add(&mut m, K::Tetra4, 6, ElementExtra::None);
    add(&mut m, K::Tetra10, 6, ElementExtra::None);
    add(&mut m, K::Penta6, 6, ElementExtra::None);
    add(&mut m, K::Penta15, 6, ElementExtra::None);
    let hexa = add(&mut m, K::Hexa8, 6, ElementExtra::None);
    add(&mut m, K::Hexa20, 6, ElementExtra::None);
    add(
        &mut m,
        K::Rigid,
        0,
        ElementExtra::Rigid {
            dependent_dofs: Dofs::ALL,
            alpha: 1e-5,
        },
    );
    let term = |weight| InterpTerm {
        weight,
        dofs: Dofs::TRANSLATIONS,
        nodes: Vec::new(),
    };
    add(
        &mut m,
        K::Interp,
        0,
        ElementExtra::Interp {
            ref_dofs: Dofs::ALL,
            terms: vec![term(1.0), term(2.0)],
        },
    );

    // An orientation node of its own, so that node references of that sort are covered.
    let third = m.nodes.len() as Id + 1;
    let xyz = [f64::from(beam) * 3.0, 2.0, 0.0];
    m.nodes.insert(
        third,
        Node {
            id: third,
            cs: 0,
            xyz,
            out_cs: 2,
            permanent_spc: Dofs(0b11_1000),
        },
    );
    if let Some(ElementExtra::Line { orient, .. }) = m.elements.get_mut(&beam).map(|e| &mut e.extra)
    {
        *orient = Orient::Node(third);
    }

    let section = BarSection {
        area: 2.0,
        i1: 0.3,
        i2: 0.4,
        i12: 0.01,
        j: 0.5,
        nsm: 0.1,
        stress_points: [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]],
    };
    let shape = SectionShape {
        kind: "BOX".into(),
        dims: vec![1.0, 2.0, 0.1, 0.1],
    };
    let ply = |angle| Ply {
        mid: 2,
        thickness: 0.125,
        angle,
        output: angle == 0.0,
    };
    let properties = [
        PropertyData::Rod {
            mid: 1,
            area: 1.0,
            j: 0.2,
            c: 0.3,
            nsm: 0.01,
        },
        PropertyData::Bar {
            mid: 1,
            section: section.clone(),
            k1: Some(0.8),
            k2: None,
            shape: Some(shape.clone()),
        },
        PropertyData::Beam {
            mid: 1,
            a: section.clone(),
            b: Some(section),
            k1: None,
            k2: Some(0.5),
            shape: Some(shape),
        },
        PropertyData::Shell {
            mid: 1,
            thickness: 0.1,
            mid_bend: Some(3),
            bend_ratio: 1.0,
            mid_shear: Some(1),
            shear_ratio: 0.833333,
            nsm: 0.2,
            z1: Some(-0.05),
            z2: Some(0.05),
            mid_coupling: Some(4),
        },
        PropertyData::Laminate {
            plies: vec![ply(0.0), ply(90.0)],
            z0: Some(-0.125),
            nsm: 0.0,
            allowable_shear: 50.0,
            failure_theory: "HILL".into(),
            tref: 21.0,
            ge: 0.02,
            layup: "SYM".into(),
        },
        PropertyData::Solid {
            mid: 4,
            material_cs: Some(1),
        },
        PropertyData::Shear {
            mid: 1,
            thickness: 0.2,
            nsm: 0.0,
        },
        PropertyData::Spring {
            k: 1000.0,
            ge: 0.0,
            s: 1.0,
        },
        PropertyData::Bush {
            k: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            b: [0.1; 6],
            ge: 0.03,
        },
    ];
    for (id, data) in (1..).zip(properties) {
        m.properties.insert(
            id,
            Property {
                id,
                title: format!("p{id}"),
                data,
            },
        );
    }

    let mut steel = isotropic(1, 7.85e-9);
    steel.thermal = Some(Thermal {
        conductivity: 50.0,
        specific_heat: 4.6e8,
    });
    m.materials.insert(1, steel);
    let other = [
        MaterialData::Orthotropic2d {
            e1: 140e3,
            e2: 10e3,
            nu12: 0.3,
            g12: 5e3,
            g1z: 4e3,
            g2z: 3e3,
            rho: 1.6e-9,
            alpha: [1e-6, 3e-5],
            tref: 0.0,
            allowables: [1.0, 2.0, 3.0, 4.0, 5.0],
            ge: 0.0,
        },
        MaterialData::Anisotropic2d {
            g: [1.0, 0.2, 0.0, 1.0, 0.0, 0.4],
            rho: 1.0,
            alpha: [0.0; 3],
            tref: 0.0,
            ge: 0.0,
            allowables: [0.0; 3],
        },
        MaterialData::Orthotropic3d {
            e: [1.0, 2.0, 3.0],
            nu: [0.1, 0.2, 0.3],
            g: [4.0, 5.0, 6.0],
            rho: 2.0,
            alpha: [0.0; 3],
            tref: 0.0,
            ge: 0.0,
        },
    ];
    for (id, data) in (2..).zip(other) {
        m.materials.insert(
            id,
            Material {
                id,
                title: format!("m{id}"),
                data,
                plastic: Vec::new(),
                thermal: None,
            },
        );
    }

    let first = |e: Id| m.elements[&e].nodes[0];
    let (n1, n2, hexa_nodes) = (first(1), first(bar), m.elements[&hexa].nodes.clone());
    let loads = vec![
        Load::Force {
            node: n1,
            cs: 2,
            vector: [1.0, 2.0, 3.0],
        },
        Load::Moment {
            node: n2,
            cs: 0,
            vector: [0.1, 0.2, 0.3],
        },
        Load::Pressure {
            element: quad,
            pressure: 2.5,
            face: None,
            direction: Some((1, [0.0, 0.0, 1.0])),
        },
        Load::Pressure {
            element: hexa,
            pressure: -1.0,
            face: Some((hexa_nodes[0], hexa_nodes[2])),
            direction: None,
        },
        Load::Gravity {
            cs: 1,
            accel: [0.0, 0.0, -9810.0],
        },
        Load::NodalTemperature {
            node: n1,
            temperature: 100.0,
        },
        Load::DefaultTemperature { temperature: 20.0 },
        Load::EnforcedDisplacement {
            node: n2,
            dofs: Dofs::TRANSLATIONS,
            value: 0.001,
        },
        Load::RotationalVelocity {
            node: n1,
            cs: 0,
            omega: 10.0,
            axis: [0.0, 0.0, 1.0],
        },
    ];
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "loads".into(),
            loads,
        },
    );
    m.load_combinations.insert(
        2,
        LoadCombination {
            id: 2,
            title: "comb".into(),
            scale: 1.5,
            terms: vec![(2.0, 1)],
        },
    );
    let constraints = ConstraintSet {
        id: 1,
        title: "fix".into(),
        spcs: vec![Spc {
            node: n1,
            dofs: Dofs::ALL,
            value: 0.0,
        }],
        equations: vec![Equation {
            terms: vec![(n1, 1, 1.0), (n2, 1, -1.0)],
        }],
    };
    m.constraint_sets.insert(1, constraints);
    m.groups.insert(
        1,
        Group {
            id: 1,
            title: "g".into(),
            nodes: [n1, n2].into(),
            elements: [1, quad].into(),
        },
    );

    let kinds = [
        AnalysisKind::Static,
        AnalysisKind::Modes {
            count: 10,
            f_min: Some(0.0),
            f_max: None,
            method: "LANCZOS".into(),
        },
        AnalysisKind::Buckling { count: 3 },
        AnalysisKind::NonlinearStatic {
            large_displacement: true,
            initial_increment: 0.1,
            max_increments: 100,
        },
        AnalysisKind::SteadyHeat,
        AnalysisKind::FrequencyResponse {
            f_start: 1.0,
            f_end: 100.0,
            steps: 50,
            damping: 0.02,
        },
        AnalysisKind::Transient {
            time_step: 1e-3,
            steps: 500,
            damping: 0.01,
        },
    ];
    for (id, kind) in (1..).zip(kinds) {
        let subcase = Subcase {
            id: 1,
            title: "s".into(),
            load_set: Some(2),
            constraint_set: Some(1),
            mpc_set: Some(1),
            temperature_set: Some(1),
        };
        m.analyses.insert(
            id,
            Analysis {
                id,
                title: format!("a{id}"),
                solver: "mystran".into(),
                kind,
                subcases: vec![subcase],
                outputs: OutputRequests {
                    strain: true,
                    ..OutputRequests::default()
                },
                params: [("AUTOSPC".to_string(), "YES".to_string())].into(),
                extra_lines: vec!["$ kept  verbatim\t".into()],
                solution: Default::default(),
                settings: Default::default(),
            },
        );
    }
    m.passthrough = vec![
        Passthrough {
            dialect: Dialect::Nastran,
            text: "PARAM,X,1\r\n".into(),
        },
        Passthrough {
            dialect: Dialect::CalculiX,
            text: "*AMPLITUDE".into(),
        },
    ];
    m
}

pub(crate) fn every_variant_results() -> Results {
    let kinds = [
        ResultKind::Static,
        ResultKind::Mode {
            index: 1,
            frequency_hz: 12.5,
            eigenvalue: 6168.5,
        },
        ResultKind::Buckling {
            index: 1,
            factor: 2.5,
        },
        ResultKind::Step { time: 0.1 },
    ];
    let vector = |location| OutputVector {
        name: names::T1.into(),
        quantity: Quantity::Displacement,
        location,
        ids: vec![1, 2],
        values: vec![0.1, -1.0 / 3.0],
    };
    let sets = kinds
        .into_iter()
        .map(|kind| ResultSet {
            title: "r".into(),
            subcase: 1,
            kind,
            vectors: vec![vector(Location::Node), vector(Location::Element)],
            provenance: None,
            grid_forces: Vec::new(),
        })
        .collect();
    Results { sets }
}

/// A directory under the system temporary directory, removed on drop.
pub(crate) struct TempDir(pub PathBuf);

impl TempDir {
    pub(crate) fn new(name: &str) -> TempDir {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sf-model-test-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    pub(crate) fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
