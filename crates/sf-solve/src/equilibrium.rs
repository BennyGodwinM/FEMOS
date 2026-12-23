//! "Applied load versus reactions" for every static subcase.
//!
//! The applied total is worked out from the model: point forces, pressures
//! (integrated over the face) and gravity (the model's mass times the
//! acceleration). Moments carry no force and thermal loads balance themselves.
//! The reactions are the constraint forces the solver reported, plus the force
//! of grounded springs.
//!
//! CalculiX prints as `RF` the internal force of a node, which at a constrained
//! node is the reaction *plus* the load applied there (measured on CalculiX
//! 2.24; `docs/BENCHMARKS.md`, "Equilibrium"). The consistent nodal share of
//! the applied loads on the constrained freedoms is therefore taken off again.
//! That share is exact for point forces and pressures. For gravity the shape
//! of each element's distribution is taken as that of an undistorted element,
//! so on distorted elements next to a support it is approximate.

use sf_model::coords::Frames;
use sf_model::results::names;
use sf_model::topology::Shape;
use sf_model::{Analysis, Element, ElementExtra, ElementKind, Id, Load, Model, ResultSet, V3};
use std::collections::{BTreeMap, BTreeSet};

/// The balance of one static subcase.
#[derive(Clone, Debug, PartialEq)]
pub struct Balance {
    /// Total applied force in basic.
    pub applied: V3,
    /// Total reaction in basic, after the CalculiX correction.
    pub reaction: V3,
    /// What was taken off the printed reactions (CalculiX), zero otherwise.
    pub correction: V3,
    /// |applied + reaction| over the gross load: the sum of the magnitudes of
    /// the nodal forces, plus that of the moments over the size of the model,
    /// of the loads or of the reactions, whichever is larger. Only forces are
    /// balanced; moments are not checked.
    pub imbalance: f64,
}

impl Balance {
    /// Sentences separated by "; ", the verdict first.
    pub fn describe(&self) -> String {
        let largest = self
            .applied
            .iter()
            .chain(&self.reaction)
            .fold(0.0_f64, |m, v| m.max(v.abs()));
        // Round-off beside the large components reads as zero.
        let v = |v: V3| {
            let [x, y, z] = v.map(|c| {
                if c.abs() <= largest * 1e-7 {
                    "0".to_string()
                } else {
                    format!("{c:.5e}")
                }
            });
            format!("({x}, {y}, {z})")
        };
        let mut text = format!(
            "imbalance {:.3}%; applied force {}; reactions {}",
            100.0 * self.imbalance,
            v(self.applied),
            v(self.reaction),
        );
        if norm(self.correction) > 0.0 {
            text.push_str(&format!(
                "; {} of load on constrained nodes taken off the printed CalculiX reactions",
                v(self.correction)
            ));
        }
        text
    }
}

fn add(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| a[k] + b[k])
}

fn scaled(a: V3, s: f64) -> V3 {
    a.map(|v| v * s)
}

fn norm(a: V3) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// The loads of a load set or combination, with their factors.
fn loads_of(model: &Model, id: Id) -> Vec<(f64, &Load)> {
    if let Some(set) = model.load_sets.get(&id) {
        return set.loads.iter().map(|l| (1.0, l)).collect();
    }
    let Some(c) = model.load_combinations.get(&id) else {
        return Vec::new();
    };
    c.terms
        .iter()
        .filter_map(|&(factor, set)| Some((factor * c.scale, model.load_sets.get(&set)?)))
        .flat_map(|(factor, set)| set.loads.iter().map(move |l| (factor, l)))
        .collect()
}

