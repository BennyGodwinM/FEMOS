//! Turning a model into vertex buffers.

use crate::convert::{material_of, ContourValues, Conversion, Split};
use crate::vertex::{LineKind, LineVertex, PointVertex, Vertex};
use glam::{DVec3, Vec3};
use sf_model::topology::{free_faces, Shape};
use sf_model::{Element, ElementKind, Id, Model, OutputVector, ResultSet, V3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// How elements are coloured.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ColorMode {
    /// `palette[(property id - 1) % len]`.
    #[default]
    ByProperty,
    /// `palette[(material id - 1) % len]`; laminates use the first ply.
    ByMaterial,
    /// One palette entry per [`ElementKind`].
    ByKind,
    /// Everything in [`SceneOptions::single_color`].
    Single,
}

/// How bars and beams are drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BeamDisplay {
    /// A segment between the end nodes.
    #[default]
    Line,
    /// Reserved for 3D cross-sections; currently drawn like [`BeamDisplay::Line`].
    CrossSection,
}

/// Every choice made while building a [`Scene`].
#[derive(Clone, Debug)]
pub struct SceneOptions {
    /// Element colouring rule.
    pub color_mode: ColorMode,
    /// Colours cycled through by the palette modes. Empty means `single_color`.
    pub palette: Vec<[u8; 4]>,
    /// Colour for [`ColorMode::Single`] and for elements with no property or material.
    pub single_color: [u8; 4],
    /// 0 draws true size; towards 1 every element contracts to its centroid.
    pub shrink: f32,
    /// Emit a point for every node.
    pub show_nodes: bool,
    /// Draw shell and solid outlines.
    pub show_edges: bool,
    /// Draw only edges used by exactly one drawn face (replaces all outlines).
    pub free_edges_only: bool,
    /// Element kinds that are not drawn.
    pub hidden_kinds: HashSet<ElementKind>,
    /// When set, only these elements (and their nodes) are drawn.
    pub visible_elements: Option<BTreeSet<Id>>,
    /// Colour of rigid element spokes.
    pub rigid_color: [u8; 4],
    /// Colour of interpolation element spokes.
    pub interp_color: [u8; 4],
    /// Colour of concentrated mass points.
    pub mass_color: [u8; 4],
    /// Colour of node points.
    pub node_color: [u8; 4],
    /// Colour of element outlines.
    pub edge_color: [u8; 4],
    /// Bar and beam display.
    pub beam_display: BeamDisplay,
    /// How elemental contour values are combined at nodes. Applies when
    /// [`Contour::average_at_nodes`] is set.
    pub conversion: Conversion,
    /// Boundaries the combining does not cross.
    pub split: Split,
}

impl Default for SceneOptions {
    fn default() -> Self {
        SceneOptions {
            color_mode: ColorMode::default(),
            palette: vec![
                [86, 156, 214, 255],
                [220, 160, 70, 255],
                [110, 190, 120, 255],
                [200, 100, 110, 255],
                [160, 130, 210, 255],
                [80, 190, 190, 255],
                [190, 190, 90, 255],
                [210, 130, 180, 255],
            ],
            single_color: [150, 165, 185, 255],
            shrink: 0.0,
            show_nodes: false,
            show_edges: true,
            free_edges_only: false,
            hidden_kinds: HashSet::new(),
            visible_elements: None,
            rigid_color: [230, 60, 200, 255],
            interp_color: [60, 210, 90, 255],
            mass_color: [240, 200, 40, 255],
            node_color: [230, 230, 230, 255],
            edge_color: [20, 20, 20, 255],
            beam_display: BeamDisplay::default(),
            conversion: Conversion::default(),
            split: Split::default(),
        }
    }
}

/// Deformed-shape display.
#[derive(Clone, Copy, Debug)]
pub struct Deform<'a> {
    /// Result set holding the translations.
    pub set: &'a ResultSet,
    /// Multiplier applied to the translations.
    pub scale: f32,
}

