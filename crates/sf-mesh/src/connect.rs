//! FEMAP "Connect": finding where parts meet, joining them with rigid,
//! interpolation, bush or glued connections and fasteners, and turning those a
//! solver cannot read into ones it can. Theory: `docs/theory/connections.md`.

use crate::near::{self, Face, FaceGrid};
use crate::vec::{add, cross, dist, dot, norm, scale, sub, unit};
use crate::{invalid, Alloc, Geo, IdRules, MeshError, Result};
use sf_model::assembly::{Connection, ConnectionKind, FaceRef};
use sf_model::topology::Shape;
use sf_model::{
    Dofs, Element, ElementExtra, ElementKind, Id, InterpTerm, Model, Node, Orient, Passthrough,
    Property, PropertyData, V3,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What the two sides of an automatic connection are.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Sides {
    /// The elements of each property.
    #[default]
    Properties,
    /// The elements of each of these groups.
    Groups(Vec<Id>),
}

/// A node that lies on a face of another part.
#[derive(Clone, PartialEq, Debug)]
pub struct Tie {
    pub node: Id,
    pub face: FaceRef,
    /// Corner nodes of the face with their interpolation weights.
    pub weights: Vec<(Id, f64)>,
    pub distance: f64,
}

/// Two parts that meet. `slave` nodes lie on `master` faces.
#[derive(Clone, PartialEq, Debug)]
pub struct Contact {
    pub slave: Id,
    pub master: Id,
    pub ties: Vec<Tie>,
}

struct Part {
    id: Id,
    elements: Vec<Id>,
    nodes: BTreeSet<Id>,
}

fn parts(model: &Model, sides: &Sides) -> Result<Vec<Part>> {
    let structural = |id: &Id| {
        model
            .elements
            .get(id)
            .is_some_and(|e| matches!(e.kind.shape(), Shape::Surface | Shape::Solid))
    };
    let mut lists: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    match sides {
        Sides::Properties => {
            for (id, e) in &model.elements {
                if structural(id) {
                    lists.entry(e.pid).or_default().push(*id);
                }
            }
        }
        Sides::Groups(groups) => {
            for &g in groups {
                let group = model.groups.get(&g).ok_or(MeshError::Missing("group", g))?;
                lists.insert(
                    g,
                    group
                        .elements
                        .iter()
                        .copied()
                        .filter(|e| structural(e))
                        .collect(),
                );
            }
        }
    }
    Ok(lists
        .into_iter()
        .map(|(id, elements)| {
            let nodes = elements
                .iter()
                .filter_map(|e| model.elements.get(e))
                .flat_map(|e| e.nodes.iter().copied())
                .collect();
            Part {
                id,
                elements,
                nodes,
            }
        })
        .filter(|p| !p.elements.is_empty())
        .collect())
}

/// Every pair of parts with nodes of one within `tolerance` of a face of the
/// other. The side with the more nodes in reach is the slave. Nodes the two
/// parts already share are not ties. O(nodes + faces).
pub fn detect(model: &Model, sides: &Sides, tolerance: f64) -> Result<Vec<Contact>> {
    if !(tolerance.is_finite() && tolerance >= 0.0) {
        return invalid("the tolerance must be a number not below zero");
    }
    let parts = parts(model, sides)?;
    let geo = Geo::new(model);
    let mut faces: Vec<Face> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let outer = near::outer_faces(model, p.elements.iter().copied());
        owner.resize(owner.len() + outer.len(), i);
        faces.extend(outer);
    }
    let by_face: HashMap<FaceRef, usize> = faces.iter().map(|f| f.at).zip(owner).collect();
    let grid = FaceGrid::new(&faces, tolerance);
    // (slave part, master part) -> ties.
    let mut found: BTreeMap<(usize, usize), Vec<Tie>> = BTreeMap::new();
    for (i, part) in parts.iter().enumerate() {
        for &node in &part.nodes {
            let Ok(p) = geo.pos(model, node) else {
                continue;
            };
            let mut best: BTreeMap<usize, (f64, Tie)> = BTreeMap::new();
            for k in grid.candidates(p) {
                let Some(f) = faces.get(k) else { continue };
                let Some(&j) = by_face.get(&f.at) else {
                    continue;
                };
                if j == i || parts[j].nodes.contains(&node) {
                    continue;
                }
                let Some((q, weights)) = near::closest_on_face(p, &f.points) else {
                    continue;
                };
                let d = dist(p, q);
                if d <= tolerance && best.get(&j).is_none_or(|b| d < b.0) {
                    let weights = f.nodes.iter().copied().zip(weights).collect();
                    best.insert(
                        j,
                        (
                            d,
                            Tie {
                                node,
                                face: f.at,
                                weights,
                                distance: d,
                            },
                        ),
                    );
                }
            }
            for (j, (_, tie)) in best {
                found.entry((i, j)).or_default().push(tie);
            }
        }
    }
    let count = |k: &(usize, usize)| found.get(k).map_or(0, Vec::len);
    let keep: Vec<(usize, usize)> = found
        .keys()
        .copied()
        .filter(|&(i, j)| {
            let (mine, theirs) = (count(&(i, j)), count(&(j, i)));
            mine > theirs || (mine == theirs && i > j)
        })
        .collect();
    Ok(keep
        .into_iter()
        .filter_map(|(i, j)| {
            Some(Contact {
                slave: parts[i].id,
                master: parts[j].id,
                ties: found.remove(&(i, j))?,
            })
        })
        .collect())
}

