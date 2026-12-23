//! Turning the values of one output vector into the values a contour shows at
//! element corners: data conversion (averaging, maximum, minimum, none) and
//! the boundaries averaging must not cross.

use sf_model::topology::Shape;
use sf_model::{Element, ElementExtra, Id, Location, Model, OutputVector, PropertyData, V3};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How elemental values meeting at a node are combined.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Conversion {
    /// Arithmetic mean of the elements at the node.
    #[default]
    Average,
    /// Largest of the elements at the node.
    Max,
    /// Smallest of the elements at the node.
    Min,
    /// No conversion: every element keeps its own value.
    None,
}

/// Elements on different sides of such a boundary are not combined.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Split {
    /// Combine everything meeting at a node.
    #[default]
    None,
    /// Only elements with the same property.
    Property,
    /// Only elements with the same material.
    Material,
    /// Stop at every break: a different property (and with it material), a
    /// different thickness at the node, or a shell normal turned more than a
    /// right angle from its neighbour's.
    Breaks,
}

/// Where a shown value sits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueAt {
    /// At a node.
    Node(Id),
    /// Over one element.
    Element(Id),
}

pub(crate) fn material_of(model: &Model, pid: Id) -> Option<Id> {
    match &model.properties.get(&pid)?.data {
        PropertyData::Rod { mid, .. }
        | PropertyData::Bar { mid, .. }
        | PropertyData::Beam { mid, .. }
        | PropertyData::Shell { mid, .. }
        | PropertyData::Solid { mid, .. }
        | PropertyData::Shear { mid, .. } => Some(*mid),
        PropertyData::Laminate { plies, .. } => plies.first().map(|p| p.mid),
        PropertyData::Spring { .. } | PropertyData::Bush { .. } => None,
    }
}

/// The values of one output vector as a contour shows them.
pub struct ContourValues<'a> {
    vector: &'a OutputVector,
    /// Elemental vectors with a conversion: the combined value per node, group
    /// and side.
    nodal: Option<HashMap<(Id, Id, Id), f64>>,
    /// Group and side of an element at one of its nodes; absent is (0, 0).
    groups: HashMap<(Id, Id), (Id, Id)>,
    /// Values per element and node, where the solver reports corners.
    corners: HashMap<(Id, Id), f64>,
}

/// Sorts the elements meeting at each node into sets that may be averaged
/// together for [`Split::Breaks`].
#[derive(Default)]
struct Breaks {
    /// A number for every (property, thickness at the node) met.
    kinds: HashMap<(Id, u64), Id>,
    /// Per node and number: one normal for each side met.
    sides: HashMap<(Id, Id), Vec<V3>>,
}

impl Breaks {
    fn place(&mut self, e: &Element, index: usize, node: Id, normal: Option<V3>) -> (Id, Id) {
        let thickness = match &e.extra {
            ElementExtra::Shell {
                corner_thickness: Some(t),
                ..
            } => t.get(index).copied().filter(|&t| t > 0.0).unwrap_or(0.0),
            _ => 0.0,
        };
        let next = self.kinds.len() as Id + 1;
        let kind = *self
            .kinds
            .entry((e.pid, thickness.to_bits()))
            .or_insert(next);
        let Some(n) = normal else {
            return (kind, 0);
        };
        let met = self.sides.entry((node, kind)).or_default();
        let dot = |a: &V3| a[0] * n[0] + a[1] * n[1] + a[2] * n[2];
        let side = met.iter().position(|a| dot(a) > 0.0).unwrap_or_else(|| {
            met.push(n);
            met.len() - 1
        });
        (kind, side as Id + 1)
    }
}

/// Normal of a shell element from its corners (Newell); `None` for other kinds.
fn shell_normal(model: &Model, e: &Element) -> Option<V3> {
    if e.kind.shape() != Shape::Surface {
        return None;
    }
    let points: Vec<V3> = e
        .nodes
        .iter()
        .take(e.kind.corner_count())
        .filter_map(|n| model.nodes.get(n).map(|n| n.xyz))
        .collect();
    let mut n = [0.0; 3];
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    Some(n)
}

