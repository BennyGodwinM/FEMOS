use crate::between::{self, BetweenOptions};
use crate::copy::{self, CopyOptions, Selection};
use crate::quality::{self, element_quality, Metric, Thresholds};
use crate::refine::{self, Diagonal};
use crate::sweep::{self, Path, Source, SweepOptions};
use crate::transform::Transform;
use crate::vec::*;
use crate::{check, create, delete, merge, modify, IdRule, IdRules, MeshError};
use sf_model::validate::{validate, Severity};
use sf_model::*;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

fn close3(a: V3, b: V3) {
    assert!(dist(a, b) < 1e-6, "{a:?} is not {b:?}");
}

fn add_node(m: &mut Model, id: Id, xyz: V3) {
    m.nodes.insert(
        id,
        Node {
            id,
            xyz,
            ..Node::default()
        },
    );
}

fn rules() -> IdRules {
    IdRules::default()
}

/// Material 1, shell property 1, solid property 2, bar property 3.
fn base() -> Model {
    let mut m = Model::default();
    let iso = MaterialData::Isotropic {
        e: Some(210000.0),
        g: None,
        nu: Some(0.3),
        rho: 7.85e-9,
        alpha: 0.0,
        tref: 0.0,
        ge: 0.0,
        allowables: [0.0; 3],
    };
    for id in [1, 2] {
        m.materials.insert(
            id,
            Material {
                id,
                title: format!("m{id}"),
                data: iso.clone(),
                plastic: Vec::new(),
                thermal: None,
            },
        );
    }
    let shell = PropertyData::Shell {
        mid: 1,
        thickness: 2.0,
        mid_bend: Some(1),
        bend_ratio: 1.0,
        mid_shear: Some(1),
        shear_ratio: 0.833333,
        nsm: 0.0,
        z1: None,
        z2: None,
        mid_coupling: None,
    };
    let section = BarSection {
        area: 1.0,
        i1: 1.0,
        i2: 1.0,
        j: 1.0,
        ..BarSection::default()
    };
    for (id, data) in [
        (1, shell),
        (
            2,
            PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        ),
        (
            3,
            PropertyData::Bar {
                mid: 1,
                section,
                k1: None,
                k2: None,
                shape: None,
            },
        ),
    ] {
        m.properties.insert(
            id,
            Property {
                id,
                title: format!("p{id}"),
                data,
            },
        );
    }
    m
}

/// A flat `nx` x `ny` quad mesh of unit cells from the origin.
fn plate(nx: u32, ny: u32) -> Model {
    let mut m = base();
    for (id, x, y) in [
        (1, 0.0, 0.0),
        (2, f64::from(nx), 0.0),
        (3, f64::from(nx), f64::from(ny)),
        (4, 0.0, f64::from(ny)),
    ] {
        add_node(&mut m, id, [x, y, 0.0]);
    }
    let opts = BetweenOptions {
        pid: 1,
        ..BetweenOptions::default()
    };
    between::mapped_surface(&mut m, [1, 2, 3, 4], nx, ny, [1.0, 1.0], &opts).unwrap();
    m
}

fn pos(m: &Model, id: Id) -> V3 {
    m.node_positions()[&id]
}

fn element_points(m: &Model, id: Id) -> Vec<V3> {
    let p = m.node_positions();
    m.elements[&id].nodes.iter().map(|n| p[n]).collect()
}

fn jacobians_positive(m: &Model) {
    let report = quality::check(m, None, &Thresholds::default()).unwrap();
    for (id, q) in &report.values {
        assert!(q.jacobian.unwrap() > 0.0, "element {id}: {q:?}");
    }
}

fn no_errors(m: &Model) {
    let errors: Vec<_> = validate(m)
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

fn normal(m: &Model, id: Id) -> V3 {
    let p = element_points(m, id);
    unit(area_vector(&p[..m.elements[&id].kind.corner_count()])).unwrap()
}

// ---------------------------------------------------------------- create

#[test]
fn stations_are_uniform_or_biased() {
    assert_eq!(
        crate::stations(4, 1.0).unwrap(),
        [0.0, 0.25, 0.5, 0.75, 1.0]
    );
    // Lengths 1, 2: the last is twice the first.
    let s = crate::stations(2, 2.0).unwrap();
    close(s[1], 1.0 / 3.0);
    for (n, b) in [(0, 1.0), (2, 0.0), (2, f64::NAN), (2, -1.0)] {
        assert!(crate::stations(n, b).is_err());
    }
}

#[test]
fn nodes_in_any_system_and_on_lines() {
    let mut m = base();
    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: String::new(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [1.0, 0.0, 0.0],
            z_point: [1.0, 0.0, 1.0],
            xz_point: [2.0, 0.0, 0.0],
        },
    );
    create::node(&mut m, 1, [2.0, 90.0, 3.0], 0, &rules()).unwrap();
    close3(pos(&m, 1), [1.0, 2.0, 3.0]);
    let r =
        create::nodes_on_line(&mut m, 0, [0.0; 3], [4.0, 0.0, 0.0], 5, 1.0, 0, &rules()).unwrap();
    assert_eq!(r.created_nodes, [2, 3, 4, 5, 6]);
    close3(pos(&m, 4), [2.0, 0.0, 0.0]);
    let r = create::nodes_between(
        &mut m,
        2,
        6,
        4,
        1.0,
        &IdRules {
            node: IdRule { start: 100 },
            ..rules()
        },
    )
    .unwrap();
    assert_eq!(r.created_nodes, [100, 101, 102]);
    close3(pos(&m, 101), [2.0, 0.0, 0.0]);
    assert!(create::nodes_between(&mut m, 2, 2, 4, 1.0, &rules()).is_err());
    assert!(create::nodes_on_line(&mut m, 0, [1.0; 3], [1.0; 3], 3, 1.0, 0, &rules()).is_err());
    assert!(create::node(&mut m, 9, [0.0; 3], 0, &rules()).is_err());
    assert!(create::node(&mut m, 0, [f64::INFINITY, 0.0, 0.0], 0, &rules()).is_err());
}

#[test]
fn id_exhaustion_is_reported() {
    let mut m = base();
    add_node(&mut m, Id::MAX, [0.0; 3]);
    let before = m.clone();
    assert!(matches!(
        create::node(&mut m, 0, [0.0; 3], 0, &rules()),
        Err(MeshError::Ids(_))
    ));
    let r = create::nodes_on_line(&mut m, 0, [0.0; 3], [1.0, 0.0, 0.0], 3, 1.0, 0, &rules());
    assert!(matches!(r, Err(MeshError::Ids(_))));
    assert_eq!(m, before);
    // A start id finds the first free ids above it instead.
    create::node(
        &mut m,
        0,
        [1.0; 3],
        0,
        &IdRules {
            node: IdRule { start: 7 },
            ..rules()
        },
    )
    .unwrap();
    assert!(m.nodes.contains_key(&7));
}

