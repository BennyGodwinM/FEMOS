//! Node order and orientation of every element type: a reference element in
//! Gmsh's node order must come out in the contract's order with a positive
//! Jacobian and every midside node on its own edge, also when mirrored.

use std::collections::BTreeMap;

use sf_gmsh::convert;
use sf_mesh::quality::element_quality;
use sf_model::ElementKind;

type P = [f64; 3];

const TRI: [P; 3] = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
const QUAD: [P; 4] = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
const TET: [P; 4] = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
const PRISM: [P; 6] = [
    [0., 0., 0.],
    [1., 0., 0.],
    [0., 1., 0.],
    [0., 0., 1.],
    [1., 0., 1.],
    [0., 1., 1.],
];
const HEX: [P; 8] = [
    [0., 0., 0.],
    [1., 0., 0.],
    [1., 1., 0.],
    [0., 1., 0.],
    [0., 0., 1.],
    [1., 0., 1.],
    [1., 1., 1.],
    [0., 1., 1.],
];

/// Gmsh's midside order, typed again from the manual so that the test does not
/// share the converter's table.
const EDGES_TRI: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 0]];
const EDGES_QUAD: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 3], [3, 0]];
const EDGES_TET: &[[usize; 2]] = &[[0, 1], [1, 2], [0, 2], [0, 3], [2, 3], [1, 3]];
const EDGES_PRISM: &[[usize; 2]] = &[
    [0, 1],
    [0, 2],
    [0, 3],
    [1, 2],
    [1, 4],
    [2, 5],
    [3, 4],
    [3, 5],
    [4, 5],
];
const EDGES_HEX: &[[usize; 2]] = &[
    [0, 1],
    [0, 3],
    [0, 4],
    [1, 2],
    [1, 5],
    [2, 3],
    [2, 6],
    [3, 7],
    [4, 5],
    [4, 7],
    [5, 6],
    [6, 7],
];

fn case(gmsh: u32, corners: &[P], edges: &[[usize; 2]], extra: usize, want: ElementKind) {
    for mirrored in [false, true] {
        let mut points: Vec<P> = corners.to_vec();
        for &[a, b] in edges {
            points.push(std::array::from_fn(|k| {
                (corners[a][k] + corners[b][k]) / 2.0
            }));
        }
        // Face and centre nodes that the model has no place for.
        points.extend(std::iter::repeat_n([0.5, 0.5, 0.5], extra));
        if mirrored {
            points.iter_mut().for_each(|p| p[0] = -p[0]);
        }
        let positions: BTreeMap<u64, P> = (1..).zip(points.iter().copied()).collect();
        let tags: Vec<u64> = (1..=points.len() as u64).collect();
        let flip = mirrored && want.shape() == sf_model::topology::Shape::Surface;
        let c = convert(gmsh, &tags, &positions, flip).unwrap_or_else(|| panic!("type {gmsh}"));
        assert_eq!(c.kind, want);
        assert_eq!(Some(c.nodes.len()), want.node_count(), "type {gmsh}");
        let p: Vec<P> = c.nodes.iter().map(|n| positions[n]).collect();
        let q = element_quality(want, &p).unwrap_or_else(|| panic!("no quality for {want:?}"));
        if let Some(j) = q.jacobian {
            assert!(j > 0.0, "type {gmsh} mirrored {mirrored}: jacobian {j}");
        }
        // Each midside node lies in the middle of its ring neighbours.
        for (ring, face) in want.face_rings().iter().zip(want.faces()) {
            if ring.len() == face.len() {
                continue;
            }
            for k in (0..ring.len()).step_by(2) {
                let (a, m, b) = (p[ring[k]], p[ring[k + 1]], p[ring[(k + 2) % ring.len()]]);
                for i in 0..3 {
                    assert!(
                        (m[i] - (a[i] + b[i]) / 2.0).abs() < 1e-12,
                        "type {gmsh} mirrored {mirrored}: midside of ring {ring:?} is astray"
                    );
                }
            }
        }
        // Solid faces point outwards.
        if want.shape() == sf_model::topology::Shape::Solid {
            let centre: P = std::array::from_fn(|i| {
                p.iter()
                    .take(want.corner_count())
                    .map(|q| q[i])
                    .sum::<f64>()
                    / want.corner_count() as f64
            });
            for face in want.faces() {
                let q: Vec<P> = face.iter().map(|&i| p[i]).collect();
                let sub = |a: P, b: P| -> P { std::array::from_fn(|i| a[i] - b[i]) };
                let (u, v) = (sub(q[1], q[0]), sub(q[2], q[0]));
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let out = sub(q[0], centre);
                assert!(
                    n[0] * out[0] + n[1] * out[1] + n[2] * out[2] > 0.0,
                    "type {gmsh} mirrored {mirrored}: face {face:?} points inwards"
                );
            }
        }
    }
}

#[test]
fn linear_elements() {
    case(2, &TRI, &[], 0, ElementKind::Tria3);
    case(3, &QUAD, &[], 0, ElementKind::Quad4);
    case(4, &TET, &[], 0, ElementKind::Tetra4);
    case(5, &HEX, &[], 0, ElementKind::Hexa8);
    case(6, &PRISM, &[], 0, ElementKind::Penta6);
}

#[test]
fn parabolic_elements() {
    case(9, &TRI, EDGES_TRI, 0, ElementKind::Tria6);
    case(16, &QUAD, EDGES_QUAD, 0, ElementKind::Quad8);
    case(10, &QUAD, EDGES_QUAD, 1, ElementKind::Quad8);
    case(11, &TET, EDGES_TET, 0, ElementKind::Tetra10);
    case(17, &HEX, EDGES_HEX, 0, ElementKind::Hexa20);
    case(12, &HEX, EDGES_HEX, 7, ElementKind::Hexa20);
    case(18, &PRISM, EDGES_PRISM, 0, ElementKind::Penta15);
    case(13, &PRISM, EDGES_PRISM, 3, ElementKind::Penta15);
}

#[test]
fn pyramids_and_others_are_refused_by_name() {
    let positions: BTreeMap<u64, P> = (1..=20).map(|i| (i, [0.0; 3])).collect();
    let tags: Vec<u64> = (1..=14).collect();
    for kind in [7, 14, 19, 92] {
        assert!(convert(kind, &tags, &positions, false).is_none());
        assert!(!sf_gmsh::type_name(kind).is_empty());
    }
    assert_eq!(sf_gmsh::type_name(7), "5-node pyramid");
}