impl<'a> ContourValues<'a> {
    /// Prepares the values. `visible` says which elements take part.
    pub fn new(
        model: &Model,
        vector: &'a OutputVector,
        conversion: Conversion,
        split: Split,
        visible: &dyn Fn(&Element) -> bool,
    ) -> Self {
        Self::with_corners(model, vector, &[], conversion, split, visible)
    }

    /// As [`ContourValues::new`], with the values an element has at its
    /// corners: `corners[i]` for its node `i`. Where one is missing the value of
    /// `vector` stands.
    pub fn with_corners(
        model: &Model,
        vector: &'a OutputVector,
        corners: &[&OutputVector],
        conversion: Conversion,
        split: Split,
        visible: &dyn Fn(&Element) -> bool,
    ) -> Self {
        let elemental = vector.location == Location::Element;
        let mut own = HashMap::new();
        if elemental && !corners.is_empty() {
            for e in model.elements.values().filter(|e| visible(e)) {
                for (i, &node) in e.nodes.iter().enumerate() {
                    let value = corners
                        .get(i)
                        .and_then(|c| c.get(e.id))
                        .or_else(|| vector.get(e.id));
                    if let Some(v) = value {
                        own.entry((e.id, node)).or_insert(v);
                    }
                }
            }
        }
        let mut groups = HashMap::new();
        let mut nodal = None;
        if elemental && conversion != Conversion::None {
            let mut sums: HashMap<(Id, Id, Id), (f64, u32)> = HashMap::new();
            let mut breaks = Breaks::default();
            for e in model.elements.values().filter(|e| visible(e)) {
                let normal = match split {
                    Split::Breaks => shell_normal(model, e),
                    _ => None,
                };
                // A node listed twice by one element counts once.
                for (i, &node) in e.nodes.iter().enumerate() {
                    if e.nodes[..i].contains(&node) {
                        continue;
                    }
                    let group = match split {
                        Split::None => (0, 0),
                        Split::Property => (e.pid, 0),
                        Split::Material => (material_of(model, e.pid).unwrap_or(0), 0),
                        Split::Breaks => breaks.place(e, i, node, normal),
                    };
                    if group != (0, 0) {
                        groups.insert((e.id, node), group);
                    }
                    let value = own.get(&(e.id, node)).copied();
                    let value = value.or_else(|| vector.get(e.id));
                    let Some(v) = value.filter(|v| v.is_finite()) else {
                        continue;
                    };
                    let s = sums
                        .entry((node, group.0, group.1))
                        .or_insert(match conversion {
                            Conversion::Max => (f64::NEG_INFINITY, 0),
                            Conversion::Min => (f64::INFINITY, 0),
                            _ => (0.0, 0),
                        });
                    s.0 = match conversion {
                        Conversion::Max => s.0.max(v),
                        Conversion::Min => s.0.min(v),
                        _ => s.0 + v,
                    };
                    s.1 += 1;
                }
            }
            let mean = conversion == Conversion::Average;
            nodal = Some(
                sums.into_iter()
                    .map(|(k, (s, n))| (k, if mean { s / f64::from(n) } else { s }))
                    .collect(),
            );
        }
        ContourValues {
            vector,
            nodal,
            groups,
            corners: own,
        }
    }

    /// The value at the corner of `element` sitting on `node`.
    pub fn at(&self, element: Id, node: Id) -> Option<f64> {
        let v = match (self.vector.location, &self.nodal) {
            (Location::Node, _) => self.vector.get(node),
            (Location::Element, Some(nodal)) => {
                let (group, side) = self
                    .groups
                    .get(&(element, node))
                    .copied()
                    .unwrap_or_default();
                nodal.get(&(node, group, side)).copied()
            }
            (Location::Element, None) => self
                .corners
                .get(&(element, node))
                .copied()
                .or_else(|| self.vector.get(element)),
        };
        v.filter(|v| v.is_finite())
    }