#[test]
fn elements_of_every_kind_by_picking_nodes() {
    use ElementKind as K;
    let mut m = base();
    let cube: [V3; 8] = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [1., 1., 1.],
        [0., 1., 1.],
    ];
    for (i, p) in cube.iter().enumerate() {
        add_node(&mut m, i as u32 + 1, *p);
    }
    // Midside nodes of the hexahedron, in order.
    let mut next = 9;
    for &[a, b] in crate::topo::mid_edges(K::Hexa20) {
        add_node(&mut m, next, mid(cube[a], cube[b]));
        next += 1;
    }
    let mut mids = |kind: K, corners: &[Id], m: &mut Model| -> Vec<Id> {
        let mut nodes = corners.to_vec();
        for &[a, b] in crate::topo::mid_edges(kind) {
            let p = mid(pos(m, corners[a]), pos(m, corners[b]));
            let found = m
                .node_positions()
                .into_iter()
                .find(|(_, q)| dist(*q, p) < 1e-9)
                .map(|x| x.0);
            let id = found.unwrap_or_else(|| {
                add_node(m, next, p);
                next += 1;
                next - 1
            });
            nodes.push(id);
        }
        nodes
    };
    let tri = [1, 2, 4];
    let quad = [1, 2, 3, 4];
    let tet = [1, 2, 4, 5];
    let penta = [1, 2, 4, 5, 6, 8];
    let hexa = [1, 2, 3, 4, 5, 6, 7, 8];
    let cases: Vec<(K, Id, Vec<Id>)> = vec![
        (K::Rod, 0, vec![1, 2]),
        (K::Bar, 3, vec![1, 2]),
        (K::Beam, 3, vec![2, 3]),
        (K::Spring, 0, vec![1]),
        (K::Bush, 0, vec![1, 2]),
        (K::Mass, 0, vec![1]),
        (K::Tria3, 1, tri.to_vec()),
        (K::Quad4, 1, quad.to_vec()),
        (K::Tria6, 1, mids(K::Tria6, &tri, &mut m)),
        (K::Quad8, 1, mids(K::Quad8, &quad, &mut m)),
        (K::Shear, 0, quad.to_vec()),
        (K::Tetra4, 2, tet.to_vec()),
        (K::Tetra10, 2, mids(K::Tetra10, &tet, &mut m)),
        (K::Penta6, 2, penta.to_vec()),
        (K::Penta15, 2, mids(K::Penta15, &penta, &mut m)),
        (K::Hexa8, 2, hexa.to_vec()),
        (K::Hexa20, 2, mids(K::Hexa20, &hexa, &mut m)),
        (K::Rigid, 0, vec![1, 2, 3]),
        (K::Interp, 0, vec![1, 2, 3]),
    ];
    for (kind, pid, nodes) in cases {
        let new = create::NewElement {
            kind,
            pid,
            nodes,
            ..Default::default()
        };
        create::element(&mut m, &new, &rules()).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
    }
    assert_eq!(m.elements.len(), 19);
    // Straight-edged quadratic elements on the unit cube are undistorted.
    for e in m.elements.values() {
        if matches!(
            e.kind.shape(),
            sf_model::topology::Shape::Solid | sf_model::topology::Shape::Surface
        ) {
            let q = element_quality(e.kind, &element_points(&m, e.id)).unwrap();
            close(q.jacobian.unwrap(), 1.0);
        }
    }
    let bad = |m: &mut Model, kind, pid, nodes: Vec<Id>| {
        let before = m.clone();
        let r = create::element(
            m,
            &create::NewElement {
                kind,
                pid,
                nodes,
                ..Default::default()
            },
            &rules(),
        );
        assert!(r.is_err() && *m == before, "{kind:?}");
    };
    bad(&mut m, K::Quad4, 1, vec![1, 2, 3]);
    bad(&mut m, K::Quad4, 1, vec![1, 3, 2, 4]); // bow tie
    bad(&mut m, K::Tria3, 1, vec![1, 2, 2]);
    bad(&mut m, K::Tetra4, 2, vec![1, 4, 2, 5]); // inside out
    bad(&mut m, K::Tetra4, 2, vec![1, 2, 3, 4]); // flat
    bad(&mut m, K::Quad4, 2, vec![1, 2, 3, 4]); // wrong property
    bad(&mut m, K::Bar, 3, vec![1, 5]); // orientation along the bar
    bad(&mut m, K::Rod, 0, vec![1, 999]);
}

// ---------------------------------------------------------------- between

#[test]
fn mapped_surface_counts_coordinates_and_normals() {
    let m = plate(4, 2);
    assert_eq!((m.nodes.len(), m.elements.len()), (15, 8));
    jacobians_positive(&m);
    no_errors(&m);
    for &id in m.elements.keys() {
        close3(normal(&m, id), [0.0, 0.0, 1.0]);
    }
    assert!(m
        .node_positions()
        .values()
        .any(|p| dist(*p, [3.0, 1.0, 0.0]) < 1e-9));
    assert_eq!(check::free_edges(&m).len(), 12);
}

#[test]
fn biased_triangle_mesh_and_curved_surface() {
    let mut m = base();
    for (id, p) in [
        (1, [0., 0., 0.]),
        (2, [3., 0., 0.]),
        (3, [3., 1., 0.]),
        (4, [0., 1., 0.]),
    ] {
        add_node(&mut m, id, p);
    }
    let opts = BetweenOptions {
        pid: 1,
        triangles: true,
        ..Default::default()
    };
    between::mapped_surface(&mut m, [1, 2, 3, 4], 2, 1, [2.0, 1.0], &opts).unwrap();
    assert_eq!(m.elements.len(), 4);
    assert!(m
        .node_positions()
        .values()
        .any(|p| dist(*p, [1.0, 0.0, 0.0]) < 1e-9));
    jacobians_positive(&m);

    let mut m = base();
    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: String::new(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [0.0; 3],
            z_point: [0., 0., 1.],
            xz_point: [1., 0., 0.],
        },
    );
    for (id, p) in [
        (1, [1., 0., 0.]),
        (2, [0., 1., 0.]),
        (3, [0., 1., 1.]),
        (4, [1., 0., 1.]),
    ] {
        add_node(&mut m, id, p);
    }
    let opts = BetweenOptions {
        cs: 1,
        ..Default::default()
    };
    let r = between::mapped_surface(&mut m, [1, 2, 3, 4], 2, 1, [1.0, 1.0], &opts).unwrap();
    assert!(r.warnings[0].contains("no property"));
    let half = 0.5f64.sqrt();
    assert!(
        m.node_positions()
            .values()
            .any(|p| dist(*p, [half, half, 0.0]) < 1e-9),
        "on the arc"
    );
}

