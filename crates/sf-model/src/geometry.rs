//! Loads and constraints applied to geometry, turned into ones on nodes and
//! elements. Deck writers call [`Model::expand_geometry`] first, so what is
//! exported and solved carries them.

use crate::{Dofs, ElementKind, Id, Load, Model, Spc, V3};
use sf_geom::{GeoLoadKind, Target};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Each node with the length or area it carries.
type Weights = BTreeMap<Id, f64>;

fn edge(a: Id, b: Id) -> (Id, Id) {
    (a.min(b), a.max(b))
}

fn distance(a: V3, b: V3) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

struct Lookup<'a> {
    model: &'a Model,
    positions: BTreeMap<Id, V3>,
    /// Midside node of each element edge that has one.
    midsides: BTreeMap<(Id, Id), Id>,
}

impl<'a> Lookup<'a> {
    fn new(model: &'a Model) -> Self {
        let mut midsides = BTreeMap::new();
        for e in model.elements.values() {
            if !matches!(
                e.kind,
                ElementKind::Tria6
                    | ElementKind::Quad8
                    | ElementKind::Tetra10
                    | ElementKind::Penta15
                    | ElementKind::Hexa20
            ) {
                continue;
            }
            for ring in e.kind.face_rings() {
                for k in (0..ring.len()).step_by(2) {
                    let node = |i: usize| ring.get(i % ring.len()).and_then(|&j| e.nodes.get(j));
                    if let (Some(&a), Some(&m), Some(&b)) = (node(k), node(k + 1), node(k + 2)) {
                        midsides.insert(edge(a, b), m);
                    }
                }
            }
        }
        Lookup {
            model,
            positions: model.node_positions(),
            midsides,
        }
    }

    /// Adds the consistent nodal shares of a uniform load on a face given in
    /// ring order (corner, midside, corner, ... when `quadratic`).
    fn share(&self, ring: &[Id], quadratic: bool, out: &mut Weights) {
        let step = if quadratic { 2 } else { 1 };
        let p: Vec<V3> = ring
            .iter()
            .step_by(step)
            .filter_map(|n| self.positions.get(n).copied())
            .collect();
        let corners = ring.len().div_ceil(step);
        if p.len() != corners || corners < 3 {
            return;
        }
        let mut n = [0.0; 3];
        for i in 1..corners - 1 {
            let u: V3 = std::array::from_fn(|k| p[i][k] - p[0][k]);
            let v: V3 = std::array::from_fn(|k| p[i + 1][k] - p[0][k]);
            n[0] += u[1] * v[2] - u[2] * v[1];
            n[1] += u[2] * v[0] - u[0] * v[2];
            n[2] += u[0] * v[1] - u[1] * v[0];
        }
        let area = 0.5 * distance([0.0; 3], n);
        let (corner, mid) = match (quadratic, corners) {
            (true, 3) => (0.0, 1.0 / 3.0),
            (true, 4) => (-1.0 / 12.0, 1.0 / 3.0),
            _ => (1.0 / corners as f64, 0.0),
        };
        for (i, &node) in ring.iter().enumerate() {
            let share = if i % step == 0 { corner } else { mid };
            *out.entry(node).or_default() += share * area;
        }
    }

