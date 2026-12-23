//! Tetrahedral meshing of the region inside a closed triangulation: graded
//! interior points, Delaunay, boundary recovery, carving and quality
//! improvement. Method and limits: `docs/GEOMETRY.md`.

use crate::delaunay::{face_key, orient, triangulate_ring, Mesh, NONE};
use serde::{Deserialize, Serialize};
use sf_geom::solid::orient_outward;
use sf_geom::vec::*;
use sf_geom::V3;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Choices of the tetrahedral mesher.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TetOptions {
    /// Edge length inside.
    pub size: f64,
    /// How fast elements may grow away from a finer boundary.
    pub growth: f64,
    /// Ten-node elements, midside nodes on the curved geometry.
    pub quadratic: bool,
    /// Element size on curved faces at most this fraction of a full turn's
    /// chord (divisions of a full circle).
    pub min_circle_divisions: u32,
    /// Improvement passes; 0 leaves the Delaunay mesh.
    pub optimize_passes: u32,
    /// Tetrahedra with a smaller dihedral angle (degrees) are worked on.
    pub target_dihedral: f64,
    /// Interior points are kept this fraction of the size off the boundary.
    pub boundary_clearance: f64,
    /// Most points that may be added on the boundary to recover it.
    pub max_boundary_points: u32,
    /// Most nodes (corner nodes) of one solid.
    pub max_nodes: u32,
    /// Property of the new elements; 0 is none.
    pub pid: u32,
}

impl Default for TetOptions {
    fn default() -> Self {
        TetOptions {
            size: 1.0,
            growth: 1.35,
            quadratic: true,
            min_circle_divisions: 16,
            optimize_passes: 6,
            target_dihedral: 25.0,
            boundary_clearance: 0.55,
            max_boundary_points: 5000,
            max_nodes: 2_000_000,
            pid: 0,
        }
    }
}

impl TetOptions {
    pub fn sanitise(&mut self) {
        let d = TetOptions::default();
        if !(self.size > 0.0 && self.size.is_finite()) {
            self.size = d.size;
        }
        if !(self.growth >= 1.0 && self.growth <= 4.0) {
            self.growth = d.growth;
        }
        if !(0.0..=1.5).contains(&self.boundary_clearance) {
            self.boundary_clearance = d.boundary_clearance;
        }
        if !(0.0..=60.0).contains(&self.target_dihedral) {
            self.target_dihedral = d.target_dihedral;
        }
        self.optimize_passes = self.optimize_passes.min(50);
        self.min_circle_divisions = self.min_circle_divisions.clamp(3, 3600);
        self.max_nodes = self.max_nodes.clamp(1000, 20_000_000);
        self.max_boundary_points = self.max_boundary_points.min(1_000_000);
    }
}

/// Shape measures of a tetrahedral mesh.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct TetQuality {
    pub min_dihedral: f64,
    pub max_dihedral: f64,
    /// Longest edge over the smallest height, divided by that of the regular
    /// tetrahedron (1 is best).
    pub max_aspect: f64,
    /// Tetrahedra with a dihedral angle under 10 degrees.
    pub slivers: usize,
}

/// A point added on the boundary, between two points of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Split {
    pub point: u32,
    pub ends: [u32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct TetMesh {
    /// The input points first, then points added.
    pub points: Vec<V3>,
    pub tets: Vec<[u32; 4]>,
    /// The boundary triangles, outward, with the tag of the input triangle.
    pub boundary: Vec<([u32; 3], u32)>,
    /// Points added on the boundary, in order.
    pub splits: Vec<Split>,
    pub interior_points: usize,
    pub quality: TetQuality,
    pub warnings: Vec<String>,
}

/// The dihedral angles of a tetrahedron, degrees.
pub fn dihedrals(p: [V3; 4]) -> [f64; 6] {
    const E: [[usize; 4]; 6] = [
        [0, 1, 2, 3],
        [0, 2, 1, 3],
        [0, 3, 1, 2],
        [1, 2, 0, 3],
        [1, 3, 0, 2],
        [2, 3, 0, 1],
    ];
    E.map(|[a, b, c, d]| {
        let e = sub(p[b], p[a]);
        let (u, v) = (sub(p[c], p[a]), sub(p[d], p[a]));
        let (n1, n2) = (cross(e, u), cross(e, v));
        norm(cross(n1, n2)).atan2(dot(n1, n2)).to_degrees()
    })
}

/// The smaller of the smallest dihedral angle and what the largest leaves to
/// 180; negative for an inverted or flat tetrahedron.
fn quality(p: [V3; 4]) -> f64 {
    if orient(p[0], p[1], p[2], p[3]) <= 0.0 {
        return -1.0;
    }
    dihedrals(p)
        .iter()
        .map(|&a| a.min(180.0 - a))
        .fold(180.0, f64::min)
}

fn aspect(p: [V3; 4]) -> f64 {
    let mut longest = 0.0f64;
    for i in 0..4 {
        for j in i + 1..4 {
            longest = longest.max(dist(p[i], p[j]));
        }
    }
    let six_v = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), sub(p[3], p[0])).abs();
    let area = |a: V3, b: V3, c: V3| norm(cross(sub(b, a), sub(c, a)));
    let big = area(p[0], p[1], p[2])
        .max(area(p[0], p[1], p[3]))
        .max(area(p[0], p[2], p[3]))
        .max(area(p[1], p[2], p[3]));
    let height = six_v / big;
    longest / height / (1.5f64).sqrt()
}

