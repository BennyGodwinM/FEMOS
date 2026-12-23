//! Everything on the CPU side of drawing: model, results and display state
//! turned into vertex lists. No GPU calls, so it can be tested.

use super::config::{colors, ColorBy, Colors, DisplayMode, SymbolSets, ViewConfig};
use crate::document::Active;
use crate::entity::{EntityRef, Kind};
use crate::post::averaging;
use crate::post::vectors::deform_set;
use crate::settings::Graphics;
use crate::theme::ThemeChoice;
use glam::{DVec3, Vec3};
use sf_model::coords::Frames;
use sf_model::topology::Shape;
use sf_model::{Element, Id, Load, LoadSet, Location, Model, PropertyData, ResultSet, Results};
use sf_scene::{
    auto_deform_scale, build_annotations, build_scene, extremes, AnnotationOptions, Annotations,
    ColorMode, ColorScale, Contour, ContourValues, Conversion, Deform, Label, LineKind, LineVertex,
    Post, Scene, SceneOptions, ValueAt,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// How much the deformed shape is exaggerated.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum DeformScale {
    /// Largest deflection is `deform_fraction` of the model size.
    #[default]
    Auto,
    Factor(f32),
}

/// Contour colour-map limits.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Range {
    #[default]
    Auto,
    Manual(f64, f64),
}

/// The result display of one view. A post-processing package drives these.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ResultDisplay {
    /// Output set id (index + 1). `None` follows the active output set.
    pub output_set: Option<u32>,
    /// Vector name. `None` takes the set's first vector.
    pub vector: Option<String>,
    pub deform: bool,
    pub deform_scale: DeformScale,
    pub contour: bool,
    pub range: Range,
    /// The component triple that deforms the model. `None` is translation.
    pub deform_vector: Option<[String; 3]>,
    /// Colour elements by pass or fail on the chosen vector instead of
    /// contouring.
    pub criteria: bool,
    /// Arrows of the vector plot.
    pub vectors: bool,
    /// Freebody arrows and section load.
    pub freebody: Option<crate::post::freebody::Freebody>,
    /// Keep each vertex's deflection apart, so the shape can be animated
    /// without building the buffers again.
    pub animate: bool,
}

/// A vertex of a shaded triangle. 44 bytes, no padding.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FaceVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [u8; 4],
    /// 0..1, or negative for "no contour value".
    pub scalar: f32,
    /// How far `pos` is from the undeformed position; zero unless animating.
    pub delta: [f32; 3],
}

/// A corner of a screen-space quad standing for a line segment or a point.
/// 64 bytes, no padding.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct QuadVertex {
    pub pos: [f32; 3],
    /// The segment's other end; equal to `pos` for a point.
    pub other: [f32; 3],
    /// Lines: x = which side. Points: the corner of the square.
    pub side: [f32; 2],
    pub color: [u8; 4],
    pub scalar: f32,
    /// Deflection of `pos` and of `other`.
    pub delta: [f32; 3],
    pub other_delta: [f32; 3],
}

/// Adds a segment as two triangles.
pub fn push_segment(
    out: &mut Vec<QuadVertex>,
    a: [f32; 3],
    b: [f32; 3],
    color: [u8; 4],
    scalar: [f32; 2],
) {
    push_moving_segment(out, a, b, color, scalar, [[0.0; 3]; 2]);
}

/// A segment whose ends carry their deflections.
pub fn push_moving_segment(
    out: &mut Vec<QuadVertex>,
    a: [f32; 3],
    b: [f32; 3],
    color: [u8; 4],
    scalar: [f32; 2],
    [da, db]: [[f32; 3]; 2],
) {
    // The side flips at the far end because the direction towards "other" does.
    let v = |pos, other, x: f32, scalar, delta, other_delta| QuadVertex {
        pos,
        other,
        side: [x, 0.0],
        color,
        scalar,
        delta,
        other_delta,
    };
    let (a1, a2) = (
        v(a, b, 1.0, scalar[0], da, db),
        v(a, b, -1.0, scalar[0], da, db),
    );
    let (b1, b2) = (
        v(b, a, -1.0, scalar[1], db, da),
        v(b, a, 1.0, scalar[1], db, da),
    );
    out.extend([a1, a2, b1, b1, a2, b2]);
}

/// Adds a point as two triangles.
pub fn push_moving_point(
    out: &mut Vec<QuadVertex>,
    p: [f32; 3],
    color: [u8; 4],
    scalar: f32,
    delta: [f32; 3],
) {
    let v = |x: f32, y: f32| QuadVertex {
        pos: p,
        other: p,
        side: [x, y],
        color,
        scalar,
        delta,
        other_delta: delta,
    };
    out.extend([
        v(-1.0, -1.0),
        v(1.0, -1.0),
        v(1.0, 1.0),
        v(-1.0, -1.0),
        v(1.0, 1.0),
        v(-1.0, 1.0),
    ]);
}

fn rgba(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

/// GLSL cannot be relied on to test for NaN.
fn encode(scalar: f32) -> f32 {
    if scalar.is_finite() {
        scalar
    } else {
        -1.0
    }
}

/// What the legend says.
#[derive(Clone, PartialEq, Debug)]
pub struct ContourInfo {
    pub title: String,
    pub set_title: String,
    pub min: f64,
    pub max: f64,
    /// How elemental values were converted; empty for nodal vectors.
    pub note: String,
}

/// The place of the smallest or largest contoured value.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Marker {
    pub is_max: bool,
    pub value: f64,
    pub at: ValueAt,
    pub pos: Vec3,
    pub delta: Vec3,
}

