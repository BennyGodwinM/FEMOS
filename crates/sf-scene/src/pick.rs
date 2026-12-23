//! Picking nodes and elements in a [`Scene`].
//!
//! With T triangles, L segments, P points and N nodes:
//! - [`Picker::pick_node`] is O(N), [`Picker::pick_element`] is O(T + L + P).
//! - [`PickIndex::pick_node`] and [`PickIndex::pick_element`] give the same
//!   answers in roughly logarithmic time, after building a spatial index once
//!   per scene (O(n log n), on first use or in [`PickIndex::prepare`]).
//! - `pick_box` is O(T + L + P + N). With `front_only` it also bins the
//!   projected triangles into a screen grid once, after which each visibility
//!   test looks only at the nearer triangles of one cell.
//!
//! Nodes, segments and points with a NaN screen position are never picked.

use crate::camera::{Camera, Projection, Projector};
use crate::scene::Scene;
use crate::vertex::LineKind;
use glam::{Vec2, Vec3};
use sf_model::Id;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A screen rectangle in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    /// Top-left corner.
    pub min: Vec2,
    /// Bottom-right corner.
    pub max: Vec2,
}

impl Rect {
    /// The rectangle spanned by two opposite corners in any order.
    pub fn from_corners(a: Vec2, b: Vec2) -> Rect {
        Rect {
            min: a.min(b),
            max: a.max(b),
        }
    }

    fn contains(&self, p: Vec2) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    /// Whether the convex polygon (point, segment or triangle) overlaps.
    fn overlaps(&self, p: &[Vec2]) -> bool {
        // Separating axis test: the two screen axes, then each polygon edge normal.
        let (lo, hi) = p.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
        if hi.cmplt(self.min).any() || lo.cmpgt(self.max).any() {
            return false;
        }
        let corners = [
            self.min,
            Vec2::new(self.max.x, self.min.y),
            self.max,
            Vec2::new(self.min.x, self.max.y),
        ];
        (0..p.len()).all(|i| {
            let n = (p[(i + 1) % p.len()] - p[i]).perp();
            let span = |q: &[Vec2]| {
                q.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                    (lo.min(n.dot(*v)), hi.max(n.dot(*v)))
                })
            };
            let (a, b) = (span(p), span(&corners));
            a.1 >= b.0 && b.1 >= a.0
        })
    }
}

/// How a box selection treats partly covered elements.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickMode {
    /// Every part of the element must be inside the box.
    Inside,
    /// Any part inside or crossing the box is enough.
    Touching,
}

/// What a box selection returns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickWhat {
    /// Node ids ([`PickMode`] makes no difference).
    Nodes,
    /// Element ids.
    Elements,
}

/// Primitives per leaf and children per branch of a [`Tree`].
const LEAF: usize = 16;
const BRANCH: usize = 8;

#[derive(Clone, Copy)]
struct Aabb {
    lo: Vec3,
    hi: Vec3,
}

impl Aabb {
    const EMPTY: Aabb = Aabb {
        lo: Vec3::MAX,
        hi: Vec3::MIN,
    };