#[test]
fn ruled_and_block_meshes() {
    let mut m = base();
    for i in 0..3 {
        add_node(&mut m, i + 1, [f64::from(i), 0.0, 0.0]);
        add_node(&mut m, i + 11, [f64::from(i), 2.0, 0.0]);
    }
    let opts = BetweenOptions {
        pid: 1,
        ..Default::default()
    };
    let r = between::ruled(&mut m, &[1, 2, 3], &[11, 12, 13], 2, 1.0, &opts).unwrap();
    assert_eq!((r.created_nodes.len(), r.created_elements.len()), (3, 4));
    jacobians_positive(&m);
    assert!(between::ruled(&mut m, &[1, 2], &[11, 12, 13], 2, 1.0, &opts).is_err());

    // A block from corners given either way round has positive volume.
    for flip in [false, true] {
        let mut m = base();
        let mut corners = [0; 8];
        for i in 0..8u32 {
            let (x, y) = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)][i as usize % 4];
            let z = if (i >= 4) != flip { 3.0 } else { 0.0 };
            add_node(&mut m, i + 1, [x * 2.0, y * 4.0, z]);
            corners[i as usize] = i + 1;
        }
        let opts = BetweenOptions {
            pid: 2,
            ..Default::default()
        };
        between::mapped_block(&mut m, corners, [2, 4, 3], [1.0; 3], &opts).unwrap();
        assert_eq!((m.nodes.len(), m.elements.len()), (3 * 5 * 4, 24));
        jacobians_positive(&m);
        no_errors(&m);
        let mass = check::mass_summary(&m).mass;
        close(mass, 2.0 * 4.0 * 3.0 * 7.85e-9);
    }
    // Collinear corners make no mesh and change nothing.
    let mut m = base();
    for (i, x) in [0.0, 1.0, 2.0, 3.0].into_iter().enumerate() {
        add_node(&mut m, i as u32 + 1, [x, 0.0, 0.0]);
    }
    let before = m.clone();
    assert!(between::mapped_surface(
        &mut m,
        [1, 2, 3, 4],
        2,
        2,
        [1.0, 1.0],
        &BetweenOptions::default()
    )
    .is_err());
    assert_eq!(m, before);
    let huge = between::mapped_surface(
        &mut m,
        [1, 2, 3, 4],
        u32::MAX - 1,
        u32::MAX - 1,
        [1.0, 1.0],
        &BetweenOptions::default(),
    );
    assert!(matches!(huge, Err(MeshError::TooLarge { .. })));
}

// ---------------------------------------------------------------- copy, move

fn loaded_plate() -> Model {
    let mut m = plate(1, 1);
    let e = *m.elements.keys().next().unwrap();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: vec![
                Load::Force {
                    node: 2,
                    cs: 0,
                    vector: [1.0, 2.0, 3.0],
                },
                Load::Moment {
                    node: 2,
                    cs: 0,
                    vector: [1.0, 0.0, 0.0],
                },
                Load::Pressure {
                    element: e,
                    pressure: 5.0,
                    face: None,
                    direction: None,
                },
            ],
        },
    );
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: String::new(),
            spcs: vec![Spc {
                node: 1,
                dofs: Dofs::ALL,
                value: 0.0,
            }],
            equations: vec![],
        },
    );
    m.groups.insert(
        1,
        Group {
            id: 1,
            title: "g".into(),
            nodes: [1].into(),
            elements: [e].into(),
        },
    );
    m
}

fn all(m: &Model) -> Selection {
    Selection {
        nodes: vec![],
        elements: m.elements.keys().copied().collect(),
    }
}

#[test]
fn translated_copies_bring_loads_constraints_and_groups() {
    let mut m = loaded_plate();
    let sel = all(&m);
    let t = Transform::Translate {
        cs: 0,
        vector: [2.0, 0.0, 0.0],
    };
    let opts = CopyOptions {
        repetitions: 2,
        add_to_groups: true,
        duplicate_properties: true,
        ..Default::default()
    };
    let r = copy::copy(&mut m, &sel, &t, &opts).unwrap();
    assert_eq!(
        (
            r.created_nodes.len(),
            r.created_elements.len(),
            r.created_properties.len()
        ),
        (8, 2, 2)
    );
    close3(pos(&m, r.created_nodes[1]), [3.0, 0.0, 0.0]);
    close3(pos(&m, r.created_nodes[5]), [5.0, 0.0, 0.0]);
    assert_eq!(m.load_sets[&1].loads.len(), 9);
    assert_eq!(m.constraint_sets[&1].spcs.len(), 3);
    assert_eq!(
        (m.groups[&1].nodes.len(), m.groups[&1].elements.len()),
        (3, 3)
    );
    jacobians_positive(&m);
    no_errors(&m);
}

#[test]
fn rotation_turns_loads_and_reflection_keeps_normals() {
    let mut m = loaded_plate();
    let sel = all(&m);
    let t = Transform::Rotate {
        cs: 0,
        origin: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        angle: 90.0,
    };
    let r = copy::copy(&mut m, &sel, &t, &CopyOptions::default()).unwrap();
    close3(pos(&m, r.created_nodes[1]), [0.0, 1.0, 0.0]);
    let Load::Force { vector, .. } = m.load_sets[&1].loads[3] else {
        panic!()
    };
    close3(vector, [-2.0, 1.0, 3.0]);

    let mut m = loaded_plate();
    let t = Transform::Reflect {
        cs: 0,
        origin: [0.0; 3],
        normal: [1.0, 0.0, 0.0],
    };
    let sel = all(&m);
    let r = copy::copy(&mut m, &sel, &t, &CopyOptions::default()).unwrap();
    let e = r.created_elements[0];
    close3(normal(&m, e), [0.0, 0.0, 1.0]);
    jacobians_positive(&m);
    let loads = &m.load_sets[&1].loads;
    let Load::Force { vector, .. } = loads[3] else {
        panic!()
    };
    close3(vector, [-1.0, 2.0, 3.0]);
    // A moment is a pseudovector: its component along the normal survives.
    let Load::Moment { vector, .. } = loads[4] else {
        panic!()
    };
    close3(vector, [1.0, 0.0, 0.0]);
    // The fibre direction (+x) is mirrored to -x.
    let t0 = crate::topo::theta_of(&m.elements[&e]).unwrap();
    let dir = crate::topo::material_direction(&element_points(&m, e), t0).unwrap();
    close3(dir, [-1.0, 0.0, 0.0]);
}