/// The buffers for one model and display state.
#[derive(Default)]
pub struct Built {
    /// Kept for picking and labels.
    pub scene: Scene,
    pub faces: Vec<FaceVertex>,
    pub edges: Vec<QuadVertex>,
    /// Line elements.
    pub lines: Vec<QuadVertex>,
    pub connectors: Vec<QuadVertex>,
    pub undeformed: Vec<QuadVertex>,
    /// Loads, constraints and coordinate system triads.
    pub symbols: Vec<QuadVertex>,
    pub nodes: Vec<QuadVertex>,
    pub masses: Vec<QuadVertex>,
    pub symbol_labels: Vec<Label>,
    /// Colour-map texture, when a contour is on.
    pub map: Vec<[u8; 4]>,
    pub contour: Option<ContourInfo>,
    /// Factor actually applied, when deformed.
    pub deformed: Option<f32>,
    /// Every drawn position, for fitting the camera.
    pub fit_points: Vec<Vec3>,
    pub bounds: Option<(Vec3, Vec3)>,
    /// Node positions as drawn.
    pub positions: HashMap<Id, Vec3>,
    /// Deflections for animation: of nodes, and of the scene's line and point
    /// vertices. Empty unless animating.
    pub node_delta: HashMap<Id, Vec3>,
    pub line_delta: Vec<[f32; 3]>,
    pub point_delta: Vec<[f32; 3]>,
    /// Minimum then maximum of the contour.
    pub markers: Vec<Marker>,
    /// Criteria labels, vector and freebody arrows and their keys.
    pub plots: super::plots::Plots,
    /// Geometry: translucent surfaces, curves, points and what they are.
    pub geo_faces: Vec<FaceVertex>,
    /// Faces of solids that are not meshed: shaded and opaque.
    pub solid_faces: Vec<FaceVertex>,
    pub geo_lines: Vec<QuadVertex>,
    pub geo_points: Vec<QuadVertex>,
    pub geo: crate::geometry::view::Drawn,
}

pub struct Inputs<'a> {
    pub model: &'a Model,
    pub results: &'a Results,
    pub hidden: &'a BTreeSet<EntityRef>,
    pub active: Active,
    pub graphics: &'a Graphics,
    pub theme: ThemeChoice,
    pub display: &'a ResultDisplay,
    pub post: &'a crate::post::settings::PostSettings,
}

fn conversion_note(v: &ViewConfig) -> String {
    let how = match converted(v) {
        Conversion::Average => "average at nodes",
        Conversion::Max => "maximum at nodes",
        Conversion::Min => "minimum at nodes",
        Conversion::None => return "element values".into(),
    };
    let split = match v.contour_split.split() {
        sf_scene::Split::None => "",
        sf_scene::Split::Property => ", within properties",
        sf_scene::Split::Material => ", within materials",
        sf_scene::Split::Breaks => ", not across breaks",
    };
    format!("{how}{split}")
}

/// The data conversion in force.
pub fn converted(v: &ViewConfig) -> Conversion {
    if v.contour_average {
        v.contour_conversion.conversion()
    } else {
        Conversion::None
    }
}

/// The set that deforms: the output set itself, or one made from the chosen
/// component triple. `None` when it cannot deform anything.
pub fn deforming_set<'a>(
    set: &'a ResultSet,
    display: &ResultDisplay,
) -> Option<std::borrow::Cow<'a, ResultSet>> {
    match &display.deform_vector {
        None => Some(std::borrow::Cow::Borrowed(set)),
        Some(names) => deform_set(set, names).map(std::borrow::Cow::Owned),
    }
}

/// The output set a view shows.
pub fn shown_set<'a>(
    results: &'a Results,
    display: &ResultDisplay,
    active: Active,
) -> Option<&'a ResultSet> {
    let id = display.output_set.or(active.output_set).unwrap_or(1);
    results.sets.get((id as usize).checked_sub(1)?)
}

fn material_of(model: &Model, e: &Element) -> Option<Id> {
    match &model.properties.get(&e.pid)?.data {
        PropertyData::Rod { mid, .. }
        | PropertyData::Bar { mid, .. }
        | PropertyData::Beam { mid, .. }
        | PropertyData::Shell { mid, .. }
        | PropertyData::Solid { mid, .. }
        | PropertyData::Shear { mid, .. } => Some(*mid),
        PropertyData::Laminate { plies, .. } => plies.first().map(|p| p.mid),
        PropertyData::Spring { .. } | PropertyData::Bush { .. } => None,
    }
}

/// The elements and nodes an entity stands for on screen.
pub fn members(model: &Model, r: EntityRef, elements: &mut BTreeSet<Id>, nodes: &mut BTreeSet<Id>) {
    match r.kind {
        Kind::Element => {
            elements.insert(r.id);
        }
        Kind::Node => {
            nodes.insert(r.id);
        }
        Kind::Property => elements.extend(
            model
                .elements
                .values()
                .filter(|e| e.pid == r.id)
                .map(|e| e.id),
        ),
        Kind::Material => {
            elements.extend(
                model
                    .elements
                    .values()
                    .filter(|e| material_of(model, e) == Some(r.id))
                    .map(|e| e.id),
            );
        }
        Kind::Group => {
            if let Some(g) = model.groups.get(&r.id) {
                elements.extend(&g.elements);
                nodes.extend(&g.nodes);
            }
        }
        _ => {}
    }
}