    fn join(self, other: Aabb) -> Aabb {
        Aabb {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    /// The box of some points, slightly enlarged to cover the tolerance of the
    /// triangle hit test. `None` if a coordinate is not finite: such a
    /// primitive can never be picked.
    fn of<const K: usize>(points: [[f32; 3]; K]) -> Option<Aabb> {
        let mut out = Aabb::EMPTY;
        for p in points {
            let p = Vec3::from_array(p);
            if !p.is_finite() {
                return None;
            }
            out = out.join(Aabb { lo: p, hi: p });
        }
        let pad = Vec3::splat(1e-4 * (out.hi - out.lo).max_element());
        Some(Aabb {
            lo: out.lo - pad,
            hi: out.hi + pad,
        })
    }
}

/// A bounding volume hierarchy that does not depend on the camera: primitives
/// sorted along a Morton curve, then boxed in runs.
#[derive(Default)]
struct Tree {
    /// Primitive indices in curve order.
    order: Vec<u32>,
    /// Boxes of the leaves first, the top level last.
    levels: Vec<Vec<Aabb>>,
    /// Largest absolute coordinate, which sets the rounding slack of a query.
    reach: f32,
}

impl Tree {
    fn build(boxes: impl Iterator<Item = Option<Aabb>>) -> Tree {
        let kept: Vec<(u32, Aabb)> = (0u32..)
            .zip(boxes)
            .filter_map(|(i, b)| Some((i, b?)))
            .collect();
        let all = kept.iter().fold(Aabb::EMPTY, |a, b| a.join(b.1));
        if kept.is_empty() {
            return Tree::default();
        }
        // One scale for the three axes keeps the cells of the curve cubic.
        let scale = 2_097_151.0 / (all.hi - all.lo).max_element().max(f32::MIN_POSITIVE);
        let mut keyed: Vec<(u64, u32)> = kept
            .iter()
            .enumerate()
            .map(|(slot, (_, b))| {
                let q = ((b.lo * 0.5 + b.hi * 0.5 - all.lo) * scale).to_array();
                let code =
                    spread(q[0] as u64) | spread(q[1] as u64) << 1 | spread(q[2] as u64) << 2;
                (code, slot as u32)
            })
            .collect();
        keyed.sort_unstable();
        let leaves = keyed
            .chunks(LEAF)
            .map(|c| {
                c.iter()
                    .fold(Aabb::EMPTY, |a, k| a.join(kept[k.1 as usize].1))
            })
            .collect();
        let mut levels: Vec<Vec<Aabb>> = vec![leaves];
        while let Some(below) = levels.last().filter(|l| l.len() > BRANCH) {
            let above = below
                .chunks(BRANCH)
                .map(|c| c.iter().fold(Aabb::EMPTY, |a, &b| a.join(b)))
                .collect();
            levels.push(above);
        }
        Tree {
            order: keyed.iter().map(|k| kept[k.1 as usize].0).collect(),
            levels,
            reach: all.lo.abs().max(all.hi.abs()).max_element(),
        }
    }

    /// Every primitive whose box may reach into the frustum, in index order.
    fn query(&self, frustum: &Frustum) -> Vec<u32> {
        let mut out = Vec::new();
        let Some(top) = self.levels.len().checked_sub(1) else {
            return out;
        };
        let slack = 1e-5 * (self.reach + frustum.reach);
        let mut stack: Vec<(usize, usize)> =
            (0..self.levels[top].len()).map(|i| (top, i)).collect();
        while let Some((level, i)) = stack.pop() {
            if !frustum.reaches(&self.levels[level][i], slack) {
                continue;
            }
            if level == 0 {
                out.extend(self.order.iter().skip(i * LEAF).take(LEAF));
            } else {
                let end = ((i + 1) * BRANCH).min(self.levels[level - 1].len());
                stack.extend((i * BRANCH..end).map(|child| (level - 1, child)));
            }
        }
        out.sort_unstable();
        out
    }
}

/// Puts two zero bits after each of the low 21 bits.
fn spread(v: u64) -> u64 {
    let mut v = v & 0x1f_ffff;
    v = (v | v << 32) & 0x001f_0000_0000_ffff;
    v = (v | v << 16) & 0x001f_0000_ff00_00ff;
    v = (v | v << 8) & 0x100f_00f0_0f00_f00f;
    v = (v | v << 4) & 0x10c3_0c30_c30c_30c3;
    (v | v << 2) & 0x1249_2492_4924_9249
}

/// The four planes bounding what projects into a screen square.
struct Frustum {
    /// Inward normal and offset.
    planes: [(Vec3, f32); 4],
    reach: f32,
}

impl Frustum {
    /// `None` if the view cannot be bounded this way; then look at everything.
    fn new(view: &Projector, px: Vec2, radius: f32) -> Option<Frustum> {
        let size = view.viewport;
        if !(size.is_finite()
            && size.x > 0.0
            && size.y > 0.0
            && view.half_height > 0.0
            && radius >= 0.0)
        {
            return None;
        }
        let x = [px.x - radius, px.x + radius].map(|s| 2.0 * s / size.x - 1.0);
        let y = [px.y + radius, px.y - radius].map(|s| 1.0 - 2.0 * s / size.y);
        // Inside where `sign * (rel . axis - bound * scale) >= 0`.
        let plane = |axis: Vec3, bound: f32, sign: f32| {
            let (normal, offset) = match view.projection {
                Projection::Orthographic => (axis, -bound * view.half_height),
                Projection::Perspective => (axis - view.forward * (bound * view.tan_half_fov), 0.0),
            };
            let length = normal.length();
            (
                normal * (sign / length),
                (offset * sign - normal.dot(view.eye) * sign) / length,
            )
        };
        Some(Frustum {
            planes: [
                plane(view.right, x[0] * view.aspect, 1.0),
                plane(view.right, x[1] * view.aspect, -1.0),
                plane(view.up, y[0], 1.0),
                plane(view.up, y[1], -1.0),
            ],
            reach: view.eye.abs().max_element(),
        })
    }

    /// False only if the whole box is certainly outside.
    fn reaches(&self, b: &Aabb, slack: f32) -> bool {
        let (centre, half) = (b.lo * 0.5 + b.hi * 0.5, b.hi * 0.5 - b.lo * 0.5);
        !self
            .planes
            .iter()
            .any(|&(n, d)| n.dot(centre) + n.abs().dot(half) + d < -slack)
    }
}

/// Trees for element picking.
struct ElementTrees {
    faces: Tree,
    /// Segments that can be picked.
    segments: Tree,
    points: Tree,
}

impl ElementTrees {
    fn build(scene: &Scene) -> ElementTrees {
        let faces = scene.tris.as_chunks::<3>().0.iter().zip(&scene.tri_element);
        let segments = scene
            .lines
            .as_chunks::<2>()
            .0
            .iter()
            .zip(&scene.line_element)
            .zip(&scene.line_kind);
        let points = scene.points.iter().zip(&scene.point_element);
        ElementTrees {
            faces: Tree::build(faces.map(|(t, _)| Aabb::of([t[0].pos, t[1].pos, t[2].pos]))),
            segments: Tree::build(segments.map(|((ends, &id), kind)| {
                Aabb::of([ends[0].pos, ends[1].pos]).filter(|_| id != 0 && *kind != LineKind::Edge)
            })),
            points: Tree::build(points.map(|(p, &id)| Aabb::of([p.pos]).filter(|_| id != 0))),
        }
    }
}

/// Marks a primitive that belongs to no element.
const NO_SLOT: u32 = u32::MAX;

/// The element of every primitive as a position in the sorted element ids.
struct Slots {
    ids: Vec<Id>,
    faces: Vec<u32>,
    segments: Vec<u32>,
    points: Vec<u32>,
}

impl Slots {
    fn build(scene: &Scene) -> Slots {
        let outline = |i: usize| scene.line_kind.get(i) == Some(&LineKind::Edge);
        let segment_ids = || {
            scene
                .line_element
                .iter()
                .enumerate()
                .map(|(i, &id)| if outline(i) { 0 } else { id })
        };
        let mut ids: Vec<Id> = scene
            .tri_element
            .iter()
            .copied()
            .chain(segment_ids())
            .chain(scene.point_element.iter().copied())
            .collect();
        // Runs of one element are long, so this shrinks the sort considerably.
        ids.dedup();
        ids.retain(|&id| id != 0);
        ids.sort_unstable();
        ids.dedup();
        let mut last = (0, NO_SLOT);
        let mut slot = |id: Id| {
            if id != last.0 {
                last = (id, ids.binary_search(&id).map_or(NO_SLOT, |i| i as u32));
            }
            last.1
        };
        let faces = scene.tri_element.iter().map(|&id| slot(id)).collect();
        let segments = segment_ids().map(&mut slot).collect();
        let points = scene.point_element.iter().map(|&id| slot(id)).collect();
        Slots {
            ids,
            faces,
            segments,
            points,
        }
    }
}

/// Which buffers an index was built from: their addresses, lengths and a sample
/// of their positions.
#[derive(PartialEq, Eq, Default)]
struct Stamp(Vec<u64>);

impl Stamp {
    fn of(scene: &Scene) -> Stamp {
        fn add<T>(out: &mut Vec<u64>, items: &[T], value: impl Fn(&T) -> [u32; 3]) {
            out.extend([items.as_ptr() as u64, items.len() as u64]);
            for item in items.iter().step_by((items.len() / 64).max(1)) {
                out.extend(value(item).map(u64::from));
            }
        }
        let bits = |p: [f32; 3]| p.map(f32::to_bits);
        let mut out = Vec::new();
        add(&mut out, &scene.nodes, |n| bits(n.1.to_array()));
        add(&mut out, &scene.tris, |v| bits(v.pos));
        add(&mut out, &scene.lines, |v| bits(v.pos));
        add(&mut out, &scene.points, |v| bits(v.pos));
        add(&mut out, &scene.tri_element, |&id| [id; 3]);
        add(&mut out, &scene.line_element, |&id| [id; 3]);
        add(&mut out, &scene.point_element, |&id| [id; 3]);
        add(&mut out, &scene.line_kind, |&k| [k as u32; 3]);
        Stamp(out)
    }
}

#[derive(Default)]
struct Cache {
    stamp: Stamp,
    nodes: Option<Arc<Tree>>,
    elements: Option<Arc<ElementTrees>>,
    slots: Option<Arc<Slots>>,
}

/// A spatial index of one scene, kept by the caller so that picks are fast.
///
/// Creating one costs nothing; each part is built the first time it is needed.
/// Keep one beside each [`Scene`] and drop or [`clear`](PickIndex::clear) it
/// when the scene is rebuilt. A replaced or resized buffer is noticed, but a
/// few positions edited in place may not be: call `clear` after doing that. The
/// camera and viewport may change freely.
///
/// ```text
/// let picker = Picker::new(&scene, &camera, viewport);
/// let node = index.pick_node(&picker, pointer, 6.0);
/// ```
#[derive(Default)]
pub struct PickIndex {
    cache: Mutex<Cache>,
}

impl std::fmt::Debug for PickIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickIndex").finish_non_exhaustive()
    }
}

