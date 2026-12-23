//! Line glyphs for loads, constraints and coordinate systems.

use crate::scene::{bounds_of, vec3};
use crate::vertex::LineVertex;
use glam::Vec3;
use sf_model::coords::Frames;
use sf_model::topology::Shape;
use sf_model::{CoordKind, Dofs, Element, ElementKind, Id, Load, Model, V3};
use std::collections::{BTreeMap, BTreeSet};

/// What to annotate and how.
#[derive(Clone, Debug)]
pub struct AnnotationOptions {
    /// Load sets (or load combinations) to draw.
    pub load_sets: Vec<Id>,
    /// Constraint sets to draw.
    pub constraint_sets: Vec<Id>,
    /// Also draw the nodes' permanent constraints.
    pub permanent_constraints: bool,
    /// Draw a triad for every coordinate system of the model.
    pub coord_systems: bool,
    /// Draw a triad for the basic system at its origin.
    pub basic_triad: bool,
    /// Glyph length as a fraction of the model's bounding-box diagonal.
    pub size: f32,
    /// Scale force, moment and pressure arrows by magnitude relative to the
    /// largest of the same type (never below `min_length` of the full length).
    pub scale_by_magnitude: bool,
    /// Shortest magnitude-scaled arrow, as a fraction of the full length.
    pub min_length: f32,
    /// Arrow head length as a fraction of the arrow length.
    pub head: f32,
    /// Force arrow colour.
    pub force_color: [u8; 4],
    /// Moment (double-headed) arrow colour.
    pub moment_color: [u8; 4],
    /// Pressure arrow colour.
    pub pressure_color: [u8; 4],
    /// Gravity arrow colour.
    pub gravity_color: [u8; 4],
    /// Constraint glyph colour.
    pub constraint_color: [u8; 4],
    /// Triad colours for the first, second and third axis.
    pub axis_colors: [[u8; 4]; 3],
}

impl Default for AnnotationOptions {
    fn default() -> Self {
        AnnotationOptions {
            load_sets: Vec::new(),
            constraint_sets: Vec::new(),
            permanent_constraints: true,
            coord_systems: true,
            basic_triad: false,
            size: 0.05,
            scale_by_magnitude: false,
            min_length: 0.2,
            head: 0.25,
            force_color: [255, 90, 60, 255],
            moment_color: [255, 170, 40, 255],
            pressure_color: [220, 80, 255, 255],
            gravity_color: [120, 220, 255, 255],
            constraint_color: [70, 200, 255, 255],
            axis_colors: [[230, 60, 60, 255], [60, 200, 80, 255], [80, 130, 255, 255]],
        }
    }
}

/// A text anchor in world space.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Where the text goes.
    pub pos: Vec3,
    /// The text.
    pub text: String,
    /// Colour matching the glyph.
    pub color: [u8; 4],
}

/// Glyph segments (two vertices each) and their labels.
#[derive(Clone, Debug, Default)]
pub struct Annotations {
    /// Segment end vertices; `scalar` is always NaN.
    pub lines: Vec<LineVertex>,
    /// Text anchors.
    pub labels: Vec<Label>,
}

impl Annotations {
    fn segment(&mut self, a: Vec3, b: Vec3, color: [u8; 4]) {
        for p in [a, b] {
            self.lines.push(LineVertex {
                pos: p.to_array(),
                color,
                scalar: f32::NAN,
            });
        }
    }

    fn label(&mut self, pos: Vec3, text: String, color: [u8; 4]) {
        self.labels.push(Label { pos, text, color });
    }

    /// Shaft plus four head strokes per head (5 segments, 9 when `double`).
    fn arrow(&mut self, tail: Vec3, tip: Vec3, head: f32, double: bool, color: [u8; 4]) {
        let along = tip - tail;
        let length = along.length();
        let dir = along.normalize_or_zero();
        if length <= 0.0 || dir == Vec3::ZERO {
            return;
        }
        self.segment(tail, tip, color);
        let (u, v) = dir.any_orthonormal_pair();
        let h = head * length;
        let tips = if double {
            vec![tip, tip - dir * h]
        } else {
            vec![tip]
        };
        for t in tips {
            for side in [u, -u, v, -v] {
                self.segment(t, t - dir * h + side * (0.4 * h), color);
            }
        }
    }
}

struct Ctx<'a> {
    model: &'a Model,
    frames: Frames,
    positions: BTreeMap<Id, V3>,
}