/// Ties from chosen slave nodes to chosen master elements, within `tolerance`.
pub fn ties_to(model: &Model, slaves: &[Id], masters: &[Id], tolerance: f64) -> Result<Vec<Tie>> {
    let geo = Geo::new(model);
    let faces = near::outer_faces(model, masters.iter().copied());
    if faces.is_empty() {
        return invalid("the master side has no shell or solid faces");
    }
    let grid = FaceGrid::new(&faces, tolerance.max(0.0));
    let mut out = Vec::new();
    for &node in slaves {
        let p = geo.pos(model, node)?;
        if let Some(hit) = grid.nearest(&faces, p, tolerance, |f| !f.nodes.contains(&node)) {
            let f = &faces[hit.face];
            out.push(Tie {
                node,
                face: f.at,
                weights: f.nodes.iter().copied().zip(hit.weights).collect(),
                distance: hit.distance,
            });
        }
    }
    Ok(out)
}

/// What a connection is made with.
#[derive(Clone, PartialEq, Debug)]
pub struct MakeOptions {
    pub title: String,
    pub stiffness: [f64; 6],
    pub tolerance: f64,
    pub rules: IdRules,
}

/// Nodes that are already the dependent side of a rigid or interpolation
/// element, which must not be made dependent again.
fn dependent_nodes(model: &Model) -> BTreeSet<Id> {
    let mut out = BTreeSet::new();
    for e in model.elements.values() {
        match e.kind {
            ElementKind::Rigid => out.extend(e.nodes.iter().skip(1).copied()),
            ElementKind::Interp => out.extend(e.nodes.first().copied()),
            _ => {}
        }
    }
    out
}

fn next_connection(model: &Model) -> Id {
    model
        .connections
        .keys()
        .next_back()
        .map_or(1, |i| i.saturating_add(1))
}

/// The master node a tie hangs on: the corner with the largest weight.
fn nearest_corner(t: &Tie) -> Option<Id> {
    t.weights
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|w| w.0)
}

fn terms(weights: &[(Id, f64)]) -> (Vec<InterpTerm>, Vec<Id>) {
    let used: Vec<(Id, f64)> = weights.iter().copied().filter(|w| w.1 > 1e-9).collect();
    let terms = used
        .iter()
        .map(|&(node, weight)| InterpTerm {
            weight,
            dofs: Dofs::TRANSLATIONS,
            nodes: vec![node],
        })
        .collect();
    (terms, used.into_iter().map(|w| w.0).collect())
}

/// A vector not parallel to `axis`, for a bush's x-y plane.
fn across(axis: V3) -> V3 {
    let Some(a) = unit(axis) else {
        return [0.0, 1.0, 0.0];
    };
    let k = (0..3)
        .min_by(|&i, &j| a[i].abs().total_cmp(&a[j].abs()))
        .unwrap_or(0);
    let mut e = [0.0; 3];
    e[k] = 1.0;
    sub(e, scale(a, dot(a, e)))
}

fn bush(id: Id, pid: Id, a: Id, b: Id, axis: V3) -> Element {
    Element {
        id,
        kind: ElementKind::Bush,
        pid,
        nodes: vec![a, b],
        extra: ElementExtra::Line {
            orient: Orient::Vector(across(axis)),
            offset_a: [0.0; 3],
            offset_b: [0.0; 3],
            pins_a: Dofs::NONE,
            pins_b: Dofs::NONE,
        },
    }
}