pub fn measure(points: &[V3], tets: &[[u32; 4]]) -> TetQuality {
    let mut q = TetQuality {
        min_dihedral: 180.0,
        ..TetQuality::default()
    };
    for t in tets {
        let p = t.map(|v| points[v as usize]);
        let d = dihedrals(p);
        let lo = d.iter().copied().fold(180.0, f64::min);
        q.min_dihedral = q.min_dihedral.min(lo);
        q.max_dihedral = d.iter().copied().fold(q.max_dihedral, f64::max);
        q.max_aspect = q.max_aspect.max(aspect(p));
        q.slivers += usize::from(lo < 10.0);
    }
    q
}

pub fn volume(points: &[V3], t: [u32; 4]) -> f64 {
    let p = t.map(|v| points[v as usize]);
    dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), sub(p[3], p[0])) / 6.0
}

/// A uniform grid of boxed items.
struct Grid {
    lo: V3,
    cell: f64,
    map: HashMap<[i32; 3], Vec<u32>>,
}

impl Grid {
    fn new(lo: V3, cell: f64) -> Grid {
        Grid {
            lo,
            cell,
            map: HashMap::new(),
        }
    }
    fn key(&self, p: V3) -> [i32; 3] {
        std::array::from_fn(|k| ((p[k] - self.lo[k]) / self.cell).floor() as i32)
    }
    fn insert(&mut self, lo: V3, hi: V3, id: u32) {
        let (a, b) = (self.key(lo), self.key(hi));
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    self.map.entry([x, y, z]).or_default().push(id);
                }
            }
        }
    }
    fn near(&self, lo: V3, hi: V3) -> impl Iterator<Item = u32> + '_ {
        let (a, b) = (self.key(lo), self.key(hi));
        (a[0]..=b[0])
            .flat_map(move |x| (a[1]..=b[1]).map(move |y| (x, y)))
            .flat_map(move |(x, y)| (a[2]..=b[2]).map(move |z| [x, y, z]))
            .filter_map(move |k| self.map.get(&k))
            .flatten()
            .copied()
    }
}

