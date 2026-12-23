//! Element topology and geometry. Node order is Nastran's throughout.
//!
//! Midside numbering (0-based indices into `Element::nodes`):
//! - Tria6: 3 (0-1), 4 (1-2), 5 (2-0)
//! - Quad8: 4 (0-1), 5 (1-2), 6 (2-3), 7 (3-0)
//! - Tetra10: 4 (0-1), 5 (1-2), 6 (2-0), 7 (0-3), 8 (1-3), 9 (2-3)
//! - Penta15: 6 (0-1), 7 (1-2), 8 (2-0), 9 (0-3), 10 (1-4), 11 (2-5),
//!   12 (3-4), 13 (4-5), 14 (5-3)
//! - Hexa20: 8 (0-1), 9 (1-2), 10 (2-3), 11 (3-0), 12 (0-4), 13 (1-5),
//!   14 (2-6), 15 (3-7), 16 (4-5), 17 (5-6), 18 (6-7), 19 (7-4)

use crate::coords::Frames;
use crate::types::{Element, ElementExtra, ElementKind, Id, Model, Orient, V3};
use crate::vec3::{add, cross, dot, norm, scale, sub, unit};
use std::collections::{BTreeMap, HashMap};

/// Broad class of an element kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// Concentrated at one node.
    Point,
    /// Joins one or two nodes.
    Line,
    /// Shell or shear panel.
    Surface,
    /// Volume element.
    Solid,
    /// Rigid or interpolation constraint.
    Constraint,
}

type Faces = &'static [&'static [usize]];

const TRI: Faces = &[&[0, 1, 2]];
const TRI6_RING: Faces = &[&[0, 3, 1, 4, 2, 5]];
const QUAD: Faces = &[&[0, 1, 2, 3]];
const QUAD8_RING: Faces = &[&[0, 4, 1, 5, 2, 6, 3, 7]];
const TET: Faces = &[&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]];
const TET10_RING: Faces = &[
    &[0, 6, 2, 5, 1, 4],
    &[0, 4, 1, 8, 3, 7],
    &[1, 5, 2, 9, 3, 8],
    &[2, 6, 0, 7, 3, 9],
];
const PENTA: Faces = &[
    &[0, 2, 1],
    &[3, 4, 5],
    &[0, 1, 4, 3],
    &[1, 2, 5, 4],
    &[2, 0, 3, 5],
];
const PENTA15_RING: Faces = &[
    &[0, 8, 2, 7, 1, 6],
    &[3, 12, 4, 13, 5, 14],
    &[0, 6, 1, 10, 4, 12, 3, 9],
    &[1, 7, 2, 11, 5, 13, 4, 10],
    &[2, 8, 0, 9, 3, 14, 5, 11],
];
const HEXA: Faces = &[
    &[0, 3, 2, 1],
    &[4, 5, 6, 7],
    &[0, 1, 5, 4],
    &[1, 2, 6, 5],
    &[2, 3, 7, 6],
    &[3, 0, 4, 7],
];
const HEXA20_RING: Faces = &[
    &[0, 11, 3, 10, 2, 9, 1, 8],
    &[4, 16, 5, 17, 6, 18, 7, 19],
    &[0, 8, 1, 13, 5, 16, 4, 12],
    &[1, 9, 2, 14, 6, 17, 5, 13],
    &[2, 10, 3, 15, 7, 18, 6, 14],
    &[3, 11, 0, 12, 4, 19, 7, 15],
];