/// Shape functions of a face with `corners` corners, with or without midside
/// nodes, at (a, b): the unit triangle or the square [-1, 1].
fn shape(corners: usize, quadratic: bool, a: f64, b: f64) -> [f64; 8] {
    let mut n = [0.0; 8];
    if corners == 3 {
        let l = [1.0 - a - b, a, b];
        for i in 0..3 {
            if quadratic {
                n[i] = l[i] * (2.0 * l[i] - 1.0);
                n[3 + i] = 4.0 * l[i] * l[(i + 1) % 3];
            } else {
                n[i] = l[i];
            }
        }
    } else {
        let at = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        for (i, [x, y]) in at.into_iter().enumerate() {
            let linear = 0.25 * (1.0 + a * x) * (1.0 + b * y);
            n[i] = if quadratic {
                linear * (a * x + b * y - 1.0)
            } else {
                linear
            };
        }
        if quadratic {
            n[4] = 0.5 * (1.0 - a * a) * (1.0 - b);
            n[5] = 0.5 * (1.0 + a) * (1.0 - b * b);
            n[6] = 0.5 * (1.0 - a * a) * (1.0 + b);
            n[7] = 0.5 * (1.0 - a) * (1.0 - b * b);
        }
    }
    n
}

/// ∫ N_i n dA for every node of a face given as corners then midsides. The
/// normal follows the node order.
pub(crate) fn face_integrals(points: &[V3], corners: usize) -> Vec<V3> {
    // Three-point Gauss rule on [-1, 1].
    const G: [(f64, f64); 3] = [
        (-0.774_596_669_241_483_4, 5.0 / 9.0),
        (0.0, 8.0 / 9.0),
        (0.774_596_669_241_483_4, 5.0 / 9.0),
    ];
    let quadratic = points.len() == 2 * corners;
    let mut out = vec![[0.0; 3]; points.len()];
    for (x, wx) in G {
        for (y, wy) in G {
            // The triangle is the square collapsed onto it.
            let (a, b, weight) = if corners == 3 {
                let u = 0.5 * (1.0 + x);
                (u, 0.5 * (1.0 + y) * (1.0 - u), wx * wy * (1.0 - u) / 4.0)
            } else {
                (x, y, wx * wy)
            };
            // Central differences are exact for these polynomials, which are
            // at most quadratic in each variable.
            const H: f64 = 0.01;
            let tangent = |da: f64, db: f64| -> V3 {
                let plus = shape(corners, quadratic, a + da, b + db);
                let minus = shape(corners, quadratic, a - da, b - db);
                points.iter().enumerate().fold([0.0; 3], |t, (i, &p)| {
                    add(t, scaled(p, (plus[i] - minus[i]) / (2.0 * H)))
                })
            };
            let (s, t) = (tangent(H, 0.0), tangent(0.0, H));
            let normal = [
                s[1] * t[2] - s[2] * t[1],
                s[2] * t[0] - s[0] * t[2],
                s[0] * t[1] - s[1] * t[0],
            ];
            let n = shape(corners, quadratic, a, b);
            for (i, value) in out.iter_mut().enumerate() {
                *value = add(*value, scaled(normal, n[i] * weight));
            }
        }
    }
    out
}

/// Node indices of the face a pressure acts on, corners then midsides, and the
/// sign that makes a positive pressure a force along the listed normal.
fn pressed_face(e: &Element, face: Option<(Id, Id)>) -> Option<(Vec<usize>, usize, f64)> {
    let corners = e.kind.corner_count();
    if e.kind.shape() == Shape::Surface {
        return Some(((0..e.nodes.len()).collect(), corners, 1.0));
    }
    let (g1, g34) = face?;
    let index = |id: Id| e.nodes.iter().take(corners).position(|&n| n == id);
    let first = index(g1)?;
    let other = (g34 != 0).then(|| index(g34)).flatten();
    let tet = matches!(e.kind, ElementKind::Tetra4 | ElementKind::Tetra10);
    let at = e.kind.faces().iter().position(|f| {
        f.contains(&first)
            && match other {
                // PLOAD4 on a tetrahedron names the corner off the face.
                Some(o) if tet => !f.contains(&o),
                Some(o) => f.contains(&o),
                None => f.len() == 3,
            }
    })?;
    let ring = e.kind.face_rings().get(at)?;
    let face_corners = e.kind.faces().get(at)?.len();
    let order: Vec<usize> = if ring.len() == 2 * face_corners {
        let corners = ring.iter().step_by(2);
        corners
            .chain(ring.iter().skip(1).step_by(2))
            .copied()
            .collect()
    } else {
        ring.to_vec()
    };
    // Faces are listed outward and a positive pressure pushes in.
    Some((order, face_corners, -1.0))
}

