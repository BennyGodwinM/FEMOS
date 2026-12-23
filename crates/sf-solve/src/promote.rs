//! Solving linear shells as quadratic ones: a temporary copy of the model with
//! midside nodes, and the way back from its results to the original nodes.
//!
//! The user's model is never touched. Pressures stay on their element, nodal
//! loads stay on the corner nodes, and a degree of freedom held on both ends of
//! an edge is held on its midside node too (`sf_mesh::refine::to_quadratic`).

use std::collections::{BTreeMap, BTreeSet};

use sf_mesh::refine::to_quadratic;
use sf_mesh::IdRules;
use sf_model::results::names;
use sf_model::{ElementKind, Id, Location, Model, OutputVector, Quantity, ResultSet, Results};

use crate::Error;

/// What `SolutionOptions::quadratic_shells == None` means. The evidence is in
/// `docs/BENCHMARKS.md`.
pub const QUADRATIC_SHELLS_DEFAULT: bool = true;

/// The copy of a model that is solved in place of it.
#[derive(Clone, Debug)]
pub struct Converted {
    /// The model with quadratic shells. Element ids and the original node ids
    /// are those of the source.
    pub model: Model,
    /// Shells that became quadratic.
    pub shells: usize,
    /// Each new midside node and the two ends of its edge.
    midsides: BTreeMap<Id, (Id, Id)>,
    pub warnings: Vec<String>,
}

fn is_linear_shell(kind: ElementKind, nodes: usize) -> bool {
    matches!(kind, ElementKind::Tria3 | ElementKind::Quad4) && kind.node_count() == Some(nodes)
}

/// The copy with every linear shell made quadratic; `None` when there is none.
pub(crate) fn promote(model: &Model) -> Result<Option<Converted>, Error> {
    let shells: Vec<Id> = model
        .elements
        .values()
        .filter(|e| is_linear_shell(e.kind, e.nodes.len()))
        .map(|e| e.id)
        .collect();
    if shells.is_empty() {
        return Ok(None);
    }
    let mut copy = model.clone();
    let (report, promotion) = to_quadratic(&mut copy, Some(&shells), &IdRules::default())
        .map_err(|e| Error::Deck(format!("shells cannot be made quadratic: {e}")))?;
    let new: BTreeSet<Id> = report.created_nodes.iter().copied().collect();
    let midsides: BTreeMap<Id, (Id, Id)> = promotion
        .edges
        .iter()
        .filter(|(_, _, m)| new.contains(m))
        .map(|&(a, b, m)| (m, (a, b)))
        .collect();
    let mut warnings = report.warnings;
    let edges: BTreeSet<(Id, Id)> = promotion.edges.iter().map(|&(a, b, _)| (a, b)).collect();
    let lines = model
        .elements
        .values()
        .filter(|e| {
            matches!(
                e.kind,
                ElementKind::Bar | ElementKind::Beam | ElementKind::Rod
            )
        })
        .filter(|e| match (e.nodes.first(), e.nodes.get(1)) {
            (Some(&a), Some(&b)) => edges.contains(&(a.min(b), a.max(b))),
            _ => false,
        })
        .count();
    if lines > 0 {
        warnings.push(format!(
            "{lines} line element(s) lie along edges of quadratic shells; they join the corner nodes only"
        ));
    }
    let frames_differ = midsides
        .values()
        .filter(|(a, b)| {
            let cs = |n: &Id| model.nodes.get(n).map_or(0, |n| n.out_cs);
            cs(a) != cs(b)
        })
        .count();
    if frames_differ > 0 {
        warnings.push(format!(
            "{frames_differ} midside node(s) lie between ends with different output systems; check their constraints"
        ));
    }
    Ok(Some(Converted {
        model: copy,
        shells: shells.len(),
        midsides,
        warnings,
    }))
}

/// Forces add up, so a midside value goes half to each end; anything else at a
/// midside node is dropped and the corner values stand.
fn additive(quantity: Quantity) -> bool {
    matches!(
        quantity,
        Quantity::ConstraintForce
            | Quantity::ConstraintMoment
            | Quantity::AppliedForce
            | Quantity::AppliedMoment
    )
}

const TOTALS: [[&str; 4]; 2] = [
    [names::CF1, names::CF2, names::CF3, names::CF_TOTAL],
    [names::CM1, names::CM2, names::CM3, names::CM_TOTAL],
];

impl Converted {
    fn restore_vector(&self, vector: &mut OutputVector) {
        if vector.location != Location::Node {
            return;
        }
        let share = additive(vector.quantity);
        let mut kept: BTreeMap<Id, f64> = BTreeMap::new();
        for (&id, &value) in vector.ids.iter().zip(&vector.values) {
            match self.midsides.get(&id) {
                Some(&(a, b)) if share => {
                    *kept.entry(a).or_default() += 0.5 * value;
                    *kept.entry(b).or_default() += 0.5 * value;
                }
                Some(_) => {}
                None => *kept.entry(id).or_default() += value,
            }
        }
        (vector.ids, vector.values) = kept.into_iter().unzip();
    }

