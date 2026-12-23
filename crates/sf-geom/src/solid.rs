//! Solids: closed shells of surfaces with shared edges. Constructions (extrude,
//! revolve, box, cylinder, from surfaces), a watertight triangulation, volume,
//! centroid, area and the validity check.

use crate::curve::CurveKind;
use crate::param::{mesh_face, Fill};
use crate::surface::{CurveUse, Surface, SurfaceKind};
use crate::vec::*;
use crate::{degenerate, invalid, next_id, GeomError, Geometry, Id, Result, Solid, V3};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::f64::consts::TAU;

/// Triangles of a set of surfaces sharing their edge points.
#[derive(Clone, Debug, Default)]
pub struct Shell {
    pub points: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
    /// The surface of each triangle.
    pub faces: Vec<Id>,
}

/// Volume, centroid and surface area.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Properties {
    pub volume: f64,
    pub centroid: V3,
    pub area: f64,
}

/// What is wrong with a shell's topology.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Check {
    /// Curves bounding only one face, with that face.
    pub free: Vec<(Id, Id)>,
    /// Curves bounding more than two faces.
    pub branched: Vec<Id>,
    pub messages: Vec<String>,
}

impl Check {
    pub fn closed(&self) -> bool {
        self.messages.is_empty()
    }
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Area and the sums for volume and centroid of triangles about `o`.
fn integrate(points: &[V3], triangles: &[[u32; 3]], o: V3) -> (f64, V3, f64) {
    let (mut volume, mut moment, mut area) = (0.0, [0.0; 3], 0.0);
    for t in triangles {
        let [a, b, c] = t.map(|i| sub(points[i as usize], o));
        let v = dot(a, cross(b, c)) / 6.0;
        volume += v;
        moment = add(moment, scale(add(add(a, b), c), v / 4.0));
        area += norm(cross(sub(b, a), sub(c, a))) / 2.0;
    }
    (volume, moment, area)
}

impl Geometry {
    /// Triangles of surfaces with the points of shared curves shared. `divide`
    /// gives the points of one curve, both ends included.
    pub fn shell_triangles(
        &self,
        surfaces: &[Id],
        fill: Fill,
        mut divide: impl FnMut(Id) -> Result<Vec<V3>>,
    ) -> Result<Shell> {
        let mut shell = Shell::default();
        let mut at_point: BTreeMap<Id, u32> = BTreeMap::new();
        let mut of_curve: BTreeMap<Id, Vec<u32>> = BTreeMap::new();
        for &s in surfaces {
            let surface = self.surface(s)?;
            let mut loops = Vec::with_capacity(surface.loops.len());
            for l in &surface.loops {
                let mut ids: Vec<u32> = Vec::new();
                for u in l {
                    if let std::collections::btree_map::Entry::Vacant(slot) =
                        of_curve.entry(u.curve)
                    {
                        let c = self.curve(u.curve)?;
                        let p = divide(u.curve)?;
                        if p.len() < 2 {
                            return degenerate(format!("curve {} has no length", u.curve));
                        }
                        let mut end = |point: Id, points: &mut Vec<V3>| -> Result<u32> {
                            if let Some(&i) = at_point.get(&point) {
                                return Ok(i);
                            }
                            let i = points.len() as u32;
                            points.push(self.point(point)?);
                            at_point.insert(point, i);
                            Ok(i)
                        };
                        let first = end(c.start, &mut shell.points)?;
                        let last = end(c.end, &mut shell.points)?;
                        let mut chain = vec![first];
                        for &q in &p[1..p.len() - 1] {
                            chain.push(shell.points.len() as u32);
                            shell.points.push(q);
                        }
                        chain.push(last);
                        slot.insert(chain);
                    }
                    let mut chain = of_curve.get(&u.curve).cloned().unwrap_or_default();
                    if u.reversed {
                        chain.reverse();
                    }
                    chain.pop();
                    ids.extend(chain);
                }
                loops.push(ids);
            }
            let made = mesh_face(self, s, &loops, &mut shell.points, fill)?;
            shell.faces.extend(std::iter::repeat_n(s, made.len()));
            shell.triangles.extend(made);
        }
        Ok(shell)
    }