fn bounds(points: &[V3]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn box_of(p: &[V3; 3]) -> (V3, V3) {
    bounds(p)
}

/// Whether the segment `a`-`b` passes through the inside of a triangle.
fn pierces(a: V3, b: V3, t: &[V3; 3]) -> bool {
    let (s, e) = (orient(t[0], t[1], t[2], a), orient(t[0], t[1], t[2], b));
    if s * e >= 0.0 {
        return false;
    }
    let x = orient(a, b, t[0], t[1]);
    let y = orient(a, b, t[1], t[2]);
    let z = orient(a, b, t[2], t[0]);
    (x > 0.0 && y > 0.0 && z > 0.0) || (x < 0.0 && y < 0.0 && z < 0.0)
}

fn near_text(p: V3) -> String {
    format!("({:.6}, {:.6}, {:.6})", p[0], p[1], p[2])
}

/// Refuses a boundary that is not a closed, orientable, non-self-intersecting
/// triangulation, and turns it outward.
pub fn check_boundary(points: &[V3], triangles: &mut [[u32; 3]]) -> Result<(), String> {
    if triangles.len() < 4 {
        return Err("the boundary has fewer than four triangles".into());
    }
    if !points.iter().all(|p| finite(*p)) {
        return Err("a boundary point is not a number".into());
    }
    let (lo, hi) = bounds(points);
    let diag = dist(lo, hi);
    let mut used = HashSet::new();
    let mut mean = 0.0;
    for t in triangles.iter() {
        if t.iter().any(|&v| v as usize >= points.len()) {
            return Err("a triangle uses a point that does not exist".into());
        }
        let [a, b, c] = t.map(|v| points[v as usize]);
        if t[0] == t[1]
            || t[1] == t[2]
            || t[2] == t[0]
            || !(norm(cross(sub(b, a), sub(c, a))) > diag * diag * 1e-20)
        {
            return Err(format!("a triangle near {} has no area", near_text(a)));
        }
        used.extend(t.iter().copied());
        mean += dist(a, b) + dist(b, c) + dist(c, a);
    }
    mean /= 3.0 * triangles.len() as f64;
    // Coincident points.
    let tiny = diag * 1e-9;
    let mut grid = Grid::new(lo, mean.max(diag / 500.0));
    let mut ordered: Vec<u32> = used.into_iter().collect();
    ordered.sort_unstable();
    for &v in &ordered {
        let p = points[v as usize];
        let r = [tiny; 3];
        if grid
            .near(sub(p, r), add(p, r))
            .any(|w| dist(points[w as usize], p) <= tiny)
        {
            return Err(format!(
                "two boundary points coincide near {}",
                near_text(p)
            ));
        }
        grid.insert(p, p, v);
    }
    orient_outward(points, triangles).map_err(|e| e.to_string())?;
    let corners = |t: [u32; 3]| t.map(|v| points[v as usize]);
    let mut grid = Grid::new(lo, (mean * 1.5).max(diag / 400.0));
    for (i, t) in triangles.iter().enumerate() {
        let p = corners(*t);
        let (a, b) = box_of(&p);
        let mut seen = HashSet::new();
        for j in grid.near(a, b) {
            if !seen.insert(j) {
                continue;
            }
            let u = triangles[j as usize];
            let shared = t.iter().filter(|v| u.contains(v)).count();
            if shared >= 2 {
                continue;
            }
            let q = corners(u);
            let crosses = |s: &[V3; 3], si: [u32; 3], o: &[V3; 3], oi: [u32; 3]| {
                (0..3).any(|k| {
                    let (x, y) = (si[k], si[(k + 1) % 3]);
                    !oi.contains(&x) && !oi.contains(&y) && pierces(s[k], s[(k + 1) % 3], o)
                })
            };
            if crosses(&p, *t, &q, u) || crosses(&q, u, &p, *t) {
                return Err(format!(
                    "the boundary intersects itself near {}",
                    near_text(p[0])
                ));
            }
        }
        grid.insert(a, b, i as u32);
    }
    Ok(())
}

/// Spatial questions about the boundary.
struct Boundary<'a> {
    points: &'a [V3],
    triangles: &'a [([u32; 3], u32)],
    grid: Grid,
    /// Triangles by their (x, y) cell, for inside tests.
    columns: HashMap<(i32, i32), Vec<u32>>,
    cell: f64,
}

impl<'a> Boundary<'a> {
    fn new(points: &'a [V3], triangles: &'a [([u32; 3], u32)], cell: f64) -> Self {
        let (lo, _) = bounds(points);
        let mut grid = Grid::new(lo, cell);
        let mut columns: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, (t, _)) in triangles.iter().enumerate() {
            let p = t.map(|v| points[v as usize]);
            let (a, b) = box_of(&p);
            grid.insert(a, b, i as u32);
            let (a, b) = (grid.key(a), grid.key(b));
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    columns.entry((x, y)).or_default().push(i as u32);
                }
            }
        }
        Boundary {
            points,
            triangles,
            grid,
            columns,
            cell,
        }
    }

    fn corners(&self, i: u32) -> [V3; 3] {
        self.triangles[i as usize]
            .0
            .map(|v| self.points[v as usize])
    }

    fn inside(&self, q: V3) -> bool {
        // Off the lattice, so that no ray runs along an edge.
        let q = [
            q[0] + self.cell * 1.234_567e-7,
            q[1] + self.cell * 2.718_281e-7,
            q[2],
        ];
        let k = self.grid.key(q);
        let Some(list) = self.columns.get(&(k[0], k[1])) else {
            return false;
        };
        let mut hits = 0;
        for &i in list {
            let p = self.corners(i);
            let side = |a: V3, b: V3| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
            let s = [side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0])];
            let all = s.iter().all(|&x| x > 0.0) || s.iter().all(|&x| x < 0.0);
            if !all {
                continue;
            }
            let area = s[0] + s[1] + s[2];
            let z = (s[1] * p[0][2] + s[2] * p[1][2] + s[0] * p[2][2]) / area;
            hits += usize::from(z > q[2]);
        }
        hits % 2 == 1
    }

    /// Whether a point is too close to a triangle, or inside its smallest
    /// sphere (which would keep it out of the Delaunay mesh).
    fn crowds(&self, q: V3, clearance: f64) -> bool {
        let r = [self.cell.max(clearance); 3];
        self.grid.near(sub(q, r), add(q, r)).any(|i| {
            let p = self.corners(i);
            if triangle_distance(q, &p) < clearance {
                return true;
            }
            let (c, radius) = circle(&p);
            dist(q, c) < radius * 1.05
        })
    }
}

/// Centre and radius of the circle through three points.
fn circle(p: &[V3; 3]) -> (V3, f64) {
    let (a, b) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let n = cross(a, b);
    let n2 = dot(n, n);
    let off = scale(
        add(scale(cross(b, n), dot(a, a)), scale(cross(n, a), dot(b, b))),
        0.5 / n2,
    );
    (add(p[0], off), norm(off))
}