fn bush_property(
    model: &mut Model,
    stiffness: [f64; 6],
    title: &str,
    rules: &IdRules,
) -> Result<Id> {
    if stiffness.iter().any(|k| !(k.is_finite() && *k >= 0.0))
        || stiffness.iter().all(|k| *k == 0.0)
    {
        return invalid("the stiffnesses must be numbers not below zero, not all zero");
    }
    let id = Alloc::new(&model.properties, rules.property, "property").take(&model.properties)?;
    model.properties.insert(
        id,
        Property {
            id,
            title: title.to_string(),
            data: PropertyData::Bush {
                k: stiffness,
                b: [0.0; 6],
                ge: 0.0,
            },
        },
    );
    Ok(id)
}

fn add_element(model: &mut Model, rules: &IdRules, mut e: Element) -> Result<Id> {
    let id = Alloc::new(&model.elements, rules.element, "element").take(&model.elements)?;
    e.id = id;
    model.elements.insert(id, e);
    Ok(id)
}

/// Makes one connection of `kind` from ties. Returns the connection id and
/// what was left out. The model is unchanged on error.
pub fn create(
    model: &mut Model,
    kind: ConnectionKind,
    ties: &[Tie],
    opts: &MakeOptions,
) -> Result<(Id, Vec<String>)> {
    if ties.is_empty() {
        return invalid("no node lies within the tolerance of the master faces");
    }
    let mut m = model.clone();
    let mut warnings = Vec::new();
    let mut c = Connection {
        id: next_connection(&m),
        title: opts.title.clone(),
        kind,
        stiffness: opts.stiffness,
        tolerance: opts.tolerance,
        ..Connection::default()
    };
    let taken = dependent_nodes(&m);
    let usable: Vec<&Tie> = ties
        .iter()
        .filter(|t| kind == ConnectionKind::Spring || !taken.contains(&t.node))
        .collect();
    if usable.len() < ties.len() {
        warnings.push(format!(
            "{} node(s) are already dependent and were left out",
            ties.len() - usable.len()
        ));
    }
    if usable.is_empty() {
        return invalid("every node in reach is already dependent in another connection");
    }
    c.slaves = usable.iter().map(|t| t.node).collect();
    let masters: BTreeSet<FaceRef> = usable.iter().map(|t| t.face).collect();
    c.masters = masters.into_iter().collect();
    match kind {
        ConnectionKind::Rigid => {
            let mut by_master: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
            for t in &usable {
                if let Some(master) = nearest_corner(t) {
                    by_master.entry(master).or_default().push(t.node);
                }
            }
            for (master, slaves) in by_master {
                let mut nodes = vec![master];
                nodes.extend(slaves);
                let e = Element {
                    id: 0,
                    kind: ElementKind::Rigid,
                    pid: 0,
                    nodes,
                    extra: ElementExtra::Rigid {
                        dependent_dofs: Dofs::ALL,
                        alpha: 0.0,
                    },
                };
                c.elements.push(add_element(&mut m, &opts.rules, e)?);
            }
        }
        ConnectionKind::Interpolation => {
            for t in &usable {
                let (terms, masters) = terms(&t.weights);
                let mut nodes = vec![t.node];
                nodes.extend(masters);
                let e = Element {
                    id: 0,
                    kind: ElementKind::Interp,
                    pid: 0,
                    nodes,
                    extra: ElementExtra::Interp {
                        ref_dofs: Dofs::TRANSLATIONS,
                        terms,
                    },
                };
                c.elements.push(add_element(&mut m, &opts.rules, e)?);
            }
        }
        ConnectionKind::Spring => {
            let pid = bush_property(&mut m, opts.stiffness, &opts.title, &opts.rules)?;
            c.properties.push(pid);
            let geo = Geo::new(&m);
            let ends: Vec<(Id, Id, V3)> = usable
                .iter()
                .filter_map(|t| {
                    let b = nearest_corner(t)?;
                    let d = sub(geo.pos(&m, b).ok()?, geo.pos(&m, t.node).ok()?);
                    Some((t.node, b, d))
                })
                .collect();
            for (a, b, axis) in ends {
                let e = bush(0, pid, a, b, axis);
                c.elements.push(add_element(&mut m, &opts.rules, e)?);
            }
        }
        ConnectionKind::Glued => {}
        ConnectionKind::Fastener => return invalid("fasteners are made with their own command"),
    }
    let id = c.id;
    m.connections.insert(id, c);
    *model = m;
    Ok((id, warnings))
}