const LINE_EDGES: &[[usize; 2]] = &[[0, 1]];
const TRI_EDGES: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 0]];
const QUAD_EDGES: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 3], [3, 0]];
const TET_EDGES: &[[usize; 2]] = &[[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const PENTA_EDGES: &[[usize; 2]] = &[
    [0, 1],
    [1, 2],
    [2, 0],
    [3, 4],
    [4, 5],
    [5, 3],
    [0, 3],
    [1, 4],
    [2, 5],
];
const HEXA_EDGES: &[[usize; 2]] = &[
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 0],
    [4, 5],
    [5, 6],
    [6, 7],
    [7, 4],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

impl ElementKind {
    /// Broad class of the kind.
    pub fn shape(self) -> Shape {
        use ElementKind::*;
        match self {
            Mass => Shape::Point,
            Rod | Bar | Beam | Spring | Bush => Shape::Line,
            Tria3 | Quad4 | Tria6 | Quad8 | Shear => Shape::Surface,
            Tetra4 | Tetra10 | Penta6 | Penta15 | Hexa8 | Hexa20 => Shape::Solid,
            Rigid | Interp => Shape::Constraint,
        }
    }

    /// Display name, the same as the variant name.
    pub fn name(self) -> &'static str {
        use ElementKind::*;
        match self {
            Rod => "Rod",
            Bar => "Bar",
            Beam => "Beam",
            Spring => "Spring",
            Bush => "Bush",
            Mass => "Mass",
            Tria3 => "Tria3",
            Quad4 => "Quad4",
            Tria6 => "Tria6",
            Quad8 => "Quad8",
            Shear => "Shear",
            Tetra4 => "Tetra4",
            Tetra10 => "Tetra10",
            Penta6 => "Penta6",
            Penta15 => "Penta15",
            Hexa8 => "Hexa8",
            Hexa20 => "Hexa20",
            Rigid => "Rigid",
            Interp => "Interp",
        }
    }

    /// Number of nodes, or `None` when variable (Rigid, Interp, Spring, Bush).
    pub fn node_count(self) -> Option<usize> {
        use ElementKind::*;
        match self {
            Rigid | Interp | Spring | Bush => None,
            Mass => Some(1),
            Rod | Bar | Beam => Some(2),
            Tria3 => Some(3),
            Quad4 | Shear | Tetra4 => Some(4),
            Tria6 | Penta6 => Some(6),
            Quad8 | Hexa8 => Some(8),
            Tetra10 => Some(10),
            Penta15 => Some(15),
            Hexa20 => Some(20),
        }
    }

    /// Number of corner nodes (the leading entries of `Element::nodes`), 0 when variable.
    pub fn corner_count(self) -> usize {
        use ElementKind::*;
        match self {
            Rigid | Interp | Spring | Bush => 0,
            Mass => 1,
            Rod | Bar | Beam => 2,
            Tria3 | Tria6 => 3,
            Quad4 | Quad8 | Shear | Tetra4 | Tetra10 => 4,
            Penta6 | Penta15 => 6,
            Hexa8 | Hexa20 => 8,
        }
    }

    /// Corner-node indices of each face. Solids: outward normal by the right-hand rule.
    /// Shells: one face. Others: empty.
    pub fn faces(self) -> &'static [&'static [usize]] {
        use ElementKind::*;
        match self {
            Tria3 | Tria6 => TRI,
            Quad4 | Quad8 | Shear => QUAD,
            Tetra4 | Tetra10 => TET,
            Penta6 | Penta15 => PENTA,
            Hexa8 | Hexa20 => HEXA,
            Rod | Bar | Beam | Spring | Bush | Mass | Rigid | Interp => &[],
        }
    }

    /// Every node index of each face in ring order (corner, midside, corner, ...); same order as `faces`.
    pub fn face_rings(self) -> &'static [&'static [usize]] {
        use ElementKind::*;
        match self {
            Tria6 => TRI6_RING,
            Quad8 => QUAD8_RING,
            Tetra10 => TET10_RING,
            Penta15 => PENTA15_RING,
            Hexa20 => HEXA20_RING,
            _ => self.faces(),
        }
    }

    /// Corner-node index pairs. Empty for kinds with a variable node count.
    pub fn edges(self) -> &'static [[usize; 2]] {
        use ElementKind::*;
        match self {
            Rod | Bar | Beam => LINE_EDGES,
            Tria3 | Tria6 => TRI_EDGES,
            Quad4 | Quad8 | Shear => QUAD_EDGES,
            Tetra4 | Tetra10 => TET_EDGES,
            Penta6 | Penta15 => PENTA_EDGES,
            Hexa8 | Hexa20 => HEXA_EDGES,
            Spring | Bush | Mass | Rigid | Interp => &[],
        }
    }
}

/// Corner node ids of an element, or `None` if it has too few nodes.
fn corner_ids(e: &Element) -> Option<&[Id]> {
    let n = e.kind.corner_count();
    if n == 0 {
        return None;
    }
    e.nodes.get(..n)
}