impl Ctx<'_> {
    /// Components in `cs` at `at`, turned into the basic system.
    fn to_basic(&self, cs: Id, at: V3, v: V3) -> Option<Vec3> {
        if cs == 0 {
            Some(vec3(v))
        } else {
            self.frames.vector_to_basic(cs, at, v).map(vec3)
        }
    }

    fn corners(&self, e: &Element, face: &[usize]) -> Option<Vec<Vec3>> {
        face.iter()
            .map(|&i| self.positions.get(e.nodes.get(i)?).map(|p| vec3(*p)))
            .collect()
    }

    /// Centroid and outward (right-hand) normal of the loaded face.
    fn face_geometry(&self, e: &Element, face: Option<(Id, Id)>) -> Option<(Vec3, Vec3)> {
        let faces = e.kind.faces();
        let index = match (e.kind.shape(), face) {
            (Shape::Surface, _) => 0,
            (Shape::Solid, Some((g1, g2))) => {
                let has = |f: &[usize], g: Id| f.iter().any(|&i| e.nodes.get(i) == Some(&g));
                // Tetrahedra: the second node is the corner off the face.
                if matches!(e.kind, ElementKind::Tetra4 | ElementKind::Tetra10) {
                    faces.iter().position(|f| has(f, g1) && !has(f, g2))?
                } else {
                    faces
                        .iter()
                        .position(|f| has(f, g1) && has(f, g2))
                        .or_else(|| faces.iter().position(|f| f.len() == 3 && has(f, g1)))?
                }
            }
            _ => return None,
        };
        let p = self.corners(e, faces.get(index)?)?;
        if p.len() < 3 {
            return None;
        }
        let centroid = p.iter().copied().sum::<Vec3>() / p.len() as f32;
        // Newell's method: valid for warped and non-convex faces.
        let normal = (0..p.len())
            .map(|i| (p[i] - centroid).cross(p[(i + 1) % p.len()] - centroid))
            .sum::<Vec3>()
            .normalize_or_zero();
        Some((centroid, normal))
    }
}

enum Arrow {
    Force,
    Moment,
    Pressure,
}

struct Pending {
    kind: Arrow,
    /// Where the tip sits.
    at: Vec3,
    dir: Vec3,
    magnitude: f64,
}

fn expand_load_sets(model: &Model, ids: &[Id]) -> Vec<(f64, Id)> {
    let mut out = Vec::new();
    for &id in ids {
        match model.load_combinations.get(&id) {
            Some(c) if !model.load_sets.contains_key(&id) => {
                out.extend(c.terms.iter().map(|&(f, set)| (f * c.scale, set)));
            }
            _ => out.push((1.0, id)),
        }
    }
    out
}

fn add_loads(
    out: &mut Annotations,
    ctx: &Ctx<'_>,
    o: &AnnotationOptions,
    length: f32,
    corner: Vec3,
) {
    let mut arrows = Vec::new();
    for (factor, set) in expand_load_sets(ctx.model, &o.load_sets) {
        let Some(set) = ctx.model.load_sets.get(&set) else {
            continue;
        };
        for load in &set.loads {
            match load {
                Load::Force { node, cs, vector } | Load::Moment { node, cs, vector } => {
                    let Some(&at) = ctx.positions.get(node) else {
                        continue;
                    };
                    let Some(v) = ctx.to_basic(*cs, at, *vector) else {
                        continue;
                    };
                    let v = v * factor as f32;
                    let kind = if matches!(load, Load::Force { .. }) {
                        Arrow::Force
                    } else {
                        Arrow::Moment
                    };
                    arrows.push(Pending {
                        kind,
                        at: vec3(at),
                        dir: v.normalize_or_zero(),
                        magnitude: f64::from(v.length()),
                    });
                }
                Load::Pressure {
                    element,
                    pressure,
                    face,
                    direction,
                } => {
                    let Some(e) = ctx.model.elements.get(element) else {
                        continue;
                    };
                    let Some((centroid, normal)) = ctx.face_geometry(e, *face) else {
                        continue;
                    };
                    let p = pressure * factor;
                    // Positive pressure pushes along a shell's normal and into a solid.
                    let mut dir = match direction {
                        Some((cs, v)) => {
                            let at = centroid.as_dvec3().to_array();
                            let Some(d) = ctx.to_basic(*cs, at, *v) else {
                                continue;
                            };
                            d.normalize_or_zero()
                        }
                        None if e.kind.shape() == Shape::Solid => -normal,
                        None => normal,
                    };
                    if p < 0.0 {
                        dir = -dir;
                    }
                    arrows.push(Pending {
                        kind: Arrow::Pressure,
                        at: centroid,
                        dir,
                        magnitude: p.abs(),
                    });
                }
                Load::Gravity { cs, accel } => {
                    let Some(v) = ctx.to_basic(*cs, [0.0; 3], *accel) else {
                        continue;
                    };
                    let v = v * factor as f32;
                    let dir = v.normalize_or_zero();
                    let tail = corner;
                    let tip = tail + dir * (2.0 * length);
                    out.arrow(tail, tip, o.head, false, o.gravity_color);
                    out.label(tip, format!("G {}", v.length()), o.gravity_color);
                }
                _ => {}
            }
        }
    }
    let largest = |want: fn(&Arrow) -> bool| {
        arrows
            .iter()
            .filter(|a| want(&a.kind))
            .map(|a| a.magnitude)
            .fold(0.0_f64, f64::max)
    };
    let max = [
        largest(|k| matches!(k, Arrow::Force)),
        largest(|k| matches!(k, Arrow::Moment)),
        largest(|k| matches!(k, Arrow::Pressure)),
    ];
    for a in &arrows {
        if a.magnitude <= 0.0 {
            continue;
        }
        let (slot, color, double) = match a.kind {
            Arrow::Force => (0, o.force_color, false),
            Arrow::Moment => (1, o.moment_color, true),
            Arrow::Pressure => (2, o.pressure_color, false),
        };
        let relative = if o.scale_by_magnitude && max[slot] > 0.0 {
            ((a.magnitude / max[slot]) as f32).max(o.min_length)
        } else {
            1.0
        };
        let tail = a.at - a.dir * (length * relative);
        out.arrow(tail, a.at, o.head, double, color);
        out.label(tail, format!("{}", a.magnitude as f32), color);
    }
}

