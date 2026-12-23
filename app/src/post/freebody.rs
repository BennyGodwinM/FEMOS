//! Freebody of a group of elements from a grid point force balance, and the
//! total force and moment through a cut: the section load.
//!
//! The solver's rows say what each element puts on each grid. The force on the
//! freebody at a grid is what balances the group's own elements there, the
//! negated sum of their rows: loads, reactions and the neighbouring elements
//! together. It is zero at a grid inside the group that nothing else touches.

use sf_model::{ForceSource, Id, Model, ResultSet, V3};
use std::collections::{BTreeMap, BTreeSet};

/// What a freebody display is of.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Freebody {
    pub elements: BTreeSet<Id>,
    /// Grids whose forces make the total. Empty takes the cut: the grids the
    /// group shares with other elements.
    pub nodes: BTreeSet<Id>,
}

/// Force and moment on the freebody at one grid.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct NodeForce {
    pub node: Id,
    pub force: V3,
    pub moment: V3,
    /// Part of the total.
    pub summed: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Balance {
    pub forces: Vec<NodeForce>,
    /// The point the total moment is about.
    pub point: V3,
    pub force: V3,
    pub moment: V3,
    pub summed: usize,
    pub notes: Vec<String>,
}

/// Grids of the group that an element outside it uses too.
pub fn cut_nodes(model: &Model, elements: &BTreeSet<Id>) -> BTreeSet<Id> {
    let mut inside = BTreeSet::new();
    let mut outside = BTreeSet::new();
    for e in model.elements.values() {
        let side = if elements.contains(&e.id) {
            &mut inside
        } else {
            &mut outside
        };
        side.extend(e.nodes.iter().copied());
    }
    inside.intersection(&outside).copied().collect()
}

/// The freebody of `fb` in `set`. The moment of the total is about `point`, or
/// the middle of the summed grids.
pub fn balance(
    model: &Model,
    set: &ResultSet,
    fb: &Freebody,
    point: Option<V3>,
) -> Result<Balance, String> {
    if set.grid_forces.is_empty() {
        return Err(
            "this output set has no grid point force balance: tick Grid point forces in the Analysis Manager and run MYSTRAN"
                .into(),
        );
    }
    let mut at: BTreeMap<Id, (V3, V3)> = BTreeMap::new();
    let mut seen: BTreeSet<Id> = BTreeSet::new();
    for row in &set.grid_forces {
        let ForceSource::Element(e) = row.source else {
            continue;
        };
        if !fb.elements.contains(&e) {
            continue;
        }
        seen.insert(e);
        let entry = at.entry(row.node).or_default();
        for i in 0..3 {
            entry.0[i] -= row.force[i];
            entry.1[i] -= row.moment[i];
        }
    }
    if seen.is_empty() {
        return Err("the grid point force balance has no rows for the chosen elements".into());
    }
    let mut notes = Vec::new();
    let missing = fb.elements.len() - seen.len();
    if missing > 0 {
        notes.push(format!(
            "{missing} of the chosen elements have no rows in the balance (rigid and mass elements have none)"
        ));
    }
    let mut summed: BTreeSet<Id> = if fb.nodes.is_empty() {
        cut_nodes(model, &fb.elements)
    } else {
        fb.nodes.clone()
    };
    summed.retain(|n| at.contains_key(n));
    if summed.is_empty() {
        notes.push(
            "the group has no cut: the total is over all of its grids and is zero in equilibrium"
                .into(),
        );
        summed = at.keys().copied().collect();
    }
    let positions = model.node_positions();
    if let Some(n) = at.keys().find(|n| !positions.contains_key(n)) {
        return Err(format!("grid {n} of the force balance is not in the model"));
    }
    let point = point.unwrap_or_else(|| {
        let mut sum = [0.0; 3];
        for p in summed.iter().filter_map(|n| positions.get(n)) {
            for i in 0..3 {
                sum[i] += p[i];
            }
        }
        sum.map(|s| s / summed.len().max(1) as f64)
    });
    let mut force = [0.0; 3];
    let mut moment = [0.0; 3];
    let mut forces = Vec::with_capacity(at.len());
    for (node, (f, m)) in at {
        let in_total = summed.contains(&node);
        if let (true, Some(p)) = (in_total, positions.get(&node)) {
            let r = [p[0] - point[0], p[1] - point[1], p[2] - point[2]];
            let turn = [
                r[1] * f[2] - r[2] * f[1],
                r[2] * f[0] - r[0] * f[2],
                r[0] * f[1] - r[1] * f[0],
            ];
            for i in 0..3 {
                force[i] += f[i];
                moment[i] += m[i] + turn[i];
            }
        }
        forces.push(NodeForce {
            node,
            force: f,
            moment: m,
            summed: in_total,
        });
    }
    Ok(Balance {
        forces,
        point,
        force,
        moment,
        summed: summed.len(),
        notes,
    })
}