fn corner_points(e: &Element, positions: &BTreeMap<Id, V3>) -> Option<Vec<V3>> {
    corner_ids(e)?
        .iter()
        .map(|id| positions.get(id).copied())
        .collect()
}

/// Sorted node ids of a face or edge, used to match it between elements.
fn key_of(e: &Element, indices: &[usize]) -> Option<Vec<Id>> {
    let mut key = indices
        .iter()
        .map(|&i| e.nodes.get(i).copied())
        .collect::<Option<Vec<_>>>()?;
    key.sort_unstable();
    Some(key)
}

fn used_once(items: Vec<(Vec<Id>, Id, usize)>) -> Vec<(Id, usize)> {
    let mut count: HashMap<&[Id], usize> = HashMap::with_capacity(items.len());
    for (key, _, _) in &items {
        *count.entry(key.as_slice()).or_insert(0) += 1;
    }
    items
        .iter()
        .filter(|(key, _, _)| count.get(key.as_slice()) == Some(&1))
        .map(|&(_, e, i)| (e, i))
        .collect()
}

/// Solid faces used by exactly one element, as (element id, face index into
/// [`ElementKind::faces`]), in id order. Faces are matched by corner nodes.
pub fn free_faces(model: &Model) -> Vec<(Id, usize)> {
    // One fixed-size record per face, sorted so that equal faces are adjacent:
    // a solid face has at most four corners, so nothing is allocated per face.
    struct Face {
        /// Sorted corner ids, packed; unused places are zero.
        key: u128,
        element: Id,
        index: u8,
        corners: u8,
    }
    let mut faces = Vec::new();
    for (&id, e) in &model.elements {
        if e.kind.shape() != Shape::Solid {
            continue;
        }
        'face: for (index, face) in (0u8..).zip(e.kind.faces()) {
            let mut ids = [0; 4];
            let Some(used) = ids.get_mut(..face.len()) else {
                continue;
            };
            for (slot, &i) in used.iter_mut().zip(*face) {
                let Some(&node) = e.nodes.get(i) else {
                    continue 'face;
                };
                *slot = node;
            }
            used.sort_unstable();
            let key = ids
                .iter()
                .fold(0u128, |key, &n| (key << 32) | u128::from(n));
            faces.push(Face {
                key,
                element: id,
                index,
                corners: face.len() as u8,
            });
        }
    }
    faces.sort_unstable_by_key(|f| (f.key, f.corners));
    let mut free: Vec<(Id, usize)> = faces
        .chunk_by(|a, b| (a.key, a.corners) == (b.key, b.corners))
        .filter_map(|same| match same {
            [only] => Some((only.element, usize::from(only.index))),
            _ => None,
        })
        .collect();
    free.sort_unstable();
    free
}

/// Shell (and shear panel) edges used by exactly one such element, as
/// (element id, edge index into [`ElementKind::edges`]), in id order.
pub fn shell_free_edges(model: &Model) -> Vec<(Id, usize)> {
    let mut items = Vec::new();
    for (&id, e) in &model.elements {
        if e.kind.shape() == Shape::Surface {
            for (i, edge) in e.kind.edges().iter().enumerate() {
                if let Some(key) = key_of(e, edge) {
                    items.push((key, id, i));
                }
            }
        }
    }
    used_once(items)
}

/// Average of the corner node positions; for kinds with a variable node count,
/// of all nodes. `None` if a node has no position or the element has no nodes.
pub fn element_centroid(element: &Element, positions: &BTreeMap<Id, V3>) -> Option<V3> {
    let ids = match element.kind.corner_count() {
        0 => element.nodes.as_slice(),
        _ => corner_ids(element)?,
    };
    if ids.is_empty() {
        return None;
    }
    let mut sum = [0.0; 3];
    for id in ids {
        sum = add(sum, *positions.get(id)?);
    }
    Some(scale(sum, 1.0 / ids.len() as f64))
}

