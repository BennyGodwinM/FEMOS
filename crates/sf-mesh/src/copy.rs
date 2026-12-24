//! Copy, move, rotate, reflect and scale.

use crate::topo;
use crate::transform::{Mapper, Transform};
use crate::vec::*;
use crate::{elements_in, invalid, Alloc, Geo, IdRules, MeshError, Report, Result};
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The nodes and elements to act on. Elements bring their nodes with them.
#[derive(Clone, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct CopyOptions {
    pub repetitions: u32,
    pub loads: bool,
    pub constraints: bool,
    /// Give the copies their own properties instead of sharing.
    pub duplicate_properties: bool,
    /// Put each copy in the groups its original is in.
    pub add_to_groups: bool,
    pub rules: IdRules,
    pub max_new: u64,
}

impl Default for CopyOptions {
    fn default() -> Self {
        CopyOptions {
            repetitions: 1,
            loads: true,
            constraints: true,
            duplicate_properties: false,
            add_to_groups: false,
            rules: IdRules::default(),
            max_new: 5_000_000,
        }
    }
}

fn orient_node(e: &Element) -> Option<Id> {
    match &e.extra {
        ElementExtra::Line {
            orient: Orient::Node(n),
            ..
        } => Some(*n),
        _ => None,
    }
}

fn element_nodes(e: &Element) -> impl Iterator<Item = Id> + '_ {
    e.nodes.iter().copied().chain(orient_node(e))
}

/// The selected elements and every node they or the selection names.
fn closure(model: &Model, sel: &Selection) -> Result<(Vec<Id>, BTreeSet<Id>)> {
    let elements = elements_in(model, Some(&sel.elements))?;
    let mut nodes: BTreeSet<Id> = sel.nodes.iter().copied().collect();
    for id in &elements {
        if let Some(e) = model.elements.get(id) {
            nodes.extend(element_nodes(e));
        }
    }
    if let Some(&bad) = nodes.iter().find(|n| !model.nodes.contains_key(n)) {
        return Err(MeshError::Missing("node", bad));
    }
    if nodes.is_empty() {
        return invalid("nothing is selected");
    }
    Ok((elements, nodes))
}

/// Where a node was and where it goes.
struct Moved {
    old: V3,
    new: V3,
    old_out: Id,
    new_id: Id,
}

struct Ctx<'a> {
    geo: &'a Geo,
    map: &'a Mapper<'a>,
    k: u32,
}