fn scene_options(v: &ViewConfig, c: &Colors, visible: Option<BTreeSet<Id>>) -> SceneOptions {
    let outline = v.display_mode != DisplayMode::Shaded || v.free_edges_only;
    SceneOptions {
        color_mode: match v.color_by {
            ColorBy::Property => ColorMode::ByProperty,
            ColorBy::Material => ColorMode::ByMaterial,
            ColorBy::Type | ColorBy::Group | ColorBy::Id | ColorBy::Single => ColorMode::Single,
        },
        palette: v.palette.iter().map(|c| rgba(*c)).collect(),
        single_color: rgba(v.single_color),
        shrink: v.shrink,
        show_nodes: false,
        show_edges: outline,
        free_edges_only: v.free_edges_only,
        visible_elements: visible,
        rigid_color: rgba(c.element.connection),
        interp_color: rgba(v.interp_color),
        mass_color: rgba(c.element.mass),
        node_color: rgba(c.element.node),
        edge_color: rgba(c.extra.edge),
        conversion: converted(v),
        split: v.contour_split.split(),
        ..SceneOptions::default()
    }
}

/// Recolours by element type, which `sf-scene` has no mode for.
fn color_by_type(scene: &mut Scene, model: &Model, c: &Colors) {
    recolor(scene, |id: Id| {
        model.elements.get(&id).and_then(|e| match e.kind.shape() {
            Shape::Surface => Some(rgba(c.element.shell_element)),
            Shape::Solid => Some(rgba(c.element.solid_element)),
            Shape::Line => Some(rgba(c.element.line_element)),
            Shape::Point | Shape::Constraint => None,
        })
    });
}

/// Gives each element the colour asked for, where one is.
fn recolor(scene: &mut Scene, color: impl Fn(Id) -> Option<[u8; 4]>) {
    for (tri, id) in scene
        .tris
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(&scene.tri_element)
    {
        if let Some(col) = color(*id) {
            tri.iter_mut().for_each(|v| v.color = col);
        }
    }
    for ((ends, id), kind) in scene
        .lines
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(&scene.line_element)
        .zip(&scene.line_kind)
    {
        if *kind == LineKind::Element {
            if let Some(col) = color(*id) {
                ends.iter_mut().for_each(|v| v.color = col);
            }
        }
    }
    for (p, id) in scene.points.iter_mut().zip(&scene.point_element) {
        if let Some(col) = color(*id) {
            p.color = col;
        }
    }
}

fn quads(lines: &[LineVertex], out: &mut Vec<QuadVertex>) {
    for s in lines.as_chunks::<2>().0 {
        push_segment(out, s[0].pos, s[1].pos, s[0].color, [-1.0; 2]);
    }
}

struct Hidden {
    elements: BTreeSet<Id>,
    nodes: BTreeSet<Id>,
}

fn hidden_members(model: &Model, hidden: &BTreeSet<EntityRef>) -> Hidden {
    let mut out = Hidden {
        elements: BTreeSet::new(),
        nodes: BTreeSet::new(),
    };
    for r in hidden {
        members(model, *r, &mut out.elements, &mut out.nodes);
    }
    out
}

/// A copy of the model for symbol building: nodes moved as drawn and hidden
/// things removed.
fn symbol_model(
    model: &Model,
    built: &Built,
    hidden: &BTreeSet<EntityRef>,
    gone: &Hidden,
) -> Model {
    let mut m = model.clone();
    if built.deformed.is_some() {
        for (id, node) in &mut m.nodes {
            if let Some(p) = built.positions.get(id) {
                node.cs = 0;
                node.xyz = p.as_dvec3().to_array();
            }
        }
    }
    for set in m.load_sets.values_mut() {
        let mut index = 0;
        let id = set.id;
        set.loads.retain(|load| {
            let r = EntityRef::sub(Kind::Load, id, index);
            index += 1;
            !hidden.contains(&r)
                && match load {
                    Load::Force { node, .. } | Load::Moment { node, .. } => {
                        !gone.nodes.contains(node)
                    }
                    Load::Pressure { element, .. } => !gone.elements.contains(element),
                    _ => true,
                }
        });
    }
    m.load_sets
        .retain(|id, _| !hidden.contains(&EntityRef::new(Kind::LoadSet, *id)));
    m.constraint_sets
        .retain(|id, _| !hidden.contains(&EntityRef::new(Kind::ConstraintSet, *id)));
    for set in m.constraint_sets.values_mut() {
        set.spcs.retain(|s| !gone.nodes.contains(&s.node));
    }
    for id in &gone.nodes {
        if let Some(n) = m.nodes.get_mut(id) {
            n.permanent_spc = Default::default();
        }
    }
    m
}

fn annotation_options(v: &ViewConfig, c: &Colors) -> AnnotationOptions {
    AnnotationOptions {
        load_sets: Vec::new(),
        constraint_sets: Vec::new(),
        permanent_constraints: false,
        coord_systems: false,
        basic_triad: false,
        size: v.symbol_size,
        scale_by_magnitude: v.scale_arrows,
        head: v.arrow_head,
        force_color: rgba(c.element.load),
        moment_color: rgba(v.moment_color),
        pressure_color: rgba(v.pressure_color),
        gravity_color: rgba(v.gravity_color),
        constraint_color: rgba(c.element.constraint),
        axis_colors: v.axis_colors.map(rgba),
        ..AnnotationOptions::default()
    }
}

fn add_annotations(built: &mut Built, a: Annotations, keep_labels: bool) {
    quads(&a.lines, &mut built.symbols);
    built.fit_points.extend(
        a.lines
            .iter()
            .map(|v| Vec3::from_array(v.pos))
            .filter(|p| p.is_finite()),
    );
    if keep_labels {
        built.symbol_labels.extend(a.labels);
    }
}