/// Area vector of a triangle or quadrilateral given by its corners.
fn area_vector(p: &[V3]) -> Option<V3> {
    match *p {
        [a, b, c] => Some(scale(cross(sub(b, a), sub(c, a)), 0.5)),
        [a, b, c, d] => Some(scale(cross(sub(c, a), sub(d, b)), 0.5)),
        _ => None,
    }
}

/// Unit normal of a shell or shear panel, by the right-hand rule over its
/// corners (for quadrilaterals, the cross product of the diagonals).
pub fn shell_normal(element: &Element, positions: &BTreeMap<Id, V3>) -> Option<V3> {
    if element.kind.shape() != Shape::Surface {
        return None;
    }
    unit(area_vector(&corner_points(element, positions)?)?)
}

/// Length, area or volume (never negative) from the corner nodes; exact for
/// linear elements, warped hexahedra included. A warped quadrilateral is
/// integrated over its bilinear surface with 3x3 Gauss points. Springs and
/// bushes with two nodes give their length. `None` for points and constraints
/// or when a node has no position.
pub fn element_measure(element: &Element, positions: &BTreeMap<Id, V3>) -> Option<f64> {
    measure_and_centroid(element, positions).map(|(m, _)| m.abs())
}

/// Signed measure (negative for an inside-out solid) and the centroid weighted
/// by length, area or volume.
pub(crate) fn measure_and_centroid(
    element: &Element,
    positions: &BTreeMap<Id, V3>,
) -> Option<(f64, V3)> {
    match element.kind.shape() {
        Shape::Point | Shape::Constraint => None,
        Shape::Line => {
            let [a, b] = [*element.nodes.first()?, *element.nodes.get(1)?];
            let (a, b) = (*positions.get(&a)?, *positions.get(&b)?);
            Some((norm(sub(b, a)), scale(add(a, b), 0.5)))
        }
        Shape::Surface => surface(&corner_points(element, positions)?),
        Shape::Solid => solid(&corner_points(element, positions)?),
    }
}

/// Signed measure and weighted centroid of a shell or solid from its corner
/// positions, for callers that have already looked them up.
pub(crate) fn measure_of_corners(shape: Shape, corners: &[V3]) -> Option<(f64, V3)> {
    match shape {
        Shape::Surface => surface(corners),
        Shape::Solid => solid(corners),
        Shape::Point | Shape::Line | Shape::Constraint => None,
    }
}

/// Accumulates weighted quadrature points.
#[derive(Default)]
struct Sum {
    w: f64,
    first: V3,
}

impl Sum {
    fn add(&mut self, w: f64, p: V3) {
        self.w += w;
        self.first = add(self.first, scale(p, w));
    }

    /// The total and its centroid; the plain average when the total is zero.
    fn finish(self, corners: &[V3]) -> (f64, V3) {
        let c = if self.w != 0.0 {
            scale(self.first, 1.0 / self.w)
        } else {
            scale(
                corners.iter().fold([0.0; 3], |s, &p| add(s, p)),
                1.0 / corners.len() as f64,
            )
        };
        (self.w, c)
    }
}

fn weighted(points: &[V3], shape: &[f64]) -> V3 {
    points
        .iter()
        .zip(shape)
        .fold([0.0; 3], |s, (&p, &n)| add(s, scale(p, n)))
}

