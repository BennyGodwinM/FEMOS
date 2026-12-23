//! Gmsh element types to the model contract's kinds and node order, with the
//! orientation that gives a positive Jacobian.

use sf_model::ElementKind;
use std::collections::BTreeMap;

/// Edges of the midside nodes, in Gmsh's node order (reference manual,
/// "Node ordering").
const TRI: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 0]];
const QUAD: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 3], [3, 0]];
const TET: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 0], [3, 0], [3, 2], [3, 1]];
const PRISM: &[[usize; 2]] = &[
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
const HEX: &[[usize; 2]] = &[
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

/// The contract's midside order (Nastran's) per kind.
const HEXA20_EDGES: &[[usize; 2]] = &[
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 0],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
    [4, 5],
    [5, 6],
    [6, 7],
    [7, 4],
];
const PENTA15_EDGES: &[[usize; 2]] = &[
    [0, 1],
    [1, 2],
    [2, 0],
    [0, 3],
    [1, 4],
    [2, 5],
    [3, 4],
    [4, 5],
    [5, 3],
];
const TET10_EDGES: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// The name Gmsh gives an element type.
pub fn type_name(kind: u32) -> String {
    let name = match kind {
        1 => "2-node line",
        2 => "3-node triangle",
        3 => "4-node quadrangle",
        4 => "4-node tetrahedron",
        5 => "8-node hexahedron",
        6 => "6-node prism",
        7 => "5-node pyramid",
        8 => "3-node line",
        9 => "6-node triangle",
        10 => "9-node quadrangle",
        11 => "10-node tetrahedron",
        12 => "27-node hexahedron",
        13 => "18-node prism",
        14 => "14-node pyramid",
        15 => "point",
        16 => "8-node quadrangle",
        17 => "20-node hexahedron",
        18 => "15-node prism",
        19 => "13-node pyramid",
        _ => return format!("Gmsh type {kind}"),
    };
    name.to_string()
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Converted {
    pub kind: ElementKind,
    /// Node tags in the contract's order.
    pub nodes: Vec<u64>,
}

struct Shape {
    kind: ElementKind,
    corners: usize,
    gmsh_edges: &'static [[usize; 2]],
    edges: &'static [[usize; 2]],
}

fn shape(kind: u32) -> Option<Shape> {
    use ElementKind::*;
    let s = |kind, corners, gmsh_edges, edges| {
        Some(Shape {
            kind,
            corners,
            gmsh_edges,
            edges,
        })
    };
    let none: &[[usize; 2]] = &[];
    match kind {
        2 => s(Tria3, 3, none, none),
        3 => s(Quad4, 4, none, none),
        4 => s(Tetra4, 4, none, none),
        5 => s(Hexa8, 8, none, none),
        6 => s(Penta6, 6, none, none),
        9 => s(Tria6, 3, TRI, TRI),
        10 | 16 => s(Quad8, 4, QUAD, QUAD),
        11 => s(Tetra10, 4, TET, TET10_EDGES),
        12 | 17 => s(Hexa20, 8, HEX, HEXA20_EDGES),
        13 | 18 => s(Penta15, 6, PRISM, PENTA15_EDGES),
        _ => None,
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn triple(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    a[0] * (b[1] * c[2] - b[2] * c[1])
        + a[1] * (b[2] * c[0] - b[0] * c[2])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
}

/// The corner order that turns a solid's handedness over.
fn mirrored(kind: ElementKind) -> &'static [usize] {
    use ElementKind::*;
    match kind {
        Tria3 | Tria6 => &[0, 2, 1],
        Quad4 | Quad8 => &[0, 3, 2, 1],
        Tetra4 | Tetra10 => &[0, 2, 1, 3],
        Penta6 | Penta15 => &[0, 2, 1, 3, 5, 4],
        Hexa8 | Hexa20 => &[0, 3, 2, 1, 4, 7, 6, 5],
        _ => &[],
    }
}

/// Signed corner volume of a solid; positive for a right-handed element.
fn volume(kind: ElementKind, p: &[[f64; 3]]) -> Option<f64> {
    use ElementKind::*;
    let at = |i: usize| p.get(i).copied();
    let mean = |ids: &[usize]| -> Option<[f64; 3]> {
        let mut s = [0.0; 3];
        for &i in ids {
            let q = at(i)?;
            for k in 0..3 {
                s[k] += q[k] / ids.len() as f64;
            }
        }
        Some(s)
    };
    Some(match kind {
        Tetra4 | Tetra10 => triple(
            sub(at(1)?, at(0)?),
            sub(at(2)?, at(0)?),
            sub(at(3)?, at(0)?),
        ),
        Penta6 | Penta15 => triple(
            sub(at(1)?, at(0)?),
            sub(at(2)?, at(0)?),
            sub(mean(&[3, 4, 5])?, mean(&[0, 1, 2])?),
        ),
        Hexa8 | Hexa20 => triple(
            sub(mean(&[1, 2, 6, 5])?, mean(&[0, 3, 7, 4])?),
            sub(mean(&[2, 3, 7, 6])?, mean(&[0, 1, 5, 4])?),
            sub(mean(&[4, 5, 6, 7])?, mean(&[0, 1, 2, 3])?),
        ),
        _ => return None,
    })
}

/// Turns one Gmsh element into the contract's. `flip` reverses a shell's
/// normal; solids are turned over when their volume is negative. `None` for a
/// type the model has no element for, or nodes without positions.
pub fn convert(
    gmsh: u32,
    nodes: &[u64],
    positions: &BTreeMap<u64, [f64; 3]>,
    flip: bool,
) -> Option<Converted> {
    let s = shape(gmsh)?;
    let corners = nodes.get(..s.corners)?;
    let p: Vec<[f64; 3]> = corners
        .iter()
        .map(|n| positions.get(n).copied())
        .collect::<Option<_>>()?;
    let flip = match volume(s.kind, &p) {
        Some(v) => v < 0.0,
        None => flip,
    };
    let order: Vec<usize> = if flip {
        mirrored(s.kind).to_vec()
    } else {
        (0..s.corners).collect()
    };
    let mut out: Vec<u64> = order
        .iter()
        .map(|&i| corners.get(i).copied())
        .collect::<Option<_>>()?;
    for &[a, b] in s.edges {
        let (a, b) = (*order.get(a)?, *order.get(b)?);
        let k = s
            .gmsh_edges
            .iter()
            .position(|e| *e == [a, b] || *e == [b, a])?;
        out.push(*nodes.get(s.corners + k)?);
    }
    Some(Converted {
        kind: s.kind,
        nodes: out,
    })
}
