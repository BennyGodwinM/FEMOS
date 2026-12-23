//! Nearness searches: closest points on element faces and a uniform grid over
//! them. Building the grid is O(F) and a query looks only at the faces of one
//! cell, so matching N points against F faces costs O(N + F) for meshes of
//! roughly even size.

use crate::vec::{add, cross, dist, dot, norm, scale, sub};
use crate::Geo;
use sf_model::assembly::FaceRef;
use sf_model::topology::Shape;
use sf_model::{Id, Model, V3};
use std::collections::{BTreeMap, HashMap};

/// Faces that would cover more cells than this are searched every time.
const MOST_CELLS: i64 = 512;

/// A face with the positions of its corner nodes.
#[derive(Clone, Debug)]
pub struct Face {
    pub at: FaceRef,
    pub nodes: Vec<Id>,
    pub points: Vec<V3>,
}

/// The closest point of a face to a point.
#[derive(Clone, Debug)]
pub struct Hit {
    /// Index into the faces searched.
    pub face: usize,
    pub point: V3,
    pub distance: f64,
    /// Interpolation weight of each corner node of the face; they add to 1 and
    /// reproduce `point`.
    pub weights: Vec<f64>,
}

/// Closest point on the triangle `abc` to `p`, with barycentric weights.
pub fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> (V3, [f64; 3]) {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let t = d1 / (d1 - d3);
        return (add(a, scale(ab, t)), [1.0 - t, t, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let t = d2 / (d2 - d6);
        return (add(a, scale(ac, t)), [1.0 - t, 0.0, t]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let t = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, scale(sub(c, b), t)), [0.0, 1.0 - t, t]);
    }
    let sum = va + vb + vc;
    if sum.abs() <= 0.0 || !sum.is_finite() {
        return (a, [1.0, 0.0, 0.0]);
    }
    let (v, w) = (vb / sum, vc / sum);
    (add(add(a, scale(ab, v)), scale(ac, w)), [1.0 - v - w, v, w])
}

