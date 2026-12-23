//! What the dialogs of [`super`] do. Each operation reads the form, makes one
//! undo step and returns the message for the log, so it can be tested and
//! driven without drawing anything.

use super::{solids, Dialog};
use crate::document::Document;
use crate::entity::{EntityRef, Kind};
use crate::meshing::select;
use crate::post::calc;
use crate::state::AppState;
use crate::theme::tokens::data;
use sf_mesh::connect::{self, FastenerAt, FastenerSpec, MakeOptions, Sides};
use sf_mesh::measure;
use sf_mesh::place::{self, Onto};
use sf_model::assembly::{self, AutoBy, ConnectionKind, GroupOp, GroupRule, Related};
use sf_model::sf_geom::transform::Transform;
use sf_model::{Id, MaterialData, Model, PropertyData, V3};

/// What Tools > Measure measures.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum MeasureWhat {
    #[default]
    Nodes,
    Points,
    NodeLine,
    NodePlane,
    Angle,
    Normals,
}

impl MeasureWhat {
    pub const ALL: [MeasureWhat; 6] = [
        MeasureWhat::Nodes,
        MeasureWhat::Points,
        MeasureWhat::NodeLine,
        MeasureWhat::NodePlane,
        MeasureWhat::Angle,
        MeasureWhat::Normals,
    ];
    pub fn label(self) -> &'static str {
        match self {
            MeasureWhat::Nodes => "Distance: node to node",
            MeasureWhat::Points => "Distance: point to point",
            MeasureWhat::NodeLine => "Distance: node to line",
            MeasureWhat::NodePlane => "Distance: node to plane",
            MeasureWhat::Angle => "Angle: three nodes",
            MeasureWhat::Normals => "Angle: element normals",
        }
    }
}

/// What nodes are projected onto.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Target {
    #[default]
    Plane,
    Line,
    Faces,
    Surface,
    Curve,
}

impl Target {
    pub const ALL: [Target; 5] = [
        Target::Plane,
        Target::Line,
        Target::Faces,
        Target::Surface,
        Target::Curve,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Target::Plane => "Plane",
            Target::Line => "Line through two nodes",
            Target::Faces => "Element faces",
            Target::Surface => "Geometry surface",
            Target::Curve => "Geometry curve",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum CalculateWhat {
    #[default]
    Expression,
    Envelope,
    Combination,
}

impl CalculateWhat {
    pub const ALL: [CalculateWhat; 3] = [
        CalculateWhat::Expression,
        CalculateWhat::Envelope,
        CalculateWhat::Combination,
    ];
    pub fn label(self) -> &'static str {
        match self {
            CalculateWhat::Expression => "Expression",
            CalculateWhat::Envelope => "Envelope",
            CalculateWhat::Combination => "Linear combination",
        }
    }
}

/// Rename, copy or delete.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Keep {
    #[default]
    Rename,
    Copy,
    Delete,
}

impl Keep {
    pub const ALL: [Keep; 3] = [Keep::Rename, Keep::Copy, Keep::Delete];
    pub fn label(self) -> &'static str {
        match self {
            Keep::Rename => "Rename",
            Keep::Copy => "Copy",
            Keep::Delete => "Delete",
        }
    }
}

/// Everything the dialogs hold.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Form {
    /// Pick boxes: empty means the current selection.
    pub nodes: String,
    pub elements: String,
    pub groups: String,
    pub properties: String,
    pub title: String,
    pub cs: Id,
    pub tolerance: f64,
    pub kind: ConnectionKind,
    pub stiffness: [f64; 6],
    pub by_groups: bool,
    pub connection: Id,
    pub at_nodes: bool,
    pub point: V3,
    pub plates: [Id; 2],
    pub diameter: f64,
    pub spider_radius: f64,
    pub from_joint: bool,
    pub fastener_modulus: f64,
    pub measure: MeasureWhat,
    pub point_b: V3,
    pub second: String,
    pub to: [Option<f64>; 3],
    pub onto_node: Id,
    pub geometry_points: bool,
    pub origin: V3,
    pub from: V3,
    pub toward: V3,
    pub target: Target,
    pub geometry_id: Id,
    pub color: [u8; 3],
    pub color_properties: bool,
    pub calculate: CalculateWhat,
    pub name: String,
    pub expression: String,
    pub sets: String,
    pub vectors: String,
    pub factors: String,
    pub envelope: calc::Envelope,
    pub set: usize,
    pub vector: String,
    pub keep: Keep,
    pub group_op: GroupOp,
    pub related: Option<Related>,
    pub group: Id,
    pub auto_by: AutoBy,
    pub solid: Id,
    pub layers: u32,
    pub size: f64,
    pub property: Id,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            nodes: String::new(),
            elements: String::new(),
            groups: String::new(),
            properties: String::new(),
            title: String::new(),
            cs: 0,
            tolerance: 0.1,
            kind: ConnectionKind::Rigid,
            stiffness: [0.0; 6],
            by_groups: false,
            connection: 0,
            at_nodes: false,
            point: [0.0; 3],
            plates: [0; 2],
            diameter: 5.0,
            spider_radius: 5.0,
            from_joint: false,
            fastener_modulus: 0.0,
            measure: MeasureWhat::default(),
            point_b: [0.0; 3],
            second: String::new(),
            to: [None; 3],
            onto_node: 0,
            geometry_points: false,
            origin: [0.0; 3],
            from: [1.0, 0.0, 0.0],
            toward: [0.0, 1.0, 0.0],
            target: Target::default(),
            geometry_id: 0,
            color: data::NEW_SHAPE,
            color_properties: false,
            calculate: CalculateWhat::default(),
            name: String::new(),
            expression: String::new(),
            sets: String::new(),
            vectors: String::new(),
            factors: String::new(),
            envelope: calc::Envelope::default(),
            set: 1,
            vector: String::new(),
            keep: Keep::default(),
            group_op: GroupOp::Union,
            related: None,
            group: 0,
            auto_by: AutoBy::Property,
            solid: 0,
            layers: 4,
            size: 5.0,
            property: 0,
        }
    }
}

