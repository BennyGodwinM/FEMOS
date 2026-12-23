//! Element quality metrics. Definitions: docs/theory/mesh-quality.md.

use crate::vec::*;
use crate::{elements_in, Geo, Result};
use sf_model::topology::Shape;
use sf_model::{ElementKind, Id, Model, V3};

use ElementKind as K;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Quality {
    /// 1 is ideal.
    pub aspect: Option<f64>,
    /// Degrees; 0 is ideal.
    pub skew: Option<f64>,
    /// 0 is ideal; quadrilateral faces only.
    pub taper: Option<f64>,
    /// Degrees; 0 is flat; quadrilateral faces only.
    pub warp: Option<f64>,
    /// Smallest over largest Jacobian determinant; 1 is ideal, <= 0 is inverted.
    pub jacobian: Option<f64>,
    /// Smallest and largest face corner angle, degrees.
    pub min_angle: Option<f64>,
    pub max_angle: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Metric {
    Aspect,
    Skew,
    Taper,
    Warp,
    Jacobian,
    MinAngle,
    MaxAngle,
}

impl Metric {
    pub const ALL: [Metric; 7] = [
        Metric::Aspect,
        Metric::Skew,
        Metric::Taper,
        Metric::Warp,
        Metric::Jacobian,
        Metric::MinAngle,
        Metric::MaxAngle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Metric::Aspect => "Aspect Ratio",
            Metric::Skew => "Skew Angle",
            Metric::Taper => "Taper",
            Metric::Warp => "Warp Angle",
            Metric::Jacobian => "Jacobian Ratio",
            Metric::MinAngle => "Min Interior Angle",
            Metric::MaxAngle => "Max Interior Angle",
        }
    }

    pub fn of(self, q: &Quality) -> Option<f64> {
        match self {
            Metric::Aspect => q.aspect,
            Metric::Skew => q.skew,
            Metric::Taper => q.taper,
            Metric::Warp => q.warp,
            Metric::Jacobian => q.jacobian,
            Metric::MinAngle => q.min_angle,
            Metric::MaxAngle => q.max_angle,
        }
    }

    /// Whether smaller values are worse.
    pub fn low_is_bad(self) -> bool {
        matches!(self, Metric::Jacobian | Metric::MinAngle)
    }
}

/// The limit of each metric; an element beyond it fails.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Thresholds {
    pub aspect: f64,
    pub skew: f64,
    pub taper: f64,
    pub warp: f64,
    pub jacobian: f64,
    pub min_angle: f64,
    pub max_angle: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            aspect: 5.0,
            skew: 60.0,
            taper: 0.5,
            warp: 10.0,
            jacobian: 0.5,
            min_angle: 30.0,
            max_angle: 150.0,
        }
    }
}

impl Thresholds {
    pub fn limit(&self, m: Metric) -> f64 {
        match m {
            Metric::Aspect => self.aspect,
            Metric::Skew => self.skew,
            Metric::Taper => self.taper,
            Metric::Warp => self.warp,
            Metric::Jacobian => self.jacobian,
            Metric::MinAngle => self.min_angle,
            Metric::MaxAngle => self.max_angle,
        }
    }

    pub fn fails(&self, m: Metric, value: f64) -> bool {
        let tiny = 1e-9 * (1.0 + value.abs());
        if m.low_is_bad() {
            value < self.limit(m) - tiny
        } else {
            value > self.limit(m) + tiny
        }
    }
}

// ----------------------------------------------------------- shape functions

