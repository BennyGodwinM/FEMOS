//! Changing the elements of a mesh: splitting, combining, refining, linear and
//! quadratic, and shell normals.

use crate::topo::{self, mid_edges};
use crate::vec::*;
use crate::{elements_in, invalid, Alloc, Geo, IdRules, MeshError, Report, Result};
use sf_model::topology::Shape;
use sf_model::*;
use std::collections::{BTreeMap, HashMap, HashSet};

use ElementKind as K;

fn edge_key(a: Id, b: Id) -> (Id, Id) {
    (a.min(b), a.max(b))
}

/// New nodes placed between existing ones, carrying what their parents share.
struct Between<'a> {
    geo: &'a Geo,
    ids: Alloc,
    nodes: Vec<Node>,
    /// Parent nodes of each new node, keyed by its id.
    parents: BTreeMap<Id, Vec<Id>>,
    found: HashMap<Vec<Id>, Id>,
    position: HashMap<Id, V3>,
}

impl<'a> Between<'a> {
    fn new(model: &Model, geo: &'a Geo, rules: &IdRules) -> Between<'a> {
        Between {
            geo,
            ids: Alloc::new(&model.nodes, rules.node, "node"),
            nodes: Vec::new(),
            parents: BTreeMap::new(),
            found: HashMap::new(),
            position: HashMap::new(),
        }
    }

    fn pos(&self, model: &Model, id: Id) -> Result<V3> {
        match self.position.get(&id) {
            Some(&p) => Ok(p),
            None => self.geo.pos(model, id),
        }
    }

    /// The one node shared by everything that asks for these parents. `at` is
    /// its basic position, the parents' average when `None`.
    fn node(&mut self, model: &Model, parents: &[Id], at: Option<V3>) -> Result<Id> {
        let mut key = parents.to_vec();
        key.sort_unstable();
        if let Some(&id) = self.found.get(&key) {
            return Ok(id);
        }
        let p = match at {
            Some(p) => p,
            None => mean(
                &key.iter()
                    .map(|&n| self.pos(model, n))
                    .collect::<Result<Vec<_>>>()?,
            ),
        };
        let of: Vec<&Node> = key.iter().filter_map(|n| model.nodes.get(n)).collect();
        let first = of.first().ok_or(MeshError::Missing(
            "node",
            key.first().copied().unwrap_or(0),
        ))?;
        let cs = if of.iter().all(|n| n.cs == first.cs)
            && model
                .coord_systems
                .get(&first.cs)
                .is_none_or(|c| c.kind == CoordKind::Rectangular)
        {
            first.cs
        } else {
            0
        };
        let out_cs = if of.iter().all(|n| n.out_cs == first.out_cs) {
            first.out_cs
        } else {
            0
        };
        let spc = of.iter().fold(Dofs::ALL.0, |d, n| d & n.permanent_spc.0);
        let id = self.ids.take(&model.nodes)?;
        self.nodes.push(Node {
            id,
            cs,
            xyz: self.geo.local_of(cs, p)?,
            out_cs,
            permanent_spc: Dofs(spc),
        });
        self.position.insert(id, p);
        self.parents.insert(id, key.clone());
        self.found.insert(key, id);
        Ok(id)
    }

    /// Adds the nodes; with `inherit`, constraints, temperatures and group
    /// memberships common to the parents pass to them.
    fn commit(self, model: &mut Model, inherit: bool, report: &mut Report) {
        for n in self.nodes {
            report.created_nodes.push(n.id);
            model.nodes.insert(n.id, n);
        }
        if !inherit || self.parents.is_empty() {
            return;
        }
        for set in model.constraint_sets.values_mut() {
            let mut by_node: HashMap<Id, Vec<Spc>> = HashMap::new();
            for c in &set.spcs {
                by_node.entry(c.node).or_default().push(c.clone());
            }
            if by_node.is_empty() {
                continue;
            }
            for (&new, parents) in &self.parents {
                // A dof is held where every parent holds it, to the average value.
                let mut held: Vec<(u64, f64, u8)> = Vec::new();
                for dof in 1..=6u8 {
                    let values: Option<Vec<f64>> = parents
                        .iter()
                        .map(|p| {
                            by_node
                                .get(p)?
                                .iter()
                                .find(|c| c.dofs.has(dof))
                                .map(|c| c.value)
                        })
                        .collect();
                    let Some(values) = values else { continue };
                    let value = values.iter().sum::<f64>() / values.len().max(1) as f64;
                    match held.iter_mut().find(|h| h.0 == value.to_bits()) {
                        Some(h) => h.2 |= 1 << (dof - 1),
                        None => held.push((value.to_bits(), value, 1 << (dof - 1))),
                    }
                }
                set.spcs
                    .extend(held.into_iter().map(|(_, value, dofs)| Spc {
                        node: new,
                        dofs: Dofs(dofs),
                        value,
                    }));
            }
        }
        for set in model.load_sets.values_mut() {
            let temperatures: HashMap<Id, f64> = set
                .loads
                .iter()
                .filter_map(|l| match l {
                    Load::NodalTemperature { node, temperature } => Some((*node, *temperature)),
                    _ => None,
                })
                .collect();
            if temperatures.is_empty() {
                continue;
            }
            for (&new, parents) in &self.parents {
                let values: Option<Vec<f64>> = parents
                    .iter()
                    .map(|p| temperatures.get(p).copied())
                    .collect();
                if let Some(v) = values {
                    let temperature = v.iter().sum::<f64>() / v.len().max(1) as f64;
                    set.loads.push(Load::NodalTemperature {
                        node: new,
                        temperature,
                    });
                }
            }
        }
        for g in model.groups.values_mut() {
            let add: Vec<Id> = self
                .parents
                .iter()
                .filter(|(_, parents)| parents.iter().all(|p| g.nodes.contains(p)))
                .map(|(&n, _)| n)
                .collect();
            g.nodes.extend(add);
        }
    }
}

/// The midside nodes a conversion made or used.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Promotion {
    /// (end node, end node, midside node) for every edge of the converted elements.
    pub edges: Vec<(Id, Id, Id)>,
    /// Original node -> the new midside nodes on its edges, for carrying
    /// results back.
    pub midsides: BTreeMap<Id, Vec<Id>>,
}