/// Closest point of a polygon of 3 or 4 corners (split into triangles), or of
/// a 2 point segment.
pub fn closest_on_face(p: V3, points: &[V3]) -> Option<(V3, Vec<f64>)> {
    let n = points.len();
    if n == 2 {
        let (a, b) = (points[0], points[1]);
        let d = sub(b, a);
        let l2 = dot(d, d);
        let t = if l2 > 0.0 {
            (dot(sub(p, a), d) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        return Some((add(a, scale(d, t)), vec![1.0 - t, t]));
    }
    let mut best: Option<(f64, V3, Vec<f64>)> = None;
    for i in 1..n.checked_sub(1)? {
        let (q, w) = closest_on_triangle(p, points[0], points[i], points[i + 1]);
        let d = dist(p, q);
        if best.as_ref().is_none_or(|b| d < b.0) {
            let mut all = vec![0.0; n];
            all[0] = w[0];
            all[i] = w[1];
            all[i + 1] = w[2];
            best = Some((d, q, all));
        }
    }
    best.map(|(_, q, w)| (q, w))
}

/// Unit normal of a face by the right-hand rule, if it has an area.
pub fn face_normal(points: &[V3]) -> Option<V3> {
    let n = match points {
        [a, b, c] => cross(sub(*b, *a), sub(*c, *a)),
        [a, b, c, d] => cross(sub(*c, *a), sub(*d, *b)),
        _ => return None,
    };
    let l = norm(n);
    (l > 0.0 && l.is_finite()).then(|| scale(n, 1.0 / l))
}

/// The faces that can be connected to: every shell face, and the faces of the
/// given solids that no other given solid shares. Elements with unresolved
/// nodes are left out.
pub fn outer_faces(model: &Model, elements: impl Iterator<Item = Id>) -> Vec<Face> {
    let geo = Geo::new(model);
    let mut shells = Vec::new();
    let mut solids: BTreeMap<Vec<Id>, (u32, Face)> = BTreeMap::new();
    for id in elements {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        let shape = e.kind.shape();
        if !matches!(shape, Shape::Surface | Shape::Solid) {
            continue;
        }
        for (i, corners) in e.kind.faces().iter().enumerate() {
            let nodes: Option<Vec<Id>> = corners.iter().map(|&k| e.nodes.get(k).copied()).collect();
            let Some(nodes) = nodes else { continue };
            let Ok(points) = geo.points(model, &nodes) else {
                continue;
            };
            let face = Face {
                at: FaceRef {
                    element: id,
                    face: u8::try_from(i).unwrap_or(0),
                },
                nodes: nodes.clone(),
                points,
            };
            if shape == Shape::Surface {
                shells.push(face);
            } else {
                let mut key = nodes;
                key.sort_unstable();
                solids.entry(key).or_insert((0, face)).0 += 1;
            }
        }
    }
    shells.extend(
        solids
            .into_values()
            .filter(|(count, _)| *count == 1)
            .map(|(_, f)| f),
    );
    shells
}

/// A uniform grid over faces.
pub struct FaceGrid {
    size: f64,
    cells: HashMap<[i64; 3], Vec<usize>>,
    large: Vec<usize>,
}

fn cell(p: V3, size: f64) -> [i64; 3] {
    p.map(|x| (x / size).floor() as i64)
}

impl FaceGrid {
    /// A grid that finds every face within `reach` of a point.
    pub fn new(faces: &[Face], reach: f64) -> FaceGrid {
        let bounds = |f: &Face| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in &f.points {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (lo, hi)
        };
        let total: f64 = faces
            .iter()
            .map(|f| {
                let (lo, hi) = bounds(f);
                (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max)
            })
            .sum();
        let mean = total / faces.len().max(1) as f64;
        let size = mean.max(reach * 2.0).max(f64::MIN_POSITIVE);
        let mut grid = FaceGrid {
            size,
            cells: HashMap::new(),
            large: Vec::new(),
        };
        for (i, f) in faces.iter().enumerate() {
            let (lo, hi) = bounds(f);
            let a = cell(lo.map(|x| x - reach), size);
            let b = cell(hi.map(|x| x + reach), size);
            let count = (0..3).fold(1_i64, |n, k| {
                n.saturating_mul(b[k].saturating_sub(a[k]).saturating_add(1))
            });
            if count > MOST_CELLS {
                grid.large.push(i);
                continue;
            }
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        grid.cells.entry([x, y, z]).or_default().push(i);
                    }
                }
            }
        }
        grid
    }

    /// Faces that may be within reach of `p`.
    pub fn candidates(&self, p: V3) -> impl Iterator<Item = usize> + '_ {
        self.cells
            .get(&cell(p, self.size))
            .into_iter()
            .flatten()
            .chain(&self.large)
            .copied()
    }

    /// The nearest face within `reach` that `accept` allows.
    pub fn nearest(
        &self,
        faces: &[Face],
        p: V3,
        reach: f64,
        mut accept: impl FnMut(&Face) -> bool,
    ) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for i in self.candidates(p) {
            let Some(f) = faces.get(i) else { continue };
            if !accept(f) {
                continue;
            }
            let Some((point, weights)) = closest_on_face(p, &f.points) else {
                continue;
            };
            let distance = dist(p, point);
            if distance <= reach && best.as_ref().is_none_or(|b| distance < b.distance) {
                best = Some(Hit {
                    face: i,
                    point,
                    distance,
                    weights,
                });
            }
        }
        best
    }
}

/// The closest point of any of the faces to `p`, however far. O(faces).
pub fn nearest_of_all(faces: &[Face], p: V3) -> Option<Hit> {
    faces
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let (point, weights) = closest_on_face(p, &f.points)?;
            Some(Hit {
                face: i,
                point,
                distance: dist(p, point),
                weights,
            })
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}
