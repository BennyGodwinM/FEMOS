//! Geometry in the graphics window: translucent surfaces, curves, points,
//! their highlight and picking.

use crate::entity::{EntityRef, Kind};
use crate::gfx::geometry::{
    push_moving_point, push_segment, Built, FaceVertex, Highlight, Inputs, QuadVertex,
};
use crate::theme::ThemeChoice;
use glam::{DVec3, Vec2, Vec3};
use sf_model::Id;
use sf_scene::Camera;
use std::collections::BTreeSet;

/// What was drawn, for picking and highlighting.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub points: Vec<(Id, Vec3)>,
    pub curves: Vec<(Id, Vec<Vec3>)>,
    pub surfaces: Vec<(Id, Vec<[Vec3; 3]>)>,
    pub solids: Vec<(Id, Vec<[Vec3; 3]>)>,
}

fn v3(p: [f64; 3]) -> Vec3 {
    DVec3::from_array(p).as_vec3()
}

fn faces(out: &mut Vec<FaceVertex>, triangles: &[[Vec3; 3]], color: [u8; 4]) {
    for t in triangles {
        let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        out.extend(t.iter().map(|p| FaceVertex {
            pos: p.to_array(),
            normal: normal.to_array(),
            color,
            scalar: -1.0,
            delta: [0.0; 3],
        }));
    }
}

/// Adds the model's geometry to the buffers.
pub fn add(built: &mut Built, i: &Inputs<'_>) {
    let g = &i.model.geometry;
    if g.is_empty() {
        return;
    }
    let v = &i.graphics.view;
    let look = &v.geometry;
    let colors = if i.theme == ThemeChoice::Dark {
        look.dark
    } else {
        look.light
    };
    let rgba = |c: [u8; 3]| [c[0], c[1], c[2], 255];
    let shown = |kind: Kind, id: Id| !i.hidden.contains(&EntityRef::new(kind, id));
    let tolerance = (g.extent() * f64::from(look.chord_tolerance)).max(1e-12);
    let mut drawn = Drawn::default();
    // The solid each surface bounds; its faces are shaded with the solid.
    let of_solid: std::collections::BTreeMap<Id, Id> = g
        .solids
        .values()
        .flat_map(|s| s.surfaces.iter().map(move |&f| (f, s.id)))
        .collect();
    let mut solids: std::collections::BTreeMap<Id, Vec<[Vec3; 3]>> = Default::default();
    if v.show_surfaces {
        let hidden = |id| of_solid.get(&id).is_some_and(|&s| !shown(Kind::Solid, s));
        for &id in g
            .surfaces
            .keys()
            .filter(|&&id| shown(Kind::Surface, id) && !hidden(id))
        {
            // A surface that cannot be drawn still has its boundary.
            let Ok(t) = g.tessellate_surface(id, tolerance) else {
                continue;
            };
            let triangles: Vec<[Vec3; 3]> = t
                .triangles
                .iter()
                .filter_map(|tri| {
                    let p = |k: usize| t.points.get(tri[k] as usize).map(|&p| v3(p));
                    Some([p(0)?, p(1)?, p(2)?])
                })
                .collect();
            built.fit_points.extend(triangles.iter().flatten().copied());
            match of_solid.get(&id) {
                Some(&solid) => {
                    // A meshed solid shows its elements instead.
                    if !g.mesh.solids.contains_key(&solid) {
                        faces(&mut built.solid_faces, &triangles, rgba(colors.solid));
                    }
                    solids.entry(solid).or_default().extend(&triangles);
                }
                None => faces(&mut built.geo_faces, &triangles, rgba(colors.surface)),
            }
            drawn.surfaces.push((id, triangles));
        }
    }
    drawn.solids = solids.into_iter().collect();
    if v.show_curves {
        for &id in g.curves.keys().filter(|&&id| shown(Kind::Curve, id)) {
            let Ok(shape) = g.shape(id) else { continue };
            let line: Vec<Vec3> = shape.tessellate(tolerance).into_iter().map(v3).collect();
            for w in line.windows(2) {
                push_segment(
                    &mut built.geo_lines,
                    w[0].to_array(),
                    w[1].to_array(),
                    rgba(colors.curve),
                    [-1.0; 2],
                );
            }
            built.fit_points.extend(&line);
            drawn.curves.push((id, line));
        }
    }
    if v.show_points {
        for p in g.points.values().filter(|p| shown(Kind::Point, p.id)) {
            let at = v3(p.xyz);
            push_moving_point(
                &mut built.geo_points,
                at.to_array(),
                rgba(colors.point),
                -1.0,
                [0.0; 3],
            );
            built.fit_points.push(at);
            drawn.points.push((p.id, at));
        }
    }
    built.fit_points.retain(|p| p.is_finite());
    built.geo = drawn;
}