fn triangle_distance(q: V3, p: &[V3; 3]) -> f64 {
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let inside = (0..3).all(|k| dot(cross(sub(p[(k + 1) % 3], p[k]), sub(q, p[k])), n) >= 0.0);
    if inside {
        return dot(sub(q, p[0]), n).abs() / norm(n);
    }
    (0..3)
        .map(|k| {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let d = sub(b, a);
            let t = (dot(sub(q, a), d) / dot(d, d)).clamp(0.0, 1.0);
            dist(q, add(a, scale(d, t)))
        })
        .fold(f64::INFINITY, f64::min)
}

/// Body-centred cubic points at the size asked for by the boundary, graded
/// through an octree.
fn interior_points(boundary: &Boundary<'_>, o: &TetOptions) -> Result<Vec<V3>, String> {
    let points = boundary.points;
    let (lo, hi) = bounds(points);
    // The size the boundary asks for at each of its points.
    let mut sum = vec![(0.0f64, 0u32); points.len()];
    for (t, _) in boundary.triangles {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            let l = dist(points[a], points[b]);
            for v in [a, b] {
                sum[v].0 += l;
                sum[v].1 += 1;
            }
        }
    }
    let growth = (o.growth - 1.0).max(0.0);
    let sources: Vec<(V3, f64)> = sum
        .iter()
        .enumerate()
        .filter(|(_, s)| s.1 > 0)
        .map(|(i, s)| (points[i], s.0 / f64::from(s.1)))
        .filter(|(_, h)| *h < o.size * 0.99)
        .collect();
    let extent = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let estimate = (hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2]) / o.size.powi(3) * 2.0;
    if estimate > 4.0 * f64::from(o.max_nodes) {
        return Err(format!(
            "element size {} would make about {estimate:.0} nodes; the limit is {}",
            o.size, o.max_nodes
        ));
    }
    let mut root = o.size;
    let mut levels = 0u32;
    while root < extent && levels < 24 {
        root *= 2.0;
        levels += 1;
    }
    let max_depth = levels + 8;
    // Finest lattice unit: half a cell at the deepest level.
    let unit_length = root / f64::from(1u32 << max_depth.min(30)) / 2.0;
    let start: V3 = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5 - root * 0.5);
    let mut keys: HashSet<[i64; 3]> = HashSet::new();
    let mut out: Vec<(V3, f64)> = Vec::new();
    let at = |k: [i64; 3]| -> V3 { std::array::from_fn(|i| start[i] + k[i] as f64 * unit_length) };
    let span = 1i64 << (max_depth.min(30) + 1);
    let all: Vec<u32> = (0..sources.len() as u32).collect();
    let mut stack = vec![([0i64; 3], span, all)];
    let mut visited = 0usize;
    while let Some((corner, side, near)) = stack.pop() {
        visited += 1;
        if visited > 8 * o.max_nodes as usize {
            return Err(format!("the node limit of {} was reached", o.max_nodes));
        }
        let length = side as f64 * unit_length;
        let low = at(corner);
        let mid: V3 = std::array::from_fn(|i| low[i] + length * 0.5);
        // Skip cells well outside the box of the part.
        if (0..3).any(|i| low[i] > hi[i] || low[i] + length < lo[i]) {
            continue;
        }
        let half = length * 3f64.sqrt() * 0.5;
        let mut h = o.size;
        let mut keep = Vec::new();
        for &s in &near {
            let (p, size) = sources[s as usize];
            let d = dist(p, mid);
            h = h.min(size + growth * d);
            if size + growth * (d - half).max(0.0) < o.size {
                keep.push(s);
            }
        }
        if length > h * 1.25 && side > 2 {
            let half = side / 2;
            for i in 0..8i64 {
                stack.push((
                    [
                        corner[0] + half * (i & 1),
                        corner[1] + half * ((i >> 1) & 1),
                        corner[2] + half * ((i >> 2) & 1),
                    ],
                    half,
                    keep.clone(),
                ));
            }
            continue;
        }
        for i in 0..9i64 {
            let k = if i == 8 {
                [
                    corner[0] + side / 2,
                    corner[1] + side / 2,
                    corner[2] + side / 2,
                ]
            } else {
                [
                    corner[0] + side * (i & 1),
                    corner[1] + side * ((i >> 1) & 1),
                    corner[2] + side * ((i >> 2) & 1),
                ]
            };
            if keys.insert(k) {
                out.push((at(k), length));
                if out.len() > 4 * o.max_nodes as usize {
                    return Err(format!("the node limit of {} was reached", o.max_nodes));
                }
            }
        }
    }
    let kept: Vec<V3> = out
        .into_iter()
        .filter(|&(p, h)| {
            boundary.inside(p) && !boundary.crowds(p, o.boundary_clearance * h.min(o.size))
        })
        .map(|p| p.0)
        .collect();
    if kept.len() + points.len() > o.max_nodes as usize {
        return Err(format!(
            "about {} nodes would be needed; the limit is {}",
            kept.len() + points.len(),
            o.max_nodes
        ));
    }
    Ok(kept)
}