    /// A watertight triangulation within `tolerance` of the surfaces.
    pub fn tessellate_shell(&self, surfaces: &[Id], tolerance: f64) -> Result<Shell> {
        let tolerance = if tolerance > 0.0 && tolerance.is_finite() {
            tolerance
        } else {
            self.extent() * 1e-3
        };
        let fill = Fill::Chord {
            tolerance: tolerance / self.extent(),
        };
        let fill = match fill {
            Fill::Chord { .. } => Fill::Chord { tolerance },
            f => f,
        };
        self.shell_triangles(surfaces, fill, |c| Ok(self.shape(c)?.tessellate(tolerance)))
    }

    /// The solid's triangulation, turned outward. Refused when it is not closed.
    pub fn solid_shell(&self, solid: Id, tolerance: f64) -> Result<Shell> {
        let s = self.solid(solid)?;
        let mut shell = self.tessellate_shell(&s.surfaces, tolerance)?;
        orient_outward(&shell.points, &mut shell.triangles)
            .map_err(|e| GeomError::Invalid(format!("solid {solid}: {e}")))?;
        Ok(shell)
    }

    pub fn solid(&self, id: Id) -> Result<&Solid> {
        self.solids.get(&id).ok_or(GeomError::Missing("solid", id))
    }

    /// Volume, centroid and area, from two triangulations extrapolated to a
    /// chord error of zero.
    pub fn solid_properties(&self, id: Id) -> Result<Properties> {
        let coarse = self.extent() * 4e-5;
        let a = self.solid_shell(id, coarse)?;
        let b = self.solid_shell(id, coarse / 4.0)?;
        let o = a.points.first().copied().unwrap_or([0.0; 3]);
        let (va, ma, aa) = integrate(&a.points, &a.triangles, o);
        let (vb, mb, ab) = integrate(&b.points, &b.triangles, o);
        let better = |x: f64, y: f64| y + (y - x) / 3.0;
        let volume = better(va, vb);
        let moment: V3 = std::array::from_fn(|k| better(ma[k], mb[k]));
        if !(volume.abs() > 0.0) {
            return degenerate(format!("solid {id} has no volume"));
        }
        Ok(Properties {
            volume,
            centroid: add(o, scale(moment, 1.0 / volume)),
            area: better(aa, ab),
        })
    }

    /// Whether the surfaces close: every curve bounds two faces (a seam counts
    /// twice within one face).
    pub fn check_shell(&self, surfaces: &[Id]) -> Result<Check> {
        let mut uses: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for &s in surfaces {
            for u in self.surface(s)?.loops.iter().flatten() {
                uses.entry(u.curve).or_default().push(s);
            }
        }
        let mut check = Check::default();
        for (c, faces) in uses {
            match faces.len() {
                2 => {}
                1 => check.free.push((c, faces[0])),
                _ => check.branched.push(c),
            }
        }
        for &(c, s) in check.free.iter().take(10) {
            check.messages.push(format!(
                "curve {c} is a free edge: only surface {s} uses it"
            ));
        }
        if check.free.len() > 10 {
            check
                .messages
                .push(format!("{} more free edges", check.free.len() - 10));
        }
        for &c in check.branched.iter().take(10) {
            check
                .messages
                .push(format!("curve {c} is shared by more than two surfaces"));
        }
        if surfaces.is_empty() {
            check.messages.push("there are no surfaces".into());
        }
        Ok(check)
    }

    /// The full validity check: closed, triangulates, consistently orientable
    /// and encloses a volume.
    pub fn check_solid(&self, id: Id) -> Result<Vec<String>> {
        let s = self.solid(id)?;
        let mut check = self.check_shell(&s.surfaces)?;
        if check.closed() {
            match self.solid_shell(id, self.extent() * 1e-3) {
                Ok(shell) => {
                    let o = shell.points.first().copied().unwrap_or([0.0; 3]);
                    let v = integrate(&shell.points, &shell.triangles, o).0;
                    if !(v > 0.0) {
                        check.messages.push("the shell encloses no volume".into());
                    }
                }
                Err(e) => check.messages.push(e.to_string()),
            }
        }
        Ok(check.messages)
    }