impl Form {
    /// The form as a dialog opens: stored defaults and the current items.
    pub fn opening(s: &AppState, dialog: Dialog) -> Form {
        let t = &s.settings.tools;
        let first = |k: Kind| {
            s.doc
                .selection
                .items
                .iter()
                .find(|r| r.kind == k)
                .map(|r| r.id)
        };
        let m = &s.doc.model;
        let mut f = Form {
            tolerance: t.connect_tolerance,
            stiffness: t.spring_stiffness,
            diameter: t.fastener_diameter,
            spider_radius: t.spider_factor * t.fastener_diameter / 2.0,
            layers: t.hex_layers,
            size: t.hex_size,
            set: s.doc.active.output_set.map_or(1, |i| i as usize),
            group: s.doc.active.group.unwrap_or(0),
            property: s.doc.active.property.unwrap_or(0),
            solid: first(Kind::Solid)
                .or_else(|| m.geometry.solids.keys().next().copied())
                .unwrap_or(0),
            connection: first(Kind::Connection)
                .or_else(|| m.connections.keys().next().copied())
                .unwrap_or(0),
            ..Form::default()
        };
        let mut plates = m
            .properties
            .iter()
            .filter_map(|(&i, p)| matches!(p.data, PropertyData::Shell { .. }).then_some(i));
        f.plates = [plates.next().unwrap_or(0), plates.next().unwrap_or(0)];
        match dialog {
            Dialog::Fastener => f.stiffness = t.fastener_stiffness,
            Dialog::ConnectionProperty => {
                if let Some(c) = m.connections.get(&f.connection) {
                    f.title = c.title.clone();
                    f.stiffness = c.stiffness;
                }
            }
            _ => {}
        }
        f
    }
}

fn selected(s: &AppState, kind: Kind) -> Vec<Id> {
    s.doc
        .selection
        .items
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| r.id)
        .collect()
}

/// The ids typed or, when the box is empty, the selected ones.
fn picked(s: &AppState, text: &str, kind: Kind) -> Result<Vec<Id>, String> {
    if text.trim().is_empty() {
        Ok(selected(s, kind))
    } else {
        select::parse(text)
    }
}

fn some(s: &AppState, text: &str, kind: Kind, what: &str) -> Result<Vec<Id>, String> {
    let ids = picked(s, text, kind)?;
    if ids.is_empty() {
        return Err(format!(
            "Pick {what}: select them in the model or type their ids."
        ));
    }
    Ok(ids)
}

fn exactly<const N: usize>(ids: Vec<Id>, what: &str) -> Result<[Id; N], String> {
    let n = ids.len();
    ids.try_into()
        .map_err(|_| format!("{what} needs exactly {N}; {n} given."))
}

