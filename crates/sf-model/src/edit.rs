//! Editing operations that keep references consistent.
//!
//! `Model::passthrough` text and analysis `extra_lines` are verbatim deck text:
//! none of these operations rewrites ids inside them.

use crate::coords::Frames;
use crate::types::*;
use crate::validate::{EntityKind, EntityRef};
use crate::vec3::{norm, sub};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

// ------------------------------------------------------------------ new ids

/// One past the largest id in use, or the lowest free id if that is `Id::MAX`.
fn next_free<'a>(ids: impl Iterator<Item = &'a Id> + Clone) -> Id {
    let max = ids.clone().copied().max().unwrap_or(0);
    max.checked_add(1).unwrap_or_else(|| {
        let used: BTreeSet<Id> = ids.copied().collect();
        (1..Id::MAX).find(|i| !used.contains(i)).unwrap_or(0)
    })
}

/// Id for a new node.
pub fn next_node_id(model: &Model) -> Id {
    next_free(model.nodes.keys())
}
/// Id for a new element.
pub fn next_element_id(model: &Model) -> Id {
    next_free(model.elements.keys())
}
/// Id for a new property.
pub fn next_property_id(model: &Model) -> Id {
    next_free(model.properties.keys())
}
/// Id for a new material.
pub fn next_material_id(model: &Model) -> Id {
    next_free(model.materials.keys())
}
/// Id for a new coordinate system.
pub fn next_coord_id(model: &Model) -> Id {
    next_free(model.coord_systems.keys())
}
/// Id for a new load set or load combination; subcases refer to either, so they share ids.
pub fn next_load_set_id(model: &Model) -> Id {
    next_free(model.load_sets.keys().chain(model.load_combinations.keys()))
}
/// Id for a new constraint set.
pub fn next_constraint_set_id(model: &Model) -> Id {
    next_free(model.constraint_sets.keys())
}
/// Id for a new group.
pub fn next_group_id(model: &Model) -> Id {
    next_free(model.groups.keys())
}
/// Id for a new analysis.
pub fn next_analysis_id(model: &Model) -> Id {
    next_free(model.analyses.keys())
}

// -------------------------------------------------------------------- users

/// Every node an element refers to, including its orientation and interpolation nodes.
fn element_node_refs(e: &Element) -> impl Iterator<Item = Id> + '_ {
    let orient = match &e.extra {
        ElementExtra::Line {
            orient: Orient::Node(n),
            ..
        } => Some(*n),
        _ => None,
    };
    let terms = match &e.extra {
        ElementExtra::Interp { terms, .. } => terms.as_slice(),
        _ => &[],
    };
    e.nodes
        .iter()
        .copied()
        .chain(orient)
        .chain(terms.iter().flat_map(|t| t.nodes.iter().copied()))
}

/// Elements that refer to `node`, in id order.
pub fn node_users(model: &Model, node: Id) -> Vec<Id> {
    model
        .elements
        .iter()
        .filter(|(_, e)| element_node_refs(e).any(|n| n == node))
        .map(|(&id, _)| id)
        .collect()
}

/// The node a load acts on, if it acts on one.
fn load_node(load: &Load) -> Option<Id> {
    match *load {
        Load::Force { node, .. }
        | Load::Moment { node, .. }
        | Load::NodalTemperature { node, .. }
        | Load::HeatSource { node, .. }
        | Load::EnforcedDisplacement { node, .. }
        | Load::RotationalVelocity { node, .. } => Some(node),
        Load::Pressure { .. }
        | Load::HeatFlux { .. }
        | Load::Convection { .. }
        | Load::Radiation { .. }
        | Load::HeatGeneration { .. }
        | Load::Gravity { .. }
        | Load::DefaultTemperature { .. } => None,
    }
}