/// One group of symbols. With `rest` (the undeformed model, while animating)
/// each vertex also learns how far it is from where it would be without the
/// deflection, so the symbols move with the shape. Value labels are drawn by
/// egui, which cannot follow, and are left out then.
fn add_group(
    built: &mut Built,
    model: &Model,
    rest: Option<&Model>,
    o: &AnnotationOptions,
    keep_labels: bool,
) {
    let first = built.symbols.len();
    add_annotations(
        built,
        build_annotations(model, o),
        keep_labels && rest.is_none(),
    );
    let Some(rest) = rest else { return };
    let mut still = Vec::new();
    quads(&build_annotations(rest, o).lines, &mut still);
    let moving = &mut built.symbols[first..];
    if moving.len() != still.len() {
        return;
    }
    let delta = |a: [f32; 3], b: [f32; 3]| {
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        if d.iter().all(|x| x.is_finite()) {
            d
        } else {
            [0.0; 3]
        }
    };
    for (v, s) in moving.iter_mut().zip(still) {
        (v.delta, v.other_delta) = (delta(v.pos, s.pos), delta(v.other, s.other));
    }
}

fn add_symbols(built: &mut Built, i: &Inputs<'_>, gone: &Hidden, c: &Colors) {
    let v = &i.graphics.view;
    if !(v.show_loads || v.show_constraints || v.show_coord_systems || v.show_basic_triad) {
        return;
    }
    // Loads and constraints on geometry are drawn where they act.
    let expanded = i.model.expand_geometry().0;
    let source: &Model = &expanded;
    let owned;
    let model = if built.deformed.is_some() || !i.hidden.is_empty() {
        owned = symbol_model(source, built, i.hidden, gone);
        &owned
    } else {
        source
    };
    let undeformed = (i.display.animate && built.deformed.is_some())
        .then(|| symbol_model(source, &Built::default(), i.hidden, gone));
    let rest = undeformed.as_ref();
    let pick = |active: Option<Id>, all: Vec<Id>| match v.symbol_sets {
        SymbolSets::All => all,
        SymbolSets::Active => active.into_iter().collect(),
    };
    if v.show_loads {
        let mut o = annotation_options(v, c);
        o.load_sets = pick(i.active.load_set, model.load_sets.keys().copied().collect());
        add_group(built, model, rest, &o, v.load_values);
    }
    if v.show_constraints {
        let mut o = annotation_options(v, c);
        o.constraint_sets = pick(
            i.active.constraint_set,
            model.constraint_sets.keys().copied().collect(),
        );
        o.permanent_constraints = true;
        add_group(built, model, rest, &o, v.constraint_labels);
    }
    if v.show_coord_systems || v.show_basic_triad {
        let mut o = annotation_options(v, c);
        o.coord_systems = v.show_coord_systems;
        o.basic_triad = v.show_basic_triad;
        if i.hidden.iter().any(|r| r.kind == Kind::CoordSys) {
            // Hidden systems are skipped one by one; removing them from the
            // model would break any system defined relative to them.
            let mut a = build_annotations(model, &o);
            let origins: Vec<String> = i
                .hidden
                .iter()
                .filter(|r| r.kind == Kind::CoordSys)
                .map(|r| format!("CS {}", r.id))
                .collect();
            drop_triads(&mut a, &origins);
            add_annotations(built, a, true);
        } else {
            add_group(built, model, rest, &o, true);
        }
    }
}

/// Removes whole triads (3 arrows of 5 segments, 4 labels) by their origin label.
fn drop_triads(a: &mut Annotations, origins: &[String]) {
    const VERTICES: usize = 3 * 5 * 2;
    const LABELS: usize = 4;
    if !a.lines.len().is_multiple_of(VERTICES) || !a.labels.len().is_multiple_of(LABELS) {
        return;
    }
    let keep: Vec<bool> = a
        .labels
        .chunks(LABELS)
        .map(|c| !c.last().is_some_and(|l| origins.contains(&l.text)))
        .collect();
    let mut n = 0;
    a.lines.retain(|_| {
        n += 1;
        keep.get((n - 1) / VERTICES).copied().unwrap_or(true)
    });
    let mut n = 0;
    a.labels.retain(|_| {
        n += 1;
        keep.get((n - 1) / LABELS).copied().unwrap_or(true)
    });
}