/// One undo step for a change that may fail; a failed change makes none.
fn change<T>(
    doc: &mut Document,
    label: &str,
    f: impl FnOnce(&mut Model) -> Result<T, String>,
) -> Result<T, String> {
    let mut out = Err("Nothing was changed".to_string());
    doc.edit(label, None, |m| {
        let mut work = m.clone();
        out = f(&mut work);
        if out.is_ok() {
            *m = work;
        }
    });
    doc.end_group();
    out
}

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn number(x: f64) -> String {
    let a = x.abs();
    if x == 0.0 {
        "0".into()
    } else if !(1e-4..1e7).contains(&a) {
        format!("{x:.6e}")
    } else {
        let s = format!("{x:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn triple(v: V3) -> String {
    format!("({}, {}, {})", number(v[0]), number(v[1]), number(v[2]))
}

// ----------------------------------------------------------------- connect

/// What automatic detection would connect, without changing anything.
pub fn find_contacts(s: &AppState, f: &Form) -> Result<(Vec<connect::Contact>, String), String> {
    let sides = if f.by_groups {
        let mut groups = picked(s, &f.groups, Kind::Group)?;
        if groups.is_empty() {
            groups = s.doc.model.groups.keys().copied().collect();
        }
        Sides::Groups(groups)
    } else {
        Sides::Properties
    };
    let found = connect::detect(&s.doc.model, &sides, f.tolerance).map_err(text)?;
    let what = if f.by_groups { "group" } else { "property" };
    let mut report = format!(
        "{} pair(s) of parts within {}:",
        found.len(),
        number(f.tolerance)
    );
    for c in &found {
        report.push_str(&format!(
            "\n  {what} {} on {what} {}: {} node(s)",
            c.slave,
            c.master,
            c.ties.len()
        ));
    }
    Ok((found, report))
}

fn options(s: &AppState, f: &Form, title: String) -> MakeOptions {
    MakeOptions {
        title,
        stiffness: f.stiffness,
        tolerance: f.tolerance,
        rules: s.settings.meshing.rules(),
    }
}

fn auto_connect(s: &mut AppState, f: &Form) -> Result<String, String> {
    let (found, _) = find_contacts(s, f)?;
    if found.is_empty() {
        return Err("No parts are within the tolerance of each other".into());
    }
    let (kind, base) = (f.kind, options(s, f, String::new()));
    let what = if f.by_groups { "group" } else { "property" };
    let (made, warnings) = change(&mut s.doc, "Connect Automatically", |m| {
        let mut made = Vec::new();
        let mut warnings = Vec::new();
        for c in &found {
            let opts = MakeOptions {
                title: format!(
                    "{}: {what} {} to {what} {}",
                    kind.label(),
                    c.slave,
                    c.master
                ),
                ..base.clone()
            };
            match connect::create(m, kind, &c.ties, &opts) {
                Ok((id, w)) => {
                    made.push(id);
                    warnings.extend(w);
                }
                Err(e) => warnings.push(format!("{}: {e}", opts.title)),
            }
        }
        if made.is_empty() {
            return Err(warnings.join("; "));
        }
        Ok((made, warnings))
    })?;
    for w in warnings {
        s.log.warn(w);
    }
    select_connections(s, &made);
    Ok(format!(
        "{} {} connection(s) created.",
        made.len(),
        kind.label()
    ))
}

fn select_connections(s: &mut AppState, ids: &[Id]) {
    s.doc
        .selection
        .set_many(ids.iter().map(|&i| EntityRef::new(Kind::Connection, i)));
}

fn connector(s: &mut AppState, f: &Form) -> Result<String, String> {
    let slaves = some(s, &f.nodes, Kind::Node, "the slave nodes")?;
    let masters = some(s, &f.elements, Kind::Element, "the master elements")?;
    let ties = connect::ties_to(&s.doc.model, &slaves, &masters, f.tolerance).map_err(text)?;
    let title = if f.title.trim().is_empty() {
        format!("{} connector", f.kind.label())
    } else {
        f.title.trim().to_string()
    };
    let opts = options(s, f, title);
    let kind = f.kind;
    let (id, warnings) = change(&mut s.doc, "Create Connector", |m| {
        connect::create(m, kind, &ties, &opts).map_err(text)
    })?;
    for w in warnings {
        s.log.warn(w);
    }
    select_connections(s, &[id]);
    Ok(format!(
        "Connection {id} created from {} of {} node(s).",
        ties.len(),
        slaves.len()
    ))
}

/// Young's modulus, Poisson ratio and thickness of a shell property.
fn plate(m: &Model, property: Id) -> Result<(f64, f64, f64), String> {
    let p = m
        .properties
        .get(&property)
        .ok_or_else(|| format!("There is no property {property}"))?;
    let PropertyData::Shell { mid, thickness, .. } = p.data else {
        return Err(format!("Property {property} is not a shell property"));
    };
    match m.materials.get(&mid).map(|m| &m.data) {
        Some(&MaterialData::Isotropic {
            e: Some(e), nu, g, ..
        }) => {
            let nu = nu.unwrap_or_else(|| g.map_or(0.3, |g| e / (2.0 * g) - 1.0));
            Ok((e, nu, thickness))
        }
        _ => Err(format!(
            "The material of property {property} is not isotropic with a modulus"
        )),
    }
}

/// Bush stiffnesses of a single-shear bolted metal joint from the joints
/// calculator: Huth shear flexibility, the shank as a rod and as a beam.
pub fn joint_stiffness(
    m: &Model,
    plates: [Id; 2],
    diameter: f64,
    fastener_modulus: f64,
) -> Result<[f64; 6], String> {
    use sf_joints::flexibility::{
        bush_stiffness, AxialModel, Axis, FlexibilityMethod, HuthConstants, JointGeometry,
        RotationModel, ShearPlanes,
    };
    let (e1, nu, t1) = plate(m, plates[0])?;
    let (e2, _, t2) = plate(m, plates[1])?;
    let ef = if fastener_modulus > 0.0 {
        fastener_modulus
    } else {
        e1
    };
    let joint = JointGeometry {
        t1,
        e1,
        t2,
        e2,
        d: diameter,
        ef,
        nu_f: nu,
    };
    let method = FlexibilityMethod::Huth {
        constants: HuthConstants::bolted_metallic(),
        planes: ShearPlanes::Single,
    };
    let length = t1 + t2;
    bush_stiffness(
        &joint,
        method,
        AxialModel::Length(length),
        RotationModel::Beam { length },
        Axis::X,
    )
    .map(|b| b.k)
    .map_err(text)
}

fn fastener(s: &mut AppState, f: &Form) -> Result<String, String> {
    let at = if f.at_nodes {
        let [a, b] = exactly(
            some(s, &f.nodes, Kind::Node, "the two nodes")?,
            "A fastener",
        )?;
        FastenerAt::Nodes(a, b)
    } else {
        FastenerAt::Point {
            point: f.point,
            plates: f.plates,
        }
    };
    let stiffness = if f.from_joint {
        let plates = match at {
            FastenerAt::Point { plates, .. } => plates,
            FastenerAt::Nodes(a, b) => {
                let of = |n: Id| {
                    s.doc
                        .model
                        .elements
                        .values()
                        .find(|e| {
                            e.kind.shape() == sf_model::topology::Shape::Surface
                                && e.nodes.contains(&n)
                        })
                        .map(|e| e.pid)
                        .ok_or_else(|| format!("Node {n} is not on a shell element"))
                };
                [of(a)?, of(b)?]
            }
        };
        joint_stiffness(&s.doc.model, plates, f.diameter, f.fastener_modulus)?
    } else {
        f.stiffness
    };
    let title = if f.title.trim().is_empty() {
        format!("Fastener d {}", number(f.diameter))
    } else {
        f.title.trim().to_string()
    };
    let spec = FastenerSpec {
        at,
        diameter: f.diameter,
        spider_radius: f.spider_radius,
        stiffness,
        title,
        rules: s.settings.meshing.rules(),
    };
    let (id, _) = change(&mut s.doc, "Create Fastener", |m| {
        connect::create_fastener(m, &spec).map_err(text)
    })?;
    select_connections(s, &[id]);
    Ok(format!(
        "Fastener connection {id} created; axial {}, shear {} per length.",
        number(stiffness[0]),
        number(stiffness[1])
    ))
}

fn connection_property(s: &mut AppState, f: &Form) -> Result<String, String> {
    let (id, stiffness, title) = (f.connection, f.stiffness, f.title.clone());
    change(&mut s.doc, "Edit Connection", |m| {
        connect::set_stiffness(m, id, stiffness).map_err(text)?;
        if let Some(c) = m.connections.get_mut(&id) {
            c.title = title;
        }
        Ok(())
    })?;
    Ok(format!("Connection {id} changed."))
}

/// Deletes a connection and what was made for it.
pub fn delete_connection(s: &mut AppState, id: Id) -> Result<String, String> {
    change(&mut s.doc, "Delete Connection", |m| {
        connect::delete(m, id).map_err(text)
    })?;
    Ok(format!("Connection {id} deleted."))
}

// ----------------------------------------------------------------- measure

/// Tools > Measure.
pub fn measure(s: &AppState, f: &Form) -> Result<String, String> {
    let m = &s.doc.model;
    let at = |n: Id| measure::position(m, n).map_err(text);
    let nodes = |count: usize| -> Result<Vec<V3>, String> {
        let ids = some(s, &f.nodes, Kind::Node, "the nodes")?;
        if ids.len() != count {
            return Err(format!("Pick exactly {count} nodes; {} given.", ids.len()));
        }
        ids.iter().map(|&n| at(n)).collect()
    };
    let distance = |a: V3, b: V3| -> Result<String, String> {
        let frames = sf_model::coords::Frames::new(m).0;
        let frame = frames
            .get(f.cs)
            .ok_or_else(|| format!("There is no coordinate system {}", f.cs))?;
        let d: V3 = std::array::from_fn(|k| b[k] - a[k]);
        let local: V3 = std::array::from_fn(|i| (0..3).map(|k| frame.axes[i][k] * d[k]).sum());
        let length = d.iter().map(|x| x * x).sum::<f64>().sqrt();
        Ok(format!(
            "Distance {}; components {} in system {}",
            number(length),
            triple(local),
            f.cs
        ))
    };
    match f.measure {
        MeasureWhat::Nodes => {
            // The order picked matters for the components only.
            let p = nodes(2)?;
            distance(p[0], p[1])
        }
        MeasureWhat::Points => {
            let basic = |p: V3| measure::basic_of(m, f.cs, p).map_err(text);
            distance(basic(f.point)?, basic(f.point_b)?)
        }
        MeasureWhat::NodeLine => {
            let p = nodes(1)?;
            let [a, b] = exactly(select::parse(&f.second)?, "The line (nodes)")?;
            let (d, foot) = measure::point_line(p[0], at(a)?, at(b)?).map_err(text)?;
            Ok(format!(
                "Distance to the line {}; nearest point {} (basic)",
                number(d),
                triple(foot)
            ))
        }
        MeasureWhat::NodePlane => {
            let p = nodes(1)?;
            let [a, b, c] = exactly(select::parse(&f.second)?, "The plane (nodes)")?;
            let n = measure::plane_normal(at(a)?, at(b)?, at(c)?).map_err(text)?;
            let (d, foot) = measure::point_plane(p[0], at(a)?, n);
            Ok(format!(
                "Distance to the plane {} (positive along {}); nearest point {} (basic)",
                number(d),
                triple(n),
                triple(foot)
            ))
        }
        MeasureWhat::Angle => {
            // The vertex is typed second, so the ids are read as written.
            // A selection has no order, so it cannot say which is the vertex.
            if f.nodes.trim().is_empty() {
                return Err("Type the three node ids in order, the vertex second.".into());
            }
            let ids = select::parse(&f.nodes)?;
            let [a, v, c] = exactly(ids, "An angle")?;
            let angle = measure::angle_at(at(a)?, at(v)?, at(c)?).map_err(text)?;
            Ok(format!("Angle at node {v}: {} degrees", number(angle)))
        }
        MeasureWhat::Normals => {
            let ids = some(s, &f.elements, Kind::Element, "two shell elements")?;
            let [a, b] = exactly(ids, "The angle between normals")?;
            let angle = measure::angle_between_normals(m, a, b).map_err(text)?;
            Ok(format!(
                "Angle between the normals of elements {a} and {b}: {} degrees",
                number(angle)
            ))
        }
    }
}

/// Tools > Mass Properties: the picked elements, else the whole model.
pub fn mass_properties(s: &AppState, f: &Form) -> Result<String, String> {
    let ids = picked(s, &f.elements, Kind::Element)?;
    let subset = (!ids.is_empty()).then_some(ids.as_slice());
    let p = measure::mass_properties(&s.doc.model, subset, f.cs).map_err(text)?;
    let count = subset.map_or(s.doc.model.elements.len(), <[Id]>::len);
    let matrix = |t: [[f64; 3]; 3]| {
        format!(
            "  Ixx {}  Iyy {}  Izz {}\n  Ixy {}  Iyz {}  Izx {}",
            number(t[0][0]),
            number(t[1][1]),
            number(t[2][2]),
            number(t[0][1]),
            number(t[1][2]),
            number(t[2][0])
        )
    };
    let mut out = format!(
        "{count} element(s), coordinate system {}\nLength {}\nArea {}\nVolume {}\nMass {}\nCentre of gravity {}\nInertia about the centre of gravity:\n{}\nInertia about the system origin:\n{}",
        f.cs,
        number(p.extent.length),
        number(p.extent.area),
        number(p.extent.volume),
        number(p.mass),
        triple(p.cg),
        matrix(p.inertia_cg),
        matrix(p.inertia_origin)
    );
    let bad = p.skipped + p.extent.unreadable;
    if bad > 0 {
        out.push_str(&format!(
            "\n{bad} element(s) could not be evaluated (missing property, material or node)."
        ));
    }
    Ok(out)
}

// ------------------------------------------------------------------ modify

fn moved(report: &sf_mesh::Report) -> String {
    format!("{} node(s) moved.", report.changed_nodes.len())
}

fn move_to(s: &mut AppState, f: &Form) -> Result<String, String> {
    let onto = f.onto_node;
    let target = if onto != 0 {
        Some(measure::position(&s.doc.model, onto).map_err(text)?)
    } else {
        None
    };
    if f.geometry_points {
        let points = some(s, &f.nodes, Kind::Point, "the geometry points")?;
        let settings = s.settings.geometry.clone();
        let (cs, to) = (f.cs, f.to);
        change(&mut s.doc, "Move Geometry To", |m| {
            for &id in &points {
                let at = m
                    .geometry
                    .points
                    .get(&id)
                    .map(|p| p.xyz)
                    .ok_or_else(|| format!("There is no point {id}"))?;
                let new = match target {
                    Some(t) => t,
                    None => {
                        let mut local = measure::local_of(m, cs, at).map_err(text)?;
                        for k in 0..3 {
                            local[k] = to[k].unwrap_or(local[k]);
                        }
                        measure::basic_of(m, cs, local).map_err(text)?
                    }
                };
                let delta: V3 = std::array::from_fn(|k| new[k] - at[k]);
                let op = crate::geometry::Op::Transform {
                    on: crate::geometry::On::Point,
                    ids: vec![id],
                    transform: Transform::Move(delta),
                    copy: false,
                };
                crate::geometry::apply(m, &op, &settings)?;
            }
            Ok(())
        })?;
        return Ok(format!("{} point(s) moved.", points.len()));
    }
    let nodes = some(s, &f.nodes, Kind::Node, "the nodes to move")?;
    let (cs, to) = match target {
        Some(t) => (0, t.map(Some)),
        None => (f.cs, f.to),
    };
    let report = change(&mut s.doc, "Move Nodes To", |m| {
        place::move_to(m, &nodes, cs, to).map_err(text)
    })?;
    Ok(moved(&report))
}

fn rotate_to(s: &mut AppState, f: &Form) -> Result<String, String> {
    let nodes = some(s, &f.nodes, Kind::Node, "the nodes to turn")?;
    let (origin, from, toward) = (f.origin, f.from, f.toward);
    let report = change(&mut s.doc, "Rotate Nodes To", |m| {
        place::rotate_to(m, &nodes, origin, from, toward).map_err(text)
    })?;
    Ok(moved(&report))
}

fn project(s: &mut AppState, f: &Form) -> Result<String, String> {
    let nodes = some(s, &f.nodes, Kind::Node, "the nodes to project")?;
    let onto = match f.target {
        Target::Plane => Onto::Plane {
            point: f.origin,
            normal: f.toward,
        },
        Target::Line => {
            let [a, b] = exactly(select::parse(&f.second)?, "The line (nodes)")?;
            let at = |n| measure::position(&s.doc.model, n).map_err(text);
            Onto::Line {
                a: at(a)?,
                b: at(b)?,
            }
        }
        Target::Faces => Onto::Faces(some(s, &f.elements, Kind::Element, "the target elements")?),
        Target::Surface => Onto::Surface(f.geometry_id),
        Target::Curve => Onto::Curve(f.geometry_id),
    };
    let report = change(&mut s.doc, "Project Nodes", |m| {
        place::project(m, &nodes, &onto).map_err(text)
    })?;
    Ok(moved(&report))
}

/// Modify > Color. `clear` takes the colour off again.
pub fn color(s: &mut AppState, f: &Form, clear: bool) -> Result<String, String> {
    let (kind, text_box, what) = if f.color_properties {
        (Kind::Property, &f.properties, "the properties")
    } else {
        (Kind::Element, &f.elements, "the elements")
    };
    let ids = if clear {
        picked(s, text_box, kind)?
    } else {
        some(s, text_box, kind, what)?
    };
    let (by_property, color) = (f.color_properties, f.color);
    change(&mut s.doc, "Colour", |m| {
        let table = if by_property {
            &mut m.colors.properties
        } else {
            &mut m.colors.elements
        };
        if clear && ids.is_empty() {
            table.clear();
        }
        for &id in &ids {
            if clear {
                table.remove(&id);
            } else {
                table.insert(id, color);
            }
        }
        Ok(())
    })?;
    Ok(if clear {
        "Colours cleared.".into()
    } else {
        format!("Colour set on {} item(s).", ids.len())
    })
}

// ------------------------------------------------------------------ output

/// The sets named, or the active one.
fn sets(s: &AppState, text_box: &str) -> Result<Vec<usize>, String> {
    let count = s.doc.results.sets.len();
    if count == 0 {
        return Err("There are no output sets".into());
    }
    if text_box.trim().eq_ignore_ascii_case("all") {
        return Ok((1..=count).collect());
    }
    if text_box.trim().is_empty() {
        return Ok(vec![s.doc.active.output_set.map_or(1, |i| i as usize)]);
    }
    Ok(select::parse(text_box)?
        .into_iter()
        .map(|i| i as usize)
        .collect())
}

fn calculate(s: &mut AppState, f: &Form) -> Result<String, String> {
    match f.calculate {
        CalculateWhat::Expression => {
            let sets = sets(s, &f.sets)?;
            let n = s.doc.edit_results("Calculate Output Vector", |r| {
                calc::calculate(r, &sets, &f.name, &f.expression)
            })?;
            Ok(format!("Vector '{}' made in {n} set(s).", f.name.trim()))
        }
        CalculateWhat::Envelope => {
            let text_box = if f.sets.trim().is_empty() {
                "all"
            } else {
                &f.sets
            };
            let sets = sets(s, text_box)?;
            let vectors: Vec<String> = f
                .vectors
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect();
            let kind = f.envelope;
            let made = s.doc.edit_results("Envelope Output Sets", |r| {
                calc::envelope(r, &sets, &vectors, kind, &f.title)
            })?;
            s.doc.active.output_set = u32::try_from(made).ok();
            Ok(format!(
                "Output set {made}: {} envelope of sets {}.",
                kind.label().to_lowercase(),
                select::format(&sets.iter().map(|&i| i as Id).collect::<Vec<_>>())
            ))
        }
        CalculateWhat::Combination => {
            let terms = factors(&f.factors)?;
            let made = s.doc.edit_results("Combine Output Sets", |r| {
                calc::combine(r, &terms, &f.title)
            })?;
            s.doc.active.output_set = u32::try_from(made).ok();
            Ok(format!("Output set {made}: linear combination."))
        }
    }
}

/// `set:factor` pairs separated by commas, such as `1:1.5, 2:-1`.
pub fn factors(text_box: &str) -> Result<Vec<(usize, f64)>, String> {
    let terms: Vec<(usize, f64)> = text_box
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            t.split_once(':')
                .and_then(|(s, f)| Some((s.trim().parse().ok()?, f.trim().parse().ok()?)))
                .ok_or_else(|| format!("'{t}' is not set:factor, such as 1:1.5"))
        })
        .collect::<Result<_, _>>()?;
    if terms.is_empty() {
        return Err("Type the sets and factors, such as 1:1.5, 2:-1".into());
    }
    Ok(terms)
}