/// Every node id referred to anywhere in the model.
fn all_node_refs(model: &Model) -> BTreeSet<Id> {
    let mut out: BTreeSet<Id> = model
        .elements
        .values()
        .flat_map(element_node_refs)
        .collect();
    for load in model.load_sets.values().flat_map(|s| &s.loads) {
        out.extend(load_node(load));
        if let Some((_, Some((a, b)))) = load.face_target() {
            out.extend([a, b]);
        }
    }
    for set in model.constraint_sets.values() {
        out.extend(set.spcs.iter().map(|s| s.node));
        out.extend(
            set.equations
                .iter()
                .flat_map(|e| e.terms.iter().map(|t| t.0)),
        );
    }
    out.extend(model.groups.values().flat_map(|g| g.nodes.iter().copied()));
    out.remove(&0);
    out
}

// ----------------------------------------------------------------- deleting

/// A deletion refused because the entities are still used.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct InUse {
    /// Who uses them, sorted, without repeats.
    pub users: Vec<EntityRef>,
}

impl fmt::Display for InUse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "still used by ")?;
        for (i, user) in self.users.iter().take(10).enumerate() {
            write!(f, "{}{user}", if i == 0 { "" } else { ", " })?;
        }
        if self.users.len() > 10 {
            write!(f, " and {} more", self.users.len() - 10)?;
        }
        Ok(())
    }
}

impl std::error::Error for InUse {}

fn refuse(users: BTreeSet<EntityRef>, force: bool) -> Result<(), InUse> {
    if force || users.is_empty() {
        Ok(())
    } else {
        Err(InUse {
            users: users.into_iter().collect(),
        })
    }
}

fn users_of<'a, T: 'a>(
    kind: EntityKind,
    map: &'a BTreeMap<Id, T>,
    uses: impl Fn(&T) -> bool + 'a,
) -> impl Iterator<Item = EntityRef> + 'a {
    map.iter()
        .filter(move |(_, v)| uses(v))
        .map(move |(&id, _)| EntityRef::new(kind, id))
}

/// Deletes nodes. Refused, naming the users, while any element, load set or
/// constraint set refers to one of them, unless `force`. Group membership does
/// not block deletion.
///
/// With `force`, elements that cannot exist without a deleted node are deleted
/// with their pressures; rigid and interpolation elements only lose the node
/// while they still make sense; a deleted orientation node is replaced by the
/// equivalent vector; loads, constraints and whole equations on deleted nodes
/// are removed.
pub fn delete_nodes(model: &mut Model, ids: &[Id], force: bool) -> Result<(), InUse> {
    let gone: BTreeSet<Id> = ids
        .iter()
        .copied()
        .filter(|id| model.nodes.contains_key(id))
        .collect();
    let mut users: BTreeSet<EntityRef> = users_of(EntityKind::Element, &model.elements, |e| {
        element_node_refs(e).any(|n| gone.contains(&n))
    })
    .collect();
    users.extend(users_of(EntityKind::LoadSet, &model.load_sets, |s| {
        s.loads
            .iter()
            .any(|l| load_node(l).is_some_and(|n| gone.contains(&n)))
    }));
    users.extend(users_of(
        EntityKind::ConstraintSet,
        &model.constraint_sets,
        |s| {
            s.spcs.iter().any(|c| gone.contains(&c.node))
                || s.equations
                    .iter()
                    .any(|e| e.terms.iter().any(|t| gone.contains(&t.0)))
        },
    ));
    refuse(users, force)?;

    let (frames, _) = Frames::new(model);
    let positions = model.node_positions();
    let mut dead = BTreeSet::new();
    for (&id, e) in &mut model.elements {
        if !element_node_refs(e).any(|n| gone.contains(&n)) {
            continue;
        }
        let first_gone = e.nodes.first().is_none_or(|n| gone.contains(n));
        let keep = match (e.kind, &mut e.extra) {
            (ElementKind::Rigid, _) => {
                e.nodes.retain(|n| !gone.contains(n));
                !first_gone && e.nodes.len() >= 2
            }
            (ElementKind::Interp, ElementExtra::Interp { terms, .. }) => {
                for t in terms.iter_mut() {
                    t.nodes.retain(|n| !gone.contains(n));
                }
                terms.retain(|t| !t.nodes.is_empty());
                e.nodes.truncate(1);
                e.nodes
                    .extend(terms.iter().flat_map(|t| t.nodes.iter().copied()));
                !first_gone && !terms.is_empty()
            }
            (_, ElementExtra::Line { orient, .. }) if !e.nodes.iter().any(|n| gone.contains(n)) => {
                // Only the orientation node goes: keep the element's axes.
                let vector = match *orient {
                    Orient::Node(third) => e.nodes.first().and_then(|a| {
                        let pa = *positions.get(a)?;
                        let v = sub(*positions.get(&third)?, pa);
                        frames.vector_from_basic(model.nodes.get(a)?.out_cs, pa, v)
                    }),
                    Orient::Vector(v) => Some(v),
                };
                vector.map(|v| *orient = Orient::Vector(v)).is_some()
            }
            _ => false,
        };
        if !keep {
            dead.insert(id);
        }
    }
    remove_elements(model, &dead);
    for set in model.load_sets.values_mut() {
        set.loads
            .retain(|l| !load_node(l).is_some_and(|n| gone.contains(&n)));
    }
    for set in model.constraint_sets.values_mut() {
        set.spcs.retain(|c| !gone.contains(&c.node));
        set.equations
            .retain(|e| !e.terms.iter().any(|t| gone.contains(&t.0)));
    }
    for g in model.groups.values_mut() {
        g.nodes.retain(|n| !gone.contains(n));
    }
    model.nodes.retain(|id, _| !gone.contains(id));
    Ok(())
}

