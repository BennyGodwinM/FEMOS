//! Bulk changes of property, material and orientation, and renumbering.

use crate::create::property_fits;
use crate::vec::*;
use crate::{elements_in, invalid, Alloc, Geo, IdRules, MeshError, Report, Result};
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Gives the elements property `pid` (0 removes it). Kinds the property does
/// not suit are left and counted.
pub fn set_property(model: &mut Model, elements: &[Id], pid: Id) -> Result<Report> {
    let ids = elements_in(model, Some(elements))?;
    if pid != 0 && !model.properties.contains_key(&pid) {
        return Err(MeshError::Missing("property", pid));
    }
    let mut report = Report::default();
    let mut unsuited = 0usize;
    for id in ids {
        let Some(e) = model.elements.get_mut(&id) else {
            continue;
        };
        if pid != 0
            && !model
                .properties
                .get(&pid)
                .is_some_and(|p| property_fits(e.kind, &p.data))
        {
            unsuited += 1;
        } else if e.pid != pid {
            e.pid = pid;
            report.changed_elements.push(id);
        }
    }
    if unsuited > 0 {
        report.warn(format!(
            "{unsuited} element(s) are of a kind property {pid} does not suit and were left."
        ));
    }
    Ok(report)
}

fn set_material_of(data: &mut PropertyData, mid: Id) {
    match data {
        PropertyData::Rod { mid: m, .. }
        | PropertyData::Bar { mid: m, .. }
        | PropertyData::Beam { mid: m, .. }
        | PropertyData::Solid { mid: m, .. }
        | PropertyData::Shear { mid: m, .. } => *m = mid,
        PropertyData::Shell {
            mid: m,
            mid_bend,
            mid_shear,
            ..
        } => {
            *m = mid;
            for slot in [mid_bend, mid_shear].into_iter().flatten() {
                *slot = mid;
            }
        }
        PropertyData::Laminate { plies, .. } => plies.iter_mut().for_each(|p| p.mid = mid),
        PropertyData::Spring { .. } | PropertyData::Bush { .. } => {}
    }
}

/// Changes the material of the chosen elements. A property also used by other
/// elements is copied first, so that those keep their material.
pub fn set_material(
    model: &mut Model,
    elements: &[Id],
    mid: Id,
    rules: &IdRules,
) -> Result<Report> {
    let ids: HashSet<Id> = elements_in(model, Some(elements))?.into_iter().collect();
    if !model.materials.contains_key(&mid) {
        return Err(MeshError::Missing("material", mid));
    }
    let pids: BTreeSet<Id> = ids
        .iter()
        .filter_map(|i| model.elements.get(i))
        .map(|e| e.pid)
        .filter(|p| *p != 0)
        .collect();
    let mut report = Report::default();
    let mut alloc = Alloc::new(&model.properties, rules.property, "property");
    alloc.room(&model.properties, pids.len() as u64)?;
    for pid in pids {
        let Some(p) = model.properties.get(&pid) else {
            continue;
        };
        let mut changed = p.clone();
        set_material_of(&mut changed.data, mid);
        if changed == *p {
            continue;
        }
        if model
            .elements
            .values()
            .any(|e| e.pid == pid && !ids.contains(&e.id))
        {
            let new = alloc.take(&model.properties)?;
            changed.id = new;
            changed.title = format!("{} (material {mid})", changed.title);
            model.properties.insert(new, changed);
            report.created_properties.push(new);
            for e in model
                .elements
                .values_mut()
                .filter(|e| e.pid == pid && ids.contains(&e.id))
            {
                e.pid = new;
                report.changed_elements.push(e.id);
            }
        } else {
            model.properties.insert(pid, changed);
            report.changed_elements.extend(
                ids.iter()
                    .copied()
                    .filter(|i| model.elements.get(i).is_some_and(|e| e.pid == pid)),
            );
        }
    }
    report.changed_elements.sort_unstable();
    if report.is_empty() {
        report.warn("No property of these elements takes a material that differs.");
    }
    Ok(report)
}