impl PickIndex {
    /// An empty index.
    pub fn new() -> PickIndex {
        PickIndex::default()
    }

    /// Forgets everything built so far.
    pub fn clear(&self) {
        *self.lock() = Cache::default();
    }

    /// Builds every part now (for instance on a worker thread after building a
    /// scene), so that the first pick does not pay for it.
    pub fn prepare(&self, scene: &Scene) {
        self.nodes(scene);
        self.elements(scene);
        self.slots(scene);
    }

    /// [`Picker::pick_node`] using the index.
    pub fn pick_node(&self, picker: &Picker<'_>, px: Vec2, tolerance_px: f32) -> Option<Id> {
        let view = picker.view();
        let nodes = &picker.scene.nodes;
        match Frustum::new(&view, px, tolerance_px + 1.0) {
            Some(f) => {
                let near = self.nodes(picker.scene).query(&f);
                picker.nearest_node(
                    &view,
                    px,
                    tolerance_px,
                    near.iter().filter_map(|&i| nodes.get(i as usize)),
                )
            }
            None => picker.nearest_node(&view, px, tolerance_px, nodes.iter()),
        }
    }

    /// [`Picker::pick_element`] using the index.
    pub fn pick_element(&self, picker: &Picker<'_>, px: Vec2, tolerance_px: f32) -> Option<Id> {
        let view = picker.view();
        // A face is hit by the ray itself; two pixels cover rounding.
        let thin = Frustum::new(&view, px, tolerance_px.max(0.0) + 1.0);
        let (Some(under), Some(thin)) = (Frustum::new(&view, px, 2.0), thin) else {
            return picker.pick_element(px, tolerance_px);
        };
        let trees = self.elements(picker.scene);
        picker.element_at(
            &view,
            px,
            tolerance_px,
            trees.faces.query(&under).into_iter().map(|i| i as usize),
            trees.segments.query(&thin).into_iter().map(|i| i as usize),
            trees.points.query(&thin).into_iter().map(|i| i as usize),
        )
    }

    /// [`Picker::pick_box`], reusing the per-element tables between calls.
    pub fn pick_box(
        &self,
        picker: &Picker<'_>,
        rect: Rect,
        mode: PickMode,
        what: PickWhat,
        front_only: bool,
    ) -> Vec<Id> {
        match what {
            PickWhat::Nodes => picker.box_nodes(rect, front_only),
            PickWhat::Elements => {
                picker.box_elements(&self.slots(picker.scene), rect, mode, front_only)
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The cache, emptied if it was built from other buffers.
    fn current(&self, scene: &Scene) -> MutexGuard<'_, Cache> {
        let stamp = Stamp::of(scene);
        let mut cache = self.lock();
        if cache.stamp != stamp {
            *cache = Cache {
                stamp,
                ..Cache::default()
            };
        }
        cache
    }

    fn nodes(&self, scene: &Scene) -> Arc<Tree> {
        let build = || {
            Arc::new(Tree::build(
                scene.nodes.iter().map(|n| Aabb::of([n.1.to_array()])),
            ))
        };
        self.current(scene).nodes.get_or_insert_with(build).clone()
    }

    fn elements(&self, scene: &Scene) -> Arc<ElementTrees> {
        self.current(scene)
            .elements
            .get_or_insert_with(|| Arc::new(ElementTrees::build(scene)))
            .clone()
    }

    fn slots(&self, scene: &Scene) -> Arc<Slots> {
        self.current(scene)
            .slots
            .get_or_insert_with(|| Arc::new(Slots::build(scene)))
            .clone()
    }
}

/// Marks a triangle that has a corner behind a perspective eye.
const BEHIND: [Vec3; 3] = [Vec3::NAN; 3];

/// Finest visibility grid, cells a side.
const FINE: usize = 512;

/// Triangles binned by screen cell, for visibility tests.
///
/// What hides what is defined by a coarse grid of at most 256 cells a side
/// (triangles that reach the viewport and share a cell with the point). The
/// lookup uses a finer grid over the area of interest only, with each cell
/// sorted nearest first.
struct Occluders<'t> {
    /// Screen positions and depth of each triangle's corners.
    tris: &'t [[Vec3; 3]],
    across: usize,
    coarse: Vec2,
    origin: Vec2,
    fine: Vec2,
    cells: usize,
    /// Where each fine cell starts in `entries`.
    start: Vec<usize>,
    /// (Least depth the triangle can reach, triangle).
    entries: Vec<(f32, u32)>,
}

impl<'t> Occluders<'t> {
    fn new(tris: &'t [[Vec3; 3]], viewport: Vec2, region: (Vec2, Vec2)) -> Occluders<'t> {
        let count = tris.iter().filter(|t| !t[0].x.is_nan()).count();
        let across = ((count as f32).sqrt() as usize).clamp(1, 256);
        let cells = ((count as f32).sqrt() as usize).clamp(1, FINE);
        let size = (region.1 - region.0).max(Vec2::ONE);
        let mut out = Occluders {
            tris,
            across,
            coarse: viewport.max(Vec2::ONE) / across as f32,
            origin: region.0,
            fine: size / cells as f32,
            cells,
            start: vec![0; cells * cells + 1],
            entries: Vec::new(),
        };
        // The fine cells a triangle belongs in, with a margin for the
        // tolerance of the inside test.
        let span = |out: &Occluders<'_>, t: &[Vec3; 3]| {
            let [a, b, c] = t.map(|v| v.truncate());
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
            if t[0].x.is_nan() || hi.cmplt(Vec2::ZERO).any() || lo.cmpgt(viewport).any() {
                return None;
            }
            let margin = Vec2::splat(2e-4 * (hi - lo).max_element() + 0.01);
            let (lo, hi) = (lo - margin, hi + margin);
            (!(hi.cmplt(region.0).any() || lo.cmpgt(region.1).any()))
                .then(|| (out.fine_of(lo), out.fine_of(hi)))
        };
        for t in tris {
            if let Some((from, to)) = span(&out, t) {
                for y in from.1..=to.1 {
                    for x in from.0..=to.0 {
                        out.start[y * cells + x + 1] += 1;
                    }
                }
            }
        }
        for i in 1..out.start.len() {
            out.start[i] += out.start[i - 1];
        }
        out.entries = vec![(0.0, 0); out.start[cells * cells]];
        let mut next = out.start.clone();
        for (i, t) in (0u32..).zip(tris) {
            let Some((from, to)) = span(&out, t) else {
                continue;
            };
            let (near, far) = (
                t[0].z.min(t[1].z).min(t[2].z),
                t[0].z.max(t[1].z).max(t[2].z),
            );
            let least = near - 1e-3 * (far - near) - 1e-5 * near.abs();
            for y in from.1..=to.1 {
                for x in from.0..=to.0 {
                    let at = &mut next[y * cells + x];
                    out.entries[*at] = (least, i);
                    *at += 1;
                }
            }
        }
        for c in 0..cells * cells {
            out.entries[out.start[c]..out.start[c + 1]]
                .sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        }
        out
    }