#[test]
fn reflected_solids_and_moves() {
    let mut m = base();
    for (id, p) in [
        (1, [1., 0., 0.]),
        (2, [2., 0., 0.]),
        (3, [1., 1., 0.]),
        (4, [1., 0., 1.]),
    ] {
        add_node(&mut m, id, p);
    }
    create::element(
        &mut m,
        &create::NewElement {
            kind: ElementKind::Tetra4,
            pid: 2,
            nodes: vec![1, 2, 3, 4],
            ..Default::default()
        },
        &rules(),
    )
    .unwrap();
    refine::to_quadratic(&mut m, None, &rules()).unwrap();
    let t = Transform::Reflect {
        cs: 0,
        origin: [0.0; 3],
        normal: [1.0, 0.0, 0.0],
    };
    let sel = all(&m);
    let r = copy::copy(&mut m, &sel, &t, &CopyOptions::default()).unwrap();
    let q = element_quality(
        ElementKind::Tetra10,
        &element_points(&m, r.created_elements[0]),
    )
    .unwrap();
    close(q.jacobian.unwrap(), 1.0);

    let before = m.clone();
    let t = Transform::Scale {
        cs: 0,
        origin: [0.0; 3],
        factors: [2.0, 2.0, 2.0],
    };
    let sel = all(&m);
    let r = copy::move_selection(&mut m, &sel, &t, true).unwrap();
    assert_eq!(r.changed_nodes.len(), 20);
    close3(pos(&m, 2), [4.0, 0.0, 0.0]);
    let back = Transform::Scale {
        cs: 0,
        origin: [0.0; 3],
        factors: [0.5, 0.5, 0.5],
    };
    copy::move_selection(&mut m, &sel, &back, true).unwrap();
    for (a, b) in m.nodes.values().zip(before.nodes.values()) {
        close3(a.xyz, b.xyz);
    }
    for bad in [
        Transform::Scale {
            cs: 0,
            origin: [0.0; 3],
            factors: [0.0, 1.0, 1.0],
        },
        Transform::Rotate {
            cs: 0,
            origin: [0.0; 3],
            axis: [0.0; 3],
            angle: 1.0,
        },
        Transform::Reflect {
            cs: 0,
            origin: [0.0; 3],
            normal: [0.0; 3],
        },
        Transform::Translate {
            cs: 0,
            vector: [f64::NAN, 0.0, 0.0],
        },
        Transform::Translate {
            cs: 42,
            vector: [1.0, 0.0, 0.0],
        },
    ] {
        assert!(
            copy::move_selection(&mut m, &sel, &bad, true).is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn a_cylindrical_translation_is_an_angular_copy() {
    let mut m = base();
    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: String::new(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [0.0; 3],
            z_point: [0., 0., 1.],
            xz_point: [1., 0., 0.],
        },
    );
    add_node(&mut m, 1, [2.0, 0.0, 0.0]);
    let t = Transform::Translate {
        cs: 1,
        vector: [0.0, 90.0, 1.0],
    };
    let r = copy::copy(
        &mut m,
        &Selection {
            nodes: vec![1],
            elements: vec![],
        },
        &t,
        &CopyOptions::default(),
    )
    .unwrap();
    close3(pos(&m, r.created_nodes[0]), [0.0, 2.0, 1.0]);
}

// ---------------------------------------------------------------- sweep

#[test]
fn extrude_nodes_lines_and_shells() {
    let mut m = base();
    add_node(&mut m, 1, [0.0; 3]);
    let path = Path::Vector {
        cs: 0,
        vector: [4.0, 0.0, 0.0],
    };
    let opts = SweepOptions {
        divisions: 4,
        pid: 3,
        ..Default::default()
    };
    let r = sweep::sweep(&mut m, &Source::Nodes(vec![1]), &path, &opts).unwrap();
    assert_eq!((r.created_nodes.len(), r.created_elements.len()), (4, 4));
    // Bars to quads.
    let path = Path::Vector {
        cs: 0,
        vector: [0.0, 2.0, 0.0],
    };
    let opts = SweepOptions {
        divisions: 2,
        pid: 1,
        delete_source: true,
        ..Default::default()
    };
    let r = sweep::sweep(
        &mut m,
        &Source::Elements(r.created_elements.clone()),
        &path,
        &opts,
    )
    .unwrap();
    assert_eq!((r.created_elements.len(), r.deleted_elements.len()), (8, 4));
    assert_eq!((m.nodes.len(), m.elements.len()), (15, 8));
    jacobians_positive(&m);
    close3(normal(&m, r.created_elements[0]), [0.0, 0.0, 1.0]);
    // Quads to hexahedra, both ways along the normal.
    for z in [3.0, -3.0] {
        let mut m = plate(2, 2);
        let path = Path::Vector {
            cs: 0,
            vector: [0.0, 0.0, z],
        };
        let opts = SweepOptions {
            divisions: 3,
            pid: 2,
            bias: 2.0,
            ..Default::default()
        };
        let ids: Vec<Id> = m.elements.keys().copied().collect();
        let r = sweep::sweep(&mut m, &Source::Elements(ids), &path, &opts).unwrap();
        assert_eq!(r.created_elements.len(), 12);
        assert!(r
            .created_elements
            .iter()
            .all(|i| m.elements[i].kind == ElementKind::Hexa8 && m.elements[i].pid == 2));
        jacobians_positive(&m);
        no_errors(&m);
    }
    // Triangles to wedges.
    let mut m = plate(1, 1);
    refine::split_quads(&mut m, None, Diagonal::Shortest, &rules()).unwrap();
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    let path = Path::Vector {
        cs: 0,
        vector: [0.0, 0.0, 1.0],
    };
    let r = sweep::sweep(
        &mut m,
        &Source::Elements(ids),
        &path,
        &SweepOptions {
            pid: 2,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(r
        .created_elements
        .iter()
        .all(|i| m.elements[i].kind == ElementKind::Penta6));
    jacobians_positive(&m);
}

#[test]
fn degenerate_sweeps_are_refused() {
    let mut m = plate(1, 1);
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    let before = m.clone();
    let source = Source::Elements(ids);
    let in_plane = Path::Vector {
        cs: 0,
        vector: [1.0, 0.0, 0.0],
    };
    assert!(sweep::sweep(&mut m, &source, &in_plane, &SweepOptions::default()).is_err());
    let zero = Path::Vector {
        cs: 0,
        vector: [0.0; 3],
    };
    assert!(sweep::sweep(&mut m, &source, &zero, &SweepOptions::default()).is_err());
    let too_far = Path::Revolve {
        cs: 0,
        origin: [0.0; 3],
        axis: [0.0, 1.0, 0.0],
        angle: 720.0,
    };
    assert!(sweep::sweep(&mut m, &source, &too_far, &SweepOptions::default()).is_err());
    // The axis runs through the middle of the plate: the solid would fold.
    let through = Path::Revolve {
        cs: 0,
        origin: [0.5, 0.0, 0.0],
        axis: [0.0, 1.0, 0.0],
        angle: 90.0,
    };
    assert!(sweep::sweep(&mut m, &source, &through, &SweepOptions::default()).is_err());
    assert_eq!(m, before);
}

#[test]
fn revolve_closes_and_welds_the_axis() {
    // A plate touching the y axis turned fully round it: wedges about the axis.
    let mut m = plate(2, 1);
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    let path = Path::Revolve {
        cs: 0,
        origin: [0.0; 3],
        axis: [0.0, 1.0, 0.0],
        angle: 360.0,
    };
    let opts = SweepOptions {
        divisions: 8,
        pid: 2,
        delete_source: true,
        ..Default::default()
    };
    let r = sweep::sweep(&mut m, &Source::Elements(ids), &path, &opts).unwrap();
    let wedges = r
        .created_elements
        .iter()
        .filter(|i| m.elements[i].kind == ElementKind::Penta6)
        .count();
    let bricks = r
        .created_elements
        .iter()
        .filter(|i| m.elements[i].kind == ElementKind::Hexa8)
        .count();
    assert_eq!((wedges, bricks), (8, 8));
    assert_eq!(m.nodes.len(), 2 + 8 * 4);
    jacobians_positive(&m);
    no_errors(&m);
    // Closed: only the outer cylinder and the two end discs are free.
    assert_eq!(check::free_faces(&m).len(), 8 + 16 + 16);
}

#[test]
fn extrude_along_a_curve() {
    let mut m = base();
    for (id, p) in [
        (1, [0., 0., 0.]),
        (2, [1., 0., 0.]),
        (10, [0., 0., 0.]),
        (11, [0., 0., 1.]),
        (12, [0., 1., 2.]),
    ] {
        add_node(&mut m, id, p);
    }
    create::element(
        &mut m,
        &create::NewElement {
            kind: ElementKind::Rod,
            nodes: vec![1, 2],
            ..Default::default()
        },
        &rules(),
    )
    .unwrap();
    let path = Path::Curve {
        nodes: vec![10, 11, 12],
        follow: false,
    };
    let r = sweep::sweep(
        &mut m,
        &Source::Elements(vec![1]),
        &path,
        &SweepOptions {
            pid: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.created_elements.len(), 2);
    close3(pos(&m, *r.created_nodes.last().unwrap()), [1.0, 1.0, 2.0]);
    jacobians_positive(&m);
}

// ---------------------------------------------------------------- merge

/// Two unit plates side by side with their own nodes along the shared edge.
fn two_plates() -> Model {
    let mut m = plate(1, 1);
    let sel = all(&m);
    let t = Transform::Translate {
        cs: 0,
        vector: [1.0, 0.0, 0.0],
    };
    copy::copy(&mut m, &sel, &t, &CopyOptions::default()).unwrap();
    m
}

#[test]
fn merge_previews_applies_and_is_idempotent() {
    let mut m = two_plates();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: vec![Load::Force {
                node: 5,
                cs: 0,
                vector: [1.0; 3],
            }],
        },
    );
    let opts = merge::MergeOptions::default();
    let plan = merge::plan(&m, &opts).unwrap();
    let pairs: Vec<(Id, Id)> = plan.pairs.iter().map(|p| (p.keep, p.remove)).collect();
    assert_eq!(pairs, [(2, 5), (3, 8)]);
    let r = merge::apply(&mut m, &plan).unwrap();
    assert_eq!((r.deleted_nodes.len(), m.nodes.len()), (2, 6));
    assert!(matches!(
        m.load_sets[&1].loads[0],
        Load::Force { node: 2, .. }
    ));
    no_errors(&m);
    jacobians_positive(&m);
    assert_eq!(check::free_edges(&m).len(), 6);
    assert!(merge::plan(&m, &opts).unwrap().pairs.is_empty());

    let mut m = two_plates();
    let plan = merge::plan(
        &m,
        &merge::MergeOptions {
            keep: merge::Keep::Highest,
            ..opts.clone()
        },
    )
    .unwrap();
    assert_eq!(
        plan.pairs.iter().map(|p| p.remove).collect::<Vec<_>>(),
        [2, 3]
    );
    merge::apply(&mut m, &plan).unwrap();
    assert!(m.nodes.contains_key(&5) && !m.nodes.contains_key(&2));
    for bad in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(merge::plan(
            &m,
            &merge::MergeOptions {
                tolerance: bad,
                ..opts.clone()
            }
        )
        .is_err());
    }
}

#[test]
fn merge_never_collapses_an_element_and_obeys_rules() {
    // A huge tolerance would reach every node of one element.
    let m = plate(1, 1);
    let plan = merge::plan(
        &m,
        &merge::MergeOptions {
            tolerance: 10.0,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(plan.pairs.is_empty() && plan.skipped_count > 0);

    let mut m = two_plates();
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: String::new(),
            spcs: vec![Spc {
                node: 2,
                dofs: Dofs::ALL,
                value: 0.0,
            }],
            equations: vec![],
        },
    );
    let keep_apart = merge::MergeOptions {
        constraints: merge::ConstraintRule::KeepApart,
        ..Default::default()
    };
    assert_eq!(merge::plan(&m, &keep_apart).unwrap().pairs.len(), 1);
    m.nodes.get_mut(&5).unwrap().out_cs = 1;
    assert_eq!(
        merge::plan(&m, &merge::MergeOptions::default())
            .unwrap()
            .pairs
            .len(),
        1
    );
    assert_eq!(check::coincident_nodes(&m, 1e-3).unwrap().len(), 2);
}

/// `cargo test -p sf-mesh --release -- --ignored --nocapture`
#[test]
#[ignore = "bench: a million nodes, run in release"]
fn merge_a_million_nodes() {
    let mut m = Model::default();
    // Two identical 500 x 1000 sheets of nodes, the first with elements.
    let (nx, ny) = (500u32, 1000u32);
    let mut id = 0;
    for sheet in 0..2 {
        for j in 0..ny {
            for i in 0..nx {
                id += 1;
                add_node(&mut m, id, [f64::from(i), f64::from(j), 0.0]);
                if sheet == 0 && i + 1 < nx && j + 1 < ny {
                    let nodes = vec![id, id + 1, id + nx + 1, id + nx];
                    m.elements.insert(
                        id,
                        Element {
                            id,
                            kind: ElementKind::Quad4,
                            pid: 0,
                            nodes,
                            extra: ElementExtra::None,
                        },
                    );
                }
            }
        }
    }
    let start = std::time::Instant::now();
    let plan = merge::plan(&m, &merge::MergeOptions::default()).unwrap();
    let planned = start.elapsed();
    merge::apply(&mut m, &plan).unwrap();
    let total = start.elapsed();
    println!("merge of {} nodes: plan {planned:?}, total {total:?}", id);
    assert_eq!(m.nodes.len(), (nx * ny) as usize);
    assert!(
        cfg!(debug_assertions) || total.as_secs_f64() < 60.0,
        "{total:?}"
    );
}

// ---------------------------------------------------------------- refine

#[test]
fn split_combine_refine() {
    let mut m = loaded_plate();
    let r = refine::split_quads(&mut m, None, Diagonal::First, &rules()).unwrap();
    assert_eq!((r.created_elements.len(), m.elements.len()), (1, 2));
    jacobians_positive(&m);
    assert_eq!(
        m.load_sets[&1]
            .loads
            .iter()
            .filter(|l| matches!(l, Load::Pressure { .. }))
            .count(),
        2
    );
    assert_eq!(m.groups[&1].elements.len(), 2);
    // The fibre direction is still +x on both.
    for e in m.elements.values() {
        let d = crate::topo::material_direction(
            &element_points(&m, e.id),
            crate::topo::theta_of(e).unwrap(),
        )
        .unwrap();
        close3(d, [1.0, 0.0, 0.0]);
    }
    let r = refine::combine_tris(&mut m, None, &Default::default()).unwrap();
    assert_eq!((r.deleted_elements.len(), m.elements.len()), (1, 1));
    let e = m.elements.values().next().unwrap();
    assert_eq!((e.kind, e.nodes.len()), (ElementKind::Quad4, 4));
    close(crate::topo::theta_of(e).unwrap(), 0.0);
    assert_eq!(
        m.load_sets[&1]
            .loads
            .iter()
            .filter(|l| matches!(l, Load::Pressure { .. }))
            .count(),
        1
    );
    no_errors(&m);

    let mut m = loaded_plate();
    m.constraint_sets.get_mut(&1).unwrap().spcs.push(Spc {
        node: 4,
        dofs: Dofs::TRANSLATIONS,
        value: 0.0,
    });
    let r = refine::refine(&mut m, None, &rules()).unwrap();
    assert_eq!((r.created_nodes.len(), m.elements.len()), (5, 4));
    jacobians_positive(&m);
    // The node between the two constrained ones holds the dofs both hold.
    assert!(m.constraint_sets[&1]
        .spcs
        .iter()
        .any(|c| c.node > 4 && c.dofs == Dofs::TRANSLATIONS));
    no_errors(&m);
}

#[test]
fn refining_solids_shares_nodes_and_keeps_volume() {
    for kind in ["hexa", "penta", "tetra"] {
        let mut m = plate(2, 1);
        if kind == "penta" {
            refine::split_quads(&mut m, None, Diagonal::Shortest, &rules()).unwrap();
        }
        let ids: Vec<Id> = m.elements.keys().copied().collect();
        let path = Path::Vector {
            cs: 0,
            vector: [0.0, 0.0, 1.0],
        };
        let opts = SweepOptions {
            pid: 2,
            delete_source: true,
            ..Default::default()
        };
        sweep::sweep(&mut m, &Source::Elements(ids), &path, &opts).unwrap();
        if kind == "tetra" {
            m = base();
            for (id, p) in [
                (1, [0., 0., 0.]),
                (2, [2., 0., 0.]),
                (3, [0., 1., 0.]),
                (4, [0., 0., 6.]),
            ] {
                add_node(&mut m, id, p);
            }
            create::element(
                &mut m,
                &create::NewElement {
                    kind: ElementKind::Tetra4,
                    pid: 2,
                    nodes: vec![1, 2, 3, 4],
                    ..Default::default()
                },
                &rules(),
            )
            .unwrap();
        }
        let (count, mass) = (m.elements.len(), check::mass_summary(&m).mass);
        let faces = check::free_faces(&m).len();
        refine::refine(&mut m, None, &rules()).unwrap();
        assert_eq!(m.elements.len(), 8 * count, "{kind}");
        jacobians_positive(&m);
        close(check::mass_summary(&m).mass, mass);
        assert_eq!(
            check::free_faces(&m).len(),
            4 * faces,
            "{kind}: the children share their inner faces"
        );
        assert!(merge::plan(&m, &Default::default())
            .unwrap()
            .pairs
            .is_empty());
    }
}

#[test]
fn linear_quadratic_linear_restores_the_model() {
    let mut m = plate(2, 2);
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: String::new(),
            spcs: [1, 4]
                .iter()
                .chain(
                    m.nodes
                        .keys()
                        .filter(|&&n| n > 4 && m.nodes[&n].xyz[0] == 0.0),
                )
                .map(|&n| Spc {
                    node: n,
                    dofs: Dofs::ALL,
                    value: 0.0,
                })
                .collect(),
            equations: vec![],
        },
    );
    m.groups.insert(
        1,
        Group {
            id: 1,
            title: "edge".into(),
            nodes: m.nodes.keys().copied().collect(),
            elements: Default::default(),
        },
    );
    let original = m.clone();
    let (r, map) = refine::to_quadratic(&mut m, None, &rules()).unwrap();
    // 2x2 quads have 12 edges, so 12 midside nodes, shared.
    assert_eq!(
        (
            r.created_nodes.len(),
            r.changed_elements.len(),
            map.edges.len()
        ),
        (12, 4, 12)
    );
    assert!(m
        .elements
        .values()
        .all(|e| e.kind == ElementKind::Quad8 && e.nodes.len() == 8));
    assert_eq!(map.midsides[&1].len(), 2);
    assert_eq!(m.constraint_sets[&1].spcs.len(), 3 + 2);
    assert_eq!(m.groups[&1].nodes.len(), 9 + 12);
    jacobians_positive(&m);
    no_errors(&m);
    let r = refine::to_linear(&mut m, None).unwrap();
    assert_eq!(r.deleted_nodes.len(), 12);
    assert_eq!(m, original);
}