/// Turns linear shells and solids into quadratic ones. Elements that share an
/// edge share its midside node, including with elements already quadratic.
/// Also what CalculiX needs for accurate shell bending.
pub fn to_quadratic(
    model: &mut Model,
    elements: Option<&[Id]>,
    rules: &IdRules,
) -> Result<(Report, Promotion)> {
    let geo = Geo::new(model);
    let ids: Vec<Id> = elements_in(model, elements)?
        .into_iter()
        .filter(|id| {
            model.elements.get(id).is_some_and(|e| {
                topo::quadratic_of(e.kind).is_some() && e.kind.node_count() == Some(e.nodes.len())
            })
        })
        .collect();
    let mut report = Report::default();
    let mut promotion = Promotion::default();
    if ids.is_empty() {
        report.warn("No linear shell or solid elements to convert.");
        return Ok((report, promotion));
    }
    let mut existing: HashMap<(Id, Id), Id> = HashMap::new();
    for e in model.elements.values() {
        if topo::linear_of(e.kind).is_some() && e.kind.node_count() == Some(e.nodes.len()) {
            let nc = e.kind.corner_count();
            for (i, &[a, b]) in mid_edges(e.kind).iter().enumerate() {
                if let (Some(&na), Some(&nb), Some(&m)) =
                    (e.nodes.get(a), e.nodes.get(b), e.nodes.get(nc + i))
                {
                    existing.insert(edge_key(na, nb), m);
                }
            }
        }
    }
    let mut between = Between::new(model, &geo, rules);
    let mut changed = Vec::with_capacity(ids.len());
    let mut done: HashSet<(Id, Id)> = HashSet::new();
    for id in &ids {
        let Some(e) = model.elements.get(id) else {
            continue;
        };
        let mut c = e.clone();
        for &[a, b] in mid_edges(e.kind) {
            let (Some(&na), Some(&nb)) = (e.nodes.get(a), e.nodes.get(b)) else {
                continue;
            };
            let key = edge_key(na, nb);
            let m = match existing.get(&key) {
                Some(&m) => m,
                None => between.node(model, &[na, nb], None)?,
            };
            c.nodes.push(m);
            if done.insert(key) {
                promotion.edges.push((key.0, key.1, m));
                if between.parents.contains_key(&m) {
                    promotion.midsides.entry(key.0).or_default().push(m);
                    promotion.midsides.entry(key.1).or_default().push(m);
                }
            }
        }
        if let Some(q) = topo::quadratic_of(e.kind) {
            c.kind = q;
        }
        changed.push(c);
    }
    between.commit(model, true, &mut report);
    for e in changed {
        report.changed_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    let converted: HashSet<Id> = report.changed_elements.iter().copied().collect();
    let hanging = model
        .elements
        .values()
        .filter(|e| !converted.contains(&e.id) && topo::quadratic_of(e.kind).is_some())
        .filter(|e| {
            e.kind.edges().iter().any(|&[a, b]| {
                matches!((e.nodes.get(a), e.nodes.get(b)), (Some(&a), Some(&b)) if done.contains(&edge_key(a, b)))
            })
        })
        .count();
    if hanging > 0 {
        report.warn(format!("{hanging} linear element(s) touch converted ones; their shared edges are not compatible."));
    }
    Ok((report, promotion))
}

/// Turns quadratic shells and solids into linear ones. Midside nodes nothing
/// else uses are deleted; forces on them are shared between the edge ends.
pub fn to_linear(model: &mut Model, elements: Option<&[Id]>) -> Result<Report> {
    let mut report = Report::default();
    let ids = elements_in(model, elements)?;
    let mut ends: BTreeMap<Id, (Id, Id)> = BTreeMap::new();
    for id in ids {
        let Some(e) = model.elements.get_mut(&id) else {
            continue;
        };
        let Some(linear) = topo::linear_of(e.kind) else {
            continue;
        };
        if e.kind.node_count() != Some(e.nodes.len()) {
            continue;
        }
        let nc = e.kind.corner_count();
        for (i, &[a, b]) in mid_edges(e.kind).iter().enumerate() {
            if let (Some(&na), Some(&nb), Some(&m)) =
                (e.nodes.get(a), e.nodes.get(b), e.nodes.get(nc + i))
            {
                ends.insert(m, (na, nb));
            }
        }
        e.nodes.truncate(nc);
        e.kind = linear;
        report.changed_elements.push(id);
    }
    if report.changed_elements.is_empty() {
        report.warn("No quadratic elements to convert.");
        return Ok(report);
    }
    let still: HashSet<Id> = model
        .elements
        .values()
        .flat_map(|e| {
            let orient = match &e.extra {
                ElementExtra::Line {
                    orient: Orient::Node(n),
                    ..
                } => Some(*n),
                _ => None,
            };
            e.nodes.iter().copied().chain(orient)
        })
        .collect();
    ends.retain(|m, _| !still.contains(m) && model.nodes.contains_key(m));
    let mut lost = 0usize;
    for set in model.load_sets.values_mut() {
        let mut add = Vec::new();
        set.loads.retain(|l| match l {
            Load::Force { node, cs, vector } | Load::Moment { node, cs, vector } => {
                let Some(&(a, b)) = ends.get(node) else {
                    return true;
                };
                for end in [a, b] {
                    let half = scale(*vector, 0.5);
                    add.push(if matches!(l, Load::Force { .. }) {
                        Load::Force {
                            node: end,
                            cs: *cs,
                            vector: half,
                        }
                    } else {
                        Load::Moment {
                            node: end,
                            cs: *cs,
                            vector: half,
                        }
                    });
                }
                false
            }
            Load::NodalTemperature { node, .. } => !ends.contains_key(node),
            Load::EnforcedDisplacement { node, .. } | Load::RotationalVelocity { node, .. } => {
                let gone = ends.contains_key(node);
                lost += usize::from(gone);
                !gone
            }
            _ => true,
        });
        if !add.is_empty() {
            report.warn(format!(
                "Load set {}: forces on removed midside nodes were shared between the edge ends.",
                set.id
            ));
            set.loads.extend(add);
        }
    }
    for set in model.constraint_sets.values_mut() {
        set.spcs.retain(|c| !ends.contains_key(&c.node));
        let before = set.equations.len();
        set.equations
            .retain(|q| !q.terms.iter().any(|t| ends.contains_key(&t.0)));
        lost += before - set.equations.len();
    }
    if lost > 0 {
        report.warn(format!(
            "{lost} equation(s) or enforced motion(s) on removed midside nodes were dropped."
        ));
    }
    for g in model.groups.values_mut() {
        g.nodes.retain(|n| !ends.contains_key(n));
    }
    for &m in ends.keys() {
        model.nodes.remove(&m);
        report.deleted_nodes.push(m);
    }
    Ok(report)
}

// --------------------------------------------------------- split and combine

/// Which diagonal a quadrilateral is split along.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Diagonal {
    #[default]
    Shortest,
    /// Corner 1 to corner 3.
    First,
    /// Corner 2 to corner 4.
    Second,
}

