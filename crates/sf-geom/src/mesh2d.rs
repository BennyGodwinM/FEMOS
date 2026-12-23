//! Meshing in the plane: a free mesher (front-advancing point placement,
//! constrained Delaunay triangulation, pairing into quads and smoothing) and
//! mapped meshing of three- and four-sided regions. Method and limits:
//! `docs/GEOMETRY.md`.

use crate::vec::{add, lerp, scale, sub};
use crate::{degenerate, invalid, GeomError, Result, V3};
use spade::{ConstrainedDelaunayTriangulation, HierarchyHintGenerator, Point2, Triangulation as _};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

pub type P2 = [f64; 2];
type Cdt = ConstrainedDelaunayTriangulation<Point2<f64>, (), (), (), HierarchyHintGenerator<f64>>;

fn d2(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn orient(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn segment_distance(p: P2, a: P2, b: P2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    d2(p, [a[0] + t * dx, a[1] + t * dy])
}

fn crosses(q: P2, a: P2, b: P2) -> bool {
    (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
}

/// Whether `q` is inside the region the segments bound (even-odd rule).
pub fn inside(q: P2, segments: &[(P2, P2)]) -> bool {
    segments.iter().filter(|s| crosses(q, s.0, s.1)).count() % 2 == 1
}

fn segments_of(loops: &[Vec<P2>]) -> Vec<(P2, P2)> {
    loops
        .iter()
        .flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
        .collect()
}

fn bounds(loops: &[Vec<P2>]) -> (P2, P2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in loops.iter().flatten() {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}

/// Signed area of a polygon.
pub fn area(l: &[P2]) -> f64 {
    (0..l.len())
        .map(|i| {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        * 0.5
}

/// A uniform grid of buckets.
struct Buckets {
    cell: f64,
    map: HashMap<(i64, i64), Vec<u32>>,
}

impl Buckets {
    fn new(cell: f64) -> Self {
        Buckets {
            cell,
            map: HashMap::new(),
        }
    }
    fn key(&self, p: P2) -> (i64, i64) {
        (
            (p[0] / self.cell).floor() as i64,
            (p[1] / self.cell).floor() as i64,
        )
    }
    fn insert_box(&mut self, lo: P2, hi: P2, id: u32) {
        let (a, b) = (self.key(lo), self.key(hi));
        for i in a.0..=b.0 {
            for j in a.1..=b.1 {
                self.map.entry((i, j)).or_default().push(id);
            }
        }
    }
    fn near(&self, p: P2, r: f64) -> impl Iterator<Item = u32> + '_ {
        let (a, b) = (
            self.key([p[0] - r, p[1] - r]),
            self.key([p[0] + r, p[1] + r]),
        );
        (a.0..=b.0)
            .flat_map(move |i| (a.1..=b.1).map(move |j| (i, j)))
            .filter_map(move |k| self.map.get(&k))
            .flatten()
            .copied()
    }
}

fn lo_hi(a: P2, b: P2) -> (P2, P2) {
    (
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    )
}

/// Refuses loops that cross or touch themselves or each other, holes outside
/// the outer loop (`loops[outer]`) and holes within holes.
pub fn check_loops(loops: &[Vec<P2>], outer: usize) -> Result<()> {
    let (lo, hi) = bounds(loops);
    let diag = d2(lo, hi);
    if !(diag > 0.0 && diag.is_finite()) {
        return degenerate("the boundary has no size");
    }
    let eps = diag * 1e-9;
    let mut segments = Vec::new();
    for (k, l) in loops.iter().enumerate() {
        if l.len() < 3 {
            return degenerate("a boundary loop has fewer than three points");
        }
        for i in 0..l.len() {
            segments.push((l[i], l[(i + 1) % l.len()], k, i));
        }
    }
    let mean = segments.iter().map(|s| d2(s.0, s.1)).sum::<f64>() / segments.len() as f64;
    let mut grid = Buckets::new(mean.max(diag / 500.0));
    for (n, s) in segments.iter().enumerate() {
        let (a, b) = lo_hi(s.0, s.1);
        grid.insert_box(a, b, n as u32);
    }
    let touch = |p: P2, a: P2, b: P2| segment_distance(p, a, b) <= eps;
    for cell in grid.map.values() {
        for (x, &i) in cell.iter().enumerate() {
            for &j in &cell[x + 1..] {
                let (a, b) = (segments[i as usize], segments[j as usize]);
                let n = loops[a.2].len();
                let next = a.2 == b.2 && (a.3 + 1) % n == b.3;
                let previous = a.2 == b.2 && (b.3 + 1) % n == a.3;
                let bad = if next {
                    // Neighbours may only share their joint.
                    touch(b.1, a.0, a.1) || touch(a.0, b.0, b.1)
                } else if previous {
                    touch(a.1, b.0, b.1) || touch(b.0, a.0, a.1)
                } else {
                    let (o1, o2) = (orient(a.0, a.1, b.0), orient(a.0, a.1, b.1));
                    let (o3, o4) = (orient(b.0, b.1, a.0), orient(b.0, b.1, a.1));
                    (o1 * o2 < 0.0 && o3 * o4 < 0.0)
                        || touch(b.0, a.0, a.1)
                        || touch(b.1, a.0, a.1)
                        || touch(a.0, b.0, b.1)
                        || touch(a.1, b.0, b.1)
                };
                if bad {
                    let at = a.0;
                    return invalid(format!(
                        "the boundary crosses or touches itself near ({:.6}, {:.6}) in the surface plane",
                        at[0], at[1]
                    ));
                }
            }
        }
    }
    let outline = segments_of(&loops[outer..=outer]);
    for (k, l) in loops.iter().enumerate() {
        if k == outer {
            continue;
        }
        if !inside(l[0], &outline) {
            return invalid("a loop lies outside the outer boundary; make it a surface of its own");
        }
        for (j, other) in loops.iter().enumerate() {
            if j != k && j != outer && inside(l[0], &segments_of(std::slice::from_ref(other))) {
                return invalid("a hole lies inside another hole");
            }
        }
    }
    Ok(())
}

fn snapped(v: f64) -> f64 {
    if v.abs() < 1e-40 {
        0.0
    } else {
        v
    }
}

fn build_cdt(points: &[P2], edges: &[(u32, u32)]) -> Result<Cdt> {
    let mut cdt = Cdt::new();
    let mut handles = Vec::with_capacity(points.len());
    for p in points {
        let h = cdt
            // spade refuses values that are tiny but not zero.
            .insert(Point2::new(snapped(p[0]), snapped(p[1])))
            .map_err(|e| GeomError::Degenerate(format!("cannot triangulate: {e}")))?;
        handles.push(h);
    }
    if cdt.num_vertices() != points.len() {
        return degenerate("two boundary points coincide");
    }
    for &(a, b) in edges {
        let (a, b) = (handles[a as usize], handles[b as usize]);
        if !cdt.can_add_constraint(a, b) {
            return degenerate("the boundary crosses itself; use a smaller element size");
        }
        cdt.add_constraint(a, b);
    }
    Ok(cdt)
}

/// The triangles inside the constraint edges, counter-clockwise: those an odd
/// number of boundaries away from outside.
fn inner_triangles(cdt: &Cdt) -> Vec<[u32; 3]> {
    let n = cdt.num_all_faces();
    let mut depth = vec![u32::MAX; n];
    let mut queue = VecDeque::new();
    let outer = cdt.outer_face().fix().index();
    depth[outer] = 0;
    queue.push_back(cdt.outer_face().fix());
    // 0-1 breadth first: crossing a constraint adds one.
    while let Some(f) = queue.pop_front() {
        let here = depth[f.index()];
        let edges: Vec<_> = match cdt.face(f).as_inner() {
            Some(face) => face.adjacent_edges().to_vec(),
            None => cdt.convex_hull().map(|e| e.rev()).collect(),
        };
        for e in edges {
            // Hull edges of the outer face point either way; take the other side.
            let mut other = e.rev().face().fix();
            if other == f {
                other = e.face().fix();
            }
            let step = u32::from(e.as_undirected().is_constraint_edge());
            if here + step < depth[other.index()] {
                depth[other.index()] = here + step;
                if step == 0 {
                    queue.push_front(other);
                } else {
                    queue.push_back(other);
                }
            }
        }
    }
    cdt.inner_faces()
        .filter(|f| depth[f.fix().index()] % 2 == 1)
        .map(|f| f.vertices().map(|v| v.fix().index() as u32))
        .collect()
}

fn loop_edges(loops: &[Vec<P2>]) -> (Vec<P2>, Vec<(u32, u32)>) {
    let mut points = Vec::new();
    let mut edges = Vec::new();
    for l in loops {
        let first = points.len() as u32;
        let n = l.len() as u32;
        points.extend_from_slice(l);
        edges.extend((0..n).map(|i| (first + i, first + (i + 1) % n)));
    }
    (points, edges)
}

/// Triangles filling the loops, using only their points (for display).
pub fn triangulate(loops: &[Vec<P2>]) -> Result<(Vec<P2>, Vec<[u32; 3]>)> {
    let (points, edges) = loop_edges(loops);
    let cdt = build_cdt(&points, &edges)?;
    Ok((points, inner_triangles(&cdt)))
}

/// Triangles filling the loops with the extra interior points inner; the
/// points come back with the loop points first.
pub fn triangulate_with(loops: &[Vec<P2>], inner: &[P2]) -> Result<(Vec<P2>, Vec<[u32; 3]>)> {
    check_loops(loops, 0)?;
    let (mut points, edges) = loop_edges(loops);
    points.extend_from_slice(inner);
    let cdt = build_cdt(&points, &edges)?;
    Ok((points, inner_triangles(&cdt)))
}

/// Choices of the free mesher.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FreeOptions {
    /// Element edge length in the interior.
    pub size: f64,
    /// How fast elements may grow away from a finer boundary (1.0 = not at all).
    pub growth: f64,
    /// Pair triangles into quadrilaterals.
    pub quads: bool,
    /// Lowest quality a pair may have to become a quad: 1 - the largest
    /// departure of a corner from 90 degrees over 90.
    pub quad_quality: f64,
    pub smoothing: u32,
    /// Most nodes; the mesher stops adding them there and says so.
    pub max_points: usize,
}

impl Default for FreeOptions {
    fn default() -> Self {
        FreeOptions {
            size: 1.0,
            growth: 1.25,
            quads: true,
            quad_quality: 0.35,
            smoothing: 4,
            max_points: 2_000_000,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Mesh2 {
    /// The boundary points first, in loop order, then interior points.
    pub points: Vec<P2>,
    pub triangles: Vec<[u32; 3]>,
    pub quads: Vec<[u32; 4]>,
    /// The node limit stopped the point placement early.
    pub capped: bool,
}

/// Places interior points by marching from the boundary.
fn place(loops: &[Vec<P2>], o: &FreeOptions, capped: &mut bool) -> Vec<P2> {
    let (lo, hi) = bounds(loops);
    let diag = d2(lo, hi);
    let segments = segments_of(loops);
    let mut lengths: Vec<f64> = segments.iter().map(|s| d2(s.0, s.1)).collect();
    lengths.sort_by(f64::total_cmp);
    let typical = lengths[lengths.len() / 2].min(o.size).max(diag / 3000.0);
    let mut walls = Buckets::new(typical);
    let mut rows: HashMap<i64, Vec<u32>> = HashMap::new();
    let row = |y: f64| (y / typical).floor() as i64;
    for (i, s) in segments.iter().enumerate() {
        let (a, b) = lo_hi(s.0, s.1);
        walls.insert_box(a, b, i as u32);
        for r in row(a[1])..=row(b[1]) {
            rows.entry(r).or_default().push(i as u32);
        }
    }
    let inside = |q: P2| {
        rows.get(&row(q[1])).is_some_and(|list| {
            list.iter()
                .filter(|&&i| crosses(q, segments[i as usize].0, segments[i as usize].1))
                .count()
                % 2
                == 1
        })
    };

    let mut points: Vec<P2> = Vec::new();
    // Size and direction of the lattice at each point.
    let mut front: Vec<(f64, f64)> = Vec::new();
    let mut near = Buckets::new(typical);
    let mut queue = BinaryHeap::new();
    for l in loops {
        for i in 0..l.len() {
            let (prev, p, next) = (l[(i + l.len() - 1) % l.len()], l[i], l[(i + 1) % l.len()]);
            let h = (0.5 * (d2(prev, p) + d2(p, next))).min(o.size);
            let direction = (next[1] - p[1]).atan2(next[0] - p[0]);
            near.insert_box(p, p, points.len() as u32);
            queue.push(Reverse((h.to_bits(), points.len())));
            points.push(p);
            front.push((h, direction));
        }
    }
    let boundary = points.len();
    let arms = if o.quads { 4 } else { 6 };
    while let Some(Reverse((_, i))) = queue.pop() {
        let (h, direction) = front[i];
        let step = (h * o.growth.max(1.0)).min(o.size);
        let from = points[i];
        for k in 0..arms {
            let angle = direction + std::f64::consts::TAU * f64::from(k) / f64::from(arms);
            let q = [from[0] + step * angle.cos(), from[1] + step * angle.sin()];
            if !inside(q) {
                continue;
            }
            let apart = 0.7 * step;
            if near
                .near(q, apart)
                .any(|j| d2(points[j as usize], q) < apart)
            {
                continue;
            }
            let clear = 0.6 * step;
            if walls.near(q, clear).any(|j| {
                segment_distance(q, segments[j as usize].0, segments[j as usize].1) < clear
            }) {
                continue;
            }
            if points.len() >= o.max_points {
                *capped = true;
                return points.split_off(boundary);
            }
            near.insert_box(q, q, points.len() as u32);
            queue.push(Reverse((step.to_bits(), points.len())));
            points.push(q);
            front.push((step, direction));
        }
    }
    points.split_off(boundary)
}

/// 1 for an equilateral triangle, 0 for a flat one, negative when inverted.
fn tri_quality(a: P2, b: P2, c: P2) -> f64 {
    let l = d2(a, b).powi(2) + d2(b, c).powi(2) + d2(c, a).powi(2);
    if l > 0.0 {
        2.0 * 3f64.sqrt() * orient(a, b, c) / l
    } else {
        0.0
    }
}

/// 1 for a rectangle; negative when not convex and counter-clockwise.
pub fn quad_quality(p: [P2; 4]) -> f64 {
    let mut worst = 1.0f64;
    for i in 0..4 {
        let (a, o, b) = (p[(i + 1) % 4], p[i], p[(i + 3) % 4]);
        let (u, v) = ([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
        let cross = u[0] * v[1] - u[1] * v[0];
        if !(cross > 0.0) {
            return -1.0;
        }
        let angle = cross.atan2(u[0] * v[0] + u[1] * v[1]).to_degrees();
        worst = worst.min(1.0 - (angle - 90.0).abs() / 90.0);
    }
    worst
}

fn quality_of(points: &[P2], e: &[u32]) -> f64 {
    let p = |i: usize| points[e[i] as usize];
    match e.len() {
        3 => tri_quality(p(0), p(1), p(2)),
        _ => quad_quality([p(0), p(1), p(2), p(3)]),
    }
}

/// Moves interior points towards the middle of their neighbours, never making
/// the worst element around them bad.
fn smooth(points: &mut [P2], fixed: usize, elements: &[&[u32]], passes: u32) {
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); points.len()];
    for (k, e) in elements.iter().enumerate() {
        for &v in e.iter() {
            around[v as usize].push(k as u32);
        }
    }
    for _ in 0..passes {
        for v in fixed..points.len() {
            if around[v].is_empty() {
                continue;
            }
            let (mut sum, mut n) = ([0.0; 2], 0.0);
            for &k in &around[v] {
                let e = elements[k as usize];
                let Some(i) = e.iter().position(|&x| x as usize == v) else {
                    continue;
                };
                for j in [(i + 1) % e.len(), (i + e.len() - 1) % e.len()] {
                    let q = points[e[j] as usize];
                    sum = [sum[0] + q[0], sum[1] + q[1]];
                    n += 1.0;
                }
            }
            let worst = |points: &[P2]| {
                around[v]
                    .iter()
                    .map(|&k| quality_of(points, elements[k as usize]))
                    .fold(f64::INFINITY, f64::min)
            };
            let before = worst(points);
            let old = points[v];
            points[v] = [sum[0] / n, sum[1] / n];
            let after = worst(points);
            if !(after > 0.0 && after >= before.min(0.55)) {
                points[v] = old;
            }
        }
    }
}

/// Pairs triangles into quadrilaterals, best pairs first, then moves pairs
/// about to mop up lone triangles.
fn recombine(points: &[P2], tris: &[[u32; 3]], limit: f64) -> (Vec<[u32; 4]>, Vec<[u32; 3]>) {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::with_capacity(tris.len() * 3);
    for (t, tri) in tris.iter().enumerate() {
        for i in 0..3 {
            edges.insert((tri[i], tri[(i + 1) % 3]), t as u32);
        }
    }
    // The quad made of triangle `t` and the one across its edge `i`.
    let merged = |t: usize, i: usize, u: usize| -> Option<[u32; 4]> {
        let (a, b, c) = (tris[t][i], tris[t][(i + 1) % 3], tris[t][(i + 2) % 3]);
        let d = *tris[u].iter().find(|&&v| v != a && v != b)?;
        Some([a, d, b, c])
    };
    let mut neighbours: Vec<Vec<(usize, f64, [u32; 4])>> = vec![Vec::new(); tris.len()];
    let mut pairs = Vec::new();
    for (t, tri) in tris.iter().enumerate() {
        for i in 0..3 {
            let Some(&u) = edges.get(&(tri[(i + 1) % 3], tri[i])) else {
                continue;
            };
            let u = u as usize;
            let Some(q) = merged(t, i, u) else { continue };
            let quality = quad_quality(q.map(|v| points[v as usize]));
            if quality >= limit.max(0.0) && quality > 0.0 {
                neighbours[t].push((u, quality, q));
                if t < u {
                    pairs.push((quality, t, u));
                }
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut partner: Vec<Option<usize>> = vec![None; tris.len()];
    for (_, t, u) in pairs {
        if partner[t].is_none() && partner[u].is_none() {
            partner[t] = Some(u);
            partner[u] = Some(t);
        }
    }
    // Augmenting paths: lone t - (u = v) - lone w becomes t = u and v = w.
    for _ in 0..3 {
        for t in 0..tris.len() {
            if partner[t].is_some() {
                continue;
            }
            let found = neighbours[t].iter().find_map(|&(u, _, _)| {
                let v = partner[u]?;
                let w = neighbours[v]
                    .iter()
                    .find(|x| x.0 != u && x.0 != t && partner[x.0].is_none())?
                    .0;
                Some((u, v, w))
            });
            if let Some((u, v, w)) = found {
                partner[t] = Some(u);
                partner[u] = Some(t);
                partner[v] = Some(w);
                partner[w] = Some(v);
            }
        }
    }
    let mut quads = Vec::new();
    let mut left = Vec::new();
    for (t, p) in partner.iter().enumerate() {
        match p {
            Some(u) if t < *u => {
                if let Some(n) = neighbours[t].iter().find(|n| n.0 == *u) {
                    quads.push(n.2);
                }
            }
            Some(_) => {}
            None => left.push(tris[t]),
        }
    }
    (quads, left)
}

/// Meshes the region inside `loops` (outer first). The loop points become mesh
/// nodes unchanged; no node is added on the boundary.
pub fn free(loops: &[Vec<P2>], o: &FreeOptions) -> Result<Mesh2> {
    if !(o.size > 0.0 && o.size.is_finite()) {
        return invalid("the element size must be above zero");
    }
    if loops.is_empty()
        || loops
            .iter()
            .flatten()
            .any(|p| !p.iter().all(|v| v.is_finite()))
    {
        return degenerate("the region has no usable boundary");
    }
    let (lo, hi) = bounds(loops);
    let cells = (hi[0] - lo[0]) * (hi[1] - lo[1]) / (o.size * o.size);
    if cells > 4.0 * o.max_points as f64 {
        return invalid(format!(
            "element size {} would make about {:.0} elements; the node limit is {}",
            o.size, cells, o.max_points
        ));
    }
    check_loops(loops, 0)?;
    // Work about the middle, where rounding is smallest.
    let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let moved: Vec<Vec<P2>> = loops
        .iter()
        .map(|l| l.iter().map(|p| [p[0] - mid[0], p[1] - mid[1]]).collect())
        .collect();
    let (mut points, edges) = loop_edges(&moved);
    let fixed = points.len();
    let mut out = Mesh2::default();
    points.extend(place(&moved, o, &mut out.capped));
    let mut tris = inner_triangles(&build_cdt(&points, &edges)?);
    if o.smoothing > 0 {
        let list: Vec<&[u32]> = tris.iter().map(|t| &t[..]).collect();
        smooth(&mut points, fixed, &list, o.smoothing);
        // Delaunay again, now that the points have moved.
        tris = inner_triangles(&build_cdt(&points, &edges)?);
        let list: Vec<&[u32]> = tris.iter().map(|t| &t[..]).collect();
        smooth(&mut points, fixed, &list, o.smoothing);
    }
    if o.quads {
        let (quads, left) = recombine(&points, &tris, o.quad_quality);
        let list: Vec<&[u32]> = left
            .iter()
            .map(|t| &t[..])
            .chain(quads.iter().map(|q| &q[..]))
            .collect();
        smooth(&mut points, fixed, &list, o.smoothing);
        out.quads = quads;
        out.triangles = left;
    } else {
        out.triangles = tris;
    }
    // Interior points that fell outside every element (never expected).
    let mut used = vec![false; points.len()];
    out.triangles
        .iter()
        .flatten()
        .chain(out.quads.iter().flatten())
        .for_each(|&v| used[v as usize] = true);
    let mut map = vec![0u32; points.len()];
    for (i, p) in points.iter().enumerate() {
        if i < fixed || used[i] {
            map[i] = out.points.len() as u32;
            out.points.push([p[0] + mid[0], p[1] + mid[1]]);
        }
    }
    // Boundary points go back exactly, free of the shift's rounding.
    for (slot, p) in out.points.iter_mut().zip(loops.iter().flatten()) {
        *slot = *p;
    }
    out.triangles
        .iter_mut()
        .flatten()
        .for_each(|v| *v = map[*v as usize]);
    out.quads
        .iter_mut()
        .flatten()
        .for_each(|v| *v = map[*v as usize]);
    Ok(out)
}

/// A structured mesh. Indices are into `points`.
#[derive(Clone, Debug, Default)]
pub struct Mapped {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    pub quads: Vec<[u32; 4]>,
}

/// Arc-length fractions of a polyline's points.
fn fractions(side: &[V3]) -> Vec<f64> {
    let mut s = vec![0.0];
    for w in side.windows(2) {
        s.push(s[s.len() - 1] + crate::vec::dist(w[0], w[1]));
    }
    let total = s[s.len() - 1];
    if total > 0.0 {
        s.iter_mut().for_each(|v| *v /= total);
    }
    s
}

/// A four-sided region from its boundary nodes, walked round: `sides[0]` and
/// `sides[2]` must hold equal numbers of points, as must 1 and 3, and each
/// side starts where the one before ended. `points` is a grid of
/// `sides[0].len()` columns, row by row from side 0; its border is the input.
pub fn mapped4(sides: &[Vec<V3>; 4], quads: bool) -> Result<Mapped> {
    let (nx, ny) = (sides[0].len(), sides[1].len());
    if nx < 2 || ny < 2 || sides[2].len() != nx || sides[3].len() != ny {
        return invalid(format!(
            "mapped meshing needs equal divisions on opposite sides; they are {} and {}, {} and {}",
            nx.saturating_sub(1),
            sides[2].len().saturating_sub(1),
            ny.saturating_sub(1),
            sides[3].len().saturating_sub(1)
        ));
    }
    let bottom = &sides[0];
    let right = &sides[1];
    let top: Vec<V3> = sides[2].iter().rev().copied().collect();
    let left: Vec<V3> = sides[3].iter().rev().copied().collect();
    let (sb, st) = (fractions(bottom), fractions(&top));
    let (sl, sr) = (fractions(left.as_slice()), fractions(right));
    let c = [bottom[0], bottom[nx - 1], top[nx - 1], top[0]];
    let mut out = Mapped::default();
    out.points.reserve(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let p = if j == 0 {
                bottom[i]
            } else if j == ny - 1 {
                top[i]
            } else if i == 0 {
                left[j]
            } else if i == nx - 1 {
                right[j]
            } else {
                // Where the line joining the two marks on one pair of sides
                // meets the line joining those on the other pair.
                let denom = 1.0 - (st[i] - sb[i]) * (sr[j] - sl[j]);
                let u = (sb[i] + sl[j] * (st[i] - sb[i])) / denom;
                let v = (sl[j] + sb[i] * (sr[j] - sl[j])) / denom;
                let edges = add(lerp(bottom[i], top[i], v), lerp(left[j], right[j], u));
                let corners = lerp(lerp(c[0], c[1], u), lerp(c[3], c[2], u), v);
                sub(edges, corners)
            };
            out.points.push(p);
        }
    }
    let at = |i: usize, j: usize| (j * nx + i) as u32;
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            if quads {
                out.quads.push(q);
            } else {
                out.triangles.push([q[0], q[1], q[2]]);
                out.triangles.push([q[0], q[2], q[3]]);
            }
        }
    }
    Ok(out)
}

/// A three-sided region with the same number of divisions on each side, walked
/// round as for [`mapped4`]. With `quads`, one triangle per step stays along
/// the third side.
pub fn mapped3(sides: &[Vec<V3>; 3], quads: bool) -> Result<Mapped> {
    let n = sides[0].len().saturating_sub(1);
    if n < 1 || sides.iter().any(|s| s.len() != n + 1) {
        return invalid(format!(
            "mapped meshing of a three-sided region needs equal divisions on all sides; they are {}, {} and {}",
            n,
            sides[1].len().saturating_sub(1),
            sides[2].len().saturating_sub(1)
        ));
    }
    let [ab, bc, ca] = sides;
    let (a, b, c) = (ab[0], bc[0], ca[0]);
    let mut out = Mapped::default();
    let mut index = vec![0u32; (n + 1) * (n + 1)];
    for j in 0..=n {
        for i in 0..=n - j {
            let p = if j == 0 {
                ab[i]
            } else if i == 0 {
                ca[n - j]
            } else if i + j == n {
                bc[j]
            } else {
                let k = n - i - j;
                let (wa, wb, wc) = (
                    k as f64 / n as f64,
                    i as f64 / n as f64,
                    j as f64 / n as f64,
                );
                // Corner blend plus each side's departure from its chord.
                let departure = |side: &[V3], p: V3, q: V3, from: f64, to: f64| {
                    let s = to / (from + to);
                    let x = s * n as f64;
                    let k = (x.floor() as usize).min(n - 1);
                    let on = lerp(side[k], side[k + 1], x - k as f64);
                    scale(sub(on, lerp(p, q, s)), from + to)
                };
                let flat = add(add(scale(a, wa), scale(b, wb)), scale(c, wc));
                add(
                    add(flat, departure(ab, a, b, wa, wb)),
                    add(departure(bc, b, c, wb, wc), departure(ca, c, a, wc, wa)),
                )
            };
            index[j * (n + 1) + i] = out.points.len() as u32;
            out.points.push(p);
        }
    }
    let at = |i: usize, j: usize| index[j * (n + 1) + i];
    for j in 0..n {
        for i in 0..n - j {
            let diagonal = i + j + 1 == n;
            if quads && !diagonal {
                out.quads
                    .push([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            } else {
                out.triangles.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
                if !diagonal {
                    out.triangles
                        .push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
        }
    }
    Ok(out)
}