/// Contour display of one output vector.
#[derive(Clone, Copy, Debug)]
pub struct Contour<'a> {
    /// Nodal or elemental values.
    pub vector: &'a OutputVector,
    /// Value mapped to 0.
    pub min: f64,
    /// Value mapped to 1.
    pub max: f64,
    /// Elemental vectors only: average the element values at each node.
    pub average_at_nodes: bool,
    /// Elemental vectors only: the values at element corners, entry `i` for
    /// node `i`. Empty where the solver reports the centre only.
    pub corners: &'a [&'a OutputVector],
}

/// Result display settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Post<'a> {
    /// Deformed shape, if any.
    pub deform: Option<Deform<'a>>,
    /// Contour, if any.
    pub contour: Option<Contour<'a>>,
}

/// Drawable buffers. Triangles take three consecutive vertices, segments two.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Triangle vertices.
    pub tris: Vec<Vertex>,
    /// Element id of each triangle.
    pub tri_element: Vec<Id>,
    /// Segment end vertices.
    pub lines: Vec<LineVertex>,
    /// Element id of each segment (0 for lines that belong to no element).
    pub line_element: Vec<Id>,
    /// What each segment stands for.
    pub line_kind: Vec<LineKind>,
    /// Point vertices: nodes (when enabled), masses and grounded springs.
    pub points: Vec<PointVertex>,
    /// Node id of each point.
    pub point_node: Vec<Id>,
    /// Element id of each point (0 for a plain node point).
    pub point_element: Vec<Id>,
    /// Every displayed node with its (deformed) position, whether or not node
    /// points are drawn. Used by picking.
    pub nodes: Vec<(Id, Vec3)>,
    /// Minimum and maximum corners of the displayed nodes.
    pub bounds: Option<(Vec3, Vec3)>,
}

pub(crate) fn vec3(p: V3) -> Vec3 {
    DVec3::from_array(p).as_vec3()
}

/// Diagonal of the bounding box of the points.
pub(crate) fn size_of_points<I: IntoIterator<Item = Vec3>>(points: I) -> f32 {
    bounds_of(points).map_or(0.0, |(lo, hi)| (hi - lo).length())
}

pub(crate) fn bounds_of<I: IntoIterator<Item = Vec3>>(points: I) -> Option<(Vec3, Vec3)> {
    points.into_iter().fold(None, |acc, p| match acc {
        None => Some((p, p)),
        Some((lo, hi)) => Some((lo.min(p), hi.max(p))),
    })
}

/// Translation of a node, taking a component the result set does not carry as
/// zero (a plate bending result may hold T3 only). `None` when the node has
/// none of the three.
fn translation(set: &ResultSet, node: Id) -> Option<V3> {
    use sf_model::results::names;
    let parts = [names::T1, names::T2, names::T3].map(|n| set.vector(n).and_then(|v| v.get(node)));
    parts
        .iter()
        .any(Option::is_some)
        .then(|| parts.map(|p| p.unwrap_or(0.0)))
}

/// Deformation scale that makes the largest translation equal to
/// `fraction_of_model_size` times the model's bounding-box diagonal. Returns 0
/// when there is nothing to scale.
pub fn auto_deform_scale(model: &Model, set: &ResultSet, fraction_of_model_size: f32) -> f32 {
    let positions = model.node_positions();
    let size = size_of_points(positions.values().map(|p| vec3(*p)));
    let largest = positions
        .keys()
        .filter_map(|id| translation(set, *id))
        .map(|t| DVec3::from_array(t).length())
        .filter(|l| l.is_finite())
        .fold(0.0_f64, f64::max);
    if largest > 0.0 {
        (f64::from(fraction_of_model_size * size) / largest) as f32
    } else {
        0.0
    }
}

struct Scalars<'a> {
    contour: Option<(Contour<'a>, ContourValues<'a>)>,
}

impl Scalars<'_> {
    fn normalise(c: &Contour<'_>, value: Option<f64>) -> f32 {
        let Some(v) = value else { return f32::NAN };
        if !v.is_finite() {
            return f32::NAN;
        }
        let range = c.max - c.min;
        if range > 0.0 {
            ((v - c.min) / range).clamp(0.0, 1.0) as f32
        } else if v < c.min {
            0.0
        } else if v > c.max {
            1.0
        } else {
            0.5
        }
    }

    /// Scalar for a vertex of element `element` sitting on node `node`.
    fn at(&self, element: Id, node: Id) -> f32 {
        let Some((c, values)) = &self.contour else {
            return f32::NAN;
        };
        Self::normalise(c, values.at(element, node))
    }
}