/// Gives `e` new corner nodes (rows of the old corners), keeping its material
/// direction in space.
fn child(
    e: &Element,
    id: Id,
    nodes: Vec<Id>,
    kind: ElementKind,
    old: &[V3],
    new: &[V3],
    thickness: Option<[f64; 4]>,
) -> Element {
    let mut c = Element {
        id,
        kind,
        pid: e.pid,
        nodes,
        extra: e.extra.clone(),
    };
    if let ElementExtra::Shell {
        corner_thickness, ..
    } = &mut c.extra
    {
        *corner_thickness = thickness;
    }
    if let Some(t) = topo::theta_of(e) {
        if let Some(t) = topo::material_direction(old, t).and_then(|d| topo::theta_for(new, d)) {
            topo::set_theta(&mut c, t);
        }
    }
    c
}

/// Copies pressures and group memberships of `parent` to the `children`.
fn inherit_element(model: &mut Model, children: &BTreeMap<Id, Vec<Id>>) {
    for set in model.load_sets.values_mut() {
        let mut add = Vec::new();
        for l in &set.loads {
            if let Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } = l
            {
                for &c in children.get(element).into_iter().flatten() {
                    add.push(Load::Pressure {
                        element: c,
                        pressure: *pressure,
                        face: *face,
                        direction: *direction,
                    });
                }
            }
        }
        set.loads.extend(add);
    }
    for g in model.groups.values_mut() {
        let add: Vec<Id> = children
            .iter()
            .filter(|(p, _)| g.elements.contains(p))
            .flat_map(|(_, c)| c.iter().copied())
            .collect();
        g.elements.extend(add);
    }
}