    /// The nodes of a target and the length or area each carries; `None` when
    /// it has no mesh.
    fn weights(&self, target: Target) -> Option<Weights> {
        let links = &self.model.geometry.mesh;
        let mut out = Weights::new();
        match target {
            Target::Point(p) => {
                let n = *links.points.get(&p)?;
                if self.positions.contains_key(&n) {
                    out.insert(n, 1.0);
                }
            }
            Target::Curve(c) => {
                let nodes = &links.curves.get(&c)?.nodes;
                for pair in nodes.windows(2) {
                    let (Some(&a), Some(&b)) =
                        (self.positions.get(&pair[0]), self.positions.get(&pair[1]))
                    else {
                        continue;
                    };
                    let l = distance(a, b);
                    match self.midsides.get(&edge(pair[0], pair[1])) {
                        Some(&m) => {
                            *out.entry(pair[0]).or_default() += l / 6.0;
                            *out.entry(m).or_default() += l * 4.0 / 6.0;
                            *out.entry(pair[1]).or_default() += l / 6.0;
                        }
                        None => {
                            *out.entry(pair[0]).or_default() += l / 2.0;
                            *out.entry(pair[1]).or_default() += l / 2.0;
                        }
                    }
                }
            }
            Target::Surface(s) => {
                let mesh = links.surfaces.get(&s)?;
                // Shell elements on the surface.
                for id in &mesh.elements {
                    let Some(e) = self.model.elements.get(id) else {
                        continue;
                    };
                    let corners = e.kind.corner_count();
                    let mids = e.nodes.len().saturating_sub(corners);
                    let ring: Vec<Id> = (0..corners)
                        .flat_map(|i| {
                            let mid = (i < mids).then(|| e.nodes.get(corners + i)).flatten();
                            e.nodes.get(i).into_iter().chain(mid)
                        })
                        .copied()
                        .collect();
                    self.share(&ring, mids > 0, &mut out);
                }
                // Faces of solid elements lying on the surface.
                for f in &mesh.faces {
                    let Some(e) = self.model.elements.get(&f.element) else {
                        continue;
                    };
                    let Some(face) = e.kind.face_rings().get(usize::from(f.face)) else {
                        continue;
                    };
                    let ring: Vec<Id> = face
                        .iter()
                        .filter_map(|&i| e.nodes.get(i).copied())
                        .collect();
                    let quadratic = face.len() > e.kind.faces()[usize::from(f.face)].len();
                    self.share(&ring, quadratic, &mut out);
                }
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

impl Model {
    /// The model with every load and constraint on geometry added to its load
    /// and constraint sets, and notes on those that could not be. The model
    /// itself is returned when there are none.
    pub fn expand_geometry(&self) -> (Cow<'_, Model>, Vec<String>) {
        let g = &self.geometry;
        if g.loads.is_empty() && g.constraints.is_empty() {
            return (Cow::Borrowed(self), Vec::new());
        }
        let look = Lookup::new(self);
        let mut out = self.clone();
        let mut notes = Vec::new();
        for l in &g.loads {
            let Some(set) = out.load_sets.get_mut(&l.set) else {
                notes.push(format!(
                    "Load on {}: load set {} does not exist; not applied.",
                    l.target, l.set
                ));
                continue;
            };
            let Some(weights) = look.weights(l.target) else {
                notes.push(format!(
                    "Load on {}: it is not meshed; not applied.",
                    l.target
                ));
                continue;
            };
            let total: f64 = weights.values().sum();
            let scaled = |v: V3, f: f64| v.map(|x| x * f);
            match l.kind {
                GeoLoadKind::Pressure(pressure) => match l.target {
                    Target::Surface(s) => {
                        let elements = g.mesh.surfaces.get(&s).map(|m| &m.elements);
                        for &element in elements.into_iter().flatten() {
                            if self.elements.contains_key(&element) {
                                set.loads.push(Load::Pressure {
                                    element,
                                    pressure,
                                    face: None,
                                    direction: None,
                                });
                            }
                        }
                        for f in g.mesh.surfaces.get(&s).into_iter().flat_map(|m| &m.faces) {
                            let Some(e) = self.elements.get(&f.element) else {
                                continue;
                            };
                            // A corner of the face and the node opposite it
                            // name the face, as PLOAD4 does.
                            let faces = e.kind.faces();
                            let Some(corners) = faces.get(usize::from(f.face)) else {
                                continue;
                            };
                            let off = match corners.len() {
                                3 => (0..e.kind.corner_count()).find(|i| !corners.contains(i)),
                                _ => corners.get(2).copied(),
                            };
                            let pair = corners
                                .first()
                                .and_then(|&a| Some((*e.nodes.get(a)?, *e.nodes.get(off?)?)));
                            if let Some(pair) = pair {
                                set.loads.push(Load::Pressure {
                                    element: f.element,
                                    pressure,
                                    face: Some(pair),
                                    direction: None,
                                });
                            }
                        }
                    }
                    _ => notes.push(format!(
                        "Pressure on {}: pressure needs a surface; not applied.",
                        l.target
                    )),
                },
                GeoLoadKind::ForcePerLength(_) if !matches!(l.target, Target::Curve(_)) => {
                    notes.push(format!(
                        "Force per length on {}: it needs a curve; not applied.",
                        l.target
                    ));
                }
                GeoLoadKind::ForceTotal(_) if total <= 0.0 || !total.is_finite() => {
                    notes.push(format!(
                        "Total force on {}: its mesh has no size; not applied.",
                        l.target
                    ));
                }
                kind => {
                    for (&node, &w) in &weights {
                        set.loads.push(match kind {
                            GeoLoadKind::ForceTotal(v) => Load::Force {
                                node,
                                cs: 0,
                                vector: scaled(v, w / total),
                            },
                            GeoLoadKind::ForcePerLength(v) => Load::Force {
                                node,
                                cs: 0,
                                vector: scaled(v, w),
                            },
                            GeoLoadKind::ForcePerNode(vector) => Load::Force {
                                node,
                                cs: 0,
                                vector,
                            },
                            GeoLoadKind::MomentPerNode(vector) => Load::Moment {
                                node,
                                cs: 0,
                                vector,
                            },
                            GeoLoadKind::Temperature(temperature) => {
                                Load::NodalTemperature { node, temperature }
                            }
                            GeoLoadKind::Pressure(_) => continue,
                        });
                    }
                }
            }
        }
        let mut conflicts = BTreeSet::new();
        for c in &g.constraints {
            let Some(set) = out.constraint_sets.get_mut(&c.set) else {
                notes.push(format!(
                    "Constraint on {}: constraint set {} does not exist; not applied.",
                    c.target, c.set
                ));
                continue;
            };
            let Some(weights) = look.weights(c.target) else {
                notes.push(format!(
                    "Constraint on {}: it is not meshed; not applied.",
                    c.target
                ));
                continue;
            };
            let mut at: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
            for (i, s) in set.spcs.iter().enumerate() {
                at.entry(s.node).or_default().push(i);
            }
            for &node in weights.keys() {
                let mut dofs = c.dofs & 0b11_1111;
                // Where two targets share a node, each dof is constrained once.
                for &i in at.get(&node).into_iter().flatten() {
                    let other = &set.spcs[i];
                    if other.dofs.0 & dofs != 0 && other.value != c.value {
                        conflicts.insert(node);
                    }
                    dofs &= !other.dofs.0;
                }
                if dofs != 0 {
                    set.spcs.push(Spc {
                        node,
                        dofs: Dofs(dofs),
                        value: c.value,
                    });
                }
            }
        }
        if let Some(first) = conflicts.first() {
            notes.push(format!(
                "Constraints on geometry give {} node(s) two different enforced values (first: node {first}); the first was kept.",
                conflicts.len()
            ));
        }
        out.geometry.loads.clear();
        out.geometry.constraints.clear();
        (Cow::Owned(out), notes)
    }
}