/// Where a fastener goes.
#[derive(Clone, PartialEq, Debug)]
pub enum FastenerAt {
    /// One node of each plate, at the hole centre.
    Nodes(Id, Id),
    /// A point, and the two shell properties it joins.
    Point { point: V3, plates: [Id; 2] },
}

#[derive(Clone, PartialEq, Debug)]
pub struct FastenerSpec {
    pub at: FastenerAt,
    pub diameter: f64,
    /// Plate nodes within `spider_radius` of the centre form each spider.
    pub spider_radius: f64,
    /// Bush stiffnesses: T1 along the fastener, T2 and T3 shear, then rotations.
    pub stiffness: [f64; 6],
    pub title: String,
    pub rules: IdRules,
}

/// The nodes and weights of one spider about `centre`.
fn spider(
    model: &Model,
    geo: &Geo,
    pid: Id,
    centre: V3,
    radius: f64,
) -> Result<(V3, Vec<(Id, f64)>)> {
    let elements: Vec<Id> = model
        .elements
        .values()
        .filter(|e| e.pid == pid && e.kind.shape() == Shape::Surface)
        .map(|e| e.id)
        .collect();
    let faces = near::outer_faces(model, elements.iter().copied());
    let hit = near::nearest_of_all(&faces, centre).ok_or_else(|| {
        MeshError::Invalid(format!("property {pid} has no shell elements to fasten to"))
    })?;
    let nodes: BTreeSet<Id> = faces.iter().flat_map(|f| f.nodes.iter().copied()).collect();
    let mut within = Vec::new();
    for n in nodes {
        if dist(geo.pos(model, n)?, hit.point) <= radius {
            within.push((n, 1.0));
        }
    }
    // Fewer than three, or three in a line, cannot carry rotations: use the face.
    if !spans_a_plane(model, geo, &within)? {
        let face = &faces[hit.face];
        within = face
            .nodes
            .iter()
            .copied()
            .zip(hit.weights.iter().map(|w| w.max(1e-3)))
            .collect();
    }
    Ok((hit.point, within))
}

fn spans_a_plane(model: &Model, geo: &Geo, nodes: &[(Id, f64)]) -> Result<bool> {
    let points = nodes
        .iter()
        .map(|n| geo.pos(model, n.0))
        .collect::<Result<Vec<_>>>()?;
    let Some((&first, rest)) = points.split_first() else {
        return Ok(false);
    };
    let far = rest
        .iter()
        .map(|&p| sub(p, first))
        .max_by(|a, b| norm(*a).total_cmp(&norm(*b)));
    let Some(far) = far else { return Ok(false) };
    Ok(rest
        .iter()
        .any(|&p| norm(cross(far, sub(p, first))) > 1e-6 * norm(far) * norm(far)))
}