fn surface(p: &[V3]) -> Option<(f64, V3)> {
    let mut sum = Sum::default();
    match p.len() {
        3 => {
            let c = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
            sum.add(norm(area_vector(p)?), c);
        }
        4 => {
            let mean = area_vector(p)?;
            let g = 0.6_f64.sqrt();
            let rule = [(-g, 5.0 / 9.0), (0.0, 8.0 / 9.0), (g, 5.0 / 9.0)];
            for (u, wu) in rule {
                for (v, wv) in rule {
                    let mut n = [0.0; 4];
                    let mut du = [0.0; 4];
                    let mut dv = [0.0; 4];
                    for (i, (a, b)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .into_iter()
                        .enumerate()
                    {
                        n[i] = 0.25 * (1.0 + a * u) * (1.0 + b * v);
                        du[i] = 0.25 * a * (1.0 + b * v);
                        dv[i] = 0.25 * b * (1.0 + a * u);
                    }
                    let j = cross(weighted(p, &du), weighted(p, &dv));
                    // A negative sign marks the folded-back part of a concave quadrilateral.
                    let sign = if dot(j, mean) < 0.0 { -1.0 } else { 1.0 };
                    sum.add(sign * norm(j) * wu * wv, weighted(p, &n));
                }
            }
        }
        _ => return None,
    }
    Some(sum.finish(p))
}

/// Volume and centroid by Gauss quadrature of the isoparametric linear solid,
/// with rules high enough to be exact.
fn solid(p: &[V3]) -> Option<(f64, V3)> {
    let det = |a: V3, b: V3, c: V3| dot(a, cross(b, c));
    let g = 1.0 / 3.0_f64.sqrt();
    let mut sum = Sum::default();
    match p.len() {
        4 => {
            let v = det(sub(p[1], p[0]), sub(p[2], p[0]), sub(p[3], p[0])) / 6.0;
            sum.add(v, scale(add(add(p[0], p[1]), add(p[2], p[3])), 0.25));
        }
        6 => {
            let (a, b) = (1.0 / 6.0, 2.0 / 3.0);
            for (r, s) in [(a, a), (b, a), (a, b)] {
                for t in [-g, g] {
                    let l = [1.0 - r - s, r, s];
                    let (lo, hi) = (0.5 * (1.0 - t), 0.5 * (1.0 + t));
                    let n = [
                        l[0] * lo,
                        l[1] * lo,
                        l[2] * lo,
                        l[0] * hi,
                        l[1] * hi,
                        l[2] * hi,
                    ];
                    let dr = [-lo, lo, 0.0, -hi, hi, 0.0];
                    let ds = [-lo, 0.0, lo, -hi, 0.0, hi];
                    let dt = [
                        -0.5 * l[0],
                        -0.5 * l[1],
                        -0.5 * l[2],
                        0.5 * l[0],
                        0.5 * l[1],
                        0.5 * l[2],
                    ];
                    let j = det(weighted(p, &dr), weighted(p, &ds), weighted(p, &dt));
                    // Triangle weight 1/6, line weight 1.
                    sum.add(j / 6.0, weighted(p, &n));
                }
            }
        }
        8 => {
            const C: [V3; 8] = [
                [-1.0, -1.0, -1.0],
                [1.0, -1.0, -1.0],
                [1.0, 1.0, -1.0],
                [-1.0, 1.0, -1.0],
                [-1.0, -1.0, 1.0],
                [1.0, -1.0, 1.0],
                [1.0, 1.0, 1.0],
                [-1.0, 1.0, 1.0],
            ];
            for u in [-g, g] {
                for v in [-g, g] {
                    for w in [-g, g] {
                        let mut n = [0.0; 8];
                        let mut d = [[0.0; 8]; 3];
                        for (i, c) in C.iter().enumerate() {
                            let f = [1.0 + c[0] * u, 1.0 + c[1] * v, 1.0 + c[2] * w];
                            n[i] = 0.125 * f[0] * f[1] * f[2];
                            d[0][i] = 0.125 * c[0] * f[1] * f[2];
                            d[1][i] = 0.125 * c[1] * f[0] * f[2];
                            d[2][i] = 0.125 * c[2] * f[0] * f[1];
                        }
                        sum.add(
                            det(weighted(p, &d[0]), weighted(p, &d[1]), weighted(p, &d[2])),
                            weighted(p, &n),
                        );
                    }
                }
            }
        }
        _ => return None,
    }
    Some(sum.finish(p))
}

/// The two ends of a line element including its offsets, which are given in
/// each end node's displacement system.
pub(crate) fn line_ends(
    model: &Model,
    frames: &Frames,
    element: &Element,
    positions: &BTreeMap<Id, V3>,
) -> Option<[V3; 2]> {
    let ids = [*element.nodes.first()?, *element.nodes.get(1)?];
    let mut ends = [*positions.get(&ids[0])?, *positions.get(&ids[1])?];
    if let ElementExtra::Line {
        offset_a, offset_b, ..
    } = &element.extra
    {
        for (k, offset) in [*offset_a, *offset_b].into_iter().enumerate() {
            if offset != [0.0; 3] {
                let out_cs = model.nodes.get(&ids[k])?.out_cs;
                ends[k] = add(ends[k], frames.vector_to_basic(out_cs, ends[k], offset)?);
            }
        }
    }
    Some(ends)
}

/// Element axes `[x, y, z]` in basic of a Bar, Beam or Bush: x from end A to
/// end B (offsets included), y in the plane of x and the orientation vector,
/// z = x cross y. A vector orientation is read in end A's displacement system;
/// a node orientation points from end A's node to that node. `None` without a
/// usable orientation, or when it is parallel to the axis.
pub fn bar_frame(
    model: &Model,
    frames: &Frames,
    element: &Element,
    positions: &BTreeMap<Id, V3>,
) -> Option<[V3; 3]> {
    let ElementExtra::Line { orient, .. } = &element.extra else {
        return None;
    };
    let [a, b] = line_ends(model, frames, element, positions)?;
    let x = unit(sub(b, a))?;
    let node_a = *element.nodes.first()?;
    let v = match orient {
        Orient::Vector(v) => frames.vector_to_basic(
            model.nodes.get(&node_a)?.out_cs,
            *positions.get(&node_a)?,
            *v,
        )?,
        Orient::Node(n) => sub(*positions.get(n)?, *positions.get(&node_a)?),
    };
    let across = sub(v, scale(x, dot(v, x)));
    if norm(across) <= 1e-10 * norm(v) {
        return None;
    }
    let y = unit(across)?;
    Some([x, y, cross(x, y)])
}

/// Nastran element coordinate system `[x, y, z]` in basic. Triangles: x along
/// G1 to G2, z the normal. Quadrilaterals: z normal to both diagonals, x and y
/// along the bisectors of the angles between them. Tria6 and Quad8 are treated
/// by their corners, which is exact when they are flat with straight edges.
pub fn shell_frame(element: &Element, positions: &BTreeMap<Id, V3>) -> Option<[V3; 3]> {
    if element.kind.shape() != Shape::Surface {
        return None;
    }
    match *corner_points(element, positions)?.as_slice() {
        [a, b, c] => {
            let x = unit(sub(b, a))?;
            let z = unit(cross(sub(b, a), sub(c, a)))?;
            Some([x, cross(z, x), z])
        }
        [a, b, c, d] => {
            let d13 = unit(sub(c, a))?;
            let d24 = unit(sub(d, b))?;
            let z = unit(cross(d13, d24))?;
            let x = unit(sub(d13, d24))?;
            Some([x, cross(z, x), z])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{assert_close, block, element, unit_solid, SOLIDS};
    use crate::types::Node;
    use ElementKind::*;

    const ALL: [ElementKind; 19] = [
        Rod, Bar, Beam, Spring, Bush, Mass, Tria3, Quad4, Tria6, Quad8, Shear, Tetra4, Tetra10,
        Penta6, Penta15, Hexa8, Hexa20, Rigid, Interp,
    ];

    #[test]
    fn tables_are_consistent() {
        for k in ALL {
            assert_eq!(k.name(), format!("{k:?}"));
            assert_eq!(k.faces().len(), k.face_rings().len(), "{k:?}");
            let corners = k.corner_count();
            for (face, ring) in k.faces().iter().zip(k.face_rings()) {
                assert!(face.iter().all(|&i| i < corners));
                let quadratic = k.node_count() != Some(corners);
                assert_eq!(
                    ring.len(),
                    face.len() * if quadratic { 2 } else { 1 },
                    "{k:?}"
                );
                let ring_corners: Vec<usize> =
                    ring.iter().copied().filter(|&i| i < corners).collect();
                assert_eq!(&ring_corners, face, "{k:?}");
            }
            for edge in k.edges() {
                assert!(edge[0] < corners && edge[1] < corners);
            }
        }
    }

    #[test]
    fn midside_nodes_sit_between_their_ring_neighbours() {
        for k in [Tetra10, Penta15, Hexa20] {
            let (e, pos) = unit_solid(k);
            for ring in k.face_rings() {
                for i in (1..ring.len()).step_by(2) {
                    let a = pos[&e.nodes[ring[i - 1]]];
                    let b = pos[&e.nodes[ring[(i + 1) % ring.len()]]];
                    assert_close(pos[&e.nodes[ring[i]]], scale(add(a, b), 0.5), 1e-14);
                }
            }
        }
    }

    #[test]
    fn solid_faces_point_outward_and_cover_each_edge_twice() {
        for k in SOLIDS {
            let (e, pos) = unit_solid(k);
            let centre = element_centroid(&e, &pos).unwrap();
            let mut directed = HashMap::new();
            for face in k.faces() {
                let p: Vec<V3> = face.iter().map(|&i| pos[&e.nodes[i]]).collect();
                let n = area_vector(&p).unwrap();
                let mid = scale(
                    p.iter().fold([0.0; 3], |s, &q| add(s, q)),
                    1.0 / p.len() as f64,
                );
                assert!(
                    dot(n, sub(mid, centre)) > 0.0,
                    "{k:?} face {face:?} points inward"
                );
                for i in 0..face.len() {
                    *directed
                        .entry((face[i], face[(i + 1) % face.len()]))
                        .or_insert(0) += 1;
                }
            }
            // A closed, consistently oriented surface uses every edge once in each direction.
            assert_eq!(directed.len(), 2 * k.edges().len(), "{k:?}");
            for edge in k.edges() {
                assert_eq!(
                    directed.get(&(edge[0], edge[1])),
                    Some(&1),
                    "{k:?} {edge:?}"
                );
                assert_eq!(
                    directed.get(&(edge[1], edge[0])),
                    Some(&1),
                    "{k:?} {edge:?}"
                );
            }
        }
    }

    #[test]
    fn measures() {
        for (k, v) in [
            (Tetra4, 1.0 / 6.0),
            (Tetra10, 1.0 / 6.0),
            (Penta6, 0.5),
            (Penta15, 0.5),
            (Hexa8, 1.0),
            (Hexa20, 1.0),
        ] {
            let (e, pos) = unit_solid(k);
            assert!(
                (element_measure(&e, &pos).unwrap() - v).abs() < 1e-14,
                "{k:?}"
            );
        }
        // A frustum: unit square base, top square of side 0.5, height 1: V = h(A1+A2+sqrt(A1 A2))/3.
        let (e, mut pos) = unit_solid(Hexa8);
        for (i, p) in [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]
            .into_iter()
            .enumerate()
        {
            pos.insert(e.nodes[4 + i], [p[0], p[1], 1.0]);
        }
        let (v, c) = measure_and_centroid(&e, &pos).unwrap();
        assert!((v - (1.0 + 0.25 + 0.5) / 3.0).abs() < 1e-14);
        // Frustum centroid height: h (A1 + 2 sqrt(A1 A2) + 3 A2) / (4 (A1 + sqrt(A1 A2) + A2)).
        assert_close(c, [0.5, 0.5, (1.0 + 1.0 + 0.75) / (4.0 * 1.75)], 1e-14);
        // A trapezium: parallel sides 4 and 2, height 3.
        let pos: BTreeMap<Id, V3> = [
            (1, [0.0, 0.0, 0.0]),
            (2, [4.0, 0.0, 0.0]),
            (3, [3.0, 3.0, 0.0]),
            (4, [1.0, 3.0, 0.0]),
        ]
        .into();
        let q = element(1, Quad4, &[1, 2, 3, 4]);
        let (a, c) = measure_and_centroid(&q, &pos).unwrap();
        assert!((a - 9.0).abs() < 1e-13);
        assert_close(c, [2.0, 3.0 * (4.0 + 2.0 * 2.0) / (3.0 * 6.0), 0.0], 1e-13);
        // A concave (arrowhead) quadrilateral of area 1.
        let pos: BTreeMap<Id, V3> = [
            (1, [0.0, 0.0, 0.0]),
            (2, [2.0, 1.0, 0.0]),
            (3, [0.0, 2.0, 0.0]),
            (4, [1.0, 1.0, 0.0]),
        ]
        .into();
        assert!((element_measure(&q, &pos).unwrap() - 1.0).abs() < 1e-13);
        let t = element(1, Tria3, &[1, 2, 3]);
        assert!((element_measure(&t, &pos).unwrap() - 2.0).abs() < 1e-13);
        let r = element(1, Rod, &[1, 3]);
        assert_eq!(element_measure(&r, &pos), Some(2.0));
        assert_eq!(element_measure(&element(1, Mass, &[1]), &pos), None);
        assert_eq!(element_measure(&element(1, Rod, &[1, 99]), &pos), None);
    }

    #[test]
    fn block_free_faces() {
        let m = block([2, 2, 2], [1.0, 1.0, 1.0]);
        let free = free_faces(&m);
        assert_eq!(free.len(), 24);
        // Every free face lies on the outside of the block and faces away from it.
        let pos = m.node_positions();
        for (id, f) in free {
            let e = &m.elements[&id];
            let p: Vec<V3> = e.kind.faces()[f]
                .iter()
                .map(|&i| pos[&e.nodes[i]])
                .collect();
            let n = unit(area_vector(&p).unwrap()).unwrap();
            let mid = scale(p.iter().fold([0.0; 3], |s, &q| add(s, q)), 0.25);
            assert!(dot(n, sub(mid, [0.5; 3])) > 0.49);
        }
    }

    #[test]
    fn free_edges_of_two_shells() {
        let mut m = Model::default();
        m.elements.insert(1, element(1, Quad4, &[1, 2, 3, 4]));
        m.elements.insert(2, element(2, Tria3, &[2, 5, 3]));
        let free = shell_free_edges(&m);
        assert_eq!(free, vec![(1, 0), (1, 2), (1, 3), (2, 0), (2, 1)]);
    }

    #[test]
    fn shell_and_bar_frames() {
        let pos: BTreeMap<Id, V3> = [
            (1, [0.0, 0.0, 0.0]),
            (2, [3.0, 0.0, 0.0]),
            (3, [3.0, 1.0, 0.0]),
            (4, [0.0, 1.0, 0.0]),
            (5, [0.0, 0.0, 2.0]),
        ]
        .into();
        let q = element(1, Quad4, &[1, 2, 3, 4]);
        let f = shell_frame(&q, &pos).unwrap();
        assert_close(f[0], [1.0, 0.0, 0.0], 1e-14);
        assert_close(f[1], [0.0, 1.0, 0.0], 1e-14);
        assert_close(shell_normal(&q, &pos).unwrap(), [0.0, 0.0, 1.0], 1e-14);
        // Skewed quadrilateral: x bisects the diagonals, not along G1-G2.
        let mut skew = pos.clone();
        skew.insert(3, [4.0, 1.0, 0.0]);
        let f = shell_frame(&q, &skew).unwrap();
        let d13 = unit([4.0, 1.0, 0.0]).unwrap();
        let d42 = unit([3.0, -1.0, 0.0]).unwrap();
        assert_close(f[0], unit(add(d13, d42)).unwrap(), 1e-14);
        let t = element(2, Tria3, &[2, 3, 1]);
        let f = shell_frame(&t, &pos).unwrap();
        assert_close(f[0], [0.0, 1.0, 0.0], 1e-14);
        assert_close(f[1], [-1.0, 0.0, 0.0], 1e-14);

        let mut m = Model::default();
        for (&id, &xyz) in &pos {
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Node::default()
                },
            );
        }
        let (frames, _) = Frames::new(&m);
        let mut bar = element(3, Bar, &[1, 2]);
        for orient in [Orient::Vector([1.0, 0.0, 5.0]), Orient::Node(5)] {
            bar.extra = ElementExtra::Line {
                orient,
                offset_a: [0.0; 3],
                offset_b: [0.0; 3],
                pins_a: Default::default(),
                pins_b: Default::default(),
            };
            let f = bar_frame(&m, &frames, &bar, &pos).unwrap();
            assert_close(f[0], [1.0, 0.0, 0.0], 1e-14);
            assert_close(f[1], [0.0, 0.0, 1.0], 1e-14);
            assert_close(f[2], [0.0, -1.0, 0.0], 1e-14);
        }
        bar.extra = ElementExtra::Line {
            orient: Orient::Vector([2.0, 0.0, 0.0]),
            offset_a: [0.0; 3],
            offset_b: [0.0; 3],
            pins_a: Default::default(),
            pins_b: Default::default(),
        };
        assert_eq!(bar_frame(&m, &frames, &bar, &pos), None);
    }
}