    /// A solid from a closed set of surfaces.
    pub fn add_solid(&mut self, surfaces: &[Id], title: &str) -> Result<Id> {
        let mut seen = BTreeSet::new();
        let surfaces: Vec<Id> = surfaces
            .iter()
            .copied()
            .filter(|s| seen.insert(*s))
            .collect();
        let check = self.check_shell(&surfaces)?;
        if !check.closed() {
            return invalid(format!(
                "the surfaces do not close into a solid: {}",
                check.messages.join("; ")
            ));
        }
        let id = next_id(&self.solids);
        self.solids.insert(
            id,
            Solid {
                id,
                surfaces,
                title: title.into(),
                mesh_size: None,
            },
        );
        // Orientable and triangulable, or no solid at all.
        if let Err(e) = self.solid_shell(id, self.extent() * 2e-3) {
            self.solids.remove(&id);
            return Err(e);
        }
        Ok(id)
    }

    /// The solid swept by a planar surface (holes and all) along `vector`.
    pub fn extrude_solid(&mut self, surface: Id, vector: V3, tolerance: f64) -> Result<Id> {
        let s = self.surface(surface)?.clone();
        let SurfaceKind::Plane { origin, u, v } = s.kind else {
            return invalid("a solid is extruded from a planar surface");
        };
        let normal = cross(u, v);
        if !finite(vector) || !(dot(vector, normal).abs() > tolerance.max(1e-12)) {
            return degenerate("the extrusion vector lies in the plane of the surface: no volume");
        }
        let mut g = self.clone();
        let mut sweep = Sweep::new(tolerance, move |p| add(p, vector));
        let mut faces = vec![surface];
        let mut top_loops = Vec::new();
        for l in &s.loops {
            let mut top = Vec::new();
            for use_ in l {
                let t = sweep.copy_curve(&mut g, use_.curve, |k| shift(k, vector))?;
                top.push(CurveUse {
                    curve: t,
                    reversed: use_.reversed,
                });
                let c = g.curve(use_.curve)?.clone();
                let right = sweep.rail(&mut g, c.end, |g, a, b| g.line_between(a, b))?;
                let left = sweep.rail(&mut g, c.start, |g, a, b| g.line_between(a, b))?;
                let loops = vec![
                    CurveUse::new(c.id),
                    CurveUse::new(right),
                    CurveUse::back(t),
                    CurveUse::back(left),
                ];
                faces.push(g.side_face(
                    SurfaceKind::Extruded {
                        profile: CurveUse::new(c.id),
                        vector,
                    },
                    loops,
                ));
            }
            top_loops.push(top);
        }
        let top = next_id(&g.surfaces);
        g.surfaces.insert(
            top,
            Surface {
                id: top,
                kind: SurfaceKind::Plane {
                    origin: add(origin, vector),
                    u,
                    v,
                },
                loops: top_loops,
                mesh_size: None,
            },
        );
        faces.push(top);
        let id = g.add_solid(&faces, "Extruded")?;
        *self = g;
        Ok(id)
    }

