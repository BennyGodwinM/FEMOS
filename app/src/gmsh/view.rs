//! The CAD shape in the graphics window: Gmsh's triangulation shaded face by
//! face, its curves, and the picked entities.

use super::cad::Pick;
use crate::gfx::geometry::{push_segment, Built, FaceVertex};
use crate::state::AppState;
use crate::theme::ThemeChoice;
use eframe::egui;
use glam::{DVec3, Vec2, Vec3};
use sf_gmsh::CadShape;
use sf_scene::Camera;
use std::collections::BTreeSet;
use std::sync::Arc;

/// What a viewport draws of the CAD shape.
#[derive(Clone)]
pub struct CadDisplay {
    pub shape: Arc<CadShape>,
    pub selected: BTreeSet<Pick>,
    pub show: bool,
}

impl PartialEq for CadDisplay {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shape, &other.shape)
            && self.selected == other.selected
            && self.show == other.show
    }
}

const PICKED: [u8; 4] = [255, 190, 40, 255];

fn v3(p: [f64; 3]) -> Vec3 {
    DVec3::from_array(p).as_vec3()
}

/// Whether a surface is picked, itself or by its solid.
fn picked(d: &CadDisplay, surface: i64) -> bool {
    d.selected.contains(&(2, surface))
        || d.shape
            .volumes
            .iter()
            .any(|(&v, s)| d.selected.contains(&(3, v)) && s.surfaces.contains(&surface))
}

/// Adds the shape to the buffers.
pub fn add(
    built: &mut Built,
    d: &CadDisplay,
    graphics: &crate::settings::Graphics,
    theme: ThemeChoice,
) {
    let look = &graphics.view.geometry;
    let colors = if theme == ThemeChoice::Dark {
        look.dark
    } else {
        look.light
    };
    let rgba = |c: [u8; 3]| [c[0], c[1], c[2], 255];
    for (&tag, surface) in &d.shape.surfaces {
        let chosen = picked(d, tag);
        if !(d.show || chosen) {
            continue;
        }
        let color = if chosen { PICKED } else { rgba(colors.surface) };
        for t in &surface.triangles {
            let t = t.map(v3);
            let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
            built.geo_faces.extend(t.iter().map(|p| FaceVertex {
                pos: p.to_array(),
                normal: normal.to_array(),
                color,
                scalar: -1.0,
                delta: [0.0; 3],
            }));
            built.fit_points.extend(t);
        }
    }
    for (&tag, curve) in &d.shape.curves {
        let chosen = d.selected.contains(&(1, tag));
        if !(d.show || chosen) {
            continue;
        }
        let color = if chosen { PICKED } else { rgba(colors.curve) };
        for [a, b] in &curve.segments {
            push_segment(
                &mut built.geo_lines,
                v3(*a).to_array(),
                v3(*b).to_array(),
                color,
                [-1.0; 2],
            );
        }
    }
    built.fit_points.retain(|p| p.is_finite());
    built.bounds = built.fit_points.iter().fold(None, |acc, &p| match acc {
        None => Some((p, p)),
        Some((lo, hi)) => Some((lo.min(p), hi.max(p))),
    });
}

/// The surface nearest the eye under a point of the window.
pub fn pick(shape: &CadShape, camera: &Camera, size: Vec2, at: Vec2) -> Option<i64> {
    let to = |p: [f64; 3]| {
        camera
            .project(v3(p), size)
            .map(|s| (Vec2::new(s.x, s.y), s.z))
    };
    let mut best: Option<(i64, f32)> = None;
    for (&tag, surface) in &shape.surfaces {
        for t in &surface.triangles {
            let (Some(a), Some(b), Some(c)) = (to(t[0]), to(t[1]), to(t[2])) else {
                continue;
            };
            let side = |p: Vec2, q: Vec2| (q - p).perp_dot(at - p);
            let s = [side(a.0, b.0), side(b.0, c.0), side(c.0, a.0)];
            if s.iter().all(|&x| x >= 0.0) || s.iter().all(|&x| x <= 0.0) {
                let depth = (a.1 + b.1 + c.1) / 3.0;
                if best.is_none_or(|x| depth < x.1) {
                    best = Some((tag, depth));
                }
            }
        }
    }
    best.map(|b| b.0)
}

/// Passes the shape to the viewports and takes their clicks on it.
pub fn sync(ctx: &egui::Context, s: &mut AppState) {
    let add_more = ctx.input(|i| i.modifiers.command);
    if let Some(c) = s.gmsh.cad.as_mut() {
        for v in &mut s.views {
            if let Some(tag) = v.viewport.cad_clicked.take() {
                if !add_more {
                    c.selected.clear();
                }
                if !c.selected.remove(&(2, tag)) {
                    c.selected.insert((2, tag));
                }
            }
        }
    }
    let wanted = s.gmsh.cad.as_ref().map(|c| CadDisplay {
        shape: c.shape.clone(),
        selected: c.selected.clone(),
        show: c.show,
    });
    for v in &mut s.views {
        if v.viewport.cad != wanted {
            v.viewport.cad.clone_from(&wanted);
            v.viewport.redraw();
            ctx.request_repaint();
        }
    }
}