    fn fine_of(&self, p: Vec2) -> (usize, usize) {
        let c = ((p - self.origin) / self.fine).max(Vec2::ZERO);
        (
            (c.x as usize).min(self.cells - 1),
            (c.y as usize).min(self.cells - 1),
        )
    }

    fn coarse_of(&self, p: Vec2) -> (usize, usize) {
        let c = (p / self.coarse).max(Vec2::ZERO);
        (
            (c.x as usize).min(self.across - 1),
            (c.y as usize).min(self.across - 1),
        )
    }
}

/// The screen area covering some points; empty input gives an empty area.
fn region_of(points: impl Iterator<Item = Vec2>) -> (Vec2, Vec2) {
    points.fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)))
}

const PRESENT: u8 = 1;
const OUTSIDE: u8 = 2;
const TOUCHING: u8 = 4;
const VISIBLE: u8 = 8;

/// A scene seen through a camera in a viewport of the given size.
///
/// The picks here look at every primitive; for large scenes keep a
/// [`PickIndex`] and pick through that.
#[derive(Clone, Copy, Debug)]
pub struct Picker<'a> {
    /// The scene being picked.
    pub scene: &'a Scene,
    /// The camera it is drawn with.
    pub camera: &'a Camera,
    /// Viewport size in pixels.
    pub viewport: Vec2,
}