/// Makes a fastener: an interpolation spider on each plate and a bush between
/// their reference nodes.
pub fn create_fastener(model: &mut Model, spec: &FastenerSpec) -> Result<(Id, Vec<String>)> {
    if !(spec.diameter.is_finite() && spec.diameter > 0.0) {
        return invalid("the fastener diameter must be above zero");
    }
    if !(spec.spider_radius.is_finite() && spec.spider_radius >= 0.0) {
        return invalid("the spider radius must not be below zero");
    }
    let mut m = model.clone();
    let geo = Geo::new(&m);
    let plate_of = |node: Id| -> Result<Id> {
        m.elements
            .values()
            .find(|e| e.kind.shape() == Shape::Surface && e.nodes.contains(&node))
            .map(|e| e.pid)
            .ok_or_else(|| MeshError::Invalid(format!("node {node} is not on a shell element")))
    };
    let (centres, plates) = match spec.at {
        FastenerAt::Nodes(a, b) => (
            [geo.pos(&m, a)?, geo.pos(&m, b)?],
            [plate_of(a)?, plate_of(b)?],
        ),
        FastenerAt::Point { point, plates } => ([point, point], plates),
    };
    if plates[0] == plates[1] {
        return invalid("the two ends of a fastener must be on different properties");
    }
    let mut spiders = Vec::new();
    for k in 0..2 {
        spiders.push(spider(&m, &geo, plates[k], centres[k], spec.spider_radius)?);
    }
    let mut c = Connection {
        id: next_connection(&m),
        title: spec.title.clone(),
        kind: ConnectionKind::Fastener,
        stiffness: spec.stiffness,
        diameter: spec.diameter,
        tolerance: spec.spider_radius,
        ..Connection::default()
    };
    let mut references = Vec::new();
    for (position, weights) in &spiders {
        let id = Alloc::new(&m.nodes, spec.rules.node, "node").take(&m.nodes)?;
        m.nodes.insert(
            id,
            Node {
                id,
                xyz: *position,
                ..Node::default()
            },
        );
        c.nodes.push(id);
        references.push(id);
        let mut nodes = vec![id];
        nodes.extend(weights.iter().map(|w| w.0));
        let e = Element {
            id: 0,
            kind: ElementKind::Interp,
            pid: 0,
            nodes,
            extra: ElementExtra::Interp {
                ref_dofs: Dofs::ALL,
                terms: weights
                    .iter()
                    .map(|&(node, weight)| InterpTerm {
                        weight,
                        dofs: Dofs::TRANSLATIONS,
                        nodes: vec![node],
                    })
                    .collect(),
            },
        };
        c.slaves.extend(weights.iter().map(|w| w.0));
        c.elements.push(add_element(&mut m, &spec.rules, e)?);
    }
    let pid = bush_property(&mut m, spec.stiffness, &spec.title, &spec.rules)?;
    c.properties.push(pid);
    let axis = sub(spiders[1].0, spiders[0].0);
    let mut b = bush(0, pid, references[0], references[1], axis);
    // The bush x axis runs from end A to end B; with coincident ends it is
    // taken along the plate normal when the solver deck is written.
    if norm(axis) <= 0.0 {
        if let ElementExtra::Line { orient, .. } = &mut b.extra {
            *orient = Orient::Vector([0.0, 1.0, 0.0]);
        }
    }
    c.elements.push(add_element(&mut m, &spec.rules, b)?);
    let id = c.id;
    m.connections.insert(id, c);
    *model = m;
    Ok((id, Vec::new()))
}

/// Removes a connection with the elements, nodes and properties made for it
/// that nothing else uses.
pub fn delete(model: &mut Model, id: Id) -> Result<()> {
    let c = model
        .connections
        .remove(&id)
        .ok_or(MeshError::Missing("connection", id))?;
    for e in &c.elements {
        model.elements.remove(e);
    }
    let used_nodes: BTreeSet<Id> = model
        .elements
        .values()
        .flat_map(|e| e.nodes.iter().copied())
        .collect();
    let used_properties: BTreeSet<Id> = model.elements.values().map(|e| e.pid).collect();
    for n in &c.nodes {
        if !used_nodes.contains(n) {
            model.nodes.remove(n);
        }
    }
    for p in &c.properties {
        if !used_properties.contains(p) {
            model.properties.remove(p);
        }
    }
    Ok(())
}

/// Sets the stiffness of a connection and of the bush properties made for it.
pub fn set_stiffness(model: &mut Model, id: Id, stiffness: [f64; 6]) -> Result<()> {
    if stiffness.iter().any(|k| !(k.is_finite() && *k >= 0.0)) {
        return invalid("the stiffnesses must be numbers not below zero");
    }
    let c = model
        .connections
        .get_mut(&id)
        .ok_or(MeshError::Missing("connection", id))?;
    c.stiffness = stiffness;
    for p in c.properties.clone() {
        if let Some(PropertyData::Bush { k, .. }) =
            model.properties.get_mut(&p).map(|p| &mut p.data)
        {
            *k = stiffness;
        }
    }
    Ok(())
}

/// Follows a renumbering of nodes, elements or properties.
pub fn remap(
    model: &mut Model,
    node: impl Fn(Id) -> Id,
    element: impl Fn(Id) -> Id,
    property: impl Fn(Id) -> Id,
) {
    for c in model.connections.values_mut() {
        c.nodes.iter_mut().for_each(|i| *i = node(*i));
        c.slaves.iter_mut().for_each(|i| *i = node(*i));
        c.elements.iter_mut().for_each(|i| *i = element(*i));
        c.masters
            .iter_mut()
            .for_each(|f| f.element = element(f.element));
        c.properties.iter_mut().for_each(|i| *i = property(*i));
    }
}

/// Which solver a model is being prepared for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    CalculiX,
    /// MYSTRAN and the other Nastran-family solvers.
    Nastran,
}