/// Removes elements together with their pressures and group memberships.
fn remove_elements(model: &mut Model, gone: &BTreeSet<Id>) {
    model.elements.retain(|id, _| !gone.contains(id));
    model.bush_data.retain(|id, _| !gone.contains(id));
    for set in model.load_sets.values_mut() {
        set.loads
            .retain(|l| !l.face_target().is_some_and(|(e, _)| gone.contains(&e)));
    }
    for g in model.groups.values_mut() {
        g.elements.retain(|e| !gone.contains(e));
    }
}

/// Deletes elements. Refused while a load set puts a pressure on one, unless
/// `force`, which removes those pressures. Nodes are kept.
pub fn delete_elements(model: &mut Model, ids: &[Id], force: bool) -> Result<(), InUse> {
    let gone: BTreeSet<Id> = ids.iter().copied().collect();
    let users = users_of(EntityKind::LoadSet, &model.load_sets, |s| {
        s.loads
            .iter()
            .any(|l| l.face_target().is_some_and(|(e, _)| gone.contains(&e)))
    })
    .collect();
    refuse(users, force)?;
    remove_elements(model, &gone);
    Ok(())
}

/// Deletes a property. Refused while elements use it, unless `force`, which
/// leaves those elements with property 0.
pub fn delete_property(model: &mut Model, id: Id, force: bool) -> Result<(), InUse> {
    refuse(
        users_of(EntityKind::Element, &model.elements, |e| e.pid == id).collect(),
        force,
    )?;
    for e in model.elements.values_mut().filter(|e| e.pid == id) {
        e.pid = 0;
    }
    model.properties.remove(&id);
    model.solid_options.remove(&id);
    Ok(())
}

/// Every material id slot of a property.
fn material_slots(data: &mut PropertyData) -> Vec<&mut Id> {
    match data {
        PropertyData::Rod { mid, .. }
        | PropertyData::Bar { mid, .. }
        | PropertyData::Beam { mid, .. }
        | PropertyData::Solid { mid, .. }
        | PropertyData::Shear { mid, .. } => vec![mid],
        PropertyData::Shell {
            mid,
            mid_bend,
            mid_shear,
            mid_coupling,
            ..
        } => std::iter::once(mid)
            .chain([mid_bend, mid_shear, mid_coupling].into_iter().flatten())
            .collect(),
        PropertyData::Laminate { plies, .. } => plies.iter_mut().map(|p| &mut p.mid).collect(),
        PropertyData::Spring { .. } | PropertyData::Bush { .. } => Vec::new(),
    }
}