impl<'a> Picker<'a> {
    /// Creates a picker.
    pub fn new(scene: &'a Scene, camera: &'a Camera, viewport: Vec2) -> Picker<'a> {
        Picker {
            scene,
            camera,
            viewport,
        }
    }

    fn view(&self) -> Projector {
        self.camera.projector(self.viewport)
    }

    /// Depth difference below which two things count as equally near.
    fn depth_slack(&self) -> f32 {
        1e-3 * self.camera.scene_radius.min(self.camera.half_height * 10.0)
    }

    /// The node nearest to `px` on screen within `tolerance_px`; among nodes at
    /// the same screen position, the one nearest the eye.
    pub fn pick_node(&self, px: Vec2, tolerance_px: f32) -> Option<Id> {
        self.nearest_node(&self.view(), px, tolerance_px, self.scene.nodes.iter())
    }

    /// `nodes` must be in scene order and hold every node within reach: the
    /// tie rule depends on the order.
    fn nearest_node<'n>(
        &self,
        view: &Projector,
        px: Vec2,
        tolerance_px: f32,
        nodes: impl Iterator<Item = &'n (Id, Vec3)>,
    ) -> Option<Id> {
        let mut best: Option<(f32, f32, Id)> = None;
        for (id, p) in nodes {
            let Some(s) = view.project(*p) else { continue };
            let off = s.truncate().distance(px);
            if off.is_nan() || off > tolerance_px {
                continue;
            }
            let better = match best {
                None => true,
                Some((d, z, _)) => off < d - 0.5 || (off <= d + 0.5 && s.z < z),
            };
            if better {
                best = Some((off, s.z, *id));
            }
        }
        best.map(|b| b.2)
    }

    /// Screen distance from `px` to a segment and the depth at the closest point.
    fn near_segment(&self, px: Vec2, a: Vec3, b: Vec3) -> (f32, f32) {
        let d = b.truncate() - a.truncate();
        let len2 = d.length_squared();
        let s = if len2 > 0.0 {
            ((px - a.truncate()).dot(d) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let off = (a.truncate() + d * s).distance(px);
        (off, self.depth_at(&[a.z, b.z], &[1.0 - s, s]))
    }

    /// Depth from screen-space weights (perspective-correct).
    fn depth_at(&self, depth: &[f32], weight: &[f32]) -> f32 {
        let pairs = depth.iter().zip(weight);
        match self.camera.projection {
            Projection::Orthographic => pairs.map(|(d, w)| d * w).sum(),
            Projection::Perspective => 1.0 / pairs.map(|(d, w)| w / d).sum::<f32>(),
        }
    }

    /// The element under `px`: the nearer of the closest triangle under the
    /// pointer and the closest line element, connector or mass point within
    /// `tolerance_px`. Lines and points win ties.
    pub fn pick_element(&self, px: Vec2, tolerance_px: f32) -> Option<Id> {
        self.element_at(
            &self.view(),
            px,
            tolerance_px,
            0..self.scene.tri_element.len(),
            0..self.scene.line_element.len(),
            0..self.scene.point_element.len(),
        )
    }

    /// The candidates of each kind must ascend: the first of equals wins.
    fn element_at(
        &self,
        view: &Projector,
        px: Vec2,
        tolerance_px: f32,
        faces: impl Iterator<Item = usize>,
        segments: impl Iterator<Item = usize>,
        points: impl Iterator<Item = usize>,
    ) -> Option<Id> {
        let scene = self.scene;
        let (origin, dir) = self.camera.ray(px, self.viewport);
        let mut face: Option<(f32, Id)> = None;
        for i in faces {
            let (Some(tri), Some(&id)) =
                (scene.tris.get(3 * i..3 * i + 3), scene.tri_element.get(i))
            else {
                continue;
            };
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(tri[k].pos));
            let Some(t) = hit_triangle(origin, dir, a, b, c) else {
                continue;
            };
            let depth = (origin + dir * t - view.eye).dot(view.forward);
            if face.is_none_or(|f| depth < f.0) {
                face = Some((depth, id));
            }
        }

        let mut thin: Option<(f32, Id)> = None;
        let mut offer = |off: f32, depth: f32, id: Id| {
            if id != 0 && off <= tolerance_px && thin.is_none_or(|t| depth < t.0) {
                thin = Some((depth, id));
            }
        };
        let project = |p: [f32; 3]| view.project(Vec3::from_array(p));
        for i in segments {
            let (Some(ends), Some(&id)) =
                (scene.lines.get(2 * i..2 * i + 2), scene.line_element.get(i))
            else {
                continue;
            };
            if scene.line_kind.get(i).is_none_or(|k| *k == LineKind::Edge) {
                continue;
            }
            let (Some(a), Some(b)) = (project(ends[0].pos), project(ends[1].pos)) else {
                continue;
            };
            let (off, depth) = self.near_segment(px, a, b);
            offer(off, depth, id);
        }
        for i in points {
            let (Some(point), Some(&id)) = (scene.points.get(i), scene.point_element.get(i)) else {
                continue;
            };
            if let Some(s) = project(point.pos) {
                offer(s.truncate().distance(px), s.z, id);
            }
        }

        match (face, thin) {
            (Some(f), Some(t)) => Some(if t.0 <= f.0 + self.depth_slack() {
                t.1
            } else {
                f.1
            }),
            (f, t) => f.or(t).map(|hit| hit.1),
        }
    }

    /// Every triangle on screen, [`BEHIND`] for those that cannot be projected.
    fn screen_triangles(&self, view: &Projector) -> Vec<[Vec3; 3]> {
        let project = |p: [f32; 3]| view.project(Vec3::from_array(p));
        self.scene
            .tris
            .as_chunks::<3>()
            .0
            .iter()
            .map(
                |t| match (project(t[0].pos), project(t[1].pos), project(t[2].pos)) {
                    (Some(a), Some(b), Some(c)) => [a, b, c],
                    _ => BEHIND,
                },
            )
            .collect()
    }

    /// Whether no triangle lies in front of the projected point `s`.
    fn visible(&self, occluders: &Occluders<'_>, s: Vec3) -> bool {
        let p = s.truncate();
        let (x, y) = occluders.fine_of(p);
        let cell = y * occluders.cells + x;
        let coarse = occluders.coarse_of(p);
        let limit = s.z - self.depth_slack();
        for &(least, i) in &occluders.entries[occluders.start[cell]..occluders.start[cell + 1]] {
            if least >= limit {
                break;
            }
            let t = occluders.tris[i as usize];
            let [a, b, c] = t.map(|v| v.truncate());
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-6 {
                continue;
            }
            let v = (p - a).perp_dot(c - a) / area;
            let w = (b - a).perp_dot(p - a) / area;
            let u = 1.0 - v - w;
            if !(u >= -1e-4 && v >= -1e-4 && w >= -1e-4) {
                continue;
            }
            let from = occluders.coarse_of(a.min(b).min(c));
            let to = occluders.coarse_of(a.max(b).max(c));
            let shared =
                from.0 <= coarse.0 && coarse.0 <= to.0 && from.1 <= coarse.1 && coarse.1 <= to.1;
            if shared && self.depth_at(&[t[0].z, t[1].z, t[2].z], &[u, v, w]) < limit {
                return false;
            }
        }
        true
    }

    /// Ids (ascending) of the nodes or elements in a box. With `front_only`,
    /// things hidden behind faces are left out; an element counts as visible
    /// when any sample point of it is unobstructed.
    pub fn pick_box(
        &self,
        rect: Rect,
        mode: PickMode,
        what: PickWhat,
        front_only: bool,
    ) -> Vec<Id> {
        match what {
            PickWhat::Nodes => self.box_nodes(rect, front_only),
            PickWhat::Elements => {
                self.box_elements(&Slots::build(self.scene), rect, mode, front_only)
            }
        }
    }

    fn box_nodes(&self, rect: Rect, front_only: bool) -> Vec<Id> {
        let view = self.view();
        let mut inside: Vec<(Id, Vec3)> = self
            .scene
            .nodes
            .iter()
            .filter_map(|&(id, p)| Some((id, view.project(p)?)))
            .filter(|(_, s)| rect.contains(s.truncate()))
            .collect();
        if front_only && !inside.is_empty() {
            let tris = self.screen_triangles(&view);
            let region = region_of(inside.iter().map(|n| n.1.truncate()));
            let occluders = Occluders::new(&tris, self.viewport, region);
            inside.retain(|&(_, s)| self.visible(&occluders, s));
        }
        let mut out: Vec<Id> = inside.into_iter().map(|n| n.0).collect();
        out.sort_unstable();
        out
    }

    fn box_elements(&self, slots: &Slots, rect: Rect, mode: PickMode, front_only: bool) -> Vec<Id> {
        let scene = self.scene;
        let view = self.view();
        let project = |p: [f32; 3]| view.project(Vec3::from_array(p));
        let mut state = vec![0u8; slots.ids.len()];

        // Which elements the box covers.
        let mut cover = |slot: u32, screen: Option<&[Vec3]>| {
            let Some(entry) = state.get_mut(slot as usize) else {
                return;
            };
            *entry |= PRESENT;
            let Some(screen) = screen else {
                *entry |= OUTSIDE;
                return;
            };
            let mut flat = [Vec2::ZERO; 3];
            for (out, s) in flat.iter_mut().zip(screen) {
                *out = s.truncate();
            }
            let flat = &flat[..screen.len().min(3)];
            if !flat.iter().all(|p| rect.contains(*p)) {
                *entry |= OUTSIDE;
            }
            if *entry & TOUCHING == 0 && rect.overlaps(flat) {
                *entry |= TOUCHING;
            }
        };
        let tris = self.screen_triangles(&view);
        for (screen, &slot) in tris.iter().zip(&slots.faces) {
            cover(slot, (!screen[0].x.is_nan()).then_some(&screen[..]));
        }
        for (ends, &slot) in scene.lines.as_chunks::<2>().0.iter().zip(&slots.segments) {
            if slot != NO_SLOT {
                match (project(ends[0].pos), project(ends[1].pos)) {
                    (Some(a), Some(b)) => cover(slot, Some(&[a, b])),
                    _ => cover(slot, None),
                }
            }
        }
        for (point, &slot) in scene.points.iter().zip(&slots.points) {
            match project(point.pos) {
                Some(s) => cover(slot, Some(&[s])),
                None => cover(slot, None),
            }
        }
        let covered = |s: u8| {
            s & PRESENT != 0
                && match mode {
                    PickMode::Inside => s & OUTSIDE == 0,
                    PickMode::Touching => s & TOUCHING != 0,
                }
        };

        // Which of those can be seen: every part of a covered element counts,
        // in the box or not.
        if front_only && state.iter().any(|&s| covered(s)) {
            let wanted = |slot: u32| state.get(slot as usize).is_some_and(|&s| covered(s));
            let parts = || {
                let faces = scene.tris.as_chunks::<3>().0.iter().zip(&slots.faces);
                let segments = scene.lines.as_chunks::<2>().0.iter().zip(&slots.segments);
                let points = scene.points.iter().zip(&slots.points);
                faces
                    .map(|(t, &s)| ([t[0].pos, t[1].pos, t[2].pos], 3, s))
                    .chain(segments.map(|(e, &s)| ([e[0].pos, e[1].pos, e[1].pos], 2, s)))
                    .chain(points.map(|(p, &s)| ([p.pos; 3], 1, s)))
                    .filter(|part| wanted(part.2))
            };
            let region = region_of(parts().flat_map(|(p, n, _)| {
                p.into_iter()
                    .take(n)
                    .filter_map(project)
                    .map(|s| s.truncate())
            }));
            let occluders = Occluders::new(&tris, self.viewport, region);
            let mut seen = vec![false; state.len()];
            for (part, n, slot) in parts() {
                let Some(found) = seen.get_mut(slot as usize) else {
                    continue;
                };
                let part = &part[..n];
                if *found || !part.iter().all(|p| project(*p).is_some()) {
                    continue;
                }
                // The centre, and points just inside each corner.
                let centre = part.iter().map(|p| Vec3::from_array(*p)).sum::<Vec3>() / n as f32;
                *found = std::iter::once(centre)
                    .chain(part.iter().map(|p| Vec3::from_array(*p).lerp(centre, 0.1)))
                    .filter_map(|p| view.project(p))
                    .any(|s| self.visible(&occluders, s));
            }
            for (entry, found) in state.iter_mut().zip(seen) {
                if found {
                    *entry |= VISIBLE;
                }
            }
        }
        slots
            .ids
            .iter()
            .zip(state)
            .filter(|&(_, s)| covered(s) && (!front_only || s & VISIBLE != 0))
            .map(|(&id, _)| id)
            .collect()
    }
}