fn output_set(s: &mut AppState, f: &Form) -> Result<String, String> {
    let set = f.set;
    match f.keep {
        Keep::Rename => {
            s.doc
                .edit_results("Rename Output Set", |r| calc::rename_set(r, set, &f.title))?;
            Ok(format!("Output set {set} renamed."))
        }
        Keep::Copy => {
            let n = s
                .doc
                .edit_results("Copy Output Set", |r| calc::copy_set(r, set))?;
            Ok(format!("Output set {set} copied to {n}."))
        }
        Keep::Delete => {
            s.doc
                .edit_results("Delete Output Set", |r| calc::delete_set(r, set))?;
            Ok(format!("Output set {set} deleted."))
        }
    }
}

fn output_vector(s: &mut AppState, f: &Form) -> Result<String, String> {
    let (set, name) = (f.set, f.vector.as_str());
    match f.keep {
        Keep::Rename => s.doc.edit_results("Rename Output Vector", |r| {
            calc::rename_vector(r, set, name, &f.name)
        })?,
        Keep::Copy => s
            .doc
            .edit_results("Copy Output Vector", |r| calc::copy_vector(r, set, name))?,
        Keep::Delete => s.doc.edit_results("Delete Output Vector", |r| {
            calc::delete_vector(r, set, name)
        })?,
    }
    Ok(format!(
        "{}: vector '{name}' of output set {set}.",
        f.keep.label()
    ))
}