pub fn build(i: &Inputs<'_>) -> Built {
    let v = &i.graphics.view;
    let c = colors(i.graphics, i.theme);
    let gone = hidden_members(i.model, i.hidden);
    let visible = (!gone.elements.is_empty()).then(|| {
        i.model
            .elements
            .keys()
            .copied()
            .filter(|id| !gone.elements.contains(id))
            .collect::<BTreeSet<Id>>()
    });
    let mut options = scene_options(v, &c, visible);

    let set = shown_set(i.results, i.display, i.active);
    // A criteria plot takes the place of the contour.
    let judged = super::plots::judge(i, set, |id| {
        !gone.elements.contains(&id)
            && options
                .visible_elements
                .as_ref()
                .is_none_or(|v| v.contains(&id))
    });
    if let Some((_, verdicts)) = judged.as_ref().filter(|_| i.post.criteria_failing_only) {
        options.visible_elements = Some(
            verdicts
                .iter()
                .filter(|v| v.fails)
                .map(|v| v.element)
                .collect(),
        );
    }
    let shaped = set
        .filter(|_| i.display.deform)
        .and_then(|set| deforming_set(set, i.display));
    let deform = shaped.as_deref().map(|set| {
        let scale = match i.display.deform_scale {
            DeformScale::Auto => auto_deform_scale(i.model, set, v.deform_fraction),
            DeformScale::Factor(f) if f.is_finite() => f,
            DeformScale::Factor(_) => 0.0,
        };
        Deform { set, scale }
    });
    let vector = set
        .filter(|_| i.display.contour && judged.is_none())
        .and_then(|set| {
            let found = match &i.display.vector {
                Some(name) => set.vector(name),
                None => set.vectors.first(),
            };
            found.map(|vector| (set, vector))
        });
    let visible_element = |e: &Element| !gone.elements.contains(&e.id);
    let drawn = vector.map(|(set, vector)| {
        let common = v.contour_common_axes && converted(v) != Conversion::None;
        averaging::shown(i.model, set, vector, v.contour_corners, common)
    });
    let corners = drawn
        .as_ref()
        .map(averaging::Shown::corner_refs)
        .unwrap_or_default();
    let shown = drawn.as_ref().map(|d| {
        let values = ContourValues::with_corners(
            i.model,
            &d.vector,
            &corners,
            converted(v),
            v.contour_split.split(),
            &visible_element,
        );
        values.shown(i.model, &visible_element)
    });
    let found = shown.as_deref().and_then(extremes);
    let contour = drawn.as_ref().map(|d| {
        let (min, max) = match i.display.range {
            Range::Manual(a, b) if a.is_finite() && b.is_finite() => (a.min(b), a.max(b)),
            _ => found.map_or((0.0, 1.0), |(lo, hi)| (lo.1, hi.1)),
        };
        Contour {
            vector: &d.vector,
            min,
            max,
            average_at_nodes: v.contour_average,
            corners: &corners,
        }
    });
    let post = Post { deform, contour };
    let mut scene = build_scene(i.model, &options, Some(&post));
    if !v.show_elements {
        scene = Scene {
            nodes: scene.nodes,
            bounds: scene.bounds,
            ..Scene::default()
        };
    }
    // Type colours come from the view's element colours; colours given with
    // Modify > Color go over whatever the view colours by.
    if v.color_by == ColorBy::Type {
        color_by_type(&mut scene, i.model, &c);
    }
    let own = crate::tools::color::element_colors(i.model, v);
    if !own.is_empty() {
        recolor(&mut scene, |id: Id| own.get(&id).map(|c| rgba(*c)));
    }
    if let Some((_, verdicts)) = &judged {
        recolor(&mut scene, super::plots::colors(i, verdicts, v.no_data));
    }

    let mut built = Built {
        deformed: deform.map(|d| d.scale),
        ..Built::default()
    };
    if let (Some((set, vector)), Some(k)) = (vector, contour) {
        built.contour = Some(ContourInfo {
            title: vector.name.clone(),
            set_title: set.title.clone(),
            min: k.min,
            max: k.max,
            note: if vector.location == Location::Element {
                let mut note = vec![conversion_note(v)];
                if let Some(d) = &drawn {
                    note.extend(d.notes.iter().map(|n| n.to_string()));
                }
                note.join(", ")
            } else {
                String::new()
            },
        });
        let scale = ColorScale {
            map: v.contour_map.map(),
            reversed: v.contour_reversed,
            no_data: rgba(v.no_data),
        };
        let levels = (v.contour_levels > 0).then_some(v.contour_levels);
        let width = levels.map_or(256, |n| n as usize * 16);
        built.map = scale.texture(levels, width);
    }

    // Loose nodes stay when an element filter is on; hidden nodes go.
    if options.visible_elements.is_some() {
        let used: HashSet<Id> = i
            .model
            .elements
            .values()
            .flat_map(|e| e.nodes.iter().copied())
            .collect();
        let loose: Vec<(Id, Vec3)> = i
            .model
            .node_positions()
            .into_iter()
            .filter(|(id, _)| !used.contains(id))
            .map(|(id, p)| (id, DVec3::from_array(p).as_vec3()))
            .collect();
        scene.nodes.extend(loose);
    }
    scene
        .nodes
        .retain(|(id, p)| p.is_finite() && !gone.nodes.contains(id));
    built.positions = scene.nodes.iter().copied().collect();
    built.fit_points = scene.nodes.iter().map(|n| n.1).collect();

    // Deflections: the same scene undeformed, vertex for vertex.
    let original =
        (i.display.animate && deform.is_some()).then(|| build_scene(i.model, &options, None));
    let moved = |a: [f32; 3], b: [f32; 3]| {
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        if d.iter().all(|x| x.is_finite()) {
            d
        } else {
            [0.0; 3]
        }
    };
    let mut face_delta: Vec<[f32; 3]> = Vec::new();
    if let Some(o) = &original {
        if o.tris.len() == scene.tris.len() {
            face_delta = scene
                .tris
                .iter()
                .zip(&o.tris)
                .map(|(a, b)| moved(a.pos, b.pos))
                .collect();
        }
        if o.lines.len() == scene.lines.len() {
            built.line_delta = scene
                .lines
                .iter()
                .zip(&o.lines)
                .map(|(a, b)| moved(a.pos, b.pos))
                .collect();
        }
        if o.points.len() == scene.points.len() {
            built.point_delta = scene
                .points
                .iter()
                .zip(&o.points)
                .map(|(a, b)| moved(a.pos, b.pos))
                .collect();
        }
        let rest: HashMap<Id, Vec3> = o.nodes.iter().copied().collect();
        built.node_delta = built
            .positions
            .iter()
            .filter_map(|(id, p)| rest.get(id).map(|q| (*id, *p - *q)))
            .filter(|(_, d)| d.is_finite())
            .collect();
    }
    let delta_of = |list: &[[f32; 3]], at: usize| list.get(at).copied().unwrap_or([0.0; 3]);

    if let Some((lo, hi)) = found {
        for (is_max, (at, value)) in [(false, lo), (true, hi)] {
            let nodes: Vec<Id> = match at {
                ValueAt::Node(id) => vec![id],
                ValueAt::Element(id) => i
                    .model
                    .elements
                    .get(&id)
                    .map(|e| e.nodes.clone())
                    .unwrap_or_default(),
            };
            let placed: Vec<(Vec3, Vec3)> = nodes
                .iter()
                .filter_map(|n| {
                    built
                        .positions
                        .get(n)
                        .map(|p| (*p, built.node_delta.get(n).copied().unwrap_or(Vec3::ZERO)))
                })
                .collect();
            if !placed.is_empty() {
                let n = placed.len() as f32;
                let pos = placed.iter().map(|p| p.0).sum::<Vec3>() / n;
                let delta = placed.iter().map(|p| p.1).sum::<Vec3>() / n;
                built.markers.push(Marker {
                    is_max,
                    value,
                    at,
                    pos,
                    delta,
                });
            }
        }
    }

    let wire = matches!(
        v.display_mode,
        DisplayMode::Wireframe | DisplayMode::HiddenLine
    );
    let element_color: HashMap<Id, [u8; 4]> = if wire {
        scene
            .tris
            .as_chunks::<3>()
            .0
            .iter()
            .zip(&scene.tri_element)
            .map(|(t, id)| (*id, t[0].color))
            .collect()
    } else {
        HashMap::new()
    };
    built.faces.reserve(scene.tris.len());
    for (t, tri) in scene.tris.as_chunks::<3>().0.iter().enumerate() {
        // A triangle with any unknown corner is shown as "no data" entirely.
        let known = tri.iter().all(|x| x.scalar.is_finite());
        built
            .faces
            .extend(tri.iter().enumerate().map(|(k, x)| FaceVertex {
                pos: x.pos,
                normal: x.normal,
                color: x.color,
                scalar: if known { x.scalar } else { -1.0 },
                delta: delta_of(&face_delta, 3 * t + k),
            }));
    }
    for (s, ((ends, id), kind)) in scene
        .lines
        .as_chunks::<2>()
        .0
        .iter()
        .zip(&scene.line_element)
        .zip(&scene.line_kind)
        .enumerate()
    {
        let (a, b) = (ends[0], ends[1]);
        let color = match kind {
            LineKind::Edge => element_color.get(id).copied().unwrap_or(a.color),
            _ => a.color,
        };
        let out = match kind {
            LineKind::Edge => &mut built.edges,
            LineKind::Element => &mut built.lines,
            LineKind::Connector => &mut built.connectors,
        };
        let delta = [
            delta_of(&built.line_delta, 2 * s),
            delta_of(&built.line_delta, 2 * s + 1),
        ];
        push_moving_segment(
            out,
            a.pos,
            b.pos,
            color,
            [encode(a.scalar), encode(b.scalar)],
            delta,
        );
    }
    for (k, (p, element)) in scene.points.iter().zip(&scene.point_element).enumerate() {
        if *element != 0 {
            let delta = delta_of(&built.point_delta, k);
            push_moving_point(&mut built.masses, p.pos, p.color, encode(p.scalar), delta);
        }
    }
    if v.show_nodes {
        for (id, p) in &scene.nodes {
            let delta = built
                .node_delta
                .get(id)
                .copied()
                .unwrap_or(Vec3::ZERO)
                .to_array();
            push_moving_point(
                &mut built.nodes,
                p.to_array(),
                rgba(c.element.node),
                -1.0,
                delta,
            );
        }
    }

    if built.deformed.is_some() && v.show_undeformed && v.show_elements {
        let outline = SceneOptions {
            show_edges: true,
            ..options
        };
        let original = build_scene(i.model, &outline, None);
        let color = rgba(c.extra.undeformed);
        for (ends, kind) in original
            .lines
            .as_chunks::<2>()
            .0
            .iter()
            .zip(&original.line_kind)
        {
            if *kind != LineKind::Connector {
                push_segment(
                    &mut built.undeformed,
                    ends[0].pos,
                    ends[1].pos,
                    color,
                    [-1.0; 2],
                );
                built.fit_points.extend(
                    ends.iter()
                        .map(|e| Vec3::from_array(e.pos))
                        .filter(|p| p.is_finite()),
                );
            }
        }
    }

    super::plots::add(&mut built, i, set, judged.as_ref());
    built.scene = scene;
    add_symbols(&mut built, i, &gone, &c);
    crate::geometry::view::add(&mut built, i);
    built.bounds = built.fit_points.iter().fold(None, |acc, &p| match acc {
        None => Some((p, p)),
        Some((lo, hi)) => Some((lo.min(p), hi.max(p))),
    });
    built
}