/// The CalculiX label of a face: `S1`.. for solids; shells use `SPOS`/`SNEG`.
fn calculix_face(model: &Model, f: FaceRef, side: f64) -> Option<String> {
    let e = model.elements.get(&f.element)?;
    if e.kind.shape() == Shape::Surface {
        return Some(if side < 0.0 { "SNEG" } else { "SPOS" }.into());
    }
    // Abaqus face numbering by corner index.
    let table: &[&[usize]] = match e.kind {
        ElementKind::Hexa8 | ElementKind::Hexa20 => &[
            &[0, 1, 2, 3],
            &[4, 7, 6, 5],
            &[0, 4, 5, 1],
            &[1, 5, 6, 2],
            &[2, 6, 7, 3],
            &[3, 7, 4, 0],
        ],
        ElementKind::Tetra4 | ElementKind::Tetra10 => {
            &[&[0, 1, 2], &[0, 3, 1], &[1, 3, 2], &[2, 3, 0]]
        }
        ElementKind::Penta6 | ElementKind::Penta15 => &[
            &[0, 1, 2],
            &[3, 4, 5],
            &[0, 1, 4, 3],
            &[1, 2, 5, 4],
            &[2, 0, 3, 5],
        ],
        _ => return None,
    };
    let corners: BTreeSet<usize> = e
        .kind
        .faces()
        .get(usize::from(f.face))?
        .iter()
        .copied()
        .collect();
    table
        .iter()
        .position(|t| t.iter().copied().collect::<BTreeSet<_>>() == corners)
        .map(|i| format!("S{}", i + 1))
}

/// A copy of the model fit for a solver: glued connections become `*TIE` cards
/// for CalculiX and interpolation elements otherwise, and connection bushes the
/// solver cannot take become scalar springs. Returns `None` when nothing needs
/// changing, with what the user should be told otherwise.
pub fn realise(model: &Model, target: Target) -> Option<(Model, Vec<String>)> {
    let needed = model.connections.values().any(|c| {
        c.kind == ConnectionKind::Glued
            || !c.properties.is_empty()
            || (target == Target::CalculiX && c.kind == ConnectionKind::Rigid)
    });
    if !needed {
        return None;
    }
    let mut m = model.clone();
    let mut notes = Vec::new();
    for c in model.connections.values() {
        if c.kind == ConnectionKind::Glued {
            glue(&mut m, c, target, &mut notes);
        } else if c.kind == ConnectionKind::Rigid {
            if target == Target::CalculiX {
                one_body(&mut m, c, &mut notes);
            }
        } else {
            springs(&mut m, c, target, &mut notes);
        }
    }
    Some((m, notes))
}