// ------------------------------------------------------------------- groups

fn group_operations(s: &mut AppState, f: &Form) -> Result<String, String> {
    if let Some(what) = f.related {
        let group = f.group;
        let (nodes, elements) = change(&mut s.doc, "Add Related to Group", |m| {
            assembly::add_related(m, group, what)
                .ok_or_else(|| format!("There is no group {group}"))
        })?;
        return Ok(format!(
            "Group {group}: {nodes} node(s) and {elements} element(s) added."
        ));
    }
    let ids = some(s, &f.groups, Kind::Group, "two or more groups")?;
    if ids.len() < 2 {
        return Err("A group operation needs two or more groups".into());
    }
    let op = f.group_op;
    let id = change(&mut s.doc, "Group Operation", |m| {
        assembly::group_operation(m, op, &ids).ok_or_else(|| "A group does not exist".into())
    })?;
    s.doc.active.group = Some(id);
    s.doc.selection.set(EntityRef::new(Kind::Group, id));
    Ok(format!("Group {id} created."))
}

fn auto_group(s: &mut AppState, f: &Form) -> Result<String, String> {
    let by = f.auto_by;
    let made = change(&mut s.doc, "Automatic Groups", |m| {
        let made = assembly::auto_groups(m, by);
        if made.is_empty() {
            Err("Every such group exists already, or there are no elements".into())
        } else {
            Ok(made)
        }
    })?;
    s.doc
        .selection
        .set_many(made.iter().map(|&i| EntityRef::new(Kind::Group, i)));
    Ok(format!(
        "{} group(s) created; they follow the model.",
        made.len()
    ))
}