/// Draws the selected geometry over the scene.
pub fn highlight(
    out: &mut Highlight,
    built: &Built,
    selected: &BTreeSet<EntityRef>,
    color: [u8; 4],
) {
    let line = |out: &mut Vec<QuadVertex>, a: Vec3, b: Vec3| {
        push_segment(out, a.to_array(), b.to_array(), color, [-1.0; 2])
    };
    let has = |kind: Kind, id: Id| selected.contains(&EntityRef::new(kind, id));
    for (id, p) in &built.geo.points {
        if has(Kind::Point, *id) {
            push_moving_point(&mut out.points, p.to_array(), color, -1.0, [0.0; 3]);
        }
    }
    for (id, curve) in &built.geo.curves {
        if has(Kind::Curve, *id) {
            for w in curve.windows(2) {
                line(&mut out.lines, w[0], w[1]);
            }
        }
    }
    for (id, triangles) in &built.geo.surfaces {
        if has(Kind::Surface, *id) {
            faces(&mut out.faces, triangles, color);
        }
    }
    for (id, triangles) in &built.geo.solids {
        if has(Kind::Solid, *id) {
            faces(&mut out.faces, triangles, color);
        }
    }
}

/// Projects to window points; `None` behind the eye.
fn screen(camera: &Camera, size: Vec2, p: Vec3) -> Option<(Vec2, f32)> {
    camera.project(p, size).map(|s| (Vec2::new(s.x, s.y), s.z))
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 {
        ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + d * t)
}

/// The geometry of `kind` under a point of the window.
pub fn pick(
    drawn: &Drawn,
    camera: &Camera,
    size: Vec2,
    at: Vec2,
    tolerance: f32,
    kind: Kind,
) -> Option<Id> {
    let to = |p: Vec3| screen(camera, size, p);
    let nearest = |found: Vec<(Id, f32)>| {
        found
            .into_iter()
            .filter(|f| f.1 <= tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|f| f.0)
    };
    match kind {
        Kind::Point => nearest(
            drawn
                .points
                .iter()
                .filter_map(|(id, p)| Some((*id, to(*p)?.0.distance(at))))
                .collect(),
        ),
        Kind::Curve => nearest(
            drawn
                .curves
                .iter()
                .map(|(id, line)| {
                    let d = line
                        .windows(2)
                        .filter_map(|w| Some(segment_distance(at, to(w[0])?.0, to(w[1])?.0)))
                        .fold(f32::INFINITY, f32::min);
                    (*id, d)
                })
                .collect(),
        ),
        Kind::Surface | Kind::Solid => {
            // The nearest surface or solid the point is over.
            let mut best: Option<(Id, f32)> = None;
            let list = if kind == Kind::Solid {
                &drawn.solids
            } else {
                &drawn.surfaces
            };
            for (id, triangles) in list {
                for t in triangles {
                    let (Some(a), Some(b), Some(c)) = (to(t[0]), to(t[1]), to(t[2])) else {
                        continue;
                    };
                    let side = |p: Vec2, q: Vec2| (q - p).perp_dot(at - p);
                    let s = [side(a.0, b.0), side(b.0, c.0), side(c.0, a.0)];
                    if s.iter().all(|&x| x >= 0.0) || s.iter().all(|&x| x <= 0.0) {
                        let depth = (a.1 + b.1 + c.1) / 3.0;
                        if best.is_none_or(|x| depth < x.1) {
                            best = Some((*id, depth));
                        }
                    }
                }
            }
            best.map(|b| b.0)
        }
        _ => None,
    }
}

/// The geometry of `kind` in a dragged box: all of it inside, or, when
/// `touching`, any of its drawn points.
pub fn pick_box(
    drawn: &Drawn,
    camera: &Camera,
    size: Vec2,
    corners: [Vec2; 2],
    touching: bool,
    kind: Kind,
) -> Vec<Id> {
    let (lo, hi) = (corners[0].min(corners[1]), corners[0].max(corners[1]));
    let within = |p: &Vec3| {
        screen(camera, size, *p).is_some_and(|(s, _)| s.cmpge(lo).all() && s.cmple(hi).all())
    };
    let take = |points: &[Vec3]| {
        if touching {
            points.iter().any(within)
        } else {
            !points.is_empty() && points.iter().all(within)
        }
    };
    match kind {
        Kind::Point => drawn
            .points
            .iter()
            .filter(|(_, p)| within(p))
            .map(|x| x.0)
            .collect(),
        Kind::Curve => drawn
            .curves
            .iter()
            .filter(|(_, l)| take(l))
            .map(|x| x.0)
            .collect(),
        Kind::Surface => drawn
            .surfaces
            .iter()
            .filter(|(_, t)| take(t.as_flattened()))
            .map(|x| x.0)
            .collect(),
        Kind::Solid => drawn
            .solids
            .iter()
            .filter(|(_, t)| take(t.as_flattened()))
            .map(|x| x.0)
            .collect(),
        _ => Vec::new(),
    }
}