#[test]
fn quadratic_conversion_of_neighbours_shares_nodes() {
    let mut m = plate(2, 1);
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    let (r, _) = refine::to_quadratic(&mut m, Some(&ids[..1]), &rules()).unwrap();
    assert_eq!(r.created_nodes.len(), 4);
    assert!(r.warnings.iter().any(|w| w.contains("not compatible")));
    let (r, _) = refine::to_quadratic(&mut m, Some(&ids[1..]), &rules()).unwrap();
    assert_eq!(
        r.created_nodes.len(),
        3,
        "the shared edge already has its node"
    );
    assert_eq!(m.nodes.len(), 13);
}

#[test]
fn normals_are_reversed_and_aligned() {
    let mut m = plate(3, 3);
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: vec![Load::Pressure {
                element: ids[4],
                pressure: 2.0,
                face: None,
                direction: None,
            }],
        },
    );
    refine::reverse_normals(&mut m, Some(&[ids[4], ids[7]])).unwrap();
    close3(normal(&m, ids[4]), [0.0, 0.0, -1.0]);
    assert!(
        matches!(m.load_sets[&1].loads[0], Load::Pressure { pressure, .. } if pressure == -2.0)
    );
    assert_eq!(check::inconsistent_normals(&m).len(), 3 + 2);
    let r = refine::align_normals(&mut m, None).unwrap();
    assert_eq!(r.changed_elements, [ids[4], ids[7]]);
    assert!(check::inconsistent_normals(&m).is_empty());
    assert!(matches!(m.load_sets[&1].loads[0], Load::Pressure { pressure, .. } if pressure == 2.0));
    // Following a chosen element instead.
    let r = refine::align_normals(&mut m, Some(ids[0])).unwrap();
    assert!(r.changed_elements.is_empty());
}