/// Adds or removes an automatic-add rule of a group.
pub fn group_rule(s: &mut AppState, group: Id, rule: GroupRule, add: bool) -> Result<(), String> {
    change(&mut s.doc, "Group Automatic Add", |m| {
        if !m.groups.contains_key(&group) {
            return Err(format!("There is no group {group}"));
        }
        let rules = m.group_rules.entry(group).or_default();
        rules.retain(|r| *r != rule);
        if add {
            rules.push(rule);
        }
        if rules.is_empty() {
            m.group_rules.remove(&group);
        }
        Ok(())
    })
}

// ------------------------------------------------------------------- solids

fn hex(s: &mut AppState, f: &Form) -> Result<String, String> {
    let tol = s.settings.geometry.tolerance;
    let (solid, size, layers, property) = (f.solid, f.size, f.layers, f.property);
    let n = change(&mut s.doc, "Hex Mesh Solid", |m| {
        solids::hex_mesh(m, solid, size, layers, property, tol).map(|e| e.len())
    })?;
    Ok(format!(
        "Solid {solid}: {n} element(s) swept in {layers} layer(s)."
    ))
}

fn mid_surface(s: &mut AppState, f: &Form) -> Result<String, String> {
    let tol = s.settings.geometry.tolerance;
    let solid = f.solid;
    let (surface, t) = change(&mut s.doc, "Mid-surface", |m| {
        solids::mid_surface(m, solid, tol)
    })?;
    s.doc.selection.set(EntityRef::new(Kind::Surface, surface));
    Ok(format!(
        "Solid {solid}: mid-surface {surface} made; thickness {}.",
        number(t)
    ))
}