    /// The solid swept by a planar surface turned about an axis in its plane.
    pub fn revolve_solid(
        &mut self,
        surface: Id,
        origin: V3,
        axis: V3,
        degrees: f64,
        tolerance: f64,
    ) -> Result<Id> {
        let s = self.surface(surface)?.clone();
        let SurfaceKind::Plane {
            origin: po,
            u: pu,
            v: pv,
        } = s.kind
        else {
            return invalid("a solid is revolved from a planar surface");
        };
        let Some(k) = unit(axis) else {
            return degenerate("the revolve axis has no direction");
        };
        if !(degrees.abs() > 1e-6 && degrees.abs() <= 360.0 + 1e-9) {
            return invalid("the revolve angle must be above 0 and at most 360 degrees");
        }
        let n = cross(pu, pv);
        if dot(n, k).abs() > 1e-9 || dot(sub(origin, po), n).abs() > tolerance.max(1e-9) {
            return invalid("the revolve axis must lie in the plane of the surface");
        }
        let full = degrees.abs() > 360.0 - 1e-6;
        // Sweep the positive way about `k`.
        let k = scale(k, degrees.signum());
        let angle = if full {
            TAU
        } else {
            degrees.abs().to_radians()
        };
        let radial = |p: V3| {
            let d = sub(p, origin);
            sub(d, scale(k, dot(d, k)))
        };
        // Clear of the axis, and all on one side of it.
        let mut side: Option<V3> = None;
        for l in &s.loops {
            for p in self.loop_points(l, self.extent() * 1e-4)? {
                let r = radial(p);
                if norm(r) <= tolerance.max(1e-12) {
                    return degenerate(
                        "the surface touches the axis; keep it clear of the axis (not supported yet)",
                    );
                }
                match side {
                    None => side = Some(r),
                    Some(a) if dot(a, r) < 0.0 => {
                        return degenerate("the surface crosses the axis")
                    }
                    Some(_) => {}
                }
            }
        }
        let turn = |p: V3| add(origin, rotate(sub(p, origin), k, angle));
        let mut g = self.clone();
        let mut sweep = Sweep::new(tolerance, turn);
        let mut faces = Vec::new();
        if !full {
            faces.push(surface);
        }
        let mut top_loops = Vec::new();
        for l in &s.loops {
            let mut top = Vec::new();
            for use_ in l {
                let c = g.curve(use_.curve)?.clone();
                let t = if full {
                    c.id
                } else {
                    sweep.copy_curve(&mut g, c.id, |kind| turned(kind, origin, k, angle))?
                };
                top.push(CurveUse {
                    curve: t,
                    reversed: use_.reversed,
                });
                let circle = |g: &mut Geometry, a: Id, b: Id| {
                    let p = g.point(a)?;
                    let center = add(origin, scale(k, dot(sub(p, origin), k)));
                    g.add_curve(
                        CurveKind::Arc {
                            center,
                            normal: k,
                            sweep: angle,
                        },
                        a,
                        b,
                    )
                };
                let right = sweep.rail(&mut g, c.end, circle)?;
                let left = sweep.rail(&mut g, c.start, circle)?;
                let shape = g.shape(c.id)?;
                let direction = shape.tangent(0.5).unwrap_or(k);
                let straight = c.kind == CurveKind::Line;
                let (a, b) = (shape.point(0.0), shape.point(1.0));
                let along = straight && norm(cross(direction, k)) < 1e-9;
                let across = straight && dot(direction, k).abs() < 1e-9;
                let loops = if full && across {
                    // A flat ring: two circles.
                    vec![vec![CurveUse::new(right)], vec![CurveUse::back(left)]]
                } else if full && along {
                    vec![vec![CurveUse::new(left)], vec![CurveUse::back(right)]]
                } else {
                    vec![vec![
                        CurveUse::new(c.id),
                        CurveUse::new(right),
                        CurveUse::back(t),
                        CurveUse::back(left),
                    ]]
                };
                let kind = if across {
                    let center = add(origin, scale(k, dot(sub(a, origin), k)));
                    let x = unit(radial(a)).unwrap_or_else(|| perpendicular(k));
                    SurfaceKind::Plane {
                        origin: center,
                        u: x,
                        v: cross(k, x),
                    }
                } else if along {
                    SurfaceKind::Cylinder {
                        origin,
                        axis: k,
                        x: unit(radial(a)).unwrap_or_else(|| perpendicular(k)),
                        radius: norm(radial(b)),
                    }
                } else {
                    SurfaceKind::Revolved {
                        profile: CurveUse::new(c.id),
                        origin,
                        axis: k,
                        angle,
                    }
                };
                let mut loops = loops;
                if full && across && norm(radial(b)) < norm(radial(a)) {
                    loops.swap(0, 1);
                }
                let id = next_id(&g.surfaces);
                g.surfaces.insert(
                    id,
                    Surface {
                        id,
                        kind,
                        loops,
                        mesh_size: None,
                    },
                );
                faces.push(id);
            }
            top_loops.push(top);
        }
        if !full {
            let x = |v: V3| rotate(v, k, angle);
            let id = next_id(&g.surfaces);
            g.surfaces.insert(
                id,
                Surface {
                    id,
                    kind: SurfaceKind::Plane {
                        origin: turn(po),
                        u: x(pu),
                        v: x(pv),
                    },
                    loops: top_loops,
                    mesh_size: None,
                },
            );
            faces.push(id);
        }
        let id = g.add_solid(&faces, "Revolved")?;
        // A full turn consumes the profile surface: it is not a face.
        if full && g.solids_of_surface(surface).is_empty() {
            g.surfaces.remove(&surface);
            g.mesh.surfaces.remove(&surface);
        }
        *self = g;
        Ok(id)
    }

    fn side_face(&mut self, kind: SurfaceKind, loops: Vec<CurveUse>) -> Id {
        let id = next_id(&self.surfaces);
        self.surfaces.insert(
            id,
            Surface {
                id,
                kind,
                loops: vec![loops],
                mesh_size: None,
            },
        );
        id
    }