fn add_constraints(out: &mut Annotations, ctx: &Ctx<'_>, o: &AnnotationOptions, length: f32) {
    let mut fixed: BTreeMap<Id, Dofs> = BTreeMap::new();
    for set in o
        .constraint_sets
        .iter()
        .filter_map(|id| ctx.model.constraint_sets.get(id))
    {
        for spc in &set.spcs {
            let d = fixed.entry(spc.node).or_default();
            d.0 |= spc.dofs.0;
        }
    }
    if o.permanent_constraints {
        for n in ctx
            .model
            .nodes
            .values()
            .filter(|n| !n.permanent_spc.is_empty())
        {
            let d = fixed.entry(n.id).or_default();
            d.0 |= n.permanent_spc.0;
        }
    }
    let s = 0.5 * length;
    for (id, dofs) in fixed {
        let (Some(node), Some(&at)) = (ctx.model.nodes.get(&id), ctx.positions.get(&id)) else {
            continue;
        };
        if dofs.is_empty() {
            continue;
        }
        let p = vec3(at);
        // Directions of the node's displacement system at the node.
        let axes: [Vec3; 3] = std::array::from_fn(|i| {
            let mut unit = [0.0; 3];
            unit[i] = 1.0;
            ctx.to_basic(node.out_cs, at, unit)
                .unwrap_or_else(|| vec3(unit))
                .normalize_or_zero()
        });
        for i in 0..3 {
            let (axis, u, v) = (axes[i], axes[(i + 1) % 3], axes[(i + 2) % 3]);
            // Translation: a stem ending in a bar.
            if dofs.has(i as u8 + 1) {
                let end = p - axis * s;
                out.segment(p, end, o.constraint_color);
                out.segment(
                    end - u * (0.25 * s),
                    end + u * (0.25 * s),
                    o.constraint_color,
                );
            }
            // Rotation: a diamond further out on the same axis.
            if dofs.has(i as u8 + 4) {
                let c = p - axis * (1.35 * s);
                let ring = [u, v, -u, -v].map(|d| c + d * (0.18 * s));
                for k in 0..4 {
                    out.segment(ring[k], ring[(k + 1) % 4], o.constraint_color);
                }
            }
        }
        out.label(p, dofs.digits(), o.constraint_color);
    }
}

fn add_triads(out: &mut Annotations, ctx: &Ctx<'_>, o: &AnnotationOptions, length: f32) {
    let mut ids: BTreeSet<Id> = BTreeSet::new();
    if o.basic_triad {
        ids.insert(0);
    }
    if o.coord_systems {
        ids.extend(ctx.model.coord_systems.keys().copied());
    }
    for id in ids {
        let Some(frame) = ctx.frames.get(id) else {
            continue;
        };
        let origin = vec3(frame.origin);
        let names = match frame.kind {
            CoordKind::Rectangular => ["X", "Y", "Z"],
            CoordKind::Cylindrical => ["R", "T", "Z"],
            CoordKind::Spherical => ["R", "T", "P"],
        };
        for ((axis, color), name) in frame.axes.iter().zip(o.axis_colors).zip(names) {
            let tip = origin + vec3(*axis) * length;
            out.arrow(origin, tip, o.head, false, color);
            out.label(tip, name.to_string(), color);
        }
        out.label(origin, format!("CS {id}"), o.axis_colors[2]);
    }
}

/// Builds load, constraint and coordinate system glyphs.
///
/// Forces, moments and pressures point at the loaded node or face centroid.
/// Gravity is drawn once per load from the maximum corner of the model.
/// Temperatures, enforced displacements and rotation are not drawn.
pub fn build_annotations(model: &Model, options: &AnnotationOptions) -> Annotations {
    let (frames, _) = Frames::new(model);
    let ctx = Ctx {
        model,
        frames,
        positions: model.node_positions(),
    };
    let bounds = bounds_of(ctx.positions.values().map(|p| vec3(*p)));
    let diagonal = bounds.map_or(0.0, |(lo, hi)| (hi - lo).length());
    // A model with no extent still gets visible glyphs.
    let length = options.size * if diagonal > 0.0 { diagonal } else { 1.0 };
    let corner = bounds.map_or(Vec3::ZERO, |b| b.1);
    let mut out = Annotations::default();
    add_loads(&mut out, &ctx, options, length, corner);
    add_constraints(&mut out, &ctx, options, length);
    add_triads(&mut out, &ctx, options, length);
    out
}