/// Möller-Trumbore, both sides. Returns the ray parameter of a hit ahead of the origin.
fn hit_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() <= 1e-7 * e1.length() * e2.length() {
        return None;
    }
    let s = origin - a;
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    let t = e2.dot(q) / det;
    (u >= -1e-5 && v >= -1e-5 && u + v <= 1.0 + 1e-5 && t >= 0.0).then_some(t)
}

#[cfg(test)]
mod reference_tests {
    //! The indexed and binned picks against straightforward linear scans.

    use super::*;
    use crate::{build_scene, SceneOptions, StandardView};
    use glam::Quat;
    use sf_model::{Element, ElementExtra, ElementKind, Model, Node, V3};
    use std::collections::{BTreeMap, BTreeSet};

    struct Rng(u64);

    impl Rng {
        fn unit(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }

        fn below(&mut self, n: usize) -> usize {
            ((self.unit() * n as f32) as usize).min(n - 1)
        }
    }

    fn node(m: &mut Model, xyz: V3) -> Id {
        let id = m.nodes.len() as Id + 1;
        m.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
        id
    }

    fn element(m: &mut Model, kind: ElementKind, nodes: Vec<Id>) {
        let id = m.elements.len() as Id + 1;
        m.elements.insert(
            id,
            Element {
                id,
                kind,
                pid: 0,
                nodes,
                extra: ElementExtra::None,
            },
        );
    }

    /// An `n` by `n` sheet of quadrilaterals at height `z(i, j)`.
    fn sheet(m: &mut Model, n: u32, origin: V3, z: impl Fn(u32, u32) -> f64) {
        let first = m.nodes.len() as Id + 1;
        for j in 0..=n {
            for i in 0..=n {
                node(
                    m,
                    [
                        origin[0] + f64::from(i),
                        origin[1] + f64::from(j),
                        origin[2] + z(i, j),
                    ],
                );
            }
        }
        for j in 0..n {
            for i in 0..n {
                let a = first + i + j * (n + 1);
                element(m, ElementKind::Quad4, vec![a, a + 1, a + n + 2, a + n + 1]);
            }
        }
    }