/// The lines for the Messages pane and the graphics window.
pub fn lines(b: &Balance, number: impl Fn(f64) -> String) -> Vec<String> {
    let three = |v: V3| v.map(&number).join(", ");
    vec![
        format!("Freebody total over {} grid(s)", b.summed),
        format!("Force ({})", three(b.force)),
        format!("Moment ({}) about ({})", three(b.moment), three(b.point)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The MYSTRAN cantilever of the fixtures: 10 bars of 100 mm, clamped at
    /// x = 0, 100 N in -z at x = 1000.
    fn cantilever() -> (Model, ResultSet) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/beam_cantilever");
        let model = sf_nastran::read_bdf_file(root.join("beam_cantilever.bdf"))
            .map(|i| i.model)
            .unwrap_or_default();
        let (results, _) =
            sf_f06::read_f06_file(root.join("mystran/beam_cantilever.F06"), Some(&model))
                .unwrap_or_default();
        let set = results.sets.into_iter().next();
        assert!(set.is_some());
        (model, set.unwrap_or_else(empty))
    }

    fn empty() -> ResultSet {
        ResultSet {
            title: String::new(),
            subcase: 1,
            kind: sf_model::ResultKind::Static,
            vectors: Vec::new(),
            provenance: None,
            grid_forces: Vec::new(),
        }
    }

    fn close(a: V3, b: V3) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-3, "{a:?} against {b:?}");
        }
    }

    /// Cutting at any station: the inboard part gets the applied load, and its
    /// moment about the cut is the load times the distance to the tip.
    #[test]
    fn a_cut_at_any_station_carries_load_and_moment() {
        let (model, set) = cantilever();
        for cut in 1..10u32 {
            let fb = Freebody {
                elements: (1..=cut).collect(),
                nodes: BTreeSet::new(),
            };
            let b = balance(&model, &set, &fb, None).unwrap_or_else(|e| panic_free(&e));
            let station = f64::from(cut) * 100.0;
            assert_eq!(b.summed, 1);
            close(b.point, [station, 0.0, 0.0]);
            close(b.force, [0.0, 0.0, -100.0]);
            // r x F with r = (1000 - station, 0, 0) and F = (0, 0, -100).
            close(b.moment, [0.0, 100.0 * (1000.0 - station), 0.0]);
        }
    }

    /// The whole beam is in equilibrium: support and tip load cancel.
    #[test]
    fn the_whole_model_sums_to_nothing() {
        let (model, set) = cantilever();
        let fb = Freebody {
            elements: (1..=10).collect(),
            nodes: BTreeSet::new(),
        };
        let b = balance(&model, &set, &fb, Some([0.0; 3])).unwrap_or_else(|e| panic_free(&e));
        close(b.force, [0.0; 3]);
        close(b.moment, [0.0; 3]);
        assert!(b.notes.iter().any(|n| n.contains("no cut")));
        // The support alone, about the root: +100 N and the clamping moment.
        let support = Freebody {
            elements: fb.elements,
            nodes: [1].into(),
        };
        let b = balance(&model, &set, &support, Some([0.0; 3])).unwrap_or_else(|e| panic_free(&e));
        close(b.force, [0.0, 0.0, 100.0]);
        close(b.moment, [0.0, -100000.0, 0.0]);
    }

    fn panic_free(e: &str) -> Balance {
        assert!(e.is_empty(), "{e}");
        Balance {
            forces: Vec::new(),
            point: [0.0; 3],
            force: [0.0; 3],
            moment: [0.0; 3],
            summed: 0,
            notes: Vec::new(),
        }
    }

    #[test]
    fn what_is_missing_is_said() {
        let (model, set) = cantilever();
        let none = Freebody {
            elements: [999].into(),
            nodes: BTreeSet::new(),
        };
        assert!(balance(&model, &set, &none, None).is_err());
        assert!(balance(&model, &empty(), &none, None).is_err());
    }
}