/// Natural coordinates of the corners of the square and the cube.
const SQUARE: [V3; 4] = [
    [-1.0, -1.0, 0.0],
    [1.0, -1.0, 0.0],
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
];
const CUBE: [V3; 8] = [
    [-1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0],
    [1.0, 1.0, -1.0],
    [-1.0, 1.0, -1.0],
    [-1.0, -1.0, 1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
    [-1.0, 1.0, 1.0],
];
const TRI: [V3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
const TET: [V3; 4] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
];
const PENTA: [V3; 6] = [
    [0.0, 0.0, -1.0],
    [1.0, 0.0, -1.0],
    [0.0, 1.0, -1.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
];

fn natural(kind: ElementKind) -> &'static [V3] {
    match kind {
        K::Tria3 | K::Tria6 => &TRI,
        K::Quad4 | K::Quad8 | K::Shear => &SQUARE,
        K::Tetra4 | K::Tetra10 => &TET,
        K::Penta6 | K::Penta15 => &PENTA,
        K::Hexa8 | K::Hexa20 => &CUBE,
        _ => &[],
    }
}

/// Shape function values at natural point `x`, in element node order.
fn shape_functions(kind: ElementKind, x: V3, out: &mut Vec<f64>) {
    out.clear();
    let [r, s, t] = x;
    let edges = crate::topo::mid_edges(kind);
    match kind {
        K::Tria3 => out.extend([1.0 - r - s, r, s]),
        K::Tria6 | K::Tetra10 => {
            let l = if kind == K::Tria6 {
                [1.0 - r - s, r, s, 0.0]
            } else {
                [1.0 - r - s - t, r, s, t]
            };
            let n = kind.corner_count();
            out.extend(l.iter().take(n).map(|&l| l * (2.0 * l - 1.0)));
            out.extend(edges.iter().map(|&[a, b]| 4.0 * l[a] * l[b]));
        }
        K::Tetra4 => out.extend([1.0 - r - s - t, r, s, t]),
        K::Quad4 | K::Shear => out.extend(
            SQUARE
                .iter()
                .map(|c| 0.25 * (1.0 + r * c[0]) * (1.0 + s * c[1])),
        ),
        K::Hexa8 => out.extend(
            CUBE.iter()
                .map(|c| 0.125 * (1.0 + r * c[0]) * (1.0 + s * c[1]) * (1.0 + t * c[2])),
        ),
        K::Quad8 | K::Hexa20 => {
            let corners = natural(kind);
            let solid = kind == K::Hexa20;
            let factor = |p: V3, c: V3| -> f64 {
                let axes = if solid { 3 } else { 2 };
                (0..axes)
                    .map(|a| {
                        if c[a] == 0.0 {
                            1.0 - p[a] * p[a]
                        } else {
                            1.0 + p[a] * c[a]
                        }
                    })
                    .product()
            };
            for c in corners {
                let sum = r * c[0] + s * c[1] + if solid { t * c[2] - 2.0 } else { -1.0 };
                out.push(factor(x, *c) * sum * if solid { 0.125 } else { 0.25 });
            }
            for &[a, b] in edges {
                let (Some(&pa), Some(&pb)) = (corners.get(a), corners.get(b)) else {
                    continue;
                };
                out.push(factor(x, mid(pa, pb)) * if solid { 0.25 } else { 0.5 });
            }
        }
        K::Penta6 => {
            let l = [1.0 - r - s, r, s];
            out.extend(l.map(|l| l * 0.5 * (1.0 - t)));
            out.extend(l.map(|l| l * 0.5 * (1.0 + t)));
        }
        K::Penta15 => {
            let l = [1.0 - r - s, r, s];
            for z in [-1.0, 1.0] {
                out.extend(
                    l.map(|l| 0.5 * l * (2.0 * l - 1.0) * (1.0 + z * t) - 0.5 * l * (1.0 - t * t)),
                );
            }
            for &[a, b] in edges {
                out.push(if b == a + 3 {
                    l[a] * (1.0 - t * t)
                } else {
                    let z = if a >= 3 { 1.0 } else { -1.0 };
                    2.0 * l[a % 3] * l[b % 3] * (1.0 + z * t)
                });
            }
        }
        _ => {}
    }
}

/// Derivatives of position along the natural coordinates at `x`. The shape
/// functions are low-order polynomials, so a central difference is accurate.
fn tangents(kind: ElementKind, points: &[V3], x: V3) -> [V3; 3] {
    const H: f64 = 1e-5;
    let mut out = [[0.0; 3]; 3];
    let (mut a, mut b) = (Vec::with_capacity(20), Vec::with_capacity(20));
    for (axis, d) in out.iter_mut().enumerate() {
        let (mut hi, mut lo) = (x, x);
        hi[axis] += H;
        lo[axis] -= H;
        shape_functions(kind, hi, &mut a);
        shape_functions(kind, lo, &mut b);
        for ((p, u), v) in points.iter().zip(&a).zip(&b) {
            *d = add(*d, scale(*p, (u - v) / (2.0 * H)));
        }
    }
    out
}

/// Jacobian ratio over the corners and the centre.
fn jacobian_ratio(kind: ElementKind, points: &[V3]) -> Option<f64> {
    let corners = natural(kind);
    if corners.is_empty() {
        return None;
    }
    let solid = kind.shape() == Shape::Solid;
    let normal = if solid {
        [0.0; 3]
    } else {
        unit(area_vector(points.get(..corners.len())?))?
    };
    let mut low = f64::INFINITY;
    let mut largest = 0.0_f64;
    for x in corners.iter().copied().chain([mean(corners)]) {
        let [a, b, c] = tangents(kind, points, x);
        let j = if solid {
            dot(cross(a, b), c)
        } else {
            dot(cross(a, b), normal)
        };
        low = low.min(j);
        largest = largest.max(j.abs());
    }
    let size = points
        .iter()
        .map(|p| dist(*p, points[0]))
        .fold(0.0, f64::max);
    if largest <= 1e-12 * size.powi(if solid { 3 } else { 2 }) || !largest.is_finite() {
        return Some(0.0);
    }
    Some(low / largest)
}

// ------------------------------------------------------------------- metrics

fn face_angles(p: &[V3]) -> Option<(f64, f64)> {
    let n = unit(area_vector(p))?;
    let count = p.len();
    let (mut lo, mut hi) = (f64::INFINITY, 0.0_f64);
    for i in 0..count {
        let a = sub(p[(i + 1) % count], p[i]);
        let b = sub(p[(i + count - 1) % count], p[i]);
        if norm(a) == 0.0 || norm(b) == 0.0 {
            return None;
        }
        let mut angle = dot(cross(a, b), n).atan2(dot(a, b)).to_degrees();
        if angle < 0.0 {
            angle += 360.0;
        }
        lo = lo.min(angle);
        hi = hi.max(angle);
    }
    Some((lo, hi))
}

fn acute(a: V3, b: V3) -> f64 {
    let t = angle(a, b);
    t.min(180.0 - t)
}

fn face_skew(p: &[V3]) -> Option<f64> {
    match *p {
        [a, b, c] => {
            let mut worst = 90.0_f64;
            for (v, o1, o2) in [(a, b, c), (b, c, a), (c, a, b)] {
                let median = sub(mid(o1, o2), v);
                let across = sub(o2, o1);
                if norm(median) == 0.0 || norm(across) == 0.0 {
                    return None;
                }
                worst = worst.min(acute(median, across));
            }
            Some(90.0 - worst)
        }
        [a, b, c, d] => {
            let u = sub(mid(b, c), mid(d, a));
            let v = sub(mid(c, d), mid(a, b));
            (norm(u) > 0.0 && norm(v) > 0.0).then(|| 90.0 - acute(u, v))
        }
        _ => None,
    }
}

fn face_taper(p: &[V3]) -> Option<f64> {
    let [a, b, c, d] = *p else { return None };
    let tri = |x: V3, y: V3, z: V3| 0.5 * norm(cross(sub(y, x), sub(z, x)));
    let areas = [tri(a, b, c), tri(a, c, d), tri(a, b, d), tri(b, c, d)];
    let mean = areas.iter().sum::<f64>() / 4.0;
    (mean > 0.0).then(|| areas.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max) / mean)
}