    /// Every distinct value shown on the visible elements, in a stable order.
    /// A nodal vector on a model with no drawn element lists all its nodes.
    pub fn shown(&self, model: &Model, visible: &dyn Fn(&Element) -> bool) -> Vec<(ValueAt, f64)> {
        let elements = || {
            model
                .elements
                .values()
                .filter(|e| visible(e) && e.kind.shape() != Shape::Constraint)
        };
        let finite = |v: Option<f64>| v.filter(|v| v.is_finite());
        match (self.vector.location, &self.nodal) {
            (Location::Node, _) => {
                let used: BTreeSet<Id> = elements().flat_map(|e| e.nodes.iter().copied()).collect();
                self.vector
                    .ids
                    .iter()
                    .zip(&self.vector.values)
                    .filter(|(id, v)| v.is_finite() && (used.is_empty() || used.contains(id)))
                    .map(|(id, v)| (ValueAt::Node(*id), *v))
                    .collect()
            }
            (Location::Element, Some(nodal)) => {
                let ordered: BTreeMap<(Id, Id, Id), f64> =
                    nodal.iter().map(|(k, v)| (*k, *v)).collect();
                ordered
                    .into_iter()
                    .filter(|(_, v)| v.is_finite())
                    .map(|((n, _, _), v)| (ValueAt::Node(n), v))
                    .collect()
            }
            (Location::Element, None) if self.corners.is_empty() => elements()
                .filter_map(|e| finite(self.vector.get(e.id)).map(|v| (ValueAt::Element(e.id), v)))
                .collect(),
            (Location::Element, None) => elements()
                .flat_map(|e| e.nodes.iter().map(move |&n| (e.id, n)))
                .filter_map(|(e, n)| finite(self.at(e, n)).map(|v| (ValueAt::Element(e), v)))
                .collect(),
        }
    }
}