// ---------------------------------------------------------------- modify

#[test]
fn bulk_property_material_and_orientation() {
    let mut m = plate(2, 1);
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    let r = modify::set_property(&mut m, &ids[..1], 2).unwrap();
    assert!(r.changed_elements.is_empty() && r.warnings[0].contains("does not suit"));
    let r = modify::set_material(&mut m, &ids[..1], 2, &rules()).unwrap();
    assert_eq!(
        (
            r.created_properties,
            m.elements[&ids[0]].pid,
            m.elements[&ids[1]].pid
        ),
        (vec![4], 4, 1)
    );
    assert!(matches!(
        m.properties[&4].data,
        PropertyData::Shell {
            mid: 2,
            mid_bend: Some(2),
            ..
        }
    ));
    modify::set_material(&mut m, &ids, 2, &rules()).unwrap();
    modify::set_orientation(
        &mut m,
        &ids,
        &modify::Orientation::Direction([0.0, 1.0, 0.0]),
    )
    .unwrap();
    close(crate::topo::theta_of(&m.elements[&ids[1]]).unwrap(), 90.0);
    assert!(modify::set_orientation(&mut m, &ids, &modify::Orientation::Vector([0.0; 3])).is_err());
    assert!(modify::set_property(&mut m, &ids, 99).is_err());
    no_errors(&m);
}