fn face_warp(p: &[V3]) -> Option<f64> {
    let [a, b, c, d] = *p else { return None };
    let n = |x: V3, y: V3, z: V3| cross(sub(y, x), sub(z, x));
    Some(angle(n(a, b, c), n(a, c, d)).max(angle(n(a, b, d), n(b, c, d))))
}

fn aspect(kind: ElementKind, c: &[V3]) -> Option<f64> {
    match kind.shape() {
        Shape::Surface => match *c {
            [a, b, d] => {
                let longest = dist(a, b).max(dist(b, d)).max(dist(d, a));
                let area = 0.5 * norm(cross(sub(b, a), sub(d, a)));
                (area > 0.0).then(|| longest * longest / (2.0 * area) * 3f64.sqrt() / 2.0)
            }
            [a, b, d, e] => {
                let u = dist(mid(b, d), mid(e, a));
                let v = dist(mid(d, e), mid(a, b));
                (u.min(v) > 0.0).then(|| u.max(v) / u.min(v))
            }
            _ => None,
        },
        _ => {
            let lengths = kind
                .edges()
                .iter()
                .filter_map(|&[a, b]| Some(dist(*c.get(a)?, *c.get(b)?)));
            let (lo, hi) = lengths.fold((f64::INFINITY, 0.0_f64), |(lo, hi), l| {
                (lo.min(l), hi.max(l))
            });
            (lo > 0.0 && lo.is_finite()).then(|| hi / lo)
        }
    }
}

