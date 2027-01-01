//! The bar of the closed-form benchmarks: bricks along x, and the same bar in
//! the other solid element kinds. Units: N, mm, t, s, degrees Celsius, mW.

use sf_model::*;

pub const E: f64 = 210000.0;
pub const RHO: f64 = 7.85e-9;
pub const K: f64 = 45.0;
pub const C: f64 = 4.6e8;
pub const LENGTH: f64 = 100.0;
pub const SIDE: f64 = 10.0;

/// A bar of `n` hexahedra along x, `LENGTH` long, `SIDE` square; station `i`
/// holds the nodes `4 i + 1 ..= 4 i + 4` at (0,0), (s,0), (s,s), (0,s).
pub fn bar(n: u32, nu: f64) -> Model {
    let mut m = Model {
        title: "bar".into(),
        units: "N, mm, t, s".into(),
        ..Model::default()
    };
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "STEEL".into(),
            data: MaterialData::Isotropic {
                e: Some(E),
                g: None,
                nu: Some(nu),
                rho: RHO,
                alpha: 0.0,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: Some(Thermal {
                conductivity: K,
                specific_heat: C,
            }),
        },
    );
    for i in 0..=n {
        let x = LENGTH * f64::from(i) / f64::from(n);
        for (k, (y, z)) in [(0.0, 0.0), (SIDE, 0.0), (SIDE, SIDE), (0.0, SIDE)]
            .into_iter()
            .enumerate()
        {
            let id = 4 * i + k as u32 + 1;
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz: [x, y, z],
                    ..Node::default()
                },
            );
        }
    }
    for i in 0..n {
        let a = 4 * i;
        m.elements.insert(
            i + 1,
            Element {
                id: i + 1,
                kind: ElementKind::Hexa8,
                pid: 1,
                nodes: (a + 1..=a + 8).collect(),
                extra: ElementExtra::None,
            },
        );
    }
    m.properties.insert(
        1,
        Property {
            id: 1,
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
            ..ConstraintSet::default()
        },
    );
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: Vec::new(),
        },
    );
    m
}

pub fn hold(m: &mut Model, node: Id, dofs: &[u8], value: f64) {
    let dofs = dofs.iter().fold(Dofs::NONE, |d, &k| d.with(k));
    m.constraint_sets
        .get_mut(&1)
        .unwrap()
        .spcs
        .push(Spc { node, dofs, value });
}

/// The root held along x without hindering the contraction of the section.
pub fn hold_root_free_to_contract(m: &mut Model) {
    hold(m, 1, &[1, 2, 3], 0.0);
    hold(m, 2, &[1, 3], 0.0);
    hold(m, 3, &[1], 0.0);
    hold(m, 4, &[1, 2], 0.0);
}

pub fn load(m: &mut Model, l: Load) {
    m.load_sets.get_mut(&1).unwrap().loads.push(l);
}

/// The diagonal of the end face of element `n` (the face at x = LENGTH).
pub fn tip_face(n: u32) -> Option<(Id, Id)> {
    let a = 4 * (n - 1);
    Some((a + 5, a + 7))
}

pub fn tip(n: u32) -> [Id; 4] {
    [4 * n + 1, 4 * n + 2, 4 * n + 3, 4 * n + 4]
}

pub fn mean(set: &ResultSet, name: &str, nodes: &[Id]) -> f64 {
    let v = set
        .vector(name)
        .unwrap_or_else(|| panic!("no '{name}' in {}", set.title));
    nodes.iter().map(|&n| v.get(n).unwrap()).sum::<f64>() / nodes.len() as f64
}

/// A face of an element, named as a face load names it: the element and a
/// pair of its nodes.
pub type Face = (Id, (Id, Id));

/// The bar in another element kind, with the faces of its end: bricks cut
/// into wedges or tetrahedra, and made quadratic.
pub fn bar_of(kind: ElementKind, n: u32, nu: f64) -> (Model, Vec<Face>) {
    use ElementKind::*;
    let mut m = bar(n, nu);
    // Corners of each piece in the brick, and the pair that names its end face.
    let pieces: &[(&[usize], (usize, usize))] = match kind {
        Hexa8 | Hexa20 => &[(&[0, 1, 2, 3, 4, 5, 6, 7], (4, 6))],
        Penta6 | Penta15 => &[(&[0, 1, 2, 4, 5, 6], (4, 5)), (&[0, 2, 3, 4, 6, 7], (4, 6))],
        _ => &[
            (&[0, 1, 2, 6], (9, 9)),
            (&[0, 2, 3, 6], (9, 9)),
            (&[0, 3, 7, 6], (9, 9)),
            (&[0, 7, 4, 6], (4, 0)),
            (&[0, 4, 5, 6], (4, 0)),
            (&[0, 5, 1, 6], (9, 9)),
        ],
    };
    let linear = match kind {
        Hexa8 | Hexa20 => Hexa8,
        Penta6 | Penta15 => Penta6,
        _ => Tetra4,
    };
    let bricks: Vec<Element> = std::mem::take(&mut m.elements).into_values().collect();
    let mut end = Vec::new();
    for brick in &bricks {
        for (corners, pair) in pieces {
            let id = m.elements.len() as Id + 1;
            m.elements.insert(
                id,
                Element {
                    id,
                    kind: linear,
                    pid: 1,
                    nodes: corners.iter().map(|&c| brick.nodes[c]).collect(),
                    extra: ElementExtra::None,
                },
            );
            if brick.id == n && pair.0 != 9 {
                end.push((id, (brick.nodes[pair.0], brick.nodes[pair.1])));
            }
        }
    }
    if kind != linear {
        sf_mesh::refine::to_quadratic(&mut m, None, &sf_mesh::IdRules::default()).unwrap();
    }
    assert!(m.elements.values().all(|e| e.kind == kind), "{kind:?}");
    (m, end)
}