impl Ctx<'_> {
    /// Components in system `cs` at the old node, carried to the new one.
    /// `offset` also scales the length; `pseudo` is for moments and rotations,
    /// which change sense in a mirror.
    fn carry(&self, m: &Moved, cs: Id, v: V3, offset: bool, pseudo: bool) -> Result<V3> {
        let basic = self
            .geo
            .frames
            .vector_to_basic(cs, m.old, v)
            .ok_or(MeshError::Missing("coordinate system", cs))?;
        let mut out = if offset {
            self.map.offset(m.old, basic, self.k)?
        } else {
            self.map.direction(m.old, basic, self.k)?
        };
        if pseudo && self.map.mirrors(self.k) {
            out = scale(out, -1.0);
        }
        self.geo
            .frames
            .vector_from_basic(cs, m.new, out)
            .ok_or(MeshError::Missing("coordinate system", cs))
    }

    fn load(&self, m: &Moved, load: &Load) -> Result<Load> {
        let mut l = load.clone();
        match &mut l {
            Load::Force { node, cs, vector } => {
                *vector = self.carry(m, *cs, *vector, false, false)?;
                *node = m.new_id;
            }
            Load::Moment { node, cs, vector } => {
                *vector = self.carry(m, *cs, *vector, false, true)?;
                *node = m.new_id;
            }
            Load::RotationalVelocity { node, cs, axis, .. } => {
                *axis = self.carry(m, *cs, *axis, false, true)?;
                *node = m.new_id;
            }
            Load::NodalTemperature { node, .. } | Load::EnforcedDisplacement { node, .. } => {
                *node = m.new_id
            }
            Load::HeatSource { node, .. } => *node = m.new_id,
            Load::Pressure { .. }
            | Load::HeatFlux { .. }
            | Load::Convection { .. }
            | Load::Radiation { .. }
            | Load::HeatGeneration { .. }
            | Load::Gravity { .. }
            | Load::DefaultTemperature { .. } => {}
        }
        Ok(l)
    }

    /// Carries the vectors an element owns. `ends` are its end nodes.
    fn element(
        &self,
        e: &mut Element,
        moved: &HashMap<Id, Moved>,
        old_nodes: &[Id],
        report: &mut Report,
    ) -> Result<()> {
        let end = |i: usize| old_nodes.get(i).and_then(|n| moved.get(n));
        match &mut e.extra {
            ElementExtra::Line {
                orient,
                offset_a,
                offset_b,
                ..
            } => {
                if let Some(a) = end(0) {
                    if let Orient::Vector(v) = orient {
                        *v = self.carry(a, a.old_out, *v, false, false)?;
                    }
                    *offset_a = self.carry(a, a.old_out, *offset_a, true, false)?;
                }
                if let Some(b) = end(1).or(end(0)) {
                    *offset_b = self.carry(b, b.old_out, *offset_b, true, false)?;
                }
            }
            ElementExtra::Mass {
                cs,
                offset,
                inertia,
                ..
            } => {
                if let Some(a) = end(0) {
                    let cs = *cs;
                    *offset = self.carry(a, cs, *offset, true, false)?;
                    // I' = R I R^T, taken column by column.
                    let [i11, i21, i22, i31, i32, i33] = *inertia;
                    let t = [[i11, -i21, -i31], [-i21, i22, -i32], [-i31, -i32, i33]];
                    let unit_vectors = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
                    let mut r = [[0.0; 3]; 3];
                    for (column, u) in r.iter_mut().zip(unit_vectors) {
                        *column = self.carry(a, cs, u, false, false)?;
                    }
                    let at = |i: usize, j: usize| -> f64 {
                        let mut s = 0.0;
                        for (p, rp) in r.iter().enumerate() {
                            for (q, rq) in r.iter().enumerate() {
                                s += rp[i] * t[p][q] * rq[j];
                            }
                        }
                        s
                    };
                    *inertia = [
                        at(0, 0),
                        -at(1, 0),
                        at(1, 1),
                        -at(2, 0),
                        -at(2, 1),
                        at(2, 2),
                    ];
                }
            }
            ElementExtra::Shell {
                material_angle: MaterialAngle::Cs(cs),
                ..
            } if !self.map.keeps_directions() => {
                report.warn(format!(
                    "Shells whose material direction comes from coordinate system {cs} keep that system; check their fibre direction."
                ));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Turns an element the right way out after a mirroring.
fn unmirror(e: &mut Element) {
    let perm = topo::mirrored_corners(e.kind);
    if !perm.is_empty() {
        topo::reorder(e, perm);
    }
}

/// Theta-angled shells keep their fibre direction in space when their corner
/// order changes: `before` are the old corner positions, mirrored.
fn keep_fibres(
    e: &mut Element,
    old: &Element,
    before: &[V3],
    after: &[V3],
    ctx: &Ctx<'_>,
) -> Result<()> {
    let Some(theta) = topo::theta_of(old) else {
        return Ok(());
    };
    let (Some(dir), Some(&at)) = (topo::material_direction(before, theta), before.first()) else {
        return Ok(());
    };
    let mapped = ctx.map.direction(at, dir, ctx.k)?;
    if let Some(t) = topo::theta_for(after, mapped) {
        topo::set_theta(e, t);
    }
    Ok(())
}

fn corners(e: &Element, moved: &HashMap<Id, Moved>, new: bool) -> Vec<V3> {
    let n = e.kind.corner_count();
    e.nodes
        .iter()
        .take(n)
        .filter_map(|id| moved.get(id).map(|m| if new { m.new } else { m.old }))
        .collect()
}

/// Copies the selection `repetitions` times, moving each copy further.
pub fn copy(
    model: &mut Model,
    sel: &Selection,
    t: &Transform,
    opts: &CopyOptions,
) -> Result<Report> {
    if opts.repetitions == 0 {
        return invalid("the number of copies must be at least 1");
    }
    let geo = Geo::new(model);
    let map = Mapper::new(t, &geo, model)?;
    let (elements, nodes) = closure(model, sel)?;
    let mut node_ids = Alloc::new(&model.nodes, opts.rules.node, "node");
    let mut element_ids = Alloc::new(&model.elements, opts.rules.element, "element");
    let mut property_ids = Alloc::new(&model.properties, opts.rules.property, "property");
    let total =
        (nodes.len() as u64 + elements.len() as u64).saturating_mul(u64::from(opts.repetitions));
    if total > opts.max_new {
        return Err(MeshError::TooLarge {
            wanted: total,
            limit: opts.max_new,
        });
    }
    node_ids.room(
        &model.nodes,
        nodes.len() as u64 * u64::from(opts.repetitions),
    )?;
    element_ids.room(
        &model.elements,
        elements.len() as u64 * u64::from(opts.repetitions),
    )?;

    let mut report = Report::default();
    // Built aside and added at the end, so that a failure changes nothing.
    let mut new_nodes = Vec::new();
    let mut new_elements = Vec::new();
    let mut new_properties: Vec<Property> = Vec::new();
    let mut new_loads: BTreeMap<Id, Vec<Load>> = BTreeMap::new();
    let mut new_spcs: BTreeMap<Id, (Vec<Spc>, Vec<Equation>)> = BTreeMap::new();
    let mut group_nodes: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    let mut group_elements: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    let mut element_set: HashSet<Id> = HashSet::with_capacity(elements.len());
    element_set.extend(elements.iter().copied());

    for k in 1..=opts.repetitions {
        let ctx = Ctx {
            geo: &geo,
            map: &map,
            k,
        };
        let mut moved: HashMap<Id, Moved> = HashMap::with_capacity(nodes.len());
        let mut coincide = 0usize;
        for &id in &nodes {
            let Some(n) = model.nodes.get(&id) else {
                continue;
            };
            let old = geo.pos(model, id)?;
            let new = map.point(old, f64::from(k))?;
            if dist(old, new) == 0.0 {
                coincide += 1;
            }
            let new_id = node_ids.take(&model.nodes)?;
            new_nodes.push(Node {
                id: new_id,
                xyz: geo.local_of(n.cs, new)?,
                ..n.clone()
            });
            moved.insert(
                id,
                Moved {
                    old,
                    new,
                    old_out: n.out_cs,
                    new_id,
                },
            );
        }
        if coincide > 0 {
            report.warn(format!("{coincide} copied node(s) lie on their originals; merge coincident nodes afterwards."));
        }

        let mut element_map: HashMap<Id, Id> = HashMap::with_capacity(elements.len());
        let mut pid_map: HashMap<Id, Id> = HashMap::new();
        for &id in &elements {
            let Some(e) = model.elements.get(&id) else {
                continue;
            };
            let new_id = element_ids.take(&model.elements)?;
            element_map.insert(id, new_id);
            let mut c = e.clone();
            c.id = new_id;
            if opts.duplicate_properties && c.pid != 0 {
                if let Some(p) = model.properties.get(&c.pid) {
                    let pid = match pid_map.get(&c.pid) {
                        Some(&p) => p,
                        None => {
                            let pid = property_ids.take(&model.properties)?;
                            new_properties.push(Property {
                                id: pid,
                                ..p.clone()
                            });
                            pid_map.insert(c.pid, pid);
                            pid
                        }
                    };
                    c.pid = pid;
                }
            }
            ctx.element(&mut c, &moved, &e.nodes, &mut report)?;
            let fix = |n: &mut Id| {
                if let Some(m) = moved.get(n) {
                    *n = m.new_id;
                }
            };
            if map.mirrors(k) {
                unmirror(&mut c);
                let mirrored = corners(&c, &moved, true);
                keep_fibres(&mut c, e, &corners(e, &moved, false), &mirrored, &ctx)?;
            }
            c.nodes.iter_mut().for_each(fix);
            match &mut c.extra {
                ElementExtra::Line {
                    orient: Orient::Node(n),
                    ..
                } => fix(n),
                ElementExtra::Interp { terms, .. } => {
                    terms.iter_mut().flat_map(|t| &mut t.nodes).for_each(fix)
                }
                _ => {}
            }
            new_elements.push(c);
        }

        if opts.loads {
            for (&set, s) in &model.load_sets {
                for l in &s.loads {
                    let copied = match l {
                        Load::Force { node, .. }
                        | Load::Moment { node, .. }
                        | Load::NodalTemperature { node, .. }
                        | Load::EnforcedDisplacement { node, .. }
                        | Load::RotationalVelocity { node, .. } => match moved.get(node) {
                            Some(m) => ctx.load(m, l)?,
                            None => continue,
                        },
                        Load::HeatSource { node, .. } => match moved.get(node) {
                            Some(m) => ctx.load(m, l)?,
                            None => continue,
                        },
                        Load::HeatFlux { .. }
                        | Load::Convection { .. }
                        | Load::Radiation { .. } => {
                            let mut copy = l.clone();
                            let Some((element, face)) = copy.face_target_mut() else {
                                continue;
                            };
                            let Some(&new) = element_map.get(element) else {
                                continue;
                            };
                            let f = |n: Id| moved.get(&n).map_or(n, |m| m.new_id);
                            *element = new;
                            *face = face.map(|(a, b)| (f(a), f(b)));
                            copy
                        }
                        Load::HeatGeneration { element, power } => match element_map.get(element) {
                            Some(&element) => Load::HeatGeneration {
                                element,
                                power: *power,
                            },
                            None => continue,
                        },
                        Load::Pressure {
                            element,
                            pressure,
                            face,
                            direction,
                        } => {
                            let Some(&new) = element_map.get(element) else {
                                continue;
                            };
                            let face = face.map(|(a, b)| {
                                let f = |n: Id| moved.get(&n).map_or(n, |m| m.new_id);
                                (f(a), f(b))
                            });
                            let direction = match direction {
                                Some((cs, v)) => {
                                    let at = model
                                        .elements
                                        .get(element)
                                        .and_then(|e| e.nodes.first())
                                        .and_then(|n| moved.get(n));
                                    match at {
                                        Some(m) => {
                                            Some((*cs, ctx.carry(m, *cs, *v, false, false)?))
                                        }
                                        None => Some((*cs, *v)),
                                    }
                                }
                                None => None,
                            };
                            Load::Pressure {
                                element: new,
                                pressure: *pressure,
                                face,
                                direction,
                            }
                        }
                        Load::Gravity { .. } | Load::DefaultTemperature { .. } => continue,
                    };
                    if matches!(copied, Load::EnforcedDisplacement { .. })
                        && !map.keeps_directions()
                    {
                        report.warn("Enforced displacements were copied with the same components; check their directions.");
                    }
                    new_loads.entry(set).or_default().push(copied);
                }
            }
        }
        if opts.constraints {
            for (&set, s) in &model.constraint_sets {
                for c in &s.spcs {
                    let Some(m) = moved.get(&c.node) else {
                        continue;
                    };
                    if !map.keeps_directions() && c.dofs != Dofs::ALL {
                        report.warn("Partial constraints were copied with the same degrees of freedom; check their directions.");
                    }
                    new_spcs.entry(set).or_default().0.push(Spc {
                        node: m.new_id,
                        ..c.clone()
                    });
                }
                for q in &s.equations {
                    if q.terms.iter().all(|t| moved.contains_key(&t.0)) && !q.terms.is_empty() {
                        let terms = q
                            .terms
                            .iter()
                            .filter_map(|&(n, d, v)| moved.get(&n).map(|m| (m.new_id, d, v)))
                            .collect();
                        new_spcs.entry(set).or_default().1.push(Equation { terms });
                    }
                }
            }
        }
        if opts.add_to_groups {
            for (&gid, g) in &model.groups {
                group_nodes.entry(gid).or_default().extend(
                    g.nodes
                        .iter()
                        .filter_map(|n| moved.get(n).map(|m| m.new_id)),
                );
                group_elements.entry(gid).or_default().extend(
                    g.elements
                        .iter()
                        .filter_map(|e| element_map.get(e).copied()),
                );
            }
        }
    }

    for n in new_nodes {
        report.created_nodes.push(n.id);
        model.nodes.insert(n.id, n);
    }
    for p in new_properties {
        report.created_properties.push(p.id);
        model.properties.insert(p.id, p);
    }
    for e in new_elements {
        report.created_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    for (set, loads) in new_loads {
        if let Some(s) = model.load_sets.get_mut(&set) {
            s.loads.extend(loads);
        }
    }
    for (set, (spcs, equations)) in new_spcs {
        if let Some(s) = model.constraint_sets.get_mut(&set) {
            s.spcs.extend(spcs);
            s.equations.extend(equations);
        }
    }
    for (gid, nodes) in group_nodes {
        if let Some(g) = model.groups.get_mut(&gid) {
            g.nodes.extend(nodes);
        }
    }
    for (gid, elements) in group_elements {
        if let Some(g) = model.groups.get_mut(&gid) {
            g.elements.extend(elements);
        }
    }
    Ok(report)
}

/// Moves (rotates, reflects, scales) the selection in place. With `loads`, the
/// vectors of loads on the moved nodes turn with them.
pub fn move_selection(
    model: &mut Model,
    sel: &Selection,
    t: &Transform,
    loads: bool,
) -> Result<Report> {
    let geo = Geo::new(model);
    let map = Mapper::new(t, &geo, model)?;
    let (_, nodes) = closure(model, sel)?;
    let ctx = Ctx {
        geo: &geo,
        map: &map,
        k: 1,
    };
    let mut report = Report::default();
    let mut moved: HashMap<Id, Moved> = HashMap::with_capacity(nodes.len());
    let mut new_xyz = Vec::with_capacity(nodes.len());
    for &id in &nodes {
        let Some(n) = model.nodes.get(&id) else {
            continue;
        };
        let old = geo.pos(model, id)?;
        let new = map.point(old, 1.0)?;
        new_xyz.push((id, geo.local_of(n.cs, new)?));
        moved.insert(
            id,
            Moved {
                old,
                new,
                old_out: n.out_cs,
                new_id: id,
            },
        );
    }

    let mut changed = Vec::new();
    let mut partial = 0usize;
    for e in model.elements.values() {
        let inside = element_nodes(e).filter(|n| moved.contains_key(n)).count();
        if inside == 0 {
            continue;
        }
        if inside < element_nodes(e).count() {
            partial += 1;
            continue;
        }
        let mut c = e.clone();
        ctx.element(&mut c, &moved, &e.nodes, &mut report)?;
        if map.mirrors(1) {
            unmirror(&mut c);
            let after = corners(&c, &moved, true);
            keep_fibres(&mut c, e, &corners(e, &moved, false), &after, &ctx)?;
        }
        if &c != e {
            changed.push(c);
        }
    }
    if partial > 0 {
        report.warn(format!(
            "{partial} element(s) only partly moved; they are stretched and their orientation is unchanged. Check element quality."
        ));
    }

    let mut new_sets = Vec::new();
    if loads {
        for (&set, s) in &model.load_sets {
            let mut list = Vec::with_capacity(s.loads.len());
            for l in &s.loads {
                let out = match l {
                    Load::Force { node, .. }
                    | Load::Moment { node, .. }
                    | Load::RotationalVelocity { node, .. } => match moved.get(node) {
                        Some(m) => ctx.load(m, l)?,
                        None => l.clone(),
                    },
                    Load::Pressure {
                        element,
                        pressure,
                        face,
                        direction: Some((cs, v)),
                    } => {
                        let at = model
                            .elements
                            .get(element)
                            .and_then(|e| e.nodes.first())
                            .and_then(|n| moved.get(n));
                        let v = match at {
                            Some(m) => ctx.carry(m, *cs, *v, false, false)?,
                            None => *v,
                        };
                        Load::Pressure {
                            element: *element,
                            pressure: *pressure,
                            face: *face,
                            direction: Some((*cs, v)),
                        }
                    }
                    other => other.clone(),
                };
                list.push(out);
            }
            if list != s.loads {
                new_sets.push((set, list));
            }
        }
    }

    for (id, xyz) in new_xyz {
        if let Some(n) = model.nodes.get_mut(&id) {
            n.xyz = xyz;
            report.changed_nodes.push(id);
        }
    }
    for e in changed {
        report.changed_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    for (set, list) in new_sets {
        if let Some(s) = model.load_sets.get_mut(&set) {
            s.loads = list;
        }
    }
    Ok(report)
}