/// Shares of an element's weight that go to its nodes, for an undistorted
/// element.
fn weight_shares(e: &Element) -> Vec<f64> {
    use ElementKind::*;
    let corners = e.kind.corner_count().min(e.nodes.len());
    let n = e.nodes.len();
    let pair = |corner: f64, mid: f64| {
        (0..n)
            .map(|i| if i < corners { corner } else { mid })
            .collect()
    };
    match e.kind {
        Tria6 if n == 6 => pair(0.0, 1.0 / 3.0),
        Quad8 if n == 8 => pair(-1.0 / 12.0, 1.0 / 3.0),
        Tetra10 if n == 10 => pair(-1.0 / 20.0, 1.0 / 5.0),
        Hexa20 if n == 20 => pair(-1.0 / 8.0, 1.0 / 6.0),
        Penta15 if n == 15 => (0..n)
            .map(|i| {
                if i < 6 {
                    return -1.0 / 9.0;
                }
                let vertical = e
                    .kind
                    .edges()
                    .get(i - 6)
                    .is_some_and(|[a, b]| a.abs_diff(*b) == 3);
                if vertical {
                    2.0 / 9.0
                } else {
                    1.0 / 6.0
                }
            })
            .collect(),
        _ => vec![1.0 / n as f64; n],
    }
}

fn element_mass(model: &Model, e: &Element) -> f64 {
    let mut one = Model {
        coord_systems: model.coord_systems.clone(),
        properties: model.properties.clone(),
        materials: model.materials.clone(),
        ..Model::default()
    };
    for id in &e.nodes {
        if let Some(n) = model.nodes.get(id) {
            one.nodes.insert(*id, n.clone());
        }
    }
    one.elements.insert(e.id, e.clone());
    sf_model::mass::mass_summary(&one).mass
}

/// The applied loads of one subcase as forces on nodes, in basic. With `only`,
/// gravity is distributed just for elements touching those nodes (the total is
/// then taken from the model's mass instead).
fn nodal_loads(
    model: &Model,
    load_set: Id,
    frames: &Frames,
    positions: &BTreeMap<Id, V3>,
    only: &BTreeSet<Id>,
) -> Result<(BTreeMap<Id, V3>, V3), String> {
    let mut nodal: BTreeMap<Id, V3> = BTreeMap::new();
    let mut gravity = [0.0; 3];
    let at = |id: &Id| {
        positions
            .get(id)
            .copied()
            .ok_or_else(|| format!("node {id} cannot be placed"))
    };
    let basic = |cs: Id, point: V3, v: V3| {
        if cs == 0 {
            Ok(v)
        } else {
            frames
                .vector_to_basic(cs, point, v)
                .ok_or_else(|| format!("coordinate system {cs} cannot be resolved"))
        }
    };
    let mut push = |node: Id, f: V3| {
        let entry = nodal.entry(node).or_default();
        *entry = add(*entry, f);
    };
    for (factor, load) in loads_of(model, load_set) {
        match load {
            Load::Force { node, cs, vector } => {
                push(*node, scaled(basic(*cs, at(node)?, *vector)?, factor));
            }
            Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } => {
                let e = model
                    .elements
                    .get(element)
                    .ok_or_else(|| format!("element {element} is missing"))?;
                let (order, corners, sign) = pressed_face(e, *face)
                    .ok_or_else(|| format!("the pressed face of element {element} is unknown"))?;
                let ids: Vec<Id> = order
                    .iter()
                    .filter_map(|&i| e.nodes.get(i).copied())
                    .collect();
                let points = ids.iter().map(at).collect::<Result<Vec<V3>, _>>()?;
                let toward = match direction {
                    Some((cs, v)) => {
                        let v = basic(*cs, points.first().copied().unwrap_or_default(), *v)?;
                        let length = norm(v);
                        (length > 0.0).then(|| scaled(v, 1.0 / length))
                    }
                    None => None,
                };
                for (id, area) in ids.iter().zip(face_integrals(&points, corners)) {
                    let force = match toward {
                        Some(d) => scaled(d, norm(area) * pressure * factor),
                        None => scaled(area, sign * pressure * factor),
                    };
                    push(*id, force);
                }
            }
            Load::Gravity { cs, accel } => {
                gravity = add(gravity, scaled(basic(*cs, [0.0; 3], *accel)?, factor));
            }
            Load::RotationalVelocity { .. } => {
                return Err("centrifugal loads are not totalled".into());
            }
            _ => {}
        }
    }
    if norm(gravity) > 0.0 {
        for e in model.elements.values() {
            if !e.nodes.iter().any(|n| only.contains(n)) {
                continue;
            }
            let mass = element_mass(model, e);
            if mass != 0.0 {
                for (node, share) in e.nodes.iter().zip(weight_shares(e)) {
                    push(*node, scaled(gravity, mass * share));
                }
            }
        }
    }
    Ok((nodal, gravity))
}