fn everything() -> Model {
    let mut m = loaded_plate();
    create::element(
        &mut m,
        &create::NewElement {
            kind: ElementKind::Rigid,
            nodes: vec![1, 2, 3],
            ..Default::default()
        },
        &rules(),
    )
    .unwrap();
    create::element(
        &mut m,
        &create::NewElement {
            kind: ElementKind::Interp,
            nodes: vec![4, 2, 3],
            ..Default::default()
        },
        &rules(),
    )
    .unwrap();
    m.constraint_sets
        .get_mut(&1)
        .unwrap()
        .equations
        .push(Equation {
            terms: vec![(2, 1, 1.0), (3, 1, -1.0)],
        });
    m.load_combinations.insert(
        5,
        LoadCombination {
            id: 5,
            title: String::new(),
            scale: 1.0,
            terms: vec![(1.0, 1)],
        },
    );
    m.analyses.insert(
        1,
        Analysis {
            id: 1,
            title: String::new(),
            solver: "mystran".into(),
            kind: AnalysisKind::Static,
            subcases: vec![Subcase {
                id: 1,
                load_set: Some(5),
                constraint_set: Some(1),
                mpc_set: Some(1),
                ..Default::default()
            }],
            outputs: Default::default(),
            params: Default::default(),
            extra_lines: vec![],
            solution: Default::default(),
            settings: Default::default(),
        },
    );
    m
}

#[test]
fn renumbering_keeps_every_reference() {
    use modify::{Method, Numbered};
    let mut m = everything();
    let original = m.clone();
    for what in Numbered::ALL {
        modify::renumber(&mut m, what, None, &Method::Offset(100)).unwrap();
        no_errors(&m);
    }
    assert!(m.nodes.keys().all(|&i| i > 100) && m.elements.keys().all(|&i| i > 100));
    assert_eq!(m.analyses[&1].subcases[0].load_set, Some(105));
    assert_eq!(m.analyses[&1].subcases[0].mpc_set, Some(101));
    assert_eq!(m.load_combinations[&105].terms[0].1, 101);
    for what in Numbered::ALL {
        modify::renumber(&mut m, what, None, &Method::Offset(-100)).unwrap();
    }
    assert_eq!(m, original);

    let before = m.clone();
    assert!(modify::renumber(&mut m, Numbered::Nodes, None, &Method::Offset(-1)).is_err());
    assert!(modify::renumber(
        &mut m,
        Numbered::Nodes,
        None,
        &Method::Offset(i64::from(u32::MAX))
    )
    .is_err());
    assert!(modify::renumber(
        &mut m,
        Numbered::Nodes,
        None,
        &Method::Compress { start: 0, step: 1 }
    )
    .is_err());
    assert!(modify::renumber(
        &mut m,
        Numbered::Nodes,
        None,
        &Method::Compress {
            start: u32::MAX - 1,
            step: 1
        }
    )
    .is_err());
    assert!(
        modify::renumber(&mut m, Numbered::Nodes, Some(&[1]), &Method::Offset(1)).is_err(),
        "clash"
    );
    assert_eq!(m, before);

    // By coordinate: x first, then y.
    let by = Method::ByCoordinate {
        start: 10,
        step: 10,
        cs: 0,
        order: [0, 1, 2],
        tolerance: 1e-6,
    };
    let (_, map) = modify::renumber(&mut m, Numbered::Nodes, None, &by).unwrap();
    assert_eq!([map[&1], map[&4], map[&2], map[&3]], [10, 20, 30, 40]);
    no_errors(&m);
}

// ---------------------------------------------------------------- checks