    fn restore_totals(set: &mut ResultSet) {
        for [x, y, z, total] in TOTALS {
            let parts: Option<Vec<OutputVector>> =
                [x, y, z].iter().map(|n| set.vector(n).cloned()).collect();
            let Some(parts) = parts else { continue };
            if let Some(t) = set.vectors.iter_mut().find(|v| v.name == total) {
                t.values = t
                    .ids
                    .iter()
                    .map(|&id| {
                        parts
                            .iter()
                            .map(|p| p.get(id).unwrap_or(0.0).powi(2))
                            .sum::<f64>()
                            .sqrt()
                    })
                    .collect();
            }
        }
    }

    /// Brings results of the copy back onto the original nodes.
    pub fn restore(&self, results: &mut Results) {
        for set in &mut results.sets {
            for vector in &mut set.vectors {
                self.restore_vector(vector);
            }
            Self::restore_totals(set);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{ConstraintSet, Dofs, Element, ElementExtra, Load, LoadSet, Node, Spc};

    /// One unit quadrilateral, its x = 0 edge held, a force on node 2.
    fn plate() -> Model {
        let mut m = Model::default();
        for (id, xyz) in [
            (1, [0.0, 0.0, 0.0]),
            (2, [1.0, 0.0, 0.0]),
            (3, [1.0, 1.0, 0.0]),
            (4, [0.0, 1.0, 0.0]),
        ] {
            let node = Node {
                id,
                xyz,
                ..Node::default()
            };
            m.nodes.insert(id, node);
        }
        m.elements.insert(
            7,
            Element {
                id: 7,
                kind: ElementKind::Quad4,
                pid: 1,
                nodes: vec![1, 2, 3, 4],
                extra: ElementExtra::None,
            },
        );
        let held = |node| Spc {
            node,
            dofs: Dofs::ALL,
            value: 0.0,
        };
        m.constraint_sets.insert(
            1,
            ConstraintSet {
                id: 1,
                spcs: vec![held(1), held(4)],
                ..ConstraintSet::default()
            },
        );
        m.load_sets.insert(
            1,
            LoadSet {
                id: 1,
                title: String::new(),
                loads: vec![
                    Load::Force {
                        node: 2,
                        cs: 0,
                        vector: [0.0, 0.0, 1.0],
                    },
                    Load::Pressure {
                        element: 7,
                        pressure: 2.0,
                        face: None,
                        direction: None,
                    },
                ],
            },
        );
        m
    }

    #[test]
    fn midside_nodes_take_the_shared_constraints_and_nothing_else_moves() {
        let model = plate();
        let before = model.clone();
        let c = promote(&model).ok().flatten().unwrap_or_else(|| panic!());
        assert_eq!(model, before);
        assert_eq!((c.shells, c.midsides.len()), (1, 4));
        assert_eq!(c.model.elements[&7].kind, ElementKind::Quad8);
        assert_eq!(c.model.load_sets, model.load_sets);
        let held: BTreeSet<Id> = c.model.constraint_sets[&1]
            .spcs
            .iter()
            .map(|s| s.node)
            .collect();
        let edge = c
            .midsides
            .iter()
            .find(|(_, &ends)| ends == (1, 4))
            .map(|(&m, _)| m)
            .unwrap_or_else(|| panic!());
        assert_eq!(held, BTreeSet::from([1, 4, edge]));
        // Nothing to promote the second time.
        assert!(promote(&c.model).ok().flatten().is_none());
    }

    #[test]
    fn midside_forces_go_to_the_ends_and_other_values_are_dropped() {
        let model = plate();
        let c = promote(&model).ok().flatten().unwrap_or_else(|| panic!());
        let edge = c
            .midsides
            .iter()
            .find(|(_, &ends)| ends == (1, 4))
            .map(|(&m, _)| m)
            .unwrap_or_else(|| panic!());
        let vector = |name: &str, quantity, values: [f64; 3]| OutputVector {
            name: name.into(),
            quantity,
            location: Location::Node,
            ids: vec![1, 4, edge],
            values: values.to_vec(),
        };
        let force = Quantity::ConstraintForce;
        let mut results = Results {
            sets: vec![ResultSet {
                title: String::new(),
                subcase: 1,
                kind: sf_model::ResultKind::Static,
                vectors: vec![
                    vector(names::CF1, force, [3.0, 0.0, 0.0]),
                    vector(names::CF2, force, [0.0, 0.0, 0.0]),
                    vector(names::CF3, force, [0.0, 0.0, 8.0]),
                    vector(names::CF_TOTAL, force, [3.0, 0.0, 8.0]),
                    vector(names::T3, Quantity::Displacement, [1.0, 2.0, 9.0]),
                ],
                provenance: None,
                grid_forces: Vec::new(),
            }],
        };
        c.restore(&mut results);
        let set = &results.sets[0];
        let get = |n: &str| set.vector(n).map(|v| (v.ids.clone(), v.values.clone()));
        assert_eq!(get(names::CF3), Some((vec![1, 4], vec![4.0, 4.0])));
        assert_eq!(get(names::CF_TOTAL), Some((vec![1, 4], vec![5.0, 4.0])));
        assert_eq!(get(names::T3), Some((vec![1, 4], vec![1.0, 2.0])));
    }
}