/// Splits quadrilaterals into two triangles each. The first keeps the id.
pub fn split_quads(
    model: &mut Model,
    elements: Option<&[Id]>,
    diagonal: Diagonal,
    rules: &IdRules,
) -> Result<Report> {
    let geo = Geo::new(model);
    let ids = elements_in(model, elements)?;
    let mut between = Between::new(model, &geo, rules);
    let mut element_ids = Alloc::new(&model.elements, rules.element, "element");
    let mut out = Vec::new();
    let mut report = Report::default();
    let mut children: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for id in ids {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        if !matches!(e.kind, K::Quad4 | K::Quad8) || e.kind.node_count() != Some(e.nodes.len()) {
            continue;
        }
        let corners = e.nodes.get(..4).unwrap_or(&[]);
        let p = geo.points(model, corners)?;
        let first = match diagonal {
            Diagonal::First => true,
            Diagonal::Second => false,
            Diagonal::Shortest => dist(p[0], p[2]) <= dist(p[1], p[3]) * (1.0 + 1e-9),
        };
        let halves: [[usize; 3]; 2] = if first {
            [[0, 1, 2], [0, 2, 3]]
        } else {
            [[0, 1, 3], [1, 2, 3]]
        };
        // A quadratic quadrilateral needs a node in the middle of the diagonal.
        let centre = if e.kind == K::Quad8 {
            let points = geo.points(model, &e.nodes)?;
            let mids = points
                .get(4..)
                .unwrap_or(&[])
                .iter()
                .fold([0.0; 3], |s, &v| add(s, v));
            let ends = p.iter().fold([0.0; 3], |s, &v| add(s, v));
            let at = sub(scale(mids, 0.5), scale(ends, 0.25));
            let diag = halves
                .first()
                .map(|h| if first { [h[0], h[2]] } else { [h[1], h[2]] })
                .unwrap_or([0, 2]);
            Some(between.node(model, &[corners[diag[0]], corners[diag[1]]], Some(at))?)
        } else {
            None
        };
        for (k, half) in halves.iter().enumerate() {
            let mut nodes: Vec<Id> = half.iter().map(|&i| corners[i]).collect();
            let new: Vec<V3> = half.iter().map(|&i| p[i]).collect();
            let thickness = match &e.extra {
                ElementExtra::Shell {
                    corner_thickness: Some(t),
                    ..
                } => Some([t[half[0]], t[half[1]], t[half[2]], 0.0]),
                _ => None,
            };
            let kind = if let Some(centre) = centre {
                for (a, b) in [(half[0], half[1]), (half[1], half[2]), (half[2], half[0])] {
                    let side = mid_edges(K::Quad4)
                        .iter()
                        .position(|&[x, y]| (x, y) == (a, b) || (y, x) == (a, b));
                    let mid_node = match side {
                        Some(s) => e.nodes.get(4 + s).copied().unwrap_or(centre),
                        None => centre,
                    };
                    nodes.push(mid_node);
                }
                K::Tria6
            } else {
                K::Tria3
            };
            let new_id = if k == 0 {
                id
            } else {
                element_ids.take(&model.elements)?
            };
            if k > 0 {
                children.entry(id).or_default().push(new_id);
            }
            out.push(child(e, new_id, nodes, kind, &p, &new, thickness));
        }
        report.changed_elements.push(id);
    }
    if out.is_empty() {
        report.warn("No quadrilaterals to split.");
        return Ok(report);
    }
    between.commit(model, false, &mut report);
    for e in out {
        if !model.elements.contains_key(&e.id) {
            report.created_elements.push(e.id);
        }
        model.elements.insert(e.id, e);
    }
    inherit_element(model, &children);
    Ok(report)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CombineOptions {
    /// Largest angle between the two triangles' normals, degrees.
    pub max_fold: f64,
    /// Largest deviation of a corner of the new quadrilateral from 90 degrees.
    pub max_angle_error: f64,
}

impl Default for CombineOptions {
    fn default() -> Self {
        CombineOptions {
            max_fold: 10.0,
            max_angle_error: 60.0,
        }
    }
}

/// Joins pairs of linear triangles into quadrilaterals, best shapes first.
pub fn combine_tris(
    model: &mut Model,
    elements: Option<&[Id]>,
    opts: &CombineOptions,
) -> Result<Report> {
    if !(opts.max_fold >= 0.0 && opts.max_angle_error >= 0.0) {
        return invalid("the angle limits must be zero or more");
    }
    let geo = Geo::new(model);
    let ids: Vec<Id> = elements_in(model, elements)?
        .into_iter()
        .filter(|id| {
            model
                .elements
                .get(id)
                .is_some_and(|e| e.kind == K::Tria3 && e.nodes.len() == 3)
        })
        .collect();
    let mut edges: BTreeMap<(Id, Id), Vec<Id>> = BTreeMap::new();
    for &id in &ids {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        for i in 0..3 {
            edges
                .entry(edge_key(e.nodes[i], e.nodes[(i + 1) % 3]))
                .or_default()
                .push(id);
        }
    }
    // Pressures of an element, comparable between elements.
    let mut pressures: HashMap<Id, Vec<String>> = HashMap::new();
    for (&sid, set) in &model.load_sets {
        for l in &set.loads {
            if let Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } = l
            {
                pressures
                    .entry(*element)
                    .or_default()
                    .push(format!("{sid} {pressure} {face:?} {direction:?}"));
            }
        }
    }
    for v in pressures.values_mut() {
        v.sort();
    }

    // (error, keep, drop, quadrilateral)
    let mut candidates: Vec<(f64, Id, Id, [Id; 4])> = Vec::new();
    for (&(a, b), owners) in &edges {
        let [x, y] = owners[..] else { continue };
        let (Some(ex), Some(ey)) = (model.elements.get(&x), model.elements.get(&y)) else {
            continue;
        };
        let angle_cs = |e: &Element| match &e.extra {
            ElementExtra::Shell {
                material_angle: MaterialAngle::Cs(c),
                z_offset,
                ..
            } => (Some(*c), *z_offset),
            ElementExtra::Shell { z_offset, .. } => (None, *z_offset),
            _ => (None, 0.0),
        };
        if ex.pid != ey.pid
            || angle_cs(ex) != angle_cs(ey)
            || pressures.get(&x) != pressures.get(&y)
        {
            continue;
        }
        // Order: triangle x with the other triangle's far node inserted on the shared edge.
        let Some(i) = (0..3).find(|&i| edge_key(ex.nodes[i], ex.nodes[(i + 1) % 3]) == (a, b))
        else {
            continue;
        };
        let (p, q, r) = (ex.nodes[i], ex.nodes[(i + 1) % 3], ex.nodes[(i + 2) % 3]);
        let Some(&s) = ey.nodes.iter().find(|&&n| n != a && n != b) else {
            continue;
        };
        if s == r {
            continue;
        }
        // The neighbour must run the shared edge the other way.
        if !(0..3).any(|j| (ey.nodes[j], ey.nodes[(j + 1) % 3]) == (q, p)) {
            continue;
        }
        // Keep triangle x's edge 1-2 as the quadrilateral's edge 1-2 where possible.
        let ring = [p, s, q, r];
        let start = if i == 0 {
            3
        } else {
            ring.iter().position(|&n| n == ex.nodes[0]).unwrap_or(0)
        };
        let quad = [
            ring[start % 4],
            ring[(start + 1) % 4],
            ring[(start + 2) % 4],
            ring[(start + 3) % 4],
        ];
        let points = geo.points(model, &quad)?;
        let fold = angle(
            area_vector(&geo.points(model, &ex.nodes)?),
            area_vector(&geo.points(model, &ey.nodes)?),
        );
        if fold > opts.max_fold + 1e-9 {
            continue;
        }
        let Some(quality) = crate::quality::element_quality(K::Quad4, &points) else {
            continue;
        };
        let (Some(lo), Some(hi), Some(j)) =
            (quality.min_angle, quality.max_angle, quality.jacobian)
        else {
            continue;
        };
        let error = (90.0 - lo).max(hi - 90.0);
        if error > opts.max_angle_error + 1e-9 || j <= 0.0 {
            continue;
        }
        candidates.push((error, x, y, quad));
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut used = HashSet::new();
    let mut joined = Vec::new();
    let mut gone: HashMap<Id, Id> = HashMap::new();
    for (_, x, y, quad) in candidates {
        if used.contains(&x) || used.contains(&y) {
            continue;
        }
        used.insert(x);
        used.insert(y);
        let Some(ex) = model.elements.get(&x) else {
            continue;
        };
        let old = geo.points(model, &ex.nodes)?;
        let new = geo.points(model, &quad)?;
        let ey = model.elements.get(&y);
        let thickness = match (&ex.extra, ey.map(|e| &e.extra)) {
            (
                ElementExtra::Shell {
                    corner_thickness: Some(tx),
                    ..
                },
                Some(ElementExtra::Shell {
                    corner_thickness: Some(ty),
                    ..
                }),
            ) => {
                let of = |n: Id| {
                    let ix = ex.nodes.iter().position(|&m| m == n).map(|i| tx[i]);
                    ix.or_else(|| {
                        ey.and_then(|e| e.nodes.iter().position(|&m| m == n))
                            .map(|i| ty[i])
                    })
                    .unwrap_or(0.0)
                };
                Some(quad.map(of))
            }
            _ => None,
        };
        joined.push(child(ex, x, quad.to_vec(), K::Quad4, &old, &new, thickness));
        gone.insert(y, x);
    }
    let mut report = Report::default();
    if joined.is_empty() {
        report.warn("No pair of triangles satisfies the limits.");
        return Ok(report);
    }
    for g in model.groups.values_mut() {
        let add: Vec<Id> = gone
            .iter()
            .filter(|(y, _)| g.elements.contains(y))
            .map(|(_, &x)| x)
            .collect();
        g.elements.extend(add);
        g.elements.retain(|e| !gone.contains_key(e));
    }
    for set in model.load_sets.values_mut() {
        set.loads
            .retain(|l| !matches!(l, Load::Pressure { element, .. } if gone.contains_key(element)));
    }
    for e in joined {
        report.changed_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    for &y in gone.keys() {
        model.elements.remove(&y);
        report.deleted_elements.push(y);
    }
    report.deleted_elements.sort_unstable();
    Ok(report)
}

// ------------------------------------------------------------------ refining

/// Splits every chosen element in two along each direction. Elements that
/// share an edge or face share the new nodes.
pub fn refine(model: &mut Model, elements: Option<&[Id]>, rules: &IdRules) -> Result<Report> {
    let geo = Geo::new(model);
    let ids = elements_in(model, elements)?;
    let mut between = Between::new(model, &geo, rules);
    let mut element_ids = Alloc::new(&model.elements, rules.element, "element");
    let mut out: Vec<Element> = Vec::new();
    let mut children: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    let mut split_edges: HashSet<(Id, Id)> = HashSet::new();
    let mut report = Report::default();
    let mut skipped = 0usize;
    let mut solid_pressure = false;
    for id in &ids {
        let id = *id;
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        if !matches!(
            e.kind,
            K::Rod | K::Bar | K::Beam | K::Tria3 | K::Quad4 | K::Tetra4 | K::Penta6 | K::Hexa8
        ) || e.kind.node_count() != Some(e.nodes.len())
        {
            skipped += 1;
            continue;
        }
        let c = e.nodes.clone();
        let mut middle = |between: &mut Between<'_>, a: usize, b: usize| -> Result<Id> {
            split_edges.insert(edge_key(c[a], c[b]));
            between.node(model, &[c[a], c[b]], None)
        };
        let mut pieces: Vec<Vec<Id>> = Vec::new();
        match e.kind {
            K::Rod | K::Bar | K::Beam => {
                let m = middle(&mut between, 0, 1)?;
                pieces.extend([vec![c[0], m], vec![m, c[1]]]);
            }
            K::Tria3 => {
                let [a, b, d] = [
                    middle(&mut between, 0, 1)?,
                    middle(&mut between, 1, 2)?,
                    middle(&mut between, 2, 0)?,
                ];
                pieces.extend([
                    vec![c[0], a, d],
                    vec![a, c[1], b],
                    vec![d, b, c[2]],
                    vec![b, d, a],
                ]);
            }
            K::Quad4 => {
                let mut m = [0; 4];
                for (i, slot) in m.iter_mut().enumerate() {
                    *slot = middle(&mut between, i, (i + 1) % 4)?;
                }
                let o = between.node(model, &c, None)?;
                pieces.extend([
                    vec![c[0], m[0], o, m[3]],
                    vec![m[0], c[1], m[1], o],
                    vec![o, m[1], c[2], m[2]],
                    vec![m[3], o, m[2], c[3]],
                ]);
            }
            K::Hexa8 => {
                // A 3 x 3 x 3 lattice; each point is the mean of the corners it
                // lies between, so shared faces and edges share nodes.
                let corner = |i: usize, j: usize, k: usize| -> usize {
                    let q = match (i, j) {
                        (0, 0) => 0,
                        (_, 0) => 1,
                        (0, _) => 3,
                        _ => 2,
                    };
                    q + if k > 0 { 4 } else { 0 }
                };
                let mut lattice = [0; 27];
                for k in 0..3 {
                    for j in 0..3 {
                        for i in 0..3 {
                            let span = |x: usize| if x == 1 { vec![0, 2] } else { vec![x] };
                            let mut parents = Vec::new();
                            for kk in span(k) {
                                for jj in span(j) {
                                    for ii in span(i) {
                                        parents.push(c[corner(ii, jj, kk)]);
                                    }
                                }
                            }
                            lattice[(k * 3 + j) * 3 + i] = match parents[..] {
                                [one] => one,
                                [a, b] => {
                                    split_edges.insert(edge_key(a, b));
                                    between.node(model, &[a, b], None)?
                                }
                                _ => between.node(model, &parents, None)?,
                            };
                        }
                    }
                }
                let at = |i: usize, j: usize, k: usize| lattice[(k * 3 + j) * 3 + i];
                for k in 0..2 {
                    for j in 0..2 {
                        for i in 0..2 {
                            let face = |k| {
                                [
                                    at(i, j, k),
                                    at(i + 1, j, k),
                                    at(i + 1, j + 1, k),
                                    at(i, j + 1, k),
                                ]
                            };
                            pieces.push(face(k).into_iter().chain(face(k + 1)).collect());
                        }
                    }
                }
            }
            K::Penta6 => {
                let mut layers = [[0; 6]; 3];
                let tri = [[0, 1], [1, 2], [2, 0]];
                layers[0][..3].copy_from_slice(&c[..3]);
                layers[2][..3].copy_from_slice(&c[3..6]);
                for (level, base) in [(0, 0), (2, 3)] {
                    for (i, [a, b]) in tri.iter().enumerate() {
                        layers[level][3 + i] = middle(&mut between, base + a, base + b)?;
                    }
                }
                for (i, slot) in layers[1].iter_mut().take(3).enumerate() {
                    *slot = middle(&mut between, i, i + 3)?;
                }
                for (i, [a, b]) in tri.iter().enumerate() {
                    layers[1][3 + i] =
                        between.node(model, &[c[*a], c[*b], c[a + 3], c[b + 3]], None)?;
                }
                for level in 0..2 {
                    for t in [[0, 3, 5], [3, 1, 4], [5, 4, 2], [4, 5, 3]] {
                        let lo = t.iter().map(|&i| layers[level][i]);
                        let hi = t.iter().map(|&i| layers[level + 1][i]);
                        pieces.push(lo.chain(hi).collect());
                    }
                }
            }
            K::Tetra4 => {
                let mut m = [0; 6];
                for (i, &[a, b]) in mid_edges(K::Tetra4).iter().enumerate() {
                    m[i] = middle(&mut between, a, b)?;
                }
                // m: 01, 12, 20, 03, 13, 23.
                pieces.extend([
                    vec![c[0], m[0], m[2], m[3]],
                    vec![m[0], c[1], m[1], m[4]],
                    vec![m[2], m[1], c[2], m[5]],
                    vec![m[3], m[4], m[5], c[3]],
                ]);
                // The octahedron left, cut along its shortest diagonal.
                let p: Vec<V3> = m
                    .iter()
                    .map(|&n| between.pos(model, n))
                    .collect::<Result<_>>()?;
                let diagonals = [
                    (0, 5, [1, 2, 3, 4]),
                    (1, 3, [0, 4, 5, 2]),
                    (2, 4, [0, 1, 5, 3]),
                ];
                let best = diagonals
                    .iter()
                    .min_by(|a, b| dist(p[a.0], p[a.1]).total_cmp(&dist(p[b.0], p[b.1])))
                    .copied()
                    .unwrap_or(diagonals[0]);
                for i in 0..4 {
                    let tet = [m[best.0], m[best.1], m[best.2[i]], m[best.2[(i + 1) % 4]]];
                    let q: Vec<V3> = tet
                        .iter()
                        .map(|&n| between.pos(model, n))
                        .collect::<Result<_>>()?;
                    let volume = dot(cross(sub(q[1], q[0]), sub(q[2], q[0])), sub(q[3], q[0]));
                    pieces.push(if volume >= 0.0 {
                        tet.to_vec()
                    } else {
                        vec![tet[0], tet[1], tet[3], tet[2]]
                    });
                }
            }
            _ => {}
        }
        if e.kind.shape() == Shape::Solid {
            solid_pressure = true;
        }
        let old_points: Vec<V3> = c
            .iter()
            .map(|&n| between.pos(model, n))
            .collect::<Result<_>>()?;
        for (k, nodes) in pieces.into_iter().enumerate() {
            let new_id = if k == 0 {
                id
            } else {
                element_ids.take(&model.elements)?
            };
            if k > 0 {
                children.entry(id).or_default().push(new_id);
            }
            let new: Vec<V3> = nodes
                .iter()
                .map(|&n| between.pos(model, n))
                .collect::<Result<_>>()?;
            let mut piece = child(e, new_id, nodes, e.kind, &old_points, &new, None);
            // Offsets and pins belong to the outer ends only.
            if let ElementExtra::Line {
                offset_a,
                offset_b,
                pins_a,
                pins_b,
                ..
            } = &mut piece.extra
            {
                if k == 0 {
                    (*offset_b, *pins_b) = ([0.0; 3], Dofs::NONE);
                } else {
                    (*offset_a, *pins_a) = ([0.0; 3], Dofs::NONE);
                }
            }
            out.push(piece);
        }
        report.changed_elements.push(id);
    }
    if skipped > 0 {
        report.warn(format!("{skipped} element(s) of kinds that cannot be refined were left (convert quadratic elements to linear first)."));
    }
    if out.is_empty() {
        return Ok(report);
    }
    // Pressures on solid faces name corner nodes that the children no longer share.
    if solid_pressure {
        let solids: HashSet<Id> = report
            .changed_elements
            .iter()
            .copied()
            .filter(|id| {
                model
                    .elements
                    .get(id)
                    .is_some_and(|e| e.kind.shape() == Shape::Solid)
            })
            .collect();
        for set in model.load_sets.values_mut() {
            let before = set.loads.len();
            set.loads.retain(
                |l| !matches!(l, Load::Pressure { element, .. } if solids.contains(element)),
            );
            if set.loads.len() < before {
                report.warn(format!(
                    "Load set {}: pressures on refined solids were removed; apply them again.",
                    set.id
                ));
            }
        }
    }
    let refined: HashSet<Id> = report.changed_elements.iter().copied().collect();
    let hanging = model
        .elements
        .values()
        .filter(|e| !refined.contains(&e.id))
        .filter(|e| {
            e.kind.edges().iter().any(|&[a, b]| {
                matches!((e.nodes.get(a), e.nodes.get(b)), (Some(&a), Some(&b)) if split_edges.contains(&edge_key(a, b)))
            })
        })
        .count();
    if hanging > 0 {
        report.warn(format!(
            "{hanging} element(s) next to the refined region now have hanging nodes."
        ));
    }
    between.commit(model, true, &mut report);
    for e in out {
        if !model.elements.contains_key(&e.id) {
            report.created_elements.push(e.id);
        }
        model.elements.insert(e.id, e);
    }
    inherit_element(model, &children);
    Ok(report)
}

// ------------------------------------------------------------------- normals

/// Turns the chosen shells over. Their shape, offset and fibre direction stay;
/// pressures are negated so that they still push the same way.
pub fn reverse_normals(model: &mut Model, elements: Option<&[Id]>) -> Result<Report> {
    let geo = Geo::new(model);
    let mut report = Report::default();
    let mut out = Vec::new();
    let mut laminate = false;
    for id in elements_in(model, elements)? {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        if e.kind.shape() != Shape::Surface || e.kind.node_count() != Some(e.nodes.len()) {
            continue;
        }
        let mut c = e.clone();
        topo::reorder(&mut c, topo::mirrored_corners(e.kind));
        let nc = e.kind.corner_count();
        let old = geo.points(model, &e.nodes[..nc])?;
        let new = geo.points(model, &c.nodes[..nc])?;
        if let Some(t) = topo::theta_of(e) {
            if let Some(t) =
                topo::material_direction(&old, t).and_then(|d| topo::theta_for(&new, d))
            {
                topo::set_theta(&mut c, t);
            }
        }
        if let ElementExtra::Shell { z_offset, .. } = &mut c.extra {
            if *z_offset != 0.0 {
                *z_offset = -*z_offset;
            }
        }
        laminate |= model
            .properties
            .get(&e.pid)
            .is_some_and(|p| matches!(p.data, PropertyData::Laminate { .. }));
        out.push(c);
    }
    let turned: HashSet<Id> = out.iter().map(|e| e.id).collect();
    for set in model.load_sets.values_mut() {
        for l in &mut set.loads {
            if let Load::Pressure {
                element,
                pressure,
                direction: None,
                ..
            } = l
            {
                if turned.contains(element) {
                    *pressure = -*pressure;
                }
            }
        }
    }
    for e in out {
        report.changed_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    if laminate {
        report.warn("Laminate elements were turned over: their ply stacking now runs the other way through the thickness.");
    }
    if report.changed_elements.is_empty() {
        report.warn("No shell elements to turn over.");
    }
    Ok(report)
}

/// The shells to turn so that each connected patch faces one way. A patch
/// follows the `seed` element if it is in it, its lowest element otherwise.
/// Edges shared by more than two shells are not crossed. Also reports
/// whether a patch cannot be made consistent (a one-sided surface).
pub fn misaligned(model: &Model, seed: Option<Id>) -> (Vec<Id>, bool) {
    let mut edges: HashMap<(Id, Id), Vec<(Id, bool)>> = HashMap::new();
    for (&id, e) in &model.elements {
        if e.kind.shape() != Shape::Surface {
            continue;
        }
        for &[a, b] in e.kind.edges() {
            let (Some(&na), Some(&nb)) = (e.nodes.get(a), e.nodes.get(b)) else {
                continue;
            };
            edges
                .entry(edge_key(na, nb))
                .or_default()
                .push((id, na < nb));
        }
    }
    // Neighbour and whether it must be turned relative to this one.
    let mut next: HashMap<Id, Vec<(Id, bool)>> = HashMap::new();
    for owners in edges.values() {
        if let [(x, dx), (y, dy)] = owners[..] {
            next.entry(x).or_default().push((y, dx == dy));
            next.entry(y).or_default().push((x, dx == dy));
        }
    }
    for v in next.values_mut() {
        v.sort_unstable();
    }
    let mut turned: BTreeMap<Id, bool> = BTreeMap::new();
    let mut one_sided = false;
    let shells = model
        .elements
        .iter()
        .filter(|(_, e)| e.kind.shape() == Shape::Surface)
        .map(|(&id, _)| id);
    let seeds = seed.filter(|s| {
        model
            .elements
            .get(s)
            .is_some_and(|e| e.kind.shape() == Shape::Surface)
    });
    for start in seeds.into_iter().chain(shells) {
        if turned.contains_key(&start) {
            continue;
        }
        turned.insert(start, false);
        let mut stack = vec![start];
        while let Some(at) = stack.pop() {
            let here = turned.get(&at).copied().unwrap_or(false);
            for &(other, differ) in next.get(&at).into_iter().flatten() {
                let want = here ^ differ;
                match turned.get(&other) {
                    Some(&t) => one_sided |= t != want,
                    None => {
                        turned.insert(other, want);
                        stack.push(other);
                    }
                }
            }
        }
    }
    (
        turned
            .into_iter()
            .filter(|(_, t)| *t)
            .map(|(id, _)| id)
            .collect(),
        one_sided,
    )
}

/// Makes every connected shell patch face the same way.
pub fn align_normals(model: &mut Model, seed: Option<Id>) -> Result<Report> {
    let (ids, one_sided) = misaligned(model, seed);
    let mut report = if ids.is_empty() {
        Report::default()
    } else {
        reverse_normals(model, Some(&ids))?
    };
    if one_sided {
        report.warn("Part of the surface is one-sided or branches; its normals cannot all agree.");
    }
    Ok(report)
}