/// Constrained translations (bit 0 = T1) of every node in a constraint set.
fn constrained(model: &Model, set: Option<Id>) -> BTreeMap<Id, u8> {
    let mut out: BTreeMap<Id, u8> = BTreeMap::new();
    for n in model.nodes.values() {
        if n.permanent_spc.0 & 7 != 0 {
            *out.entry(n.id).or_default() |= n.permanent_spc.0 & 7;
        }
    }
    for spc in set
        .and_then(|s| model.constraint_sets.get(&s))
        .into_iter()
        .flat_map(|s| &s.spcs)
    {
        if spc.dofs.0 & 7 != 0 {
            *out.entry(spc.node).or_default() |= spc.dofs.0 & 7;
        }
    }
    out
}

/// The diagonal of the box round the nodes, 1 for a model without extent.
fn size_of(positions: &BTreeMap<Id, V3>) -> f64 {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for p in positions.values() {
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let diagonal = norm(std::array::from_fn(|k| high[k] - low[k]));
    if diagonal.is_finite() && diagonal > 0.0 {
        diagonal
    } else {
        1.0
    }
}

/// The balance of one static output set. `model` is the user's model, `solved`
/// the one the deck was written from, `calculix` says whose reactions these
/// are. `Err` says why it cannot be checked.
pub fn balance(
    model: &Model,
    solved: &Model,
    analysis: &Analysis,
    set: &ResultSet,
    calculix: bool,
) -> Result<Balance, String> {
    // CalculiX numbers its steps from 1 in subcase order.
    let subcase = if calculix {
        (set.subcase as usize)
            .checked_sub(1)
            .and_then(|i| analysis.subcases.get(i))
    } else {
        analysis.subcases.iter().find(|s| s.id == set.subcase)
    }
    .or_else(|| (analysis.subcases.len() == 1).then(|| &analysis.subcases[0]))
    .ok_or("the output set belongs to no subcase")?;
    let components = [names::CF1, names::CF2, names::CF3].map(|n| set.vector(n));
    let [Some(x), Some(y), Some(z)] = components else {
        return Err("the reactions were not requested or not printed".into());
    };
    let mut reaction = [0.0; 3];
    let mut gross_reaction = 0.0;
    for &id in &x.ids {
        let r = [x, y, z].map(|v| v.get(id).unwrap_or(0.0));
        reaction = add(reaction, r);
        gross_reaction += norm(r);
    }

    let (expanded, _) = model.expand_geometry();
    let mass = sf_model::mass::mass_summary(&expanded);
    let positions = expanded.node_positions();
    let (frames, _) = Frames::new(&expanded);
    // Moments set the scale of a load that carries no force.
    let size = size_of(&positions);
    let moments = [names::CM1, names::CM2, names::CM3].map(|n| set.vector(n));
    if let [Some(x), Some(y), Some(z)] = moments {
        for &id in &x.ids {
            gross_reaction += norm([x, y, z].map(|v| v.get(id).unwrap_or(0.0))) / size;
        }
    }
    let load_set = subcase.load_set;
    let (mut applied, mut gross) = ([0.0; 3], 0.0);
    if let Some(load_set) = load_set {
        for (factor, load) in loads_of(&expanded, load_set) {
            if let Load::Moment { vector, .. } = load {
                gross += norm(*vector) * factor.abs() / size;
            }
        }
        let (nodal, gravity) =
            nodal_loads(&expanded, load_set, &frames, &positions, &BTreeSet::new())?;
        for f in nodal.values() {
            applied = add(applied, *f);
            gross += norm(*f);
        }
        if norm(gravity) > 0.0 {
            if !mass.skipped.is_empty() {
                return Err("the mass of some elements cannot be worked out".into());
            }
            applied = add(applied, scaled(gravity, mass.mass));
            gross += norm(gravity) * mass.mass;
        }
    }

    // Springs to ground push back without appearing among the reactions.
    for e in model.elements.values() {
        if let ElementExtra::Spring { dof_a, k, .. } = &e.extra {
            let &[node] = e.nodes.as_slice() else {
                continue;
            };
            let axis = usize::from(*dof_a).wrapping_sub(1);
            if axis > 2 {
                continue;
            }
            let k = match (k, model.properties.get(&e.pid).map(|p| &p.data)) {
                (Some(k), _) => *k,
                (None, Some(sf_model::PropertyData::Spring { k, .. })) => *k,
                _ => return Err(format!("the stiffness of spring {} is unknown", e.id)),
            };
            if model.nodes.get(&node).is_some_and(|n| n.out_cs != 0) {
                return Err("a grounded spring acts in a local system".into());
            }
            let name = [names::T1, names::T2, names::T3][axis];
            let u = set.vector(name).and_then(|v| v.get(node)).unwrap_or(0.0);
            reaction[axis] -= k * u;
            gross_reaction += (k * u).abs();
        }
    }

    let mut correction = [0.0; 3];
    if let Some(load_set) = load_set.filter(|_| calculix) {
        let (expanded, _) = solved.expand_geometry();
        let held = constrained(&expanded, subcase.constraint_set);
        let nodes: BTreeSet<Id> = held.keys().copied().collect();
        let positions = expanded.node_positions();
        let (frames, _) = Frames::new(&expanded);
        let (nodal, _) = nodal_loads(&expanded, load_set, &frames, &positions, &nodes)?;
        for (node, f) in nodal {
            let bits = held.get(&node).copied().unwrap_or(0);
            // In a local output system every component was kept.
            let local = expanded.nodes.get(&node).is_some_and(|n| n.out_cs != 0);
            for k in 0..3 {
                if bits & (1 << k) != 0 || (local && bits != 0) {
                    correction[k] += f[k];
                }
            }
        }
        reaction = std::array::from_fn(|k| reaction[k] - correction[k]);
    }

    let scale = gross.max(gross_reaction);
    let imbalance = if scale > 0.0 {
        norm(add(applied, reaction)) / scale
    } else {
        0.0
    };
    Ok(Balance {
        applied,
        reaction,
        correction,
        imbalance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[V3], b: &[f64]) {
        for (a, b) in a.iter().zip(b) {
            assert!((a[2] - b).abs() < 1e-9, "{a:?} {b}");
        }
    }

    #[test]
    fn face_integrals_give_the_textbook_consistent_loads() {
        // A 2 x 3 rectangle, area 6.
        let c = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 3.0, 0.0],
            [0.0, 3.0, 0.0],
        ];
        close(&face_integrals(&c, 4), &[1.5; 4]);
        let mut q = c.to_vec();
        q.extend([
            [1.0, 0.0, 0.0],
            [2.0, 1.5, 0.0],
            [1.0, 3.0, 0.0],
            [0.0, 1.5, 0.0],
        ]);
        close(
            &face_integrals(&q, 4),
            &[-0.5, -0.5, -0.5, -0.5, 2.0, 2.0, 2.0, 2.0],
        );
        // A triangle of area 3.
        let t = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 3.0, 0.0]];
        close(&face_integrals(&t, 3), &[1.0; 3]);
        let mut t6 = t.to_vec();
        t6.extend([[1.0, 0.0, 0.0], [1.0, 1.5, 0.0], [0.0, 1.5, 0.0]]);
        close(&face_integrals(&t6, 3), &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    }
}
