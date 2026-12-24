//! Merging coincident nodes: a plan that can be looked at first, then applied.
//! Spatial hashing keeps it near linear in the number of nodes.

use crate::vec::dist;
use crate::{invalid, Geo, Report, Result};
use sf_model::*;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Keep {
    #[default]
    Lowest,
    Highest,
}

/// What to do when two coincident nodes are constrained differently.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum ConstraintRule {
    /// Merge; the kept node carries both sets of constraints.
    #[default]
    Combine,
    /// Leave such pairs apart.
    KeepApart,
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct MergeOptions {
    /// Nodes no farther apart than this are coincident.
    pub tolerance: f64,
    pub keep: Keep,
    /// Only these nodes (all when `None`).
    pub nodes: Option<Vec<Id>>,
    /// Leave apart nodes with different displacement coordinate systems.
    pub same_output_cs: bool,
    pub constraints: ConstraintRule,
    /// Leave apart nodes that a constraint equation ties together.
    pub keep_equation_pairs: bool,
    /// Leave apart nodes of one element (zero-length springs and fasteners).
    pub keep_element_pairs: bool,
}

impl Default for MergeOptions {
    fn default() -> Self {
        MergeOptions {
            tolerance: 1e-3,
            keep: Keep::Lowest,
            nodes: None,
            same_output_cs: true,
            constraints: ConstraintRule::Combine,
            keep_equation_pairs: true,
            keep_element_pairs: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MergePair {
    pub keep: Id,
    pub remove: Id,
    pub distance: f64,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct MergePlan {
    pub pairs: Vec<MergePair>,
    /// Coincident pairs left apart, with the reason (the first hundred).
    pub skipped: Vec<(Id, Id, &'static str)>,
    pub skipped_count: usize,
}

const SKIPPED_SHOWN: usize = 100;

type Cell = [i64; 3];

/// Points sorted by cell, with each cell's run in a hash map.
struct Grid {
    size: f64,
    items: Vec<(Cell, u32)>,
    runs: HashMap<Cell, (u32, u32)>,
}

impl Grid {
    fn new(points: &[(Id, V3)], tol: f64) -> Grid {
        let extent = points
            .iter()
            .flat_map(|(_, p)| p)
            .fold(0.0_f64, |m, v| m.max(v.abs()));
        // Cells at least twice the tolerance, so only the nearer neighbour in
        // each direction can hold a match.
        let size = (2.0 * tol).max(extent * 1e-7);
        let size = if size > 0.0 && size.is_finite() {
            size
        } else {
            1.0
        };
        let mut items: Vec<(Cell, u32)> = points
            .iter()
            .zip(0u32..)
            .map(|((_, p), i)| (p.map(|v| (v / size).floor() as i64), i))
            .collect();
        items.sort_unstable();
        let mut runs = HashMap::with_capacity(items.len());
        let mut start = 0u32;
        for run in items.chunk_by(|a, b| a.0 == b.0) {
            let end = start + run.len() as u32;
            if let Some(first) = run.first() {
                runs.insert(first.0, (start, end));
            }
            start = end;
        }
        Grid { size, items, runs }
    }

    /// Calls `f` with the index of every point that might be near `p`.
    fn near(&self, p: V3, mut f: impl FnMut(usize)) {
        let t = p.map(|v| v / self.size);
        let c = t.map(|v| v.floor() as i64);
        let step: [i64; 3] = [0, 1, 2].map(|a| if t[a] - t[a].floor() < 0.5 { -1 } else { 1 });
        for dx in [0, step[0]] {
            for dy in [0, step[1]] {
                for dz in [0, step[2]] {
                    let key = [
                        c[0].saturating_add(dx),
                        c[1].saturating_add(dy),
                        c[2].saturating_add(dz),
                    ];
                    if let Some(&(a, b)) = self.runs.get(&key) {
                        for &(_, i) in self.items.get(a as usize..b as usize).unwrap_or(&[]) {
                            f(i as usize);
                        }
                    }
                }
            }
        }
    }
}

fn element_refs(e: &Element) -> impl Iterator<Item = Id> + '_ {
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

/// Which nodes would merge. The model is not touched.
pub fn plan(model: &Model, opts: &MergeOptions) -> Result<MergePlan> {
    let tol = opts.tolerance;
    if !(tol.is_finite() && tol >= 0.0) {
        return invalid("the tolerance must be a number, zero or more");
    }
    let geo = Geo::new(model);
    let mut points: Vec<(Id, V3)> = Vec::with_capacity(model.nodes.len());
    match &opts.nodes {
        None => {
            for (&id, n) in &model.nodes {
                if let Some(p) = geo
                    .frames
                    .point_to_basic(n.cs, n.xyz)
                    .filter(|p| p.iter().all(|v| v.is_finite()))
                {
                    points.push((id, p));
                }
            }
        }
        Some(list) => {
            let mut list = list.clone();
            list.sort_unstable();
            list.dedup();
            for id in list {
                points.push((id, geo.pos(model, id)?));
            }
        }
    }
    let grid = Grid::new(&points, tol);

    // Only nodes with a neighbour need any further bookkeeping.
    let mut close: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, &(_, p)) in points.iter().enumerate() {
        let mut near = Vec::new();
        grid.near(p, |j| {
            if j != i && points.get(j).is_some_and(|&(_, q)| dist(p, q) <= tol) {
                near.push(j);
            }
        });
        if !near.is_empty() {
            near.sort_unstable();
            close.push((i, near));
        }
    }
    let mut out = MergePlan::default();
    if close.is_empty() {
        return Ok(out);
    }
    let involved: HashSet<Id> = close
        .iter()
        .filter_map(|(i, _)| points.get(*i).map(|p| p.0))
        .collect();
    let mut owners: HashMap<Id, Vec<Id>> = HashMap::new();
    if opts.keep_element_pairs {
        for (&eid, e) in &model.elements {
            for n in element_refs(e) {
                if involved.contains(&n) {
                    owners.entry(n).or_default().push(eid);
                }
            }
        }
    }
    let mut equations: HashMap<Id, Vec<(Id, usize)>> = HashMap::new();
    let mut spcs: HashMap<Id, Vec<(Id, u8, u64)>> = HashMap::new();
    for (&sid, set) in &model.constraint_sets {
        if opts.keep_equation_pairs {
            for (k, q) in set.equations.iter().enumerate() {
                for t in &q.terms {
                    if involved.contains(&t.0) {
                        equations.entry(t.0).or_default().push((sid, k));
                    }
                }
            }
        }
        if opts.constraints == ConstraintRule::KeepApart {
            for c in &set.spcs {
                if involved.contains(&c.node) {
                    spcs.entry(c.node)
                        .or_default()
                        .push((sid, c.dofs.0, c.value.to_bits()));
                }
            }
        }
    }
    for v in spcs.values_mut() {
        v.sort_unstable();
    }
    fn share<T: PartialEq>(map: &HashMap<Id, Vec<T>>, a: Id, b: Id) -> bool {
        match (map.get(&a), map.get(&b)) {
            (Some(x), Some(y)) => x.iter().any(|v| y.contains(v)),
            _ => false,
        }
    }
    let why_not = |a: Id, b: Id| -> Option<&'static str> {
        let (na, nb) = (model.nodes.get(&a)?, model.nodes.get(&b)?);
        if opts.same_output_cs && na.out_cs != nb.out_cs {
            return Some("different displacement systems");
        }
        if share(&owners, a, b) {
            return Some("both in one element");
        }
        if share(&equations, a, b) {
            return Some("tied by a constraint equation");
        }
        if opts.constraints == ConstraintRule::KeepApart {
            let empty = Vec::new();
            let (x, y) = (
                spcs.get(&a).unwrap_or(&empty),
                spcs.get(&b).unwrap_or(&empty),
            );
            if x != y || na.permanent_spc != nb.permanent_spc {
                return Some("constrained differently");
            }
        }
        None
    };

    if opts.keep == Keep::Highest {
        close.reverse();
    }
    // Greedy from the preferred end: a keeper takes what is within the
    // tolerance of itself, so merging never chains farther than that.
    let mut removed: HashSet<usize> = HashSet::new();
    let mut kept: HashSet<usize> = HashSet::new();
    for (i, near) in &close {
        if removed.contains(i) {
            continue;
        }
        let Some(&(keeper, p)) = points.get(*i) else {
            continue;
        };
        kept.insert(*i);
        let mut cluster = vec![keeper];
        for j in near {
            if removed.contains(j) || kept.contains(j) {
                continue;
            }
            let Some(&(other, q)) = points.get(*j) else {
                continue;
            };
            match cluster.iter().find_map(|&m| why_not(m, other)) {
                Some(reason) => {
                    out.skipped_count += 1;
                    if out.skipped.len() < SKIPPED_SHOWN {
                        out.skipped.push((keeper, other, reason));
                    }
                }
                None => {
                    removed.insert(*j);
                    cluster.push(other);
                    out.pairs.push(MergePair {
                        keep: keeper,
                        remove: other,
                        distance: dist(p, q),
                    });
                }
            }
        }
    }
    out.pairs.sort_unstable_by_key(|p| p.remove);
    Ok(out)
}

/// Merges as planned, rewriting every reference to a removed node.
pub fn apply(model: &mut Model, plan: &MergePlan) -> Result<Report> {
    let mut map: HashMap<Id, Id> = HashMap::with_capacity(plan.pairs.len());
    for p in &plan.pairs {
        if p.keep != p.remove
            && model.nodes.contains_key(&p.keep)
            && model.nodes.contains_key(&p.remove)
        {
            map.insert(p.remove, p.keep);
        }
    }
    let keepers: HashSet<Id> = map.values().copied().collect();
    if map.keys().any(|k| keepers.contains(k)) {
        return invalid("the merge plan is out of date; make it again");
    }
    let mut report = Report::default();
    if map.is_empty() {
        return Ok(report);
    }
    for (old, keeper) in &map {
        if let Some(node) = model.nodes.remove(old) {
            if let Some(k) = model.nodes.get_mut(keeper) {
                k.permanent_spc = Dofs(k.permanent_spc.0 | node.permanent_spc.0);
            }
        }
    }
    report.deleted_nodes = map.keys().copied().collect();
    report.deleted_nodes.sort_unstable();
    let touched: HashSet<Id> = map.values().copied().collect();

    let fix = |n: &mut Id| {
        if let Some(&new) = map.get(n) {
            *n = new;
        }
    };
    for (&id, e) in &mut model.elements {
        if !element_refs(e).any(|n| map.contains_key(&n)) {
            continue;
        }
        report.changed_elements.push(id);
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
    for set in model.load_sets.values_mut() {
        let mut temperatures: BTreeMap<Id, f64> = BTreeMap::new();
        let mut conflicting = false;
        set.loads.retain_mut(|l| {
            match l {
                Load::Force { node, .. }
                | Load::Moment { node, .. }
                | Load::RotationalVelocity { node, .. } => fix(node),
                Load::NodalTemperature { node, temperature } => {
                    fix(node);
                    if touched.contains(node) {
                        if let Some(&before) = temperatures.get(node) {
                            conflicting |= before != *temperature;
                            return false;
                        }
                        temperatures.insert(*node, *temperature);
                    }
                }
                Load::EnforcedDisplacement { node, .. } | Load::HeatSource { node, .. } => {
                    fix(node)
                }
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
            true
        });
        if conflicting {
            report.warn(format!(
                "Load set {}: merged nodes had different temperatures; the first was kept.",
                set.id
            ));
        }
    }
    for set in model.constraint_sets.values_mut() {
        set.spcs.iter_mut().for_each(|s| fix(&mut s.node));
        let mut seen: HashMap<Id, Vec<Spc>> = HashMap::new();
        let mut conflicting = false;
        set.spcs.retain(|s| {
            if !touched.contains(&s.node) {
                return true;
            }
            let same = seen.entry(s.node).or_default();
            if same.contains(s) {
                return false;
            }
            conflicting |= same
                .iter()
                .any(|o| o.dofs.0 & s.dofs.0 != 0 && o.value != s.value);
            same.push(s.clone());
            true
        });
        if conflicting {
            report.warn(format!(
                "Constraint set {}: merged nodes had conflicting enforced values; check them.",
                set.id
            ));
        }
        for q in &mut set.equations {
            if !q.terms.iter().any(|t| map.contains_key(&t.0)) {
                continue;
            }
            let mut terms: Vec<(Id, u8, f64)> = Vec::with_capacity(q.terms.len());
            for &(node, dof, k) in &q.terms {
                let node = map.get(&node).copied().unwrap_or(node);
                match terms.iter_mut().find(|t| t.0 == node && t.1 == dof) {
                    Some(t) => t.2 += k,
                    None => terms.push((node, dof, k)),
                }
            }
            terms.retain(|t| t.2 != 0.0);
            q.terms = terms;
        }
        set.equations.retain(|e| !e.terms.is_empty());
    }
    // Geometry remembers which nodes came from it.
    model
        .geometry
        .mesh
        .remap_nodes(|n| map.get(&n).copied().unwrap_or(n));
    for g in model.groups.values_mut() {
        if g.nodes.iter().any(|n| map.contains_key(n)) {
            g.nodes = std::mem::take(&mut g.nodes)
                .into_iter()
                .map(|n| map.get(&n).copied().unwrap_or(n))
                .collect();
        }
    }
    Ok(report)
}