fn element_color(model: &Model, element: &Element, options: &SceneOptions) -> [u8; 4] {
    let index = match options.color_mode {
        ColorMode::ByProperty => (element.pid as usize).checked_sub(1),
        ColorMode::ByMaterial => {
            material_of(model, element.pid).and_then(|m| (m as usize).checked_sub(1))
        }
        ColorMode::ByKind => Some(element.kind as usize),
        ColorMode::Single => None,
    };
    match index {
        Some(i) if !options.palette.is_empty() => options.palette[i % options.palette.len()],
        _ => options.single_color,
    }
}

/// A face of a shell or solid element, resolved to the nodes that exist.
struct Face {
    element: Id,
    color: [u8; 4],
    centroid: Vec3,
    /// Nodes in ring order; `true` marks a corner.
    ring: Vec<(Id, Vec3, bool)>,
}

fn triangulate(ring: &[(Id, Vec3, bool)]) -> Vec<[usize; 3]> {
    let n = ring.len();
    let quadratic = (n == 6 || n == 8) && ring.iter().enumerate().all(|(i, r)| r.2 == (i % 2 == 0));
    if quadratic {
        // One triangle at each corner, then the polygon of midside nodes.
        let mut out: Vec<[usize; 3]> = (0..n)
            .step_by(2)
            .map(|i| [i, i + 1, (i + n - 1) % n])
            .collect();
        out.extend((1..n / 2 - 1).map(|k| [1, 2 * k + 1, 2 * k + 3]));
        out
    } else {
        (1..n.saturating_sub(1)).map(|i| [0, i, i + 1]).collect()
    }
}

struct Builder<'a> {
    scene: Scene,
    scalars: Scalars<'a>,
    positions: BTreeMap<Id, Vec3>,
    shrink: f32,
}

impl Builder<'_> {
    fn shrunk(&self, p: Vec3, centroid: Vec3) -> Vec3 {
        p.lerp(centroid, self.shrink)
    }

    fn segment(&mut self, ends: [(Vec3, f32); 2], color: [u8; 4], element: Id, kind: LineKind) {
        for (pos, scalar) in ends {
            self.scene.lines.push(LineVertex {
                pos: pos.to_array(),
                color,
                scalar,
            });
        }
        self.scene.line_element.push(element);
        self.scene.line_kind.push(kind);
    }

    fn point(&mut self, pos: Vec3, color: [u8; 4], scalar: f32, node: Id, element: Id) {
        self.scene.points.push(PointVertex {
            pos: pos.to_array(),
            color,
            scalar,
        });
        self.scene.point_node.push(node);
        self.scene.point_element.push(element);
    }

    fn face(&mut self, face: &Face) {
        for tri in triangulate(&face.ring) {
            let p = tri.map(|i| self.shrunk(face.ring[i].1, face.centroid));
            let normal = (p[1] - p[0])
                .cross(p[2] - p[0])
                .normalize_or_zero()
                .to_array();
            for (corner, pos) in tri.iter().zip(p) {
                let scalar = self.scalars.at(face.element, face.ring[*corner].0);
                self.scene.tris.push(Vertex {
                    pos: pos.to_array(),
                    normal,
                    color: face.color,
                    scalar,
                });
            }
            self.scene.tri_element.push(face.element);
        }
    }

    fn centroid(&self, nodes: &[Id]) -> Vec3 {
        let (sum, n) = nodes
            .iter()
            .filter_map(|id| self.positions.get(id))
            .fold((Vec3::ZERO, 0u32), |(s, n), p| (s + *p, n + 1));
        sum / n.max(1) as f32
    }

    fn resolve_face(&self, e: &Element, face: usize, color: [u8; 4]) -> Option<Face> {
        let corners = *e.kind.faces().get(face)?;
        let ring_indices = *e.kind.face_rings().get(face)?;
        let mut ring = Vec::with_capacity(ring_indices.len());
        for &i in ring_indices {
            let corner = corners.contains(&i);
            match e
                .nodes
                .get(i)
                .and_then(|id| self.positions.get(id).map(|p| (*id, *p)))
            {
                Some((id, p)) => ring.push((id, p, corner)),
                // A missing midside node is allowed, a missing corner is not.
                None if corner => return None,
                None => {}
            }
        }
        let count = e.kind.corner_count().min(e.nodes.len());
        Some(Face {
            element: e.id,
            color,
            centroid: self.centroid(&e.nodes[..count]),
            ring,
        })
    }
}