    fn solids(m: &mut Model, n: u32, origin: V3) {
        let first = m.nodes.len() as Id + 1;
        let row = n + 1;
        for k in 0..=n {
            for j in 0..=n {
                for i in 0..=n {
                    node(
                        m,
                        [
                            origin[0] + f64::from(i),
                            origin[1] + f64::from(j),
                            origin[2] + f64::from(k),
                        ],
                    );
                }
            }
        }
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let a = first + i + row * (j + row * k);
                    let low = [a, a + 1, a + row + 1, a + row];
                    let nodes = low
                        .iter()
                        .copied()
                        .chain(low.iter().map(|x| x + row * row))
                        .collect();
                    element(m, ElementKind::Hexa8, nodes);
                }
            }
        }
    }

    /// Shells, coincident shells, solids, lines, points and a loose cloud.
    fn meshes(rng: &mut Rng) -> Vec<Model> {
        let mut shells = Model::default();
        sheet(&mut shells, 24, [0.0; 3], |i, j| {
            (f64::from(i) * 0.4).sin() + (f64::from(j) * 0.3).cos()
        });
        sheet(&mut shells, 12, [4.0, 4.0, 3.0], |_, _| 0.0);
        // The same place twice: ties between elements and between nodes.
        sheet(&mut shells, 6, [4.0, 4.0, 3.0], |_, _| 0.0);

        let mut block = Model::default();
        solids(&mut block, 9, [-3.0, 2.0, 1.0]);

        let mut mixed = Model::default();
        sheet(&mut mixed, 10, [0.0; 3], |_, _| 0.0);
        for i in 0..150 {
            let mut at = || f64::from(rng.unit() * 10.0);
            let (a, b) = ([at(), at(), at() * 0.4], [at(), at(), at() * 0.4]);
            let ends = vec![node(&mut mixed, a), node(&mut mixed, b)];
            element(&mut mixed, ElementKind::Bar, ends.clone());
            if i % 10 == 0 {
                element(&mut mixed, ElementKind::Rod, ends.clone());
            }
            if i % 3 == 0 {
                element(&mut mixed, ElementKind::Mass, vec![ends[0]]);
            }
        }
        // Lines and a mass lying on the sheet.
        element(&mut mixed, ElementKind::Rod, vec![1, 11]);
        element(&mut mixed, ElementKind::Rod, vec![1, 121]);
        element(&mut mixed, ElementKind::Mass, vec![1]);
        node(&mut mixed, [f64::NAN, 0.0, 0.0]);
        node(&mut mixed, [f64::MAX, 1.0, 1.0]);
        let far = mixed.nodes.len() as Id;
        element(&mut mixed, ElementKind::Rod, vec![far, 1]);
        vec![shells, block, mixed, Model::default()]
    }

    fn linear_node(p: &Picker<'_>, px: Vec2, tolerance: f32) -> Option<Id> {
        let mut best: Option<(f32, f32, Id)> = None;
        for (id, at) in &p.scene.nodes {
            let Some(s) = p.camera.project(*at, p.viewport) else {
                continue;
            };
            let off = s.truncate().distance(px);
            if off.is_nan() || off > tolerance {
                continue;
            }
            if best.is_none_or(|(d, z, _)| off < d - 0.5 || (off <= d + 0.5 && s.z < z)) {
                best = Some((off, s.z, *id));
            }
        }
        best.map(|b| b.2)
    }

    /// Box selection with one coarse bin grid and an ordered map, as first written.
    fn linear_box(
        p: &Picker<'_>,
        rect: Rect,
        mode: PickMode,
        what: PickWhat,
        front_only: bool,
    ) -> Vec<Id> {
        let project = |v: [f32; 3]| p.camera.project(Vec3::from_array(v), p.viewport);
        let tris: Vec<[Vec3; 3]> = p
            .scene
            .tris
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|t| Some([project(t[0].pos)?, project(t[1].pos)?, project(t[2].pos)?]))
            .collect();
        let across = ((tris.len() as f32).sqrt() as usize).clamp(1, 256);
        let cell = p.viewport.max(Vec2::ONE) / across as f32;
        let cell_of = |v: Vec2| {
            let c = (v / cell).max(Vec2::ZERO);
            (
                (c.x as usize).min(across - 1),
                (c.y as usize).min(across - 1),
            )
        };
        let mut cells = vec![Vec::new(); across * across];
        for t in &tris {
            let [a, b, c] = t.map(|v| v.truncate());
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
            if hi.cmplt(Vec2::ZERO).any() || lo.cmpgt(p.viewport).any() {
                continue;
            }
            let (from, to) = (cell_of(lo), cell_of(hi));
            for y in from.1..=to.1 {
                for x in from.0..=to.0 {
                    cells[y * across + x].push(*t);
                }
            }
        }
        let seen = |s: Vec3| {
            let q = s.truncate();
            let (x, y) = cell_of(q);
            !front_only
                || !cells[y * across + x].iter().any(|t| {
                    let [a, b, c] = t.map(|v| v.truncate());
                    let area = (b - a).perp_dot(c - a);
                    if area.abs() < 1e-6 {
                        return false;
                    }
                    let v = (q - a).perp_dot(c - a) / area;
                    let w = (b - a).perp_dot(q - a) / area;
                    let u = 1.0 - v - w;
                    u >= -1e-4
                        && v >= -1e-4
                        && w >= -1e-4
                        && p.depth_at(&[t[0].z, t[1].z, t[2].z], &[u, v, w]) < s.z - p.depth_slack()
                })
        };
        if what == PickWhat::Nodes {
            let found = p.scene.nodes.iter().filter(|(_, at)| {
                p.camera
                    .project(*at, p.viewport)
                    .is_some_and(|s| rect.contains(s.truncate()) && seen(s))
            });
            return found
                .map(|n| n.0)
                .collect::<BTreeSet<Id>>()
                .into_iter()
                .collect();
        }
        let mut state: BTreeMap<Id, (bool, bool, bool)> = BTreeMap::new();
        let mut add = |id: Id, part: &[[f32; 3]]| {
            if id == 0 {
                return;
            }
            let entry = state.entry(id).or_insert((true, false, false));
            let Some(screen) = part.iter().map(|v| project(*v)).collect::<Option<Vec<_>>>() else {
                entry.0 = false;
                return;
            };
            let flat: Vec<Vec2> = screen.iter().map(|v| v.truncate()).collect();
            entry.0 &= flat.iter().all(|v| rect.contains(*v));
            entry.1 |= rect.overlaps(&flat);
            let centre =
                part.iter().map(|v| Vec3::from_array(*v)).sum::<Vec3>() / part.len() as f32;
            entry.2 |= std::iter::once(centre)
                .chain(part.iter().map(|v| Vec3::from_array(*v).lerp(centre, 0.1)))
                .filter_map(|v| p.camera.project(v, p.viewport))
                .any(&seen);
        };
        for (t, &id) in p
            .scene
            .tris
            .as_chunks::<3>()
            .0
            .iter()
            .zip(&p.scene.tri_element)
        {
            add(id, &[t[0].pos, t[1].pos, t[2].pos]);
        }
        let segments = p
            .scene
            .lines
            .as_chunks::<2>()
            .0
            .iter()
            .zip(&p.scene.line_element);
        for ((ends, &id), kind) in segments.zip(&p.scene.line_kind) {
            if *kind != LineKind::Edge {
                add(id, &[ends[0].pos, ends[1].pos]);
            }
        }
        for (point, &id) in p.scene.points.iter().zip(&p.scene.point_element) {
            add(id, &[point.pos]);
        }
        state
            .into_iter()
            .filter(|(_, (inside, touching, visible))| {
                let covered = if mode == PickMode::Inside {
                    *inside
                } else {
                    *touching
                };
                covered && (*visible || !front_only)
            })
            .map(|(id, _)| id)
            .collect()
    }

    fn camera(rng: &mut Rng, round: usize, scene: &Scene, viewport: Vec2) -> Camera {
        let projection = if round.is_multiple_of(2) {
            Projection::Orthographic
        } else {
            Projection::Perspective
        };
        let mut camera = Camera {
            projection,
            ..Camera::default()
        };
        if round.is_multiple_of(4) {
            camera.set_view(StandardView::Top);
        } else {
            let q = [0, 1, 2, 3].map(|_| rng.unit() - 0.5);
            camera.orientation = Quat::from_xyzw(q[0], q[1], q[2], q[3] + 0.01).normalize();
        }
        // A far-off point makes the model's own bounds too wide to fit.
        camera.fit(
            (Vec3::new(-3.0, 0.0, -1.0), Vec3::new(26.0, 26.0, 11.0)),
            viewport.x / viewport.y,
        );
        // Zoomed in, sometimes far enough to put the eye inside the mesh.
        if round % 3 == 2 && !scene.nodes.is_empty() {
            camera.target = scene.nodes[rng.below(scene.nodes.len())]
                .1
                .clamp(Vec3::splat(-30.0), Vec3::splat(30.0));
            camera.half_height *= if round % 6 == 5 { 0.02 } else { 0.2 };
        }
        camera
    }

    #[test]
    fn indexed_picks_equal_linear_scans() {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        let viewport = Vec2::new(800.0, 600.0);
        let (mut points, mut boxes, mut hits, mut misses) = (0, 0, 0, 0);
        for (number, model) in meshes(&mut rng).iter().enumerate() {
            let show_nodes = number == 2;
            let scene = build_scene(
                model,
                &SceneOptions {
                    show_nodes,
                    ..SceneOptions::default()
                },
                None,
            );
            let index = PickIndex::new();
            for round in 0..12 {
                let camera = camera(&mut rng, round, &scene, viewport);
                let p = Picker::new(&scene, &camera, viewport);
                for query in 0..120 {
                    let mut px =
                        Vec2::new(rng.unit() * 1.4 - 0.2, rng.unit() * 1.4 - 0.2) * viewport;
                    // Exactly on a node, or half way between two, to force ties.
                    if query % 3 == 0 && !scene.nodes.is_empty() {
                        let mut on = || {
                            let at = scene.nodes[rng.below(scene.nodes.len())].1;
                            camera.project(at, viewport).map(|s| s.truncate())
                        };
                        if let (Some(a), Some(b)) = (on(), on()) {
                            px = if query % 2 == 0 { a } else { (a + b) * 0.5 };
                        }
                    }
                    let tolerance = [0.0, 3.0, 6.0, 25.0][query % 4];
                    let node = linear_node(&p, px, tolerance);
                    assert_eq!(
                        index.pick_node(&p, px, tolerance),
                        node,
                        "node {number} {round} {query}"
                    );
                    assert_eq!(p.pick_node(px, tolerance), node);
                    // The unindexed element pick looks at every primitive.
                    let element = p.pick_element(px, tolerance);
                    assert_eq!(
                        index.pick_element(&p, px, tolerance),
                        element,
                        "element {number} {round} {query}"
                    );
                    points += 2;
                    hits += usize::from(node.is_some()) + usize::from(element.is_some());
                    misses += usize::from(node.is_none()) + usize::from(element.is_none());
                }
                for query in 0..6 {
                    let mut corner =
                        || Vec2::new(rng.unit() * 1.2 - 0.1, rng.unit() * 1.2 - 0.1) * viewport;
                    let rect = if query == 0 {
                        Rect::from_corners(Vec2::ZERO, viewport)
                    } else {
                        Rect::from_corners(corner(), corner())
                    };
                    for what in [PickWhat::Nodes, PickWhat::Elements] {
                        for mode in [PickMode::Inside, PickMode::Touching] {
                            for front in [false, true] {
                                let want = linear_box(&p, rect, mode, what, front);
                                let case = (number, round, query, what, mode, front);
                                assert_eq!(p.pick_box(rect, mode, what, front), want, "{case:?}");
                                assert_eq!(
                                    index.pick_box(&p, rect, mode, what, front),
                                    want,
                                    "{case:?}"
                                );
                                boxes += 1;
                            }
                        }
                    }
                }
            }
        }
        println!("{points} point queries ({hits} hits, {misses} misses), {boxes} box queries");
        assert!(hits > 1000 && misses > 1000);
    }

    #[test]
    fn index_follows_the_scene() {
        let mut m = Model::default();
        sheet(&mut m, 4, [0.0; 3], |_, _| 0.0);
        let mut scene = build_scene(&m, &SceneOptions::default(), None);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        camera.fit((Vec3::ZERO, Vec3::new(12.0, 12.0, 0.0)), 1.0);
        let view = Vec2::new(600.0, 600.0);
        let at = |x: f32| {
            camera
                .project(Vec3::new(x, x, 0.0), view)
                .map(|s| s.truncate())
                .unwrap_or_default()
        };
        let index = PickIndex::new();
        index.prepare(&scene);
        assert_eq!(
            index.pick_node(&Picker::new(&scene, &camera, view), at(0.0), 3.0),
            Some(1)
        );
        // Moved wholesale in place, as a deformation would.
        for n in &mut scene.nodes {
            n.1 += Vec3::new(8.0, 8.0, 0.0);
        }
        let picker = Picker::new(&scene, &camera, view);
        assert_eq!(index.pick_node(&picker, at(8.0), 3.0), Some(1));
        assert_eq!(index.pick_node(&picker, at(0.0), 3.0), None);
        // A different scene altogether.
        let empty = Scene::default();
        let picker = Picker::new(&empty, &camera, view);
        assert_eq!(index.pick_node(&picker, at(0.0), 3.0), None);
        assert_eq!(index.pick_element(&picker, at(0.0), 3.0), None);
        assert!(index
            .pick_box(
                &picker,
                Rect::from_corners(Vec2::ZERO, view),
                PickMode::Touching,
                PickWhat::Elements,
                true
            )
            .is_empty());
    }
}