fn glue(m: &mut Model, c: &Connection, target: Target, notes: &mut Vec<String>) {
    let geo = Geo::new(m);
    let elements: Vec<Id> = c.masters.iter().map(|f| f.element).collect();
    let wanted: BTreeSet<FaceRef> = c.masters.iter().copied().collect();
    let faces: Vec<Face> = near::outer_faces(m, elements.into_iter())
        .into_iter()
        .filter(|f| wanted.contains(&f.at))
        .collect();
    let slaves: Vec<Id> = c
        .slaves
        .iter()
        .copied()
        .filter(|n| m.nodes.contains_key(n))
        .collect();
    if faces.is_empty() || slaves.is_empty() {
        notes.push(format!(
            "connection {}: nothing left to glue; it was not written",
            c.id
        ));
        return;
    }
    let reach = c.tolerance.max(0.0);
    let grid = FaceGrid::new(&faces, reach);
    let hits: Vec<(Id, V3, near::Hit)> = slaves
        .iter()
        .filter_map(|&n| {
            let p = geo.pos(m, n).ok()?;
            let hit = grid
                .nearest(&faces, p, reach, |_| true)
                .or_else(|| near::nearest_of_all(&faces, p))?;
            Some((n, p, hit))
        })
        .collect();
    if target == Target::CalculiX {
        let mut lines = vec![format!("*SURFACE, NAME=SF_TIE{}S, TYPE=NODE", c.id)];
        lines.extend(hits.iter().map(|h| h.0.to_string()));
        lines.push(format!("*SURFACE, NAME=SF_TIE{}M, TYPE=ELEMENT", c.id));
        let mut sides: BTreeMap<FaceRef, f64> = BTreeMap::new();
        for (_, p, hit) in &hits {
            let f = &faces[hit.face];
            let normal = near::face_normal(&f.points).unwrap_or([0.0; 3]);
            *sides.entry(f.at).or_insert(0.0) += dot(sub(*p, hit.point), normal);
        }
        for f in &faces {
            let side = sides.get(&f.at).copied().unwrap_or(0.0);
            if let Some(label) = calculix_face(m, f.at, side) {
                lines.push(format!("{}, {label}", f.at.element));
            }
        }
        let tol = if reach > 0.0 { reach } else { 1e-6 };
        lines.push(format!(
            "*TIE, NAME=SF_TIE{}, POSITION TOLERANCE={tol}, ADJUST=NO",
            c.id
        ));
        lines.push(format!("SF_TIE{0}S, SF_TIE{0}M", c.id));
        m.passthrough.push(Passthrough {
            dialect: sf_model::Dialect::CalculiX,
            text: lines.join("\n"),
        });
        return;
    }
    let rules = IdRules::default();
    let taken = dependent_nodes(m);
    let mut made = 0;
    for (node, _, hit) in &hits {
        if taken.contains(node) {
            continue;
        }
        // Every corner of the face keeps a little weight so that an offset
        // slave still has its rotations defined.
        let weights: Vec<(Id, f64)> = faces[hit.face]
            .nodes
            .iter()
            .copied()
            .zip(hit.weights.iter().map(|w| w.max(1e-6)))
            .collect();
        let (terms, masters) = terms(&weights);
        let mut nodes = vec![*node];
        nodes.extend(masters);
        let e = Element {
            id: 0,
            kind: ElementKind::Interp,
            pid: 0,
            nodes,
            extra: ElementExtra::Interp {
                ref_dofs: Dofs::TRANSLATIONS,
                terms,
            },
        };
        if add_element(m, &rules, e).is_ok() {
            made += 1;
        }
    }
    notes.push(format!(
        "connection {}: this solver has no glued contact, so it was written as {made} interpolation (multi-point constraint) element(s)",
        c.id
    ));
}

/// CalculiX does not turn a shell node's rotations with a `*RIGID BODY`, so
/// separate two-node links would be mechanisms: the links of a rigid
/// connection are written as one body.
fn one_body(m: &mut Model, c: &Connection, notes: &mut Vec<String>) {
    let mut nodes: Vec<Id> = Vec::new();
    let mut seen = BTreeSet::new();
    for id in &c.elements {
        let Some(e) = m.elements.get(id).filter(|e| e.kind == ElementKind::Rigid) else {
            continue;
        };
        nodes.extend(e.nodes.iter().copied().filter(|n| seen.insert(*n)));
    }
    let Some(&first) = c.elements.first() else {
        return;
    };
    for id in &c.elements {
        m.elements.remove(id);
    }
    if nodes.len() < 2 {
        return;
    }
    m.elements.insert(
        first,
        Element {
            id: first,
            kind: ElementKind::Rigid,
            pid: 0,
            nodes,
            extra: ElementExtra::Rigid {
                dependent_dofs: Dofs::ALL,
                alpha: 0.0,
            },
        },
    );
    notes.push(format!(
        "connection {}: CalculiX cannot make separate rigid links turn with shell nodes, so it was written as one rigid body (the joined region is rigid)",
        c.id
    ));
}