fn edge_key(a: Id, b: Id) -> (Id, Id) {
    (a.min(b), a.max(b))
}

/// Outlines of the faces. Shared edges are emitted once, except when shrunk,
/// where each element keeps its own.
fn draw_edges(b: &mut Builder<'_>, faces: &[Face], options: &SceneOptions) {
    if !(options.show_edges || options.free_edges_only) {
        return;
    }
    // Corner-to-corner sides of a face, each with the ring nodes along it.
    let sides = |face: &Face| -> Vec<Vec<(Id, Vec3)>> {
        let n = face.ring.len();
        (0..n)
            .filter(|&i| face.ring[i].2)
            .map(|start| {
                let mut path = vec![(face.ring[start].0, face.ring[start].1)];
                for step in 1..=n {
                    let node = face.ring[(start + step) % n];
                    path.push((node.0, node.1));
                    if node.2 {
                        break;
                    }
                }
                path
            })
            .collect()
    };
    let key = |path: &[(Id, Vec3)]| edge_key(path[0].0, path[path.len() - 1].0);

    let mut uses: HashMap<(Id, Id), u32> = HashMap::new();
    if options.free_edges_only {
        for face in faces {
            for path in sides(face) {
                *uses.entry(key(&path)).or_insert(0) += 1;
            }
        }
    }
    let per_element = b.shrink > 0.0;
    let mut done: HashSet<(Id, Id, Id)> = HashSet::new();
    for face in faces {
        for path in sides(face) {
            if options.free_edges_only && uses.get(&key(&path)) != Some(&1) {
                continue;
            }
            for pair in path.windows(2) {
                let (lo, hi) = edge_key(pair[0].0, pair[1].0);
                if lo == hi || !done.insert((if per_element { face.element } else { 0 }, lo, hi)) {
                    continue;
                }
                let ends = [pair[0].1, pair[1].1].map(|p| (b.shrunk(p, face.centroid), f32::NAN));
                b.segment(ends, options.edge_color, face.element, LineKind::Edge);
            }
        }
    }
}