    /// A box with one corner at `corner` and edges `size` along x, y, z.
    pub fn add_box(&mut self, corner: V3, size: V3, tolerance: f64) -> Result<Id> {
        if !finite(corner) || !finite(size) || !size.iter().all(|s| s.abs() > tolerance) {
            return degenerate("a box needs three edge lengths above the merge tolerance");
        }
        let mut g = self.clone();
        let made = g.add_rectangle(
            corner,
            [size[0], 0.0, 0.0],
            [0.0, size[1], 0.0],
            true,
            tolerance,
        )?;
        let face = made.surfaces.first().copied().unwrap_or(0);
        let id = g.extrude_solid(face, [0.0, 0.0, size[2]], tolerance)?;
        if let Some(s) = g.solids.get_mut(&id) {
            s.title = "Box".into();
        }
        *self = g;
        Ok(id)
    }

    /// A cylinder from the circle at `base` along `axis`.
    pub fn add_cylinder(
        &mut self,
        base: V3,
        axis: V3,
        radius: f64,
        height: f64,
        tolerance: f64,
    ) -> Result<Id> {
        let Some(k) = unit(axis) else {
            return degenerate("a cylinder needs an axis direction");
        };
        if !(height.abs() > tolerance && height.is_finite()) {
            return degenerate("a cylinder needs a height");
        }
        let mut g = self.clone();
        let circle = g.add_circle(base, k, radius)?;
        let face = g.add_planar_surface(&[circle], tolerance)?;
        let id = g.extrude_solid(face, scale(k, height), tolerance)?;
        if let Some(s) = g.solids.get_mut(&id) {
            s.title = "Cylinder".into();
        }
        *self = g;
        Ok(id)
    }

    /// Solids that have `surface` as a face.
    pub fn solids_of_surface(&self, surface: Id) -> Vec<Id> {
        self.solids
            .values()
            .filter(|s| s.surfaces.contains(&surface))
            .map(|s| s.id)
            .collect()
    }
}

fn shift(kind: &CurveKind, v: V3) -> CurveKind {
    match kind {
        CurveKind::Line => CurveKind::Line,
        CurveKind::Arc {
            center,
            normal,
            sweep,
        } => CurveKind::Arc {
            center: add(*center, v),
            normal: *normal,
            sweep: *sweep,
        },
        CurveKind::Spline(n) => {
            let mut n = n.clone();
            n.points.iter_mut().for_each(|p| *p = add(*p, v));
            CurveKind::Spline(n)
        }
    }
}

fn turned(kind: &CurveKind, origin: V3, k: V3, angle: f64) -> CurveKind {
    let turn = |p: V3| add(origin, rotate(sub(p, origin), k, angle));
    match kind {
        CurveKind::Line => CurveKind::Line,
        CurveKind::Arc {
            center,
            normal,
            sweep,
        } => CurveKind::Arc {
            center: turn(*center),
            normal: rotate(*normal, k, angle),
            sweep: *sweep,
        },
        CurveKind::Spline(n) => {
            let mut n = n.clone();
            n.points.iter_mut().for_each(|p| *p = turn(*p));
            CurveKind::Spline(n)
        }
    }
}

/// The points and curves a sweep has already made, so faces share them.
struct Sweep<F: Fn(V3) -> V3> {
    tolerance: f64,
    map: F,
    points: BTreeMap<Id, Id>,
    curves: BTreeMap<Id, Id>,
    rails: BTreeMap<Id, Id>,
}

impl<F: Fn(V3) -> V3> Sweep<F> {
    fn new(tolerance: f64, map: F) -> Self {
        Sweep {
            tolerance,
            map,
            points: BTreeMap::new(),
            curves: BTreeMap::new(),
            rails: BTreeMap::new(),
        }
    }

    fn point(&mut self, g: &mut Geometry, p: Id) -> Result<Id> {
        if let Some(&q) = self.points.get(&p) {
            return Ok(q);
        }
        let at = (self.map)(g.point(p)?);
        let q = g.point_at(at, self.tolerance)?;
        self.points.insert(p, q);
        Ok(q)
    }