/// Deletes a material. Refused while properties use it, unless `force`, which
/// leaves those references at 0.
pub fn delete_material(model: &mut Model, id: Id, force: bool) -> Result<(), InUse> {
    let users = users_of(EntityKind::Property, &model.properties, |p| {
        material_slots(&mut p.data.clone())
            .iter()
            .any(|m| **m == id)
    })
    .collect();
    refuse(users, force)?;
    for p in model.properties.values_mut() {
        for slot in material_slots(&mut p.data) {
            if *slot == id {
                *slot = 0;
            }
        }
    }
    model.materials.remove(&id);
    Ok(())
}

// -------------------------------------------------------------- renumbering

/// Why ids could not be renumbered. The model is unchanged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenumberError {
    /// `start` and `step` must be at least 1.
    ZeroStartOrStep,
    /// The new ids would exceed the largest id.
    Overflow,
    /// Something refers to this id, which does not exist; renumbering would
    /// give the id to an entity and silently connect the two.
    DanglingReference(Id),
}

impl fmt::Display for RenumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenumberError::ZeroStartOrStep => f.write_str("start and step must be at least 1"),
            RenumberError::Overflow => f.write_str("the new ids would exceed the largest id"),
            RenumberError::DanglingReference(id) => {
                write!(f, "id {id} is referred to but does not exist and would be reused; fix the reference first")
            }
        }
    }
}

impl std::error::Error for RenumberError {}

