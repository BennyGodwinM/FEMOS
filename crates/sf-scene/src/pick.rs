//! Picking nodes and elements in a [`Scene`].
//!
//! With T triangles, L segments, P points and N nodes:
//! - [`Picker::pick_node`] is O(N), [`Picker::pick_element`] is O(T + L + P).
//! - [`Picker::pick_box`] is O(T + L + P + N). With `front_only` it also bins
//!   the projected triangles into a screen grid once, after which each
//!   visibility test looks only at the triangles of one cell.

use crate::camera::{Camera, Projection};
use crate::scene::Scene;
use crate::vertex::LineKind;
use glam::{Vec2, Vec3};
use sf_model::Id;
use std::collections::{BTreeMap, BTreeSet};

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
        Rect { min: a.min(b), max: a.max(b) }
    }

    fn contains(&self, p: Vec2) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    /// Whether the convex polygon (point, segment or triangle) overlaps.
    fn overlaps(&self, p: &[Vec2]) -> bool {
        // Separating axis test: the two screen axes, then each polygon edge normal.
        let (lo, hi) = p.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        if hi.cmplt(self.min).any() || lo.cmpgt(self.max).any() {
            return false;
        }
        let corners = [self.min, Vec2::new(self.max.x, self.min.y), self.max, Vec2::new(self.min.x, self.max.y)];
        (0..p.len()).all(|i| {
            let n = (p[(i + 1) % p.len()] - p[i]).perp();
            let span = |q: &[Vec2]| {
                q.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(n.dot(*v)), hi.max(n.dot(*v))))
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

/// Triangles binned by screen cell, for visibility tests.
struct Occluders {
    cells: Vec<Vec<usize>>,
    /// Screen positions and depth of each triangle's corners.
    tris: Vec<[Vec3; 3]>,
    across: usize,
    cell: Vec2,
}

impl Occluders {
    fn cell_of(&self, p: Vec2) -> (usize, usize) {
        let c = (p / self.cell).max(Vec2::ZERO);
        ((c.x as usize).min(self.across - 1), (c.y as usize).min(self.across - 1))
    }
}

/// A scene seen through a camera in a viewport of the given size.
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
        Picker { scene, camera, viewport }
    }

    fn project(&self, p: [f32; 3]) -> Option<Vec3> {
        self.camera.project(Vec3::from_array(p), self.viewport)
    }

    /// Depth difference below which two things count as equally near.
    fn depth_slack(&self) -> f32 {
        1e-3 * self.camera.scene_radius.min(self.camera.half_height * 10.0)
    }

    /// The node nearest to `px` on screen within `tolerance_px`; among nodes at
    /// the same screen position, the one nearest the eye.
    pub fn pick_node(&self, px: Vec2, tolerance_px: f32) -> Option<Id> {
        let mut best: Option<(f32, f32, Id)> = None;
        for (id, p) in &self.scene.nodes {
            let Some(s) = self.camera.project(*p, self.viewport) else { continue };
            let off = s.truncate().distance(px);
            if off > tolerance_px {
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
        let s = if len2 > 0.0 { ((px - a.truncate()).dot(d) / len2).clamp(0.0, 1.0) } else { 0.0 };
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
        let (origin, dir) = self.camera.ray(px, self.viewport);
        let eye = self.camera.eye();
        let forward = self.camera.forward();
        let mut face: Option<(f32, Id)> = None;
        for (tri, &id) in self.scene.tris.chunks_exact(3).zip(&self.scene.tri_element) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(tri[i].pos));
            let Some(t) = hit_triangle(origin, dir, a, b, c) else { continue };
            let depth = (origin + dir * t - eye).dot(forward);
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
        let segments = self.scene.lines.chunks_exact(2).zip(&self.scene.line_element);
        for ((ends, &id), kind) in segments.zip(&self.scene.line_kind) {
            if *kind == LineKind::Edge {
                continue;
            }
            let (Some(a), Some(b)) = (self.project(ends[0].pos), self.project(ends[1].pos)) else { continue };
            let (off, depth) = self.near_segment(px, a, b);
            offer(off, depth, id);
        }
        for (point, &id) in self.scene.points.iter().zip(&self.scene.point_element) {
            if let Some(s) = self.project(point.pos) {
                offer(s.truncate().distance(px), s.z, id);
            }
        }

        match (face, thin) {
            (Some(f), Some(t)) => Some(if t.0 <= f.0 + self.depth_slack() { t.1 } else { f.1 }),
            (f, t) => f.or(t).map(|hit| hit.1),
        }
    }

    fn occluders(&self) -> Occluders {
        let tris: Vec<[Vec3; 3]> = self
            .scene
            .tris
            .chunks_exact(3)
            .filter_map(|t| Some([self.project(t[0].pos)?, self.project(t[1].pos)?, self.project(t[2].pos)?]))
            .collect();
        let across = ((tris.len() as f32).sqrt() as usize).clamp(1, 256);
        let cell = self.viewport.max(Vec2::ONE) / across as f32;
        let mut out = Occluders { cells: vec![Vec::new(); across * across], tris, across, cell };
        for i in 0..out.tris.len() {
            let [a, b, c] = out.tris[i].map(|v| v.truncate());
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
            if hi.cmplt(Vec2::ZERO).any() || lo.cmpgt(self.viewport).any() {
                continue;
            }
            let (from, to) = (out.cell_of(lo), out.cell_of(hi));
            for y in from.1..=to.1 {
                for x in from.0..=to.0 {
                    out.cells[y * out.across + x].push(i);
                }
            }
        }
        out
    }

    /// Whether no triangle lies in front of the projected point `s`.
    fn visible(&self, occluders: &Occluders, s: Vec3) -> bool {
        let p = s.truncate();
        let (x, y) = occluders.cell_of(p);
        let limit = s.z - self.depth_slack();
        !occluders.cells[y * occluders.across + x].iter().any(|&i| {
            let t = occluders.tris[i];
            let [a, b, c] = t.map(|v| v.truncate());
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-6 {
                return false;
            }
            let v = (p - a).perp_dot(c - a) / area;
            let w = (b - a).perp_dot(p - a) / area;
            let u = 1.0 - v - w;
            u >= -1e-4 && v >= -1e-4 && w >= -1e-4 && self.depth_at(&[t[0].z, t[1].z, t[2].z], &[u, v, w]) < limit
        })
    }

    /// Ids (ascending) of the nodes or elements in a box. With `front_only`,
    /// things hidden behind faces are left out; an element counts as visible
    /// when any sample point of it is unobstructed.
    pub fn pick_box(&self, rect: Rect, mode: PickMode, what: PickWhat, front_only: bool) -> Vec<Id> {
        let occluders = front_only.then(|| self.occluders());
        let seen = |s: Vec3| occluders.as_ref().is_none_or(|o| self.visible(o, s));
        match what {
            PickWhat::Nodes => {
                let mut out: Vec<Id> = self
                    .scene
                    .nodes
                    .iter()
                    .filter(|(_, p)| {
                        self.camera
                            .project(*p, self.viewport)
                            .is_some_and(|s| rect.contains(s.truncate()) && seen(s))
                    })
                    .map(|n| n.0)
                    .collect();
                out.sort_unstable();
                out
            }
            PickWhat::Elements => {
                // Per element: (all parts inside, some part touching, visible).
                let mut state: BTreeMap<Id, (bool, bool, bool)> = BTreeMap::new();
                let mut add = |id: Id, part: &[[f32; 3]]| {
                    if id == 0 {
                        return;
                    }
                    let entry = state.entry(id).or_insert((true, false, false));
                    let projected: Option<Vec<Vec3>> = part.iter().map(|p| self.project(*p)).collect();
                    let Some(projected) = projected else {
                        entry.0 = false;
                        return;
                    };
                    let flat: Vec<Vec2> = projected.iter().map(|v| v.truncate()).collect();
                    entry.0 &= flat.iter().all(|p| rect.contains(*p));
                    let touching = rect.overlaps(&flat);
                    entry.1 |= touching;
                    if front_only && !entry.2 {
                        // The centre, and points just inside each corner.
                        let n = part.len() as f32;
                        let centre = part.iter().map(|p| Vec3::from_array(*p)).sum::<Vec3>() / n;
                        entry.2 = std::iter::once(centre)
                            .chain(part.iter().map(|p| Vec3::from_array(*p).lerp(centre, 0.1)))
                            .filter_map(|p| self.camera.project(p, self.viewport))
                            .any(seen);
                    }
                };
                for (t, &id) in self.scene.tris.chunks_exact(3).zip(&self.scene.tri_element) {
                    add(id, &[t[0].pos, t[1].pos, t[2].pos]);
                }
                let segments = self.scene.lines.chunks_exact(2).zip(&self.scene.line_element);
                for ((ends, &id), kind) in segments.zip(&self.scene.line_kind) {
                    if *kind != LineKind::Edge {
                        add(id, &[ends[0].pos, ends[1].pos]);
                    }
                }
                for (p, &id) in self.scene.points.iter().zip(&self.scene.point_element) {
                    add(id, &[p.pos]);
                }
                state
                    .into_iter()
                    .filter(|(_, (inside, touching, visible))| {
                        let covered = match mode {
                            PickMode::Inside => *inside,
                            PickMode::Touching => *touching,
                        };
                        covered && (*visible || !front_only)
                    })
                    .map(|(id, _)| id)
                    .collect::<BTreeSet<Id>>()
                    .into_iter()
                    .collect()
            }
        }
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