    fn copy_curve(
        &mut self,
        g: &mut Geometry,
        id: Id,
        moved: impl Fn(&CurveKind) -> CurveKind,
    ) -> Result<Id> {
        if let Some(&c) = self.curves.get(&id) {
            return Ok(c);
        }
        let c = g.curve(id)?.clone();
        let (a, b) = (self.point(g, c.start)?, self.point(g, c.end)?);
        let new = match moved(&c.kind) {
            CurveKind::Line => g.line_between(a, b)?,
            kind => g.add_curve(kind, a, b)?,
        };
        self.curves.insert(id, new);
        Ok(new)
    }

    /// The curve a point sweeps out.
    fn rail(
        &mut self,
        g: &mut Geometry,
        p: Id,
        make: impl Fn(&mut Geometry, Id, Id) -> Result<Id>,
    ) -> Result<Id> {
        if let Some(&c) = self.rails.get(&p) {
            return Ok(c);
        }
        let q = self.point(g, p)?;
        let c = make(g, p, q)?;
        self.rails.insert(p, c);
        Ok(c)
    }
}

/// Makes the triangles of a closed shell turn the same way, outward (inward on
/// the walls of a void). Errors name the first open or non-manifold edge.
pub fn orient_outward(points: &[V3], triangles: &mut [[u32; 3]]) -> Result<()> {
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(triangles.len() * 2);
    for (i, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            edges.entry(key(t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let at = |e: (u32, u32)| {
        let p = points.get(e.0 as usize).copied().unwrap_or([0.0; 3]);
        format!("({:.6}, {:.6}, {:.6})", p[0], p[1], p[2])
    };
    let mut bad: Vec<_> = edges.iter().filter(|(_, t)| t.len() != 2).collect();
    bad.sort_by_key(|b| *b.0);
    if let Some((&e, t)) = bad.first() {
        return invalid(format!(
            "the shell is not closed: an edge at {} has {} triangle(s); {} such edge(s)",
            at(e),
            t.len(),
            bad.len()
        ));
    }
    let directed = |t: [u32; 3], a: u32, b: u32| (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b);
    let mut component = vec![usize::MAX; triangles.len()];
    let mut members: Vec<Vec<usize>> = Vec::new();
    for seed in 0..triangles.len() {
        if component[seed] != usize::MAX {
            continue;
        }
        let c = members.len();
        component[seed] = c;
        let mut list = vec![seed];
        let mut queue = VecDeque::from([seed]);
        while let Some(i) = queue.pop_front() {
            let t = triangles[i];
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                for &j in &edges[&key(a, b)] {
                    if j == i {
                        continue;
                    }
                    // Neighbours walk the shared edge opposite ways.
                    let same = directed(triangles[j], a, b);
                    if component[j] == usize::MAX {
                        if same {
                            triangles[j].swap(1, 2);
                        }
                        component[j] = c;
                        list.push(j);
                        queue.push_back(j);
                    } else if same {
                        return invalid(format!(
                            "the shell cannot be oriented consistently near {}",
                            at(key(a, b))
                        ));
                    }
                }
            }
        }
        members.push(list);
    }
    let o = points.first().copied().unwrap_or([0.0; 3]);
    for (c, list) in members.iter().enumerate() {
        // Inside how many of the other shells is this one?
        let probe = points[triangles[list[0]][0] as usize];
        let depth = members
            .iter()
            .enumerate()
            .filter(|(d, other)| *d != c && winding(points, triangles, other, probe).abs() > TAU)
            .count();
        let volume: f64 = list
            .iter()
            .map(|&i| {
                let [a, b, d] = triangles[i].map(|v| sub(points[v as usize], o));
                dot(a, cross(b, d))
            })
            .sum();
        if (volume < 0.0) == (depth % 2 == 0) {
            for &i in list {
                triangles[i].swap(1, 2);
            }
        }
    }
    Ok(())
}

/// The solid angle a set of triangles subtends at `p`: about 4 pi inside.
fn winding(points: &[V3], triangles: &[[u32; 3]], list: &[usize], p: V3) -> f64 {
    list.iter()
        .map(|&i| {
            let [a, b, c] = triangles[i].map(|v| sub(points[v as usize], p));
            let (la, lb, lc) = (norm(a), norm(b), norm(c));
            let num = dot(a, cross(b, c));
            let den = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
            2.0 * num.atan2(den)
        })
        .sum()
}