/// Old id to new id for `ids` in order, after checking the dangling references.
fn numbering(
    ids: impl Iterator<Item = Id>,
    start: Id,
    step: Id,
    referred: &BTreeSet<Id>,
) -> Result<BTreeMap<Id, Id>, RenumberError> {
    if start == 0 || step == 0 {
        return Err(RenumberError::ZeroStartOrStep);
    }
    let mut map = BTreeMap::new();
    let mut next = Some(start);
    for old in ids {
        let new = next.ok_or(RenumberError::Overflow)?;
        map.insert(old, new);
        next = new.checked_add(step);
    }
    let new_ids: BTreeSet<Id> = map.values().copied().collect();
    match referred
        .iter()
        .find(|id| !map.contains_key(id) && new_ids.contains(id))
    {
        Some(&id) => Err(RenumberError::DanglingReference(id)),
        None => Ok(map),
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

/// Rewrites every reference to a node according to `map`; other ids are kept.
fn remap_node_refs(model: &mut Model, map: &BTreeMap<Id, Id>) {
    let fix = |n: &mut Id| {
        if let Some(&new) = map.get(n) {
            *n = new;
        }
    };
    for e in model.elements.values_mut() {
        e.nodes.iter_mut().for_each(fix);
        match &mut e.extra {
            ElementExtra::Line {
                orient: Orient::Node(n),
                ..
            } => fix(n),
            ElementExtra::Interp { terms, .. } => {
                terms.iter_mut().flat_map(|t| &mut t.nodes).for_each(fix)
            }
            _ => {}
        }
    }
    for load in model.load_sets.values_mut().flat_map(|s| &mut s.loads) {
        match load {
            Load::Force { node, .. }
            | Load::Moment { node, .. }
            | Load::NodalTemperature { node, .. }
            | Load::EnforcedDisplacement { node, .. }
            | Load::RotationalVelocity { node, .. }
            | Load::HeatSource { node, .. } => fix(node),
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
                fix(a);
                fix(b);
            }
            Load::Pressure { face: None, .. }
            | Load::HeatFlux { face: None, .. }
            | Load::Convection { face: None, .. }
            | Load::Radiation { face: None, .. }
            | Load::HeatGeneration { .. }
            | Load::Gravity { .. }
            | Load::DefaultTemperature { .. } => {}
        }
    }
    for set in model.constraint_sets.values_mut() {
        set.spcs.iter_mut().for_each(|s| fix(&mut s.node));
        set.equations
            .iter_mut()
            .flat_map(|e| &mut e.terms)
            .for_each(|t| fix(&mut t.0));
    }
    for g in model.groups.values_mut() {
        g.nodes = std::mem::take(&mut g.nodes)
            .into_iter()
            .map(|n| map.get(&n).copied().unwrap_or(n))
            .collect();
    }
}

/// Renumbers all nodes `start`, `start + step`, ... in their present order and
/// updates every reference. Returns old id to new id, for updating results.
pub fn renumber_nodes(
    model: &mut Model,
    start: Id,
    step: Id,
) -> Result<BTreeMap<Id, Id>, RenumberError> {
    let map = numbering(
        model.nodes.keys().copied(),
        start,
        step,
        &all_node_refs(model),
    )?;
    rekey(&mut model.nodes, &map, |n, id| n.id = id);
    remap_node_refs(model, &map);
    Ok(map)
}

/// Renumbers all elements like [`renumber_nodes`], updating pressures and groups.
pub fn renumber_elements(
    model: &mut Model,
    start: Id,
    step: Id,
) -> Result<BTreeMap<Id, Id>, RenumberError> {
    let mut referred: BTreeSet<Id> = model
        .groups
        .values()
        .flat_map(|g| g.elements.iter().copied())
        .collect();
    referred.extend(
        model
            .load_sets
            .values()
            .flat_map(|s| &s.loads)
            .filter_map(|l| l.face_target().map(|(e, _)| e)),
    );
    let map = numbering(model.elements.keys().copied(), start, step, &referred)?;
    let new = |id: Id| map.get(&id).copied().unwrap_or(id);
    rekey(&mut model.elements, &map, |e, id| e.id = id);
    model.bush_data = std::mem::take(&mut model.bush_data)
        .into_iter()
        .map(|(id, data)| (new(id), data))
        .collect();
    for load in model.load_sets.values_mut().flat_map(|s| &mut s.loads) {
        if let Some((element, _)) = load.face_target_mut() {
            *element = new(*element);
        }
    }
    for g in model.groups.values_mut() {
        g.elements = std::mem::take(&mut g.elements)
            .into_iter()
            .map(new)
            .collect();
    }
    Ok(map)
}

// ------------------------------------------------------------------ merging

/// Spatial hash for finding nodes within a distance of a point.
pub(crate) struct Grid {
    tol: f64,
    size: f64,
    cells: HashMap<[i64; 3], Vec<Id>>,
}

impl Grid {
    pub(crate) fn new(positions: &BTreeMap<Id, V3>, tol: f64) -> Grid {
        let tol = if tol > 0.0 { tol } else { 0.0 };
        let extent = positions
            .values()
            .flatten()
            .fold(0.0_f64, |m, v| m.max(v.abs()));
        // Cells no smaller than the tolerance, so neighbours are at most one cell away.
        let size = tol.max(extent * 1e-6);
        let size = if size > 0.0 { size } else { 1.0 };
        let mut grid = Grid {
            tol,
            size,
            cells: HashMap::new(),
        };
        for (&id, &p) in positions {
            grid.cells.entry(grid.cell(p)).or_default().push(id);
        }
        grid
    }

    fn cell(&self, p: V3) -> [i64; 3] {
        p.map(|v| (v / self.size).floor() as i64)
    }

    /// Ids within the tolerance of `p`, `p`'s own node included.
    pub(crate) fn near(&self, p: V3, positions: &BTreeMap<Id, V3>) -> Vec<Id> {
        let c = self.cell(p);
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let key = [
                        c[0].saturating_add(dx),
                        c[1].saturating_add(dy),
                        c[2].saturating_add(dz),
                    ];
                    let close = |id: &&Id| {
                        positions
                            .get(id)
                            .is_some_and(|&q| norm(sub(q, p)) <= self.tol)
                    };
                    out.extend(self.cells.get(&key).into_iter().flatten().filter(close));
                }
            }
        }
        out
    }
}