/// Interleaves the bits of a point's cell, so that nearby points come together.
fn morton(p: V3, lo: V3, scale_by: f64) -> u64 {
    let mut code = 0u64;
    let q: [u64; 3] =
        std::array::from_fn(|k| ((p[k] - lo[k]) * scale_by).clamp(0.0, 2_097_151.0) as u64);
    for bit in 0..21 {
        for (k, v) in q.iter().enumerate() {
            code |= ((v >> bit) & 1) << (3 * bit + k);
        }
    }
    code
}

/// A progress report: fraction done and what is being done. `false` cancels.
pub type Progress<'a> = &'a dyn Fn(f32, &str) -> bool;

/// Meshes the inside of a closed triangulation. `triangles` carry a tag (the
/// surface they belong to) kept on the boundary faces. `snap` places a point
/// added between two boundary points onto the geometry.
pub fn tetrahedralize(
    points: &[V3],
    triangles: &[([u32; 3], u32)],
    o: &TetOptions,
    snap: &dyn Fn([u32; 2], V3) -> V3,
    progress: Progress<'_>,
) -> Result<TetMesh, String> {
    let step = |f: f32, what: &str| {
        if progress(f, what) {
            Ok(())
        } else {
            Err("cancelled".to_string())
        }
    };
    if !(o.size > 0.0 && o.size.is_finite()) {
        return Err("the element size must be above zero".into());
    }
    step(0.0, "checking the boundary")?;
    let mut list: Vec<[u32; 3]> = triangles.iter().map(|t| t.0).collect();
    check_boundary(points, &mut list)?;
    let mut surface: Vec<([u32; 3], u32)> = list
        .iter()
        .zip(triangles)
        .map(|(&t, old)| (t, old.1))
        .collect();

    step(0.05, "placing interior points")?;
    let mean = surface
        .iter()
        .map(|(t, _)| dist(points[t[0] as usize], points[t[1] as usize]))
        .sum::<f64>()
        / surface.len() as f64;
    let (lo, hi) = bounds(points);
    let inner = {
        let boundary = Boundary::new(points, &surface, mean.min(o.size).max(dist(lo, hi) / 400.0));
        interior_points(&boundary, o)?
    };

    step(0.15, "triangulating")?;
    // Boundary points in use and interior points, in space-filling order.
    let used: HashSet<u32> = surface.iter().flat_map(|t| t.0).collect();
    let mut order: Vec<(u64, u32, V3)> = Vec::with_capacity(used.len() + inner.len());
    let by = 2_000_000.0 / dist(lo, hi).max(1e-30);
    for &v in &used {
        order.push((morton(points[v as usize], lo, by), v, points[v as usize]));
    }
    for (k, &p) in inner.iter().enumerate() {
        order.push((morton(p, lo, by), (points.len() + k) as u32, p));
    }
    order.sort_unstable_by_key(|x| (x.0, x.1));
    let mut mesh = Mesh::around(lo, hi);
    // Mesh vertex of each point, and point of each mesh vertex.
    let mut vertex: Vec<u32> = vec![NONE; points.len() + inner.len()];
    let total = order.len();
    for (n, (_, id, p)) in order.into_iter().enumerate() {
        if n % 5000 == 0 {
            step(0.15 + 0.35 * n as f32 / total as f32, "triangulating")?;
        }
        match mesh.insert(p) {
            Some(v) => vertex[id as usize] = v,
            None if (id as usize) < points.len() => {
                return Err(format!(
                    "a boundary point near {} could not be inserted",
                    near_text(p)
                ));
            }
            None => {}
        }
    }
    // From here on the surface is in mesh vertex numbers.
    for t in &mut surface {
        t.0 = t.0.map(|v| vertex[v as usize]);
    }
    let mut point_of: Vec<u32> = vec![NONE; mesh.points.len()];
    for (id, &v) in vertex.iter().enumerate() {
        if v != NONE {
            point_of[v as usize] = id as u32;
        }
    }

    step(0.5, "recovering the boundary")?;
    let mut result = TetMesh {
        interior_points: inner.len(),
        ..TetMesh::default()
    };
    let mut next_point = (points.len() + inner.len()) as u32;
    let mut out_points: Vec<V3> = points.to_vec();
    out_points.extend_from_slice(&inner);
    recover(
        &mut mesh,
        &mut surface,
        o,
        &mut |mesh, a, b| {
            let (pa, pb) = (point_of[a as usize], point_of[b as usize]);
            let middle = scale(add(mesh.p(a), mesh.p(b)), 0.5);
            let at = snap([pa, pb], middle);
            let v = mesh.insert(at)?;
            point_of.push(next_point);
            out_points.push(at);
            result.splits.push(Split {
                point: next_point,
                ends: [pa, pb],
            });
            next_point += 1;
            Some(v)
        },
        progress,
    )?;

    step(0.7, "removing the outside")?;
    let walls: HashSet<[u32; 3]> = surface
        .iter()
        .map(|(t, _)| face_key(t[0], t[1], t[2]))
        .collect();
    let inside = carve(&mesh, &walls);
    if !inside.iter().any(|&i| i) {
        return Err("no element is left inside the boundary".into());
    }

    step(0.75, "improving element quality")?;
    let fixed: HashSet<u32> = surface.iter().flat_map(|t| t.0).collect();
    optimize(&mut mesh, inside, &walls, &fixed, o, progress)?;

    step(0.98, "finishing")?;
    let inside = carve(&mesh, &walls);
    for (t, tet) in mesh.tets.iter().enumerate() {
        if tet.alive && inside[t] {
            let v = tet.v.map(|v| point_of[v as usize]);
            result.tets.push(v);
        }
    }
    for (v, &id) in point_of.iter().enumerate() {
        if id != NONE {
            out_points[id as usize] = mesh.points[v];
        }
    }
    result.boundary = surface
        .iter()
        .map(|(t, tag)| (t.map(|v| point_of[v as usize]), *tag))
        .collect();
    result.points = out_points;
    result.quality = measure(&result.points, &result.tets);
    if let Some(t) = result
        .tets
        .iter()
        .find(|&&t| volume(&result.points, t) <= 0.0)
    {
        return Err(format!(
            "an element near {} has no volume",
            near_text(result.points[t[0] as usize])
        ));
    }
    if !result.splits.is_empty() {
        result.warnings.push(format!(
            "{} node(s) were added on the boundary to recover it.",
            result.splits.len()
        ));
    }
    Ok(result)
}