/// The buffers drawn over the scene for the selection.
#[derive(Default)]
pub struct Highlight {
    pub faces: Vec<FaceVertex>,
    pub lines: Vec<QuadVertex>,
    pub points: Vec<QuadVertex>,
}

/// Corner-to-corner outline of an element's faces (through midside nodes).
fn outline(e: &Element, built: &Built, color: [u8; 4], out: &mut Vec<QuadVertex>) {
    let at = |i: usize| {
        let id = e.nodes.get(i)?;
        let delta = built.node_delta.get(id).map_or([0.0; 3], |d| d.to_array());
        built.positions.get(id).map(|p| (*p, delta))
    };
    for ring in e.kind.face_rings() {
        let points: Vec<(Vec3, [f32; 3])> = ring.iter().filter_map(|&i| at(i)).collect();
        for k in 0..points.len() {
            let (a, b) = (points[k], points[(k + 1) % points.len()]);
            push_moving_segment(
                out,
                a.0.to_array(),
                b.0.to_array(),
                color,
                [-1.0; 2],
                [a.1, b.1],
            );
        }
    }
}

pub fn highlight(i: &Inputs<'_>, built: &Built, selected: &BTreeSet<EntityRef>) -> Highlight {
    let mut out = Highlight::default();
    if selected.is_empty() {
        return out;
    }
    let v = &i.graphics.view;
    let c = colors(i.graphics, i.theme);
    let color = rgba(c.extra.highlight);
    let (mut elements, mut nodes) = (BTreeSet::new(), BTreeSet::new());
    for r in selected {
        members(i.model, *r, &mut elements, &mut nodes);
    }

    for (tri, id) in built
        .faces
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&built.scene.tri_element)
    {
        if elements.contains(id) {
            out.faces.extend(tri.iter().map(|x| FaceVertex {
                color,
                scalar: -1.0,
                ..*x
            }));
        }
    }
    for id in &elements {
        if let Some(e) = i.model.elements.get(id) {
            if matches!(e.kind.shape(), Shape::Surface | Shape::Solid) {
                outline(e, built, color, &mut out.lines);
            }
        }
    }
    let scene = &built.scene;
    let delta_of = |list: &[[f32; 3]], at: usize| list.get(at).copied().unwrap_or([0.0; 3]);
    for (s, ((ends, id), kind)) in scene
        .lines
        .as_chunks::<2>()
        .0
        .iter()
        .zip(&scene.line_element)
        .zip(&scene.line_kind)
        .enumerate()
    {
        if *kind != LineKind::Edge && elements.contains(id) {
            let delta = [
                delta_of(&built.line_delta, 2 * s),
                delta_of(&built.line_delta, 2 * s + 1),
            ];
            push_moving_segment(
                &mut out.lines,
                ends[0].pos,
                ends[1].pos,
                color,
                [-1.0; 2],
                delta,
            );
        }
    }
    for (k, (p, id)) in scene.points.iter().zip(&scene.point_element).enumerate() {
        if elements.contains(id) {
            push_moving_point(
                &mut out.points,
                p.pos,
                color,
                -1.0,
                delta_of(&built.point_delta, k),
            );
        }
    }
    for id in &nodes {
        if let Some(p) = built.positions.get(id) {
            let delta = built.node_delta.get(id).map_or([0.0; 3], |d| d.to_array());
            push_moving_point(&mut out.points, p.to_array(), color, -1.0, delta);
        }
    }
    if !i.display.animate {
        highlight_symbols(i, built, selected, color, v, &c, &mut out);
    }
    crate::geometry::view::highlight(&mut out, built, selected, color);
    out
}