/// Merges nodes no farther than `tol` apart and returns how many were removed.
///
/// Nodes are visited from the lowest id (or the highest when `keep_lower_id` is
/// false); each surviving node absorbs those within `tol` of it, so merging
/// never chains across more than `tol`. Nodes with different displacement
/// systems are not merged, because their constraints and loads are written in
/// different directions. Permanent constraints are combined. Rigid elements and
/// equations that no longer tie two different things together are removed.
pub fn merge_coincident_nodes(model: &mut Model, tol: f64, keep_lower_id: bool) -> usize {
    let positions = model.node_positions();
    let grid = Grid::new(&positions, tol);
    let mut order: Vec<Id> = positions.keys().copied().collect();
    if !keep_lower_id {
        order.reverse();
    }
    let mut map: BTreeMap<Id, Id> = BTreeMap::new();
    let mut kept = BTreeSet::new();
    for keeper in order {
        if map.contains_key(&keeper) {
            continue;
        }
        kept.insert(keeper);
        let (Some(&p), Some(out_cs)) = (
            positions.get(&keeper),
            model.nodes.get(&keeper).map(|n| n.out_cs),
        ) else {
            continue;
        };
        for other in grid.near(p, &positions) {
            let free = other != keeper && !kept.contains(&other) && !map.contains_key(&other);
            if free && model.nodes.get(&other).is_some_and(|n| n.out_cs == out_cs) {
                map.insert(other, keeper);
            }
        }
    }
    if map.is_empty() {
        return 0;
    }
    for (old, keeper) in &map {
        if let Some(node) = model.nodes.remove(old) {
            if let Some(k) = model.nodes.get_mut(keeper) {
                k.permanent_spc = Dofs(k.permanent_spc.0 | node.permanent_spc.0);
            }
        }
    }
    let touched: BTreeSet<Id> = map.values().copied().collect();
    remap_node_refs(model, &map);
    tidy_after_merge(model, &touched);
    map.len()
}