/// The metrics of one shell, shear panel or solid from its node positions in
/// element order. `None` for other kinds or a wrong number of points.
pub fn element_quality(kind: ElementKind, points: &[V3]) -> Option<Quality> {
    if !matches!(kind.shape(), Shape::Surface | Shape::Solid)
        || Some(points.len()) != kind.node_count()
    {
        return None;
    }
    let corners = points.get(..kind.corner_count())?;
    let mut q = Quality {
        aspect: aspect(kind, corners),
        jacobian: jacobian_ratio(kind, points),
        ..Quality::default()
    };
    let worst = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    for face in kind.faces() {
        let p: Vec<V3> = face
            .iter()
            .filter_map(|&i| corners.get(i).copied())
            .collect();
        q.skew = worst(q.skew, face_skew(&p));
        q.taper = worst(q.taper, face_taper(&p));
        q.warp = worst(q.warp, face_warp(&p));
        if let Some((lo, hi)) = face_angles(&p) {
            q.min_angle = Some(q.min_angle.map_or(lo, |v: f64| v.min(lo)));
            q.max_angle = worst(q.max_angle, Some(hi));
        }
    }
    Some(q)
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct QualityReport {
    /// Every shell and solid examined, in id order.
    pub values: Vec<(Id, Quality)>,
    /// For each metric of [`Metric::ALL`], the elements beyond its threshold.
    pub failed: [Vec<Id>; 7],
    /// Elements whose nodes could not be found.
    pub unreadable: Vec<Id>,
}

impl QualityReport {
    /// Every element that fails any metric, in id order.
    pub fn offenders(&self) -> Vec<Id> {
        let mut out: Vec<Id> = self.failed.iter().flatten().copied().collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The worst value of a metric over the elements that have it.
    pub fn worst(&self, m: Metric) -> Option<(Id, f64)> {
        let mut out: Option<(Id, f64)> = None;
        for (id, q) in &self.values {
            let Some(v) = m.of(q) else { continue };
            if out.is_none_or(|(_, w)| if m.low_is_bad() { v < w } else { v > w }) {
                out = Some((*id, v));
            }
        }
        out
    }
}

/// Quality of the given elements (all when `None`).
pub fn check(model: &Model, elements: Option<&[Id]>, limits: &Thresholds) -> Result<QualityReport> {
    let geo = Geo::new(model);
    let mut out = QualityReport::default();
    for id in elements_in(model, elements)? {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        if !matches!(e.kind.shape(), Shape::Surface | Shape::Solid) {
            continue;
        }
        let Some(q) = geo
            .points(model, &e.nodes)
            .ok()
            .and_then(|p| element_quality(e.kind, &p))
        else {
            out.unreadable.push(id);
            continue;
        };
        for (slot, m) in out.failed.iter_mut().zip(Metric::ALL) {
            if m.of(&q).is_some_and(|v| limits.fails(m, v)) {
                slot.push(id);
            }
        }
        out.values.push((id, q));
    }
    Ok(out)
}