/// Bushes become scalar springs where the solver cannot take them: always for
/// CalculiX, and for coincident ends otherwise (a CBUSH would need a
/// coordinate system).
fn springs(m: &mut Model, c: &Connection, target: Target, notes: &mut Vec<String>) {
    // CalculiX springs between separate points would hold back a rigid body
    // rotation, so a fastener's two reference nodes (only its spiders and bush
    // use them) are brought together at the middle.
    let mut fastener_axis = None;
    if target == Target::CalculiX && c.kind == ConnectionKind::Fastener {
        if let &[a, b] = &c.nodes[..] {
            let geo = Geo::new(m);
            if let (Ok(pa), Ok(pb)) = (geo.pos(m, a), geo.pos(m, b)) {
                fastener_axis = Some(sub(pb, pa));
                for id in [a, b] {
                    let cs = m.nodes.get(&id).map_or(0, |n| n.cs);
                    let at = geo.local_of(cs, scale(add(pa, pb), 0.5));
                    if let (Some(n), Ok(p)) = (m.nodes.get_mut(&id), at) {
                        n.xyz = p;
                    }
                }
            }
        }
    }
    let geo = Geo::new(m);
    let rules = IdRules::default();
    let mut replaced = 0;
    for &id in &c.elements {
        let Some(e) = m.elements.get(&id).filter(|e| e.kind == ElementKind::Bush) else {
            continue;
        };
        let (&[a, b], pid) = (&e.nodes[..], e.pid) else {
            continue;
        };
        let Some(PropertyData::Bush { k, .. }) = m.properties.get(&pid).map(|p| &p.data) else {
            continue;
        };
        let k = *k;
        let (Ok(pa), Ok(pb)) = (geo.pos(m, a), geo.pos(m, b)) else {
            continue;
        };
        let length = dist(pa, pb);
        let coincident = length <= 1e-9 * (1.0 + norm(add(pa, pb)));
        if target == Target::Nastran && !coincident {
            continue;
        }
        // A fastener's stiffnesses are in its own axes (T1 along it); springs
        // act along the basic axes, so they are turned to those.
        let (translation, rotation) = if c.kind == ConnectionKind::Fastener {
            let axis = fastener_axis.unwrap_or_else(|| sub(pb, pa));
            let axis = if norm(axis) > 0.0 {
                axis
            } else {
                [0.0, 0.0, 1.0]
            };
            (
                basic_diagonal(axis, [k[0], k[1], k[2]]),
                basic_diagonal(axis, [k[3], k[4], k[5]]),
            )
        } else {
            ([k[0], k[1], k[2]], [k[3], k[4], k[5]])
        };
        let all = [
            translation[0],
            translation[1],
            translation[2],
            rotation[0],
            rotation[1],
            rotation[2],
        ];
        let last = if target == Target::CalculiX { 3 } else { 6 };
        m.elements.remove(&id);
        for (i, &stiffness) in all.iter().enumerate().take(last) {
            if stiffness <= 0.0 {
                continue;
            }
            let dof = i as u8 + 1;
            let spring = Element {
                id: 0,
                kind: ElementKind::Spring,
                pid: 0,
                nodes: vec![a, b],
                extra: ElementExtra::Spring {
                    dof_a: dof,
                    dof_b: dof,
                    k: Some(stiffness),
                    ge: 0.0,
                    s: 0.0,
                },
            };
            // Ids cannot run out here without having run out before.
            let _ = add_element(m, &rules, spring);
        }
        replaced += 1;
        if target == Target::CalculiX && !coincident && fastener_axis.is_none() {
            notes.push(format!(
                "connection {}: the springs of bush {id} join separate points and will resist a rotation of the whole model",
                c.id
            ));
        }
    }
    if replaced > 0 {
        let what = if target == Target::CalculiX {
            "translational springs along the basic axes (CalculiX has no bush element; rotational stiffness is left out)"
        } else {
            "scalar springs (coincident ends)"
        };
        notes.push(format!(
            "connection {}: {replaced} bush element(s) written as {what}",
            c.id
        ));
    }
}

/// The diagonal in basic axes of a stiffness that is `k[0]` along `axis` and
/// `k[1]`, `k[2]` across it. Exact when `axis` is a basic axis.
fn basic_diagonal(axis: V3, k: [f64; 3]) -> V3 {
    let x = unit(axis).unwrap_or([0.0, 0.0, 1.0]);
    let y = unit(across(x)).unwrap_or([0.0, 1.0, 0.0]);
    let z = cross(x, y);
    [0, 1, 2].map(|i| k[0] * x[i] * x[i] + k[1] * y[i] * y[i] + k[2] * z[i] * z[i])
}

/// Drops connection references to things that no longer exist and connections
/// with nothing left.
pub fn prune(model: &mut Model) {
    let (nodes, elements, properties) = (&model.nodes, &model.elements, &model.properties);
    for c in model.connections.values_mut() {
        c.nodes.retain(|i| nodes.contains_key(i));
        c.slaves.retain(|i| nodes.contains_key(i));
        c.elements.retain(|i| elements.contains_key(i));
        c.masters.retain(|f| elements.contains_key(&f.element));
        c.properties.retain(|i| properties.contains_key(i));
    }
    model.connections.retain(|_, c| {
        if c.kind == ConnectionKind::Glued {
            !c.slaves.is_empty() && !c.masters.is_empty()
        } else {
            !c.elements.is_empty()
        }
    });
}