/// How to orient elements in bulk.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Orientation {
    /// Shells: angle from edge 1-2.
    Theta(f64),
    /// Shells: material x along this coordinate system's x axis.
    MaterialCs(Id),
    /// Shells: material x along this basic direction (stored as an angle).
    Direction(V3),
    /// Bars, beams and bushes: orientation vector.
    Vector(V3),
}

pub fn set_orientation(
    model: &mut Model,
    elements: &[Id],
    orientation: &Orientation,
) -> Result<Report> {
    let ids = elements_in(model, Some(elements))?;
    let geo = Geo::new(model);
    match orientation {
        Orientation::Theta(t) if !t.is_finite() => return invalid("the angle must be a number"),
        Orientation::MaterialCs(cs) => geo.has_cs(*cs)?,
        Orientation::Direction(v) | Orientation::Vector(v) if unit(*v).is_none() => {
            return Err(MeshError::Degenerate("the direction has no length".into()))
        }
        _ => {}
    }
    let mut report = Report::default();
    let mut along = 0usize;
    let mut changed = Vec::new();
    for id in ids {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        let mut c = e.clone();
        match (orientation, &mut c.extra) {
            (Orientation::Theta(t), ElementExtra::Shell { material_angle, .. }) => {
                *material_angle = MaterialAngle::Theta(*t)
            }
            (Orientation::MaterialCs(cs), ElementExtra::Shell { material_angle, .. }) => {
                *material_angle = MaterialAngle::Cs(*cs)
            }
            (Orientation::Direction(d), ElementExtra::Shell { material_angle, .. }) => {
                let p = geo.points(model, &e.nodes[..e.kind.corner_count().min(e.nodes.len())])?;
                match crate::topo::theta_for(&p, *d) {
                    Some(t) => *material_angle = MaterialAngle::Theta(t),
                    None => along += 1,
                }
            }
            (Orientation::Vector(v), ElementExtra::Line { orient, .. }) => {
                *orient = Orient::Vector(*v)
            }
            _ => {}
        }
        if c != *e {
            changed.push(c);
        }
    }
    for e in changed {
        report.changed_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    if along > 0 {
        report.warn(format!(
            "{along} shell(s) lie across the direction and were left."
        ));
    }
    Ok(report)
}

// ---------------------------------------------------------------- renumbering

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Numbered {
    #[default]
    Nodes,
    Elements,
    Properties,
    Materials,
    CoordSystems,
    /// Load sets and load combinations share their ids.
    LoadSets,
    ConstraintSets,
    Groups,
}

impl Numbered {
    pub const ALL: [Numbered; 8] = [
        Numbered::Nodes,
        Numbered::Elements,
        Numbered::Properties,
        Numbered::Materials,
        Numbered::CoordSystems,
        Numbered::LoadSets,
        Numbered::ConstraintSets,
        Numbered::Groups,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Numbered::Nodes => "Nodes",
            Numbered::Elements => "Elements",
            Numbered::Properties => "Properties",
            Numbered::Materials => "Materials",
            Numbered::CoordSystems => "Coordinate Systems",
            Numbered::LoadSets => "Load Sets",
            Numbered::ConstraintSets => "Constraint Sets",
            Numbered::Groups => "Groups",
        }
    }
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Method {
    /// Add to every id.
    Offset(i64),
    /// `start`, `start + step`, ... in the present order.
    Compress { start: Id, step: Id },
    /// Sorted by position (nodes) or centroid (elements) in system `cs`;
    /// `order` lists the axes, most significant first. Coordinates within
    /// `tolerance` count as equal.
    ByCoordinate {
        start: Id,
        step: Id,
        cs: Id,
        order: [usize; 3],
        tolerance: f64,
    },
}

fn map_of<T>(model_map: &BTreeMap<Id, T>) -> Vec<Id> {
    model_map.keys().copied().collect()
}

fn existing(model: &Model, what: Numbered) -> BTreeSet<Id> {
    match what {
        Numbered::Nodes => model.nodes.keys().copied().collect(),
        Numbered::Elements => model.elements.keys().copied().collect(),
        Numbered::Properties => model.properties.keys().copied().collect(),
        Numbered::Materials => model.materials.keys().copied().collect(),
        Numbered::CoordSystems => model.coord_systems.keys().copied().collect(),
        Numbered::LoadSets => model
            .load_sets
            .keys()
            .chain(model.load_combinations.keys())
            .copied()
            .collect(),
        Numbered::ConstraintSets => model.constraint_sets.keys().copied().collect(),
        Numbered::Groups => map_of(&model.groups).into_iter().collect(),
    }
}

/// Calls `f` on every place the model refers to an entity of kind `what`.
/// Keys and `id` fields are not references.
fn references(model: &mut Model, what: Numbered, f: &mut dyn FnMut(&mut Id)) {
    use Numbered as N;
    fn set(ids: &mut BTreeSet<Id>, f: &mut dyn FnMut(&mut Id)) {
        *ids = std::mem::take(ids)
            .into_iter()
            .map(|mut i| {
                f(&mut i);
                i
            })
            .collect();
    }
    match what {
        N::Nodes => {
            for e in model.elements.values_mut() {
                e.nodes.iter_mut().for_each(&mut *f);
                match &mut e.extra {
                    ElementExtra::Line {
                        orient: Orient::Node(n),
                        ..
                    } => f(n),
                    ElementExtra::Interp { terms, .. } => terms
                        .iter_mut()
                        .flat_map(|t| &mut t.nodes)
                        .for_each(&mut *f),
                    _ => {}
                }
            }
            for l in model.load_sets.values_mut().flat_map(|s| &mut s.loads) {
                match l {
                    Load::Force { node, .. }
                    | Load::Moment { node, .. }
                    | Load::NodalTemperature { node, .. }
                    | Load::EnforcedDisplacement { node, .. }
                    | Load::RotationalVelocity { node, .. }
                    | Load::HeatSource { node, .. } => f(node),
                    Load::Pressure {
                        face: Some((a, b)), ..
                    }
                    | Load::HeatFlux {
                        face: Some((a, b)), ..
                    }
                    | Load::Convection {
                        face: Some((a, b)), ..
                    }
                    | Load::Radiation {
                        face: Some((a, b)), ..
                    } => {
                        f(a);
                        // A zero second node (wedge and tetra faces) is not a node.
                        if *b != 0 {
                            f(b);
                        }
                    }
                    _ => {}
                }
            }
            for s in model.constraint_sets.values_mut() {
                s.spcs.iter_mut().for_each(|c| f(&mut c.node));
                s.equations
                    .iter_mut()
                    .flat_map(|e| &mut e.terms)
                    .for_each(|t| f(&mut t.0));
            }
            for g in model.groups.values_mut() {
                set(&mut g.nodes, f);
            }
        }
        N::Elements => {
            for l in model.load_sets.values_mut().flat_map(|s| &mut s.loads) {
                if let Some((element, _)) = l.face_target_mut() {
                    f(element);
                }
            }
            for g in model.groups.values_mut() {
                set(&mut g.elements, f);
            }
        }
        N::Properties => model.elements.values_mut().for_each(|e| f(&mut e.pid)),
        N::Materials => {
            for p in model.properties.values_mut() {
                match &mut p.data {
                    PropertyData::Rod { mid, .. }
                    | PropertyData::Bar { mid, .. }
                    | PropertyData::Beam { mid, .. }
                    | PropertyData::Solid { mid, .. }
                    | PropertyData::Shear { mid, .. } => f(mid),
                    PropertyData::Shell {
                        mid,
                        mid_bend,
                        mid_shear,
                        mid_coupling,
                        ..
                    } => {
                        f(mid);
                        [mid_bend, mid_shear, mid_coupling]
                            .into_iter()
                            .flatten()
                            .for_each(&mut *f);
                    }
                    PropertyData::Laminate { plies, .. } => {
                        plies.iter_mut().for_each(|p| f(&mut p.mid))
                    }
                    PropertyData::Spring { .. } | PropertyData::Bush { .. } => {}
                }
            }
        }
        N::CoordSystems => {
            model.nodes.values_mut().for_each(|n| {
                f(&mut n.cs);
                f(&mut n.out_cs);
            });
            model
                .coord_systems
                .values_mut()
                .for_each(|c| f(&mut c.ref_cs));
            for e in model.elements.values_mut() {
                match &mut e.extra {
                    ElementExtra::Shell {
                        material_angle: MaterialAngle::Cs(c),
                        ..
                    } => f(c),
                    ElementExtra::Mass { cs, .. } => f(cs),
                    _ => {}
                }
            }
            for p in model.properties.values_mut() {
                if let PropertyData::Solid {
                    material_cs: Some(c),
                    ..
                } = &mut p.data
                {
                    f(c);
                }
            }
            for l in model.load_sets.values_mut().flat_map(|s| &mut s.loads) {
                match l {
                    Load::Force { cs, .. }
                    | Load::Moment { cs, .. }
                    | Load::Gravity { cs, .. }
                    | Load::RotationalVelocity { cs, .. }
                    | Load::Pressure {
                        direction: Some((cs, _)),
                        ..
                    } => f(cs),
                    _ => {}
                }
            }
        }
        N::LoadSets => {
            for c in model.load_combinations.values_mut() {
                c.terms.iter_mut().for_each(|t| f(&mut t.1));
            }
            for s in model.analyses.values_mut().flat_map(|a| &mut a.subcases) {
                [&mut s.load_set, &mut s.temperature_set]
                    .into_iter()
                    .flatten()
                    .for_each(&mut *f);
            }
        }
        N::ConstraintSets => {
            for s in model.analyses.values_mut().flat_map(|a| &mut a.subcases) {
                [&mut s.constraint_set, &mut s.mpc_set]
                    .into_iter()
                    .flatten()
                    .for_each(&mut *f);
            }
        }
        N::Groups => {}
    }
}

fn rekey<T>(map: &mut BTreeMap<Id, T>, ids: &BTreeMap<Id, Id>, set_id: impl Fn(&mut T, Id)) {
    *map = std::mem::take(map)
        .into_iter()
        .map(|(old, mut v)| {
            let new = ids.get(&old).copied().unwrap_or(old);
            set_id(&mut v, new);
            (new, v)
        })
        .collect();
}

/// The order and new id of each entity to renumber.
fn numbering(
    model: &Model,
    what: Numbered,
    subset: Option<&[Id]>,
    method: &Method,
) -> Result<BTreeMap<Id, Id>> {
    let all = existing(model, what);
    let mut ids: Vec<Id> = match subset {
        None => all.iter().copied().collect(),
        Some(s) => {
            let s: BTreeSet<Id> = s.iter().copied().collect();
            if let Some(&bad) = s.iter().find(|i| !all.contains(i)) {
                return Err(MeshError::Missing("entity", bad));
            }
            s.into_iter().collect()
        }
    };
    if let Method::ByCoordinate {
        cs,
        order,
        tolerance,
        ..
    } = *method
    {
        let geo = Geo::new(model);
        geo.has_cs(cs)?;
        if !(tolerance.is_finite() && tolerance >= 0.0) || order.iter().any(|a| *a > 2) {
            return invalid("the sort axes and tolerance are not usable");
        }
        let mut keys: Vec<([u64; 3], Id)> = Vec::with_capacity(ids.len());
        for &id in &ids {
            let p = match what {
                Numbered::Nodes => geo.pos(model, id)?,
                Numbered::Elements => {
                    let e = model
                        .elements
                        .get(&id)
                        .ok_or(MeshError::Missing("element", id))?;
                    mean(&geo.points(model, &e.nodes)?)
                }
                _ => return invalid("only nodes and elements can be sorted by coordinate"),
            };
            let local = geo.local_of(cs, p)?;
            let key = order.map(|a| {
                let mut v = local[a];
                if tolerance > 0.0 {
                    v = (v / tolerance).round();
                }
                // Order-preserving bits of a float; -0 and 0 are the same place.
                let bits = (v + 0.0).to_bits();
                if bits >> 63 == 1 {
                    !bits
                } else {
                    bits | (1 << 63)
                }
            });
            keys.push((key, id));
        }
        keys.sort_unstable();
        ids = keys.into_iter().map(|k| k.1).collect();
    }
    let mut map = BTreeMap::new();
    match *method {
        Method::Offset(by) => {
            for &id in &ids {
                let new = i64::from(id)
                    .checked_add(by)
                    .and_then(|v| Id::try_from(v).ok())
                    .filter(|v| *v > 0);
                let new = new.ok_or_else(|| {
                    MeshError::Ids(format!(
                        "offsetting id {id} by {by} leaves the range of ids (1 to {})",
                        Id::MAX
                    ))
                })?;
                map.insert(id, new);
            }
        }
        Method::Compress { start, step } | Method::ByCoordinate { start, step, .. } => {
            if start == 0 || step == 0 {
                return invalid("the start id and the step must be at least 1");
            }
            let mut next = Some(start);
            for &old in &ids {
                let new = next.ok_or_else(|| {
                    MeshError::Ids(format!("the new ids would exceed {}", Id::MAX))
                })?;
                map.insert(old, new);
                next = new.checked_add(step);
            }
        }
    }
    let new: BTreeSet<Id> = map.values().copied().collect();
    if let Some(&clash) = all.iter().find(|i| !map.contains_key(i) && new.contains(i)) {
        return Err(MeshError::Ids(format!(
            "new id {clash} is already used by an entity that keeps its number"
        )));
    }
    Ok(map)
}

/// Renumbers and rewrites every reference. Returns old id to new id. Verbatim
/// deck text is not rewritten.
pub fn renumber(
    model: &mut Model,
    what: Numbered,
    subset: Option<&[Id]>,
    method: &Method,
) -> Result<(Report, BTreeMap<Id, Id>)> {
    let map = numbering(model, what, subset, method)?;
    let present = existing(model, what);
    let new: BTreeSet<Id> = map.values().copied().collect();
    let mut dangling = None;
    references(model, what, &mut |id| {
        if *id != 0 && !present.contains(id) && new.contains(id) {
            dangling = Some(*id);
        }
    });
    if let Some(id) = dangling {
        return Err(MeshError::Ids(format!(
            "id {id} is referred to but does not exist and would be reused; fix that first"
        )));
    }
    let changed: Vec<Id> = map
        .iter()
        .filter(|(a, b)| a != b)
        .map(|(_, &b)| b)
        .collect();
    references(model, what, &mut |id| {
        if let Some(&n) = map.get(id) {
            *id = n;
        }
    });
    use Numbered as N;
    match what {
        N::Nodes => rekey(&mut model.nodes, &map, |n, i| n.id = i),
        N::Elements => rekey(&mut model.elements, &map, |e, i| e.id = i),
        N::Properties => rekey(&mut model.properties, &map, |e, i| e.id = i),
        N::Materials => rekey(&mut model.materials, &map, |e, i| e.id = i),
        N::CoordSystems => rekey(&mut model.coord_systems, &map, |e, i| e.id = i),
        N::LoadSets => {
            rekey(&mut model.load_sets, &map, |e, i| e.id = i);
            rekey(&mut model.load_combinations, &map, |e, i| e.id = i);
        }
        N::ConstraintSets => rekey(&mut model.constraint_sets, &map, |e, i| e.id = i),
        N::Groups => rekey(&mut model.groups, &map, |e, i| e.id = i),
    }
    // Geometry links and loads on geometry follow the new numbers.
    let new = |i: Id| map.get(&i).copied().unwrap_or(i);
    match what {
        N::Nodes => model.geometry.mesh.remap_nodes(new),
        N::Elements => model.geometry.mesh.remap_elements(new),
        N::LoadSets => model
            .geometry
            .loads
            .iter_mut()
            .for_each(|l| l.set = new(l.set)),
        N::ConstraintSets => model
            .geometry
            .constraints
            .iter_mut()
            .for_each(|c| c.set = new(c.set)),
        _ => {}
    }
    let mut report = Report::default();
    match what {
        N::Nodes => report.changed_nodes = changed,
        N::Elements => report.changed_elements = changed,
        _ => {
            if !changed.is_empty() {
                report.warn(format!(
                    "{} {} renumbered.",
                    changed.len(),
                    what.label().to_lowercase()
                ));
            }
        }
    }
    let verbatim = !model.passthrough.is_empty()
        || model
            .analyses
            .values()
            .any(|a| !a.extra_lines.is_empty() || !a.params.is_empty());
    if verbatim {
        report.warn(
            "Kept deck text and analysis parameters are not rewritten; check any ids in them.",
        );
    }
    Ok((report, map))
}