#[test]
fn quality_of_known_shapes() {
    use ElementKind as K;
    let square = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
    let q = element_quality(K::Quad4, &square).unwrap();
    close(q.aspect.unwrap(), 1.0);
    close(q.skew.unwrap(), 0.0);
    close(q.taper.unwrap(), 0.0);
    close(q.warp.unwrap(), 0.0);
    close(q.jacobian.unwrap(), 1.0);
    close(q.min_angle.unwrap(), 90.0);
    close(q.max_angle.unwrap(), 90.0);

    let rect = [[0., 0., 0.], [4., 0., 0.], [4., 1., 0.], [0., 1., 0.]];
    close(
        element_quality(K::Quad4, &rect).unwrap().aspect.unwrap(),
        4.0,
    );

    // Parallelogram leaning 45 degrees.
    let slant = [[0., 0., 0.], [1., 0., 0.], [2., 1., 0.], [1., 1., 0.]];
    let q = element_quality(K::Quad4, &slant).unwrap();
    close(q.skew.unwrap(), 45.0);
    close(q.min_angle.unwrap(), 45.0);
    close(q.max_angle.unwrap(), 135.0);
    close(q.taper.unwrap(), 0.0);
    close(q.jacobian.unwrap(), 1.0);

    // Trapezoid with a base twice the top: triangle areas 1, 0.5, 1, 0.5.
    let trap = [[0., 0., 0.], [2., 0., 0.], [1.5, 1., 0.], [0.5, 1., 0.]];
    let q = element_quality(K::Quad4, &trap).unwrap();
    close(q.taper.unwrap(), 1.0 / 3.0);
    close(q.jacobian.unwrap(), 0.5);

    // One corner lifted by the side length: the triangle normals are 60 deg apart.
    let warped = [[0., 0., 0.], [1., 0., 0.], [1., 1., 1.], [0., 1., 0.]];
    close(
        element_quality(K::Quad4, &warped).unwrap().warp.unwrap(),
        60.0,
    );

    let h = 3f64.sqrt() / 2.0;
    let q = element_quality(K::Tria3, &[[0., 0., 0.], [1., 0., 0.], [0.5, h, 0.]]).unwrap();
    close(q.aspect.unwrap(), 1.0);
    close(q.skew.unwrap(), 0.0);
    close(q.min_angle.unwrap(), 60.0);
    assert_eq!((q.taper, q.warp), (None, None));

    // Right isosceles: longest √2, altitude √2/2, so √3; median angle gives atan(1/3)...
    let q = element_quality(K::Tria3, &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]).unwrap();
    close(q.aspect.unwrap(), 3f64.sqrt());
    close(q.max_angle.unwrap(), 90.0);

    // Concave quadrilateral: an angle beyond 180 and a negative Jacobian ratio.
    let dart = [[0., 0., 0.], [2., 0., 0.], [0.5, 0.5, 0.], [0., 2., 0.]];
    let q = element_quality(K::Quad4, &dart).unwrap();
    assert!(q.jacobian.unwrap() < 0.0 && q.max_angle.unwrap() > 180.0);

    let mut cube: Vec<V3> = square.to_vec();
    cube.extend(square.map(|p| [p[0], p[1], 1.0]));
    let q = element_quality(K::Hexa8, &cube).unwrap();
    close(q.aspect.unwrap(), 1.0);
    close(q.jacobian.unwrap(), 1.0);
    close(q.skew.unwrap(), 0.0);
    cube.rotate_left(4); // top first: inside out
    close(
        element_quality(K::Hexa8, &cube).unwrap().jacobian.unwrap(),
        -1.0,
    );

    let flat = [[0., 0., 0.], [1., 0., 0.], [2., 0., 0.], [3., 0., 0.]];
    assert!(element_quality(K::Quad4, &flat)
        .unwrap()
        .jacobian
        .is_none_or(|j| j <= 0.0));
    assert_eq!(element_quality(K::Quad4, &flat[..3]), None);
}

#[test]
fn quality_report_lists_offenders_against_the_thresholds() {
    let mut m = plate(2, 1);
    m.nodes.get_mut(&2).unwrap().xyz = [20.0, 0.0, 0.0];
    m.nodes.get_mut(&3).unwrap().xyz = [20.0, 1.0, 0.0];
    let r = quality::check(&m, None, &Thresholds::default()).unwrap();
    let bad = *m.elements.keys().last().unwrap();
    assert_eq!(r.offenders(), [bad]);
    assert_eq!(r.worst(Metric::Aspect).unwrap(), (bad, 19.0));
    let lax = Thresholds {
        aspect: 100.0,
        ..Default::default()
    };
    assert!(quality::check(&m, None, &lax)
        .unwrap()
        .offenders()
        .is_empty());
}

#[test]
fn model_checks() {
    let mut m = two_plates();
    assert_eq!(check::duplicate_elements(&m, 1e-3).unwrap().len(), 0);
    let sel = all(&m);
    copy::copy(
        &mut m,
        &sel,
        &Transform::Translate {
            cs: 0,
            vector: [0.0; 3],
        },
        &CopyOptions::default(),
    )
    .unwrap();
    let dup = check::duplicate_elements(&m, 1e-3).unwrap();
    assert_eq!(dup.len(), 2);
    assert!(check::duplicate_elements(&m, 0.0).unwrap().len() == 2);
    add_node(&mut m, 500, [9.0; 3]);
    let u = check::unreferenced(&m);
    assert_eq!(
        (u.nodes, u.properties, u.materials),
        (vec![500], vec![2, 3], vec![2])
    );
    let (_, gid) =
        check::group_of(&mut m, "offenders", &[500, 999], &[], IdRule::default()).unwrap();
    assert_eq!(m.groups[&gid].nodes.len(), 1);
}

// ---------------------------------------------------------------- delete

#[test]
fn delete_refuses_or_cascades_and_removes_orphans() {
    let mut m = loaded_plate();
    let ids: Vec<Id> = m.elements.keys().copied().collect();
    let before = m.clone();
    assert!(delete::delete(&mut m, &[], &ids, Default::default()).is_err());
    assert!(delete::delete(&mut m, &[2], &[], Default::default()).is_err());
    assert_eq!(m, before);
    let opts = delete::DeleteOptions {
        cascade: true,
        orphan_nodes: true,
    };
    let r = delete::delete(&mut m, &[], &ids, opts).unwrap();
    // Nodes 1 (constrained, grouped) and 2 (loaded) are still referred to.
    assert_eq!(
        (r.deleted_elements.len(), r.deleted_nodes.clone()),
        (1, vec![3, 4])
    );
    no_errors(&m);
}