/// Smallest and largest of the shown values, each with where it is (the first
/// one in order when several are equal).
pub fn extremes(shown: &[(ValueAt, f64)]) -> Option<((ValueAt, f64), (ValueAt, f64))> {
    let first = *shown.first()?;
    Some(shown.iter().fold((first, first), |(lo, hi), x| {
        (
            if x.1 < lo.1 { *x } else { lo },
            if x.1 > hi.1 { *x } else { hi },
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{ElementKind, Quantity};

    fn two_triangles() -> (Model, OutputVector) {
        let mut m = Model::default();
        for (id, pid, nodes) in [(1, 1, vec![1, 2, 3]), (2, 2, vec![2, 4, 3])] {
            m.elements.insert(
                id,
                Element {
                    id,
                    kind: ElementKind::Tria3,
                    pid,
                    nodes,
                    extra: ElementExtra::None,
                },
            );
        }
        let v = OutputVector {
            name: "s".into(),
            quantity: Quantity::Stress,
            location: Location::Element,
            ids: vec![1, 2],
            values: vec![10.0, 30.0],
        };
        (m, v)
    }

    #[test]
    fn conversions_combine_at_shared_nodes() {
        let (m, v) = two_triangles();
        let all = |_: &Element| true;
        for (c, shared) in [
            (Conversion::Average, 20.0),
            (Conversion::Max, 30.0),
            (Conversion::Min, 10.0),
        ] {
            let x = ContourValues::new(&m, &v, c, Split::None, &all);
            assert_eq!(
                (x.at(1, 2), x.at(1, 1), x.at(2, 4)),
                (Some(shared), Some(10.0), Some(30.0)),
                "{c:?}"
            );
        }
        let x = ContourValues::new(&m, &v, Conversion::None, Split::None, &all);
        assert_eq!((x.at(1, 2), x.at(2, 2)), (Some(10.0), Some(30.0)));
        let x = ContourValues::new(&m, &v, Conversion::Average, Split::Property, &all);
        assert_eq!((x.at(1, 2), x.at(2, 2)), (Some(10.0), Some(30.0)));
        let ((_, lo), (at, hi)) = extremes(&x.shown(&m, &all))
            .unwrap_or(((ValueAt::Node(0), 0.0), (ValueAt::Node(0), 0.0)));
        assert_eq!((lo, hi, at), (10.0, 30.0, ValueAt::Node(2)));
    }

    #[test]
    fn missing_and_nan_values_are_left_out() {
        let (m, mut v) = two_triangles();
        v.values = vec![f64::NAN, 5.0];
        let all = |_: &Element| true;
        let x = ContourValues::new(&m, &v, Conversion::Average, Split::None, &all);
        assert_eq!((x.at(1, 1), x.at(1, 2)), (None, Some(5.0)));
        v.values = vec![f64::NAN, f64::INFINITY];
        let x = ContourValues::new(&m, &v, Conversion::None, Split::None, &all);
        assert!(extremes(&x.shown(&m, &all)).is_none());
    }
}

#[cfg(test)]
mod break_tests {
    use super::*;
    use sf_model::{ElementKind, Node, Quantity};

    /// Two triangles on a shared edge; `flipped` turns the second one's normal.
    fn pair(flipped: bool) -> (Model, OutputVector) {
        let mut m = Model::default();
        for (id, xyz) in [
            (1, [0.0, 0.0, 0.0]),
            (2, [1.0, 0.0, 0.0]),
            (3, [0.0, 1.0, 0.0]),
            (4, [1.0, 1.0, 0.0]),
        ] {
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Node::default()
                },
            );
        }
        let second = if flipped { [2, 3, 4] } else { [2, 4, 3] };
        for (id, nodes) in [(1, vec![1, 2, 3]), (2, second.to_vec())] {
            m.elements.insert(
                id,
                Element {
                    id,
                    kind: ElementKind::Tria3,
                    pid: 1,
                    nodes,
                    extra: ElementExtra::None,
                },
            );
        }
        let v = OutputVector {
            name: "s".into(),
            quantity: Quantity::Stress,
            location: Location::Element,
            ids: vec![1, 2],
            values: vec![10.0, 30.0],
        };
        (m, v)
    }

    fn at(m: &Model, v: &OutputVector, split: Split, element: Id) -> Option<f64> {
        ContourValues::new(m, v, Conversion::Average, split, &|_| true).at(element, 2)
    }

    #[test]
    fn breaks_stop_at_normal_reversals_and_thickness_steps() {
        let (m, v) = pair(false);
        assert_eq!(at(&m, &v, Split::Breaks, 1), Some(20.0));
        let (m, v) = pair(true);
        assert_eq!(at(&m, &v, Split::Breaks, 1), Some(10.0));
        assert_eq!(at(&m, &v, Split::Breaks, 2), Some(30.0));
        assert_eq!(at(&m, &v, Split::None, 1), Some(20.0));
        let (mut m, v) = pair(false);
        if let Some(e) = m.elements.get_mut(&2) {
            e.extra = ElementExtra::Shell {
                material_angle: sf_model::MaterialAngle::Theta(0.0),
                z_offset: 0.0,
                corner_thickness: Some([2.0, 2.0, 2.0, 0.0]),
            };
        }
        assert_eq!(at(&m, &v, Split::Breaks, 1), Some(10.0));
    }

    #[test]
    fn corner_values_replace_the_centre() {
        let (m, v) = pair(false);
        let corner = |values: Vec<f64>| OutputVector {
            values,
            ..v.clone()
        };
        let (a, b, c) = (
            corner(vec![1.0, 2.0]),
            corner(vec![3.0, 4.0]),
            corner(vec![5.0, 6.0]),
        );
        let corners = [&a, &b, &c];
        let values =
            ContourValues::with_corners(&m, &v, &corners, Conversion::None, Split::None, &|_| true);
        // Node 2 is the second node of element 1 and the first of element 2.
        assert_eq!(values.at(1, 2), Some(3.0));
        assert_eq!(values.at(2, 2), Some(2.0));
    }
}