/// Removes the repeats that merging onto the `touched` nodes can create.
fn tidy_after_merge(model: &mut Model, touched: &BTreeSet<Id>) {
    let mut dead = BTreeSet::new();
    for (&id, e) in &mut model.elements {
        if !e.nodes.iter().any(|n| touched.contains(n)) {
            continue;
        }
        match (e.kind, &mut e.extra) {
            (ElementKind::Rigid, _) => {
                let before = e.nodes.len();
                let mut seen = BTreeSet::new();
                e.nodes.retain(|n| seen.insert(*n));
                if before >= 2 && e.nodes.len() < 2 {
                    dead.insert(id);
                }
            }
            (ElementKind::Interp, ElementExtra::Interp { terms, .. }) => {
                for t in terms.iter_mut() {
                    let mut seen = BTreeSet::new();
                    t.nodes.retain(|n| seen.insert(*n));
                }
                e.nodes.truncate(1);
                e.nodes
                    .extend(terms.iter().flat_map(|t| t.nodes.iter().copied()));
            }
            _ => {}
        }
    }
    remove_elements(model, &dead);
    for set in model.constraint_sets.values_mut() {
        let mut unique: Vec<Spc> = Vec::with_capacity(set.spcs.len());
        let mut seen: HashMap<Id, Vec<usize>> = HashMap::new();
        for spc in set.spcs.drain(..) {
            let same = seen.entry(spc.node).or_default();
            if !same.iter().any(|&i| unique[i] == spc) {
                same.push(unique.len());
                unique.push(spc);
            }
        }
        set.spcs = unique;
        for eq in &mut set.equations {
            let mut terms: Vec<(Id, u8, f64)> = Vec::with_capacity(eq.terms.len());
            let mut combined = false;
            for &(node, dof, k) in &eq.terms {
                match terms.iter_mut().find(|t| t.0 == node && t.1 == dof) {
                    Some(t) => {
                        t.2 += k;
                        combined = true;
                    }
                    None => terms.push((node, dof, k)),
                }
            }
            if combined {
                terms.retain(|t| t.2 != 0.0);
                eq.terms = terms;
            }
        }
        set.equations.retain(|e| !e.terms.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{block, element, every_variant_model};
    use crate::validate::validate;

    fn errors(model: &Model) -> Vec<crate::validate::Issue> {
        validate(model)
    }

    #[test]
    fn next_ids() {
        let mut m = every_variant_model();
        assert_eq!(next_node_id(&m), m.nodes.keys().max().unwrap() + 1);
        assert_eq!(next_load_set_id(&m), 3);
        assert_eq!(next_element_id(&Model::default()), 1);
        m.groups.insert(Id::MAX, Group::default());
        assert_eq!(next_group_id(&m), 2);
    }

    #[test]
    fn renumbering_keeps_the_model_valid() {
        let original = every_variant_model();
        let mut m = original.clone();
        let nodes = renumber_nodes(&mut m, 1000, 10).unwrap();
        let elements = renumber_elements(&mut m, 500, 3).unwrap();
        assert_eq!(errors(&m), vec![]);
        assert_eq!(nodes.len(), original.nodes.len());
        for (old, e) in &original.elements {
            let new = &m.elements[&elements[old]];
            assert_eq!(new.id, elements[old]);
            assert!(e
                .nodes
                .iter()
                .map(|n| nodes[n])
                .eq(new.nodes.iter().copied()));
        }
        // Renumbering back restores the original when it was consecutive.
        let first = *original.nodes.keys().next().unwrap();
        renumber_nodes(&mut m, first, 1).unwrap();
        renumber_elements(&mut m, 1, 1).unwrap();
        assert_eq!(m, original);
    }

    #[test]
    fn renumbering_refuses_bad_input_without_changes() {
        let mut m = block([1, 1, 1], [1.0; 3]);
        assert_eq!(
            renumber_nodes(&mut m, 0, 1),
            Err(RenumberError::ZeroStartOrStep)
        );
        assert_eq!(
            renumber_nodes(&mut m, Id::MAX, 1),
            Err(RenumberError::Overflow)
        );
        m.groups.insert(
            1,
            Group {
                id: 1,
                nodes: [100].into(),
                ..Default::default()
            },
        );
        let before = m.clone();
        assert_eq!(
            renumber_nodes(&mut m, 100, 1),
            Err(RenumberError::DanglingReference(100))
        );
        assert_eq!(m, before);
    }

    #[test]
    fn deleting_refuses_then_cascades() {
        let original = every_variant_model();
        let mut m = original.clone();
        let node = m.elements[&1].nodes[0];
        let users = node_users(&m, node);
        assert!(users.contains(&1));
        let refused = delete_nodes(&mut m, &[node], false).unwrap_err();
        assert!(
            refused
                .users
                .contains(&EntityRef::new(EntityKind::Element, 1)),
            "{refused}"
        );
        assert_eq!(m, original);
        delete_nodes(&mut m, &[node], true).unwrap();
        assert!(!m.nodes.contains_key(&node));
        assert_eq!(errors(&m), vec![]);

        // Deleting every node one at a time never leaves a dangling reference.
        let mut m = original.clone();
        for id in original.nodes.keys() {
            delete_nodes(&mut m, &[*id], true).unwrap();
            assert_eq!(errors(&m), vec![], "after deleting node {id}");
        }
        assert!(m.nodes.is_empty() && m.elements.is_empty());

        let mut m = original.clone();
        let ids: Vec<Id> = m.elements.keys().copied().collect();
        assert!(delete_elements(&mut m, &ids, false).is_err());
        delete_elements(&mut m, &ids, true).unwrap();
        assert_eq!(errors(&m), vec![]);
    }

    #[test]
    fn a_deleted_orientation_node_becomes_a_vector() {
        let mut m = Model::default();
        for (id, xyz) in [(1, [0.0; 3]), (2, [1.0, 0.0, 0.0]), (3, [0.0, 2.0, 0.0])] {
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Default::default()
                },
            );
        }
        let mut bar = element(1, ElementKind::Bar, &[1, 2]);
        bar.extra = ElementExtra::Line {
            orient: Orient::Node(3),
            offset_a: [0.0; 3],
            offset_b: [0.0; 3],
            pins_a: Dofs::NONE,
            pins_b: Dofs::NONE,
        };
        m.elements.insert(1, bar);
        assert!(delete_nodes(&mut m, &[3], false).is_err());
        delete_nodes(&mut m, &[3], true).unwrap();
        assert!(
            matches!(&m.elements[&1].extra, ElementExtra::Line { orient: Orient::Vector(v), .. } if *v == [0.0, 2.0, 0.0])
        );
    }

    #[test]
    fn properties_and_materials() {
        let mut m = block([1, 1, 1], [1.0; 3]);
        let e = delete_material(&mut m, 1, false).unwrap_err();
        assert_eq!(e.users, vec![EntityRef::new(EntityKind::Property, 1)]);
        let e = delete_property(&mut m, 1, false).unwrap_err();
        assert_eq!(e.users, vec![EntityRef::new(EntityKind::Element, 1)]);
        delete_material(&mut m, 1, true).unwrap();
        assert!(matches!(
            m.properties[&1].data,
            PropertyData::Solid { mid: 0, .. }
        ));
        delete_property(&mut m, 1, true).unwrap();
        assert_eq!(m.elements[&1].pid, 0);
        assert!(m.properties.is_empty() && m.materials.is_empty());
    }

    #[test]
    fn merging_two_blocks() {
        // Two unit cubes sharing a face, each with its own nodes.
        let mut m = block([1, 1, 1], [1.0; 3]);
        let other = block([1, 1, 1], [1.0; 3]);
        for (id, n) in &other.nodes {
            let mut n = n.clone();
            n.id = id + 100;
            n.xyz[0] += 1.0 + 1e-9;
            m.nodes.insert(n.id, n);
        }
        let mut e = other.elements[&1].clone();
        e.id = 2;
        e.nodes.iter_mut().for_each(|n| *n += 100);
        m.elements.insert(2, e);
        let shared = m.elements[&2].nodes[0];
        m.nodes.get_mut(&shared).unwrap().permanent_spc = Dofs::TRANSLATIONS;
        let mut tie = element(3, ElementKind::Rigid, &[m.elements[&1].nodes[1], shared]);
        tie.extra = ElementExtra::Rigid {
            dependent_dofs: Dofs::ALL,
            alpha: 0.0,
        };
        m.elements.insert(3, tie);

        let mut high = m.clone();
        assert_eq!(merge_coincident_nodes(&mut m, 1e-12, true), 0);
        assert_eq!(merge_coincident_nodes(&mut m, 1e-6, true), 4);
        assert_eq!(m.nodes.len(), 12);
        assert!(!m.nodes.contains_key(&shared));
        assert_eq!(
            m.nodes[&m.elements[&1].nodes[1]].permanent_spc,
            Dofs::TRANSLATIONS
        );
        // The rigid tie between the two merged nodes has nothing left to do.
        assert!(!m.elements.contains_key(&3));
        assert_eq!(errors(&m), vec![]);
        assert_eq!(crate::topology::free_faces(&m).len(), 10);

        assert_eq!(merge_coincident_nodes(&mut high, 1e-6, false), 4);
        assert!(high.nodes.contains_key(&shared));
        assert_eq!(errors(&high), vec![]);
    }

    #[test]
    fn merging_does_not_chain() {
        let mut m = Model::default();
        for (id, x) in [(1, 0.0), (2, 0.9), (3, 1.8)] {
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz: [x, 0.0, 0.0],
                    ..Default::default()
                },
            );
        }
        assert_eq!(merge_coincident_nodes(&mut m, 1.0, true), 1);
        assert_eq!(m.nodes.keys().copied().collect::<Vec<_>>(), vec![1, 3]);
    }
}