/// What the main button of a dialog does.
pub fn apply(s: &mut AppState, dialog: Dialog, f: &Form) -> Result<String, String> {
    match dialog {
        Dialog::AutoConnect => auto_connect(s, f),
        Dialog::ConnectionRegion => auto_connect(
            s,
            &Form {
                by_groups: true,
                ..f.clone()
            },
        ),
        Dialog::Connector => connector(s, f),
        Dialog::Fastener => fastener(s, f),
        Dialog::ConnectionProperty => connection_property(s, f),
        Dialog::Measure => measure(s, f),
        Dialog::MassProperties => mass_properties(s, f),
        Dialog::MoveTo => move_to(s, f),
        Dialog::RotateTo => rotate_to(s, f),
        Dialog::Project => project(s, f),
        Dialog::Color => color(s, f, false),
        Dialog::Calculate => calculate(s, f),
        Dialog::OutputSet => output_set(s, f),
        Dialog::OutputVector => output_vector(s, f),
        Dialog::GroupOperations => group_operations(s, f),
        Dialog::AutoGroup => auto_group(s, f),
        Dialog::HexMesh => hex(s, f),
        Dialog::MidSurface => mid_surface(s, f),
    }
}

/// Ids are remapped after a renumbering; see `meshing::ops`.
pub fn renumbered(
    m: &mut Model,
    what: sf_mesh::modify::Numbered,
    map: &std::collections::BTreeMap<Id, Id>,
) {
    use sf_mesh::modify::Numbered;
    let new = |i: Id| map.get(&i).copied().unwrap_or(i);
    let same = |i: Id| i;
    match what {
        Numbered::Nodes => connect::remap(m, new, same, same),
        Numbered::Elements => {
            connect::remap(m, same, new, same);
            m.colors.elements = std::mem::take(&mut m.colors.elements)
                .into_iter()
                .map(|(i, c)| (new(i), c))
                .collect();
        }
        Numbered::Properties => {
            connect::remap(m, same, same, new);
            m.colors.properties = std::mem::take(&mut m.colors.properties)
                .into_iter()
                .map(|(i, c)| (new(i), c))
                .collect();
            for rule in m.group_rules.values_mut().flatten() {
                if let GroupRule::Property(i) = rule {
                    *i = new(*i);
                }
            }
        }
        Numbered::Materials => {
            for rule in m.group_rules.values_mut().flatten() {
                if let GroupRule::Material(i) = rule {
                    *i = new(*i);
                }
            }
        }
        Numbered::Groups => {
            m.group_rules = std::mem::take(&mut m.group_rules)
                .into_iter()
                .map(|(i, r)| (new(i), r))
                .collect();
        }
        _ => {}
    }
}