/// Selected loads, sets and coordinate systems redraw their symbols.
fn highlight_symbols(
    i: &Inputs<'_>,
    built: &Built,
    selected: &BTreeSet<EntityRef>,
    color: [u8; 4],
    v: &ViewConfig,
    c: &Colors,
    out: &mut Highlight,
) {
    let wanted = |k: Kind| selected.iter().any(|r| r.kind == k);
    if wanted(Kind::LoadSet) || wanted(Kind::Load) || wanted(Kind::ConstraintSet) {
        let gone = hidden_members(i.model, i.hidden);
        let mut m = symbol_model(i.model, built, &BTreeSet::new(), &gone);
        // Gather the chosen loads into sets of their own.
        let mut chosen: BTreeMap<Id, LoadSet> = BTreeMap::new();
        for r in selected {
            match r.kind {
                Kind::LoadSet => {
                    if let Some(set) = m.load_sets.get(&r.id) {
                        chosen.insert(r.id, set.clone());
                    }
                }
                Kind::Load if !selected.contains(&EntityRef::new(Kind::LoadSet, r.id)) => {
                    if let Some(load) = m
                        .load_sets
                        .get(&r.id)
                        .and_then(|s| s.loads.get(r.sub as usize))
                    {
                        let set = chosen.entry(r.id).or_insert_with(|| LoadSet {
                            id: r.id,
                            title: String::new(),
                            loads: Vec::new(),
                        });
                        set.loads.push(load.clone());
                    }
                }
                _ => {}
            }
        }
        m.load_sets = chosen;
        m.load_combinations.clear();
        let mut o = annotation_options(v, c);
        o.load_sets = m.load_sets.keys().copied().collect();
        o.constraint_sets = selected
            .iter()
            .filter(|r| r.kind == Kind::ConstraintSet)
            .map(|r| r.id)
            .collect();
        let a = build_annotations(&m, &o);
        for s in a.lines.as_chunks::<2>().0 {
            push_segment(&mut out.lines, s[0].pos, s[1].pos, color, [-1.0; 2]);
        }
    }
    if wanted(Kind::CoordSys) {
        let (frames, _) = Frames::new(i.model);
        let length = v.symbol_size
            * built
                .bounds
                .map_or(1.0, |(lo, hi)| (hi - lo).length().max(f32::MIN_POSITIVE));
        for r in selected.iter().filter(|r| r.kind == Kind::CoordSys) {
            let Some(f) = frames.get(r.id) else { continue };
            let o = DVec3::from_array(f.origin).as_vec3();
            for axis in f.axes {
                let tip = o + DVec3::from_array(axis).as_vec3() * length;
                push_segment(
                    &mut out.lines,
                    o.to_array(),
                    tip.to_array(),
                    color,
                    [-1.0; 2],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs<'a>(
        model: &'a Model,
        results: &'a Results,
        hidden: &'a BTreeSet<EntityRef>,
        graphics: &'a Graphics,
        display: &'a ResultDisplay,
    ) -> Inputs<'a> {
        let active = Active {
            load_set: Some(1),
            constraint_set: Some(1),
            output_set: Some(1),
            ..Active::default()
        };
        Inputs {
            model,
            results,
            hidden,
            active,
            graphics,
            theme: ThemeChoice::Dark,
            display,
            post: Box::leak(Box::default()),
        }
    }

    #[test]
    fn the_example_builds_every_buffer() {
        let model = crate::demo::model();
        let results = crate::demo::sample_results(&model);
        let (none, mut g) = (BTreeSet::new(), Graphics::default());
        g.view.show_nodes = true;
        let display = ResultDisplay {
            deform: true,
            contour: true,
            ..ResultDisplay::default()
        };
        let i = inputs(&model, &results, &none, &g, &display);
        let b = build(&i);
        assert_eq!(b.faces.len(), 48 * 2 * 3);
        assert_eq!(b.lines.len(), 24 * 6);
        assert_eq!(b.nodes.len(), model.nodes.len() * 6);
        assert!(
            !b.edges.is_empty()
                && !b.symbols.is_empty()
                && !b.connectors.is_empty()
                && !b.masses.is_empty()
        );
        assert!(
            b.deformed.is_some_and(|s| s > 1.0) && !b.undeformed.is_empty() && b.map.len() == 192
        );
        // The sample holds T3 only; the far edge still deflects.
        assert!(b.positions.values().any(|p| p.x > 399.0 && p.z > 10.0));
        assert_eq!(b.contour.as_ref().map(|c| c.min), Some(0.0));

        let selected = BTreeSet::from([
            EntityRef::new(Kind::Element, 1),
            EntityRef::new(Kind::Node, 5),
        ]);
        let h = highlight(&i, &b, &selected);
        assert_eq!(
            (h.faces.len(), h.lines.len(), h.points.len()),
            (6, 4 * 6, 6)
        );
        let h = highlight(&i, &b, &BTreeSet::from([EntityRef::sub(Kind::Load, 1, 0)]));
        assert_eq!(h.lines.len(), 5 * 6);
    }

    #[test]
    fn animating_keeps_deflections_apart_and_marks_the_extremes() {
        let model = crate::demo::model();
        let results = crate::demo::sample_results(&model);
        let (none, g) = (BTreeSet::new(), Graphics::default());
        let still = ResultDisplay {
            deform: true,
            contour: true,
            ..ResultDisplay::default()
        };
        let moving = ResultDisplay {
            animate: true,
            ..still.clone()
        };
        let a = build(&inputs(&model, &results, &none, &g, &still));
        let b = build(&inputs(&model, &results, &none, &g, &moving));
        assert_eq!(a.faces.len(), b.faces.len());
        assert!(a.faces.iter().all(|v| v.delta == [0.0; 3]));
        assert!(b.faces.iter().any(|v| v.delta[2] > 1.0));
        // Taking the deflection away gives the flat panel back.
        assert!(b.faces.iter().all(|v| (v.pos[2] - v.delta[2]).abs() < 1e-3));
        // Load and constraint symbols stay, and follow their nodes.
        assert_eq!(b.symbols.len(), a.symbols.len());
        assert!(a.symbols.iter().all(|v| v.delta == [0.0; 3]));
        assert!(
            b.symbols.iter().any(|v| v.delta[2] > 1.0),
            "a load on the moving edge"
        );
        assert!(b
            .symbols
            .iter()
            .all(|v| (v.pos[2] - v.delta[2]).abs() < 60.0));
        assert_eq!(b.markers.len(), 2);
        assert!(
            b.markers[1].is_max
                && b.markers[1].value > b.markers[0].value
                && b.markers[1].delta.z > 1.0
        );
    }

    #[test]
    fn hidden_elements_and_nodes_are_left_out() {
        let model = crate::demo::model();
        let results = Results::default();
        let g = Graphics::default();
        let display = ResultDisplay::default();
        let hidden = BTreeSet::from([
            EntityRef::new(Kind::Group, 1),
            EntityRef::new(Kind::Node, 1),
        ]);
        let b = build(&inputs(&model, &results, &hidden, &g, &display));
        assert!(b.faces.is_empty() && !b.lines.is_empty());
        assert!(!b.positions.contains_key(&1));
    }

    #[test]
    fn empty_and_one_node_models_build() {
        let results = Results::default();
        let (none, g) = (BTreeSet::new(), Graphics::default());
        let display = ResultDisplay {
            deform: true,
            contour: true,
            ..ResultDisplay::default()
        };
        let mut model = Model::default();
        let b = build(&inputs(&model, &results, &none, &g, &display));
        assert!(b.bounds.is_none() && b.faces.is_empty());
        model.nodes.insert(
            1,
            sf_model::Node {
                id: 1,
                ..Default::default()
            },
        );
        model.nodes.insert(
            2,
            sf_model::Node {
                id: 2,
                xyz: [f64::NAN, 0.0, 0.0],
                ..Default::default()
            },
        );
        let b = build(&inputs(&model, &results, &none, &g, &display));
        assert_eq!(b.bounds, Some((Vec3::ZERO, Vec3::ZERO)));
    }
}