/// Makes every boundary triangle a face of the mesh: flips where neighbouring
/// triangles lie flat, else a point in the middle of an edge.
fn recover(
    mesh: &mut Mesh,
    surface: &mut Vec<([u32; 3], u32)>,
    o: &TetOptions,
    add_point: &mut dyn FnMut(&mut Mesh, u32, u32) -> Option<u32>,
    progress: Progress<'_>,
) -> Result<(), String> {
    let mut added = 0u32;
    for round in 0..200 {
        if !progress(
            0.5 + (round as f32 / 200.0) * 0.2,
            "recovering the boundary",
        ) {
            return Err("cancelled".into());
        }
        let faces: HashSet<[u32; 3]> = mesh
            .tets
            .iter()
            .filter(|t| t.alive)
            .flat_map(|t| (0..4).map(move |i| t.face(i)))
            .map(|f| face_key(f[0], f[1], f[2]))
            .collect();
        let missing: Vec<[u32; 3]> = surface
            .iter()
            .map(|t| t.0)
            .filter(|t| !faces.contains(&face_key(t[0], t[1], t[2])))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let key = |a: u32, b: u32| (a.min(b), a.max(b));
        let mut beside: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, (t, _)) in surface.iter().enumerate() {
            for k in 0..3 {
                beside.entry(key(t[k], t[(k + 1) % 3])).or_default().push(i);
            }
        }
        let mut split: Vec<(u32, u32)> = Vec::new();
        let mut flipped = false;
        for t in &missing {
            let mut absent = None;
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if !mesh.star(a).iter().any(|&x| mesh.tets[x as usize].has(b)) {
                    absent = Some((a, b));
                    // The other diagonal of a flat pair of triangles.
                    let others: Vec<u32> = beside[&key(a, b)]
                        .iter()
                        .filter_map(|&i| surface[i].0.iter().copied().find(|&v| v != a && v != b))
                        .collect();
                    if let [c, d] = others[..] {
                        if flip_diagonal(mesh, c, d, a, b) {
                            flipped = true;
                            absent = None;
                            break;
                        }
                    }
                }
            }
            let longest = absent.unwrap_or_else(|| {
                (0..3)
                    .map(|k| (t[k], t[(k + 1) % 3]))
                    .max_by(|x, y| {
                        dist(mesh.p(x.0), mesh.p(x.1)).total_cmp(&dist(mesh.p(y.0), mesh.p(y.1)))
                    })
                    .unwrap_or((t[0], t[1]))
            });
            split.push(longest);
        }
        // Give flips a round of their own before adding points.
        if flipped && round < 100 {
            continue;
        }
        let mut done = HashSet::new();
        let budget = (split.len() / 2).max(1);
        for (a, b) in split {
            if done.len() >= budget || !done.insert(key(a, b)) {
                continue;
            }
            if added >= o.max_boundary_points {
                return Err(format!(
                    "the boundary could not be recovered within {} added points; {} triangle(s) are missing (try a smaller size or a finer surface)",
                    o.max_boundary_points,
                    missing.len()
                ));
            }
            // The triangles beside this edge, which may have changed.
            let holding: Vec<usize> = (0..surface.len())
                .filter(|&i| surface[i].0.contains(&a) && surface[i].0.contains(&b))
                .collect();
            if holding.is_empty() {
                continue;
            }
            if dist(mesh.p(a), mesh.p(b)) < o.size * 1e-4 {
                return Err(format!(
                    "the boundary near {} could not be recovered: it has very sharp angles or nearly touching parts",
                    near_text(mesh.p(a))
                ));
            }
            let Some(v) = add_point(mesh, a, b) else {
                return Err(format!(
                    "a point could not be added on the boundary near {}",
                    near_text(mesh.p(a))
                ));
            };
            added += 1;
            for i in holding {
                let (t, tag) = surface[i];
                let swap = |from: u32| t.map(|x| if x == from { v } else { x });
                surface[i] = (swap(a), tag);
                surface.push((swap(b), tag));
            }
        }
    }
    Err("the boundary could not be recovered".into())
}