/// Builds the drawable buffers of a model.
///
/// Elements whose corner or end nodes are missing (or sit in an unresolvable
/// coordinate system) are not drawn. Solids show only their skin: faces used
/// by exactly one *visible* solid.
pub fn build_scene(model: &Model, options: &SceneOptions, post: Option<&Post<'_>>) -> Scene {
    let deform = post.and_then(|p| p.deform);
    let positions: BTreeMap<Id, Vec3> = model
        .node_positions()
        .into_iter()
        .map(|(id, p)| {
            let mut p = DVec3::from_array(p);
            if let Some(d) = deform {
                if let Some(t) = translation(d.set, id) {
                    let moved = p + DVec3::from_array(t) * f64::from(d.scale);
                    if moved.is_finite() {
                        p = moved;
                    }
                }
            }
            (id, p.as_vec3())
        })
        .collect();

    let visible = |e: &Element| {
        !options.hidden_kinds.contains(&e.kind)
            && options
                .visible_elements
                .as_ref()
                .is_none_or(|set| set.contains(&e.id))
    };

    let contour = post.and_then(|p| p.contour).map(|c| {
        let conversion = if c.average_at_nodes {
            options.conversion
        } else {
            Conversion::None
        };
        (
            c,
            ContourValues::with_corners(
                model,
                c.vector,
                c.corners,
                conversion,
                options.split,
                &visible,
            ),
        )
    });

    let mut b = Builder {
        scene: Scene::default(),
        scalars: Scalars { contour },
        positions,
        shrink: options.shrink.clamp(0.0, 1.0),
    };

    // The skin of the visible solids. Copy them out only if some are hidden.
    let is_solid = |e: &Element| e.kind.shape() == Shape::Solid;
    let skin = if model.elements.values().any(|e| is_solid(e) && !visible(e)) {
        let elements = model
            .elements
            .iter()
            .filter(|(_, e)| is_solid(e) && visible(e))
            .map(|(id, e)| (*id, e.clone()))
            .collect();
        free_faces(&Model {
            elements,
            ..Model::default()
        })
    } else {
        free_faces(model)
    };

    let mut faces = Vec::new();
    for e in model
        .elements
        .values()
        .filter(|e| visible(e) && e.kind.shape() == Shape::Surface)
    {
        let color = element_color(model, e, options);
        faces.extend((0..e.kind.faces().len()).filter_map(|f| b.resolve_face(e, f, color)));
    }
    for (id, f) in skin {
        if let Some(e) = model.elements.get(&id).filter(|e| visible(e)) {
            faces.extend(b.resolve_face(e, f, element_color(model, e, options)));
        }
    }
    for face in &faces {
        b.face(face);
    }
    draw_edges(&mut b, &faces, options);

    for e in model.elements.values().filter(|e| visible(e)) {
        let found: Vec<(Id, Vec3)> = e
            .nodes
            .iter()
            .filter_map(|id| b.positions.get(id).map(|p| (*id, *p)))
            .collect();
        match e.kind.shape() {
            Shape::Surface | Shape::Solid => {}
            Shape::Line => {
                let color = element_color(model, e, options);
                if let [first, second, ..] = found[..] {
                    let middle = (first.1 + second.1) * 0.5;
                    let ends =
                        [first, second].map(|(n, p)| (b.shrunk(p, middle), b.scalars.at(e.id, n)));
                    b.segment(ends, color, e.id, LineKind::Element);
                } else if let ([(node, p)], 1) =
                    (&found[..], e.nodes.iter().filter(|n| **n != 0).count())
                {
                    // Grounded at the other end.
                    let scalar = b.scalars.at(e.id, *node);
                    b.point(*p, color, scalar, *node, e.id);
                }
            }
            Shape::Point => {
                if let Some(&(node, p)) = found.first() {
                    let scalar = b.scalars.at(e.id, node);
                    b.point(p, options.mass_color, scalar, node, e.id);
                }
            }
            Shape::Constraint => {
                let color = if e.kind == ElementKind::Rigid {
                    options.rigid_color
                } else {
                    options.interp_color
                };
                let Some((hub_id, hub)) = e
                    .nodes
                    .first()
                    .and_then(|id| b.positions.get(id).map(|p| (*id, *p)))
                else {
                    continue;
                };
                let mut seen = HashSet::from([hub_id]);
                for &(node, p) in &found {
                    if seen.insert(node) {
                        b.segment(
                            [(hub, f32::NAN), (p, f32::NAN)],
                            color,
                            e.id,
                            LineKind::Connector,
                        );
                    }
                }
            }
        }
    }

    // Displayed nodes. Without an element filter, loose nodes show too.
    let used = |keep: bool| -> HashSet<Id> {
        model
            .elements
            .values()
            .filter(|e| visible(e) == keep)
            .flat_map(|e| e.nodes.iter().copied())
            .collect()
    };
    let shown = used(true);
    let hidden = used(false);
    let filtered = options.visible_elements.is_some();
    b.scene.nodes = b
        .positions
        .iter()
        .filter(|(id, _)| shown.contains(id) || (!filtered && !hidden.contains(id)))
        .map(|(id, p)| (*id, *p))
        .collect();
    b.scene.bounds = bounds_of(b.scene.nodes.iter().map(|n| n.1));
    if options.show_nodes {
        for i in 0..b.scene.nodes.len() {
            let (id, p) = b.scene.nodes[i];
            b.point(p, options.node_color, f32::NAN, id, 0);
        }
    }
    b.scene
}