/// Replaces the edge `cd` of the mesh by the edge `ab`, when the tetrahedra
/// round `cd` allow it.
fn flip_diagonal(mesh: &mut Mesh, c: u32, d: u32, a: u32, b: u32) -> bool {
    let Some((u, v, tets, ring)) = mesh.ring(c, d) else {
        return false;
    };
    let (Some(i), Some(j)) = (
        ring.iter().position(|&x| x == a),
        ring.iter().position(|&x| x == b),
    ) else {
        return false;
    };
    let n = ring.len();
    let (i, j) = (i.min(j), i.max(j));
    if j - i < 2 || n - (j - i) < 2 {
        return false;
    }
    let positive = |m: &Mesh, t: [u32; 4]| {
        let [a, b, c, d] = t.map(|v| m.p(v));
        if orient(a, b, c, d) > 0.0 {
            1.0
        } else {
            -1.0
        }
    };
    match triangulate_ring(mesh, u, v, &ring, Some((i, j)), positive) {
        Some((q, new)) if q > 0.0 => {
            mesh.replace(&tets, &new);
            true
        }
        _ => false,
    }
}

/// Which live tetrahedra are inside: an odd number of walls from the outside.
fn carve(mesh: &Mesh, walls: &HashSet<[u32; 3]>) -> Vec<bool> {
    let mut depth = vec![u32::MAX; mesh.tets.len()];
    let mut queue = VecDeque::new();
    for (i, t) in mesh.tets.iter().enumerate() {
        if t.alive && t.v.iter().any(|&v| v < 4) {
            depth[i] = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let t = mesh.tets[i];
        for k in 0..4 {
            let n = t.n[k];
            if n == NONE {
                continue;
            }
            let f = t.face(k);
            let step = u32::from(walls.contains(&face_key(f[0], f[1], f[2])));
            let d = depth[i] + step;
            if d < depth[n as usize] {
                depth[n as usize] = d;
                if step == 0 {
                    queue.push_front(n as usize);
                } else {
                    queue.push_back(n as usize);
                }
            }
        }
    }
    depth.iter().map(|&d| d != u32::MAX && d % 2 == 1).collect()
}

/// Raises the worst dihedral angles by reconnecting and moving interior points.
/// The boundary faces are never touched.
fn optimize(
    mesh: &mut Mesh,
    mut inside: Vec<bool>,
    walls: &HashSet<[u32; 3]>,
    fixed: &HashSet<u32>,
    o: &TetOptions,
    progress: Progress<'_>,
) -> Result<(), String> {
    let q = |m: &Mesh, t: [u32; 4]| quality(t.map(|v| m.p(v)));
    let mut wall_edges: HashSet<(u32, u32)> = HashSet::new();
    for w in walls {
        for (a, b) in [(w[0], w[1]), (w[1], w[2]), (w[0], w[2])] {
            wall_edges.insert((a, b));
        }
    }
    let mark = |inside: &mut Vec<bool>, ids: &[u32]| {
        for &t in ids {
            if inside.len() <= t as usize {
                inside.resize(t as usize + 1, false);
            }
            inside[t as usize] = true;
        }
    };
    for pass in 0..o.optimize_passes {
        if !progress(
            0.75 + 0.22 * pass as f32 / o.optimize_passes as f32,
            "improving element quality",
        ) {
            return Err("cancelled".into());
        }
        let mut bad: Vec<(u32, [u32; 4])> = mesh
            .tets
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                t.alive
                    && inside.get(*i).copied().unwrap_or(false)
                    && q(mesh, t.v) < o.target_dihedral
            })
            .map(|(i, t)| (i as u32, t.v))
            .collect();
        if bad.is_empty() {
            break;
        }
        bad.sort_by(|a, b| q(mesh, a.1).total_cmp(&q(mesh, b.1)));
        let mut improved = 0usize;
        for (t, v) in bad {
            let still = |m: &Mesh| m.tets.get(t as usize).is_some_and(|x| x.alive && x.v == v);
            if !still(mesh) {
                continue;
            }
            // Remove one of its edges.
            'edges: for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
                let (a, b) = (v[i], v[j]);
                if wall_edges.contains(&(a.min(b), a.max(b))) {
                    continue;
                }
                let Some((u, w, tets, ring)) = mesh.ring(a, b) else {
                    continue;
                };
                let interior = tets
                    .iter()
                    .all(|&x| inside.get(x as usize).copied().unwrap_or(false));
                // A face holding the edge must not be a wall.
                if !interior || ring.iter().any(|&r| walls.contains(&face_key(u, w, r))) {
                    continue;
                }
                let before = tets
                    .iter()
                    .map(|&x| q(mesh, mesh.tets[x as usize].v))
                    .fold(180.0, f64::min);
                if let Some((after, new)) = triangulate_ring(mesh, u, w, &ring, None, q) {
                    if after > before + 0.1 {
                        let ids = mesh.replace(&tets, &new);
                        mark(&mut inside, &ids);
                        improved += 1;
                        break 'edges;
                    }
                }
            }
            if !still(mesh) {
                continue;
            }
            // Turn a face into an edge.
            for i in 0..4 {
                let tet = mesh.tets[t as usize];
                let n = tet.n[i];
                let [a, b, c] = tet.face(i);
                if n == NONE
                    || !inside.get(n as usize).copied().unwrap_or(false)
                    || walls.contains(&face_key(a, b, c))
                {
                    continue;
                }
                let apex = tet.v[i];
                let other = mesh.tets[n as usize];
                let Some(&far) = other.v.iter().find(|&&x| x != a && x != b && x != c) else {
                    continue;
                };
                let before = q(mesh, tet.v).min(q(mesh, other.v));
                let new = [[a, b, far, apex], [b, c, far, apex], [c, a, far, apex]];
                // Outward faces seen from the apex need turning for a positive
                // volume; try the other order when the first is inverted.
                let turned = [[b, a, far, apex], [c, b, far, apex], [a, c, far, apex]];
                for candidate in [new, turned] {
                    let after = candidate.iter().map(|&x| q(mesh, x)).fold(180.0, f64::min);
                    if after > before + 0.1 {
                        let ids = mesh.replace(&[t, n], &candidate);
                        mark(&mut inside, &ids);
                        improved += 1;
                        break;
                    }
                }
                if !still(mesh) {
                    break;
                }
            }
            if !still(mesh) {
                continue;
            }
            // Move an interior corner.
            for &corner in &v {
                if fixed.contains(&corner) || corner < 4 {
                    continue;
                }
                let star = mesh.star(corner);
                let worst = |m: &Mesh| {
                    star.iter()
                        .map(|&x| q(m, m.tets[x as usize].v))
                        .fold(180.0, f64::min)
                };
                let mut best = worst(mesh);
                if best >= o.target_dihedral {
                    continue;
                }
                let old = mesh.p(corner);
                let mut sum = [0.0; 3];
                let mut n = 0.0;
                let mut reach = f64::INFINITY;
                for &x in &star {
                    for &w in &mesh.tets[x as usize].v {
                        if w != corner {
                            sum = add(sum, mesh.p(w));
                            n += 1.0;
                            reach = reach.min(dist(mesh.p(w), old));
                        }
                    }
                }
                let mut at = old;
                let mut try_at = scale(sum, 1.0 / n);
                let mut step = reach * 0.3;
                for trial in 0..40 {
                    mesh.points[corner as usize] = try_at;
                    let value = worst(mesh);
                    if value > best + 0.05 {
                        best = value;
                        at = try_at;
                    }
                    if trial % 8 == 7 {
                        step *= 0.6;
                    }
                    let d: V3 =
                        std::array::from_fn(|_| (mesh.random() % 2001) as f64 / 1000.0 - 1.0);
                    try_at = add(at, scale(d, step));
                }
                mesh.points[corner as usize] = at;
                if at != old {
                    improved += 1;
                }
            }
        }
        if improved == 0 {
            break;
        }
    }
    Ok(())
}

/// Surface edges used by the triangles: each must appear twice.
pub fn edge_uses(triangles: &[[u32; 3]]) -> BTreeMap<(u32, u32), usize> {
    let mut out = BTreeMap::new();
    for t in triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *out.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    out
}
