//! Turning the values of one output vector into the values a contour shows at
//! element corners: data conversion (averaging, maximum, minimum, none) and
//! the boundaries averaging must not cross.

use sf_model::topology::Shape;
use sf_model::{Element, Id, Location, Model, OutputVector, PropertyData};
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
    /// Elemental vectors with a conversion: the combined value per node and group.
    nodal: Option<HashMap<(Id, Id), f64>>,
    /// Group of each element; empty without a split.
    groups: HashMap<Id, Id>,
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
        let mut groups = HashMap::new();
        let mut nodal = None;
        if vector.location == Location::Element && conversion != Conversion::None {
            let mut sums: HashMap<(Id, Id), (f64, u32)> = HashMap::new();
            for e in model.elements.values().filter(|e| visible(e)) {
                let group = match split {
                    Split::None => 0,
                    Split::Property => e.pid,
                    Split::Material => material_of(model, e.pid).unwrap_or(0),
                };
                if group != 0 {
                    groups.insert(e.id, group);
                }
                let Some(v) = vector.get(e.id).filter(|v| v.is_finite()) else {
                    continue;
                };
                // A node listed twice by one element counts once.
                for (i, node) in e.nodes.iter().enumerate() {
                    if e.nodes[..i].contains(node) {
                        continue;
                    }
                    let s = sums.entry((*node, group)).or_insert(match conversion {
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
        }
    }

    /// The value at the corner of `element` sitting on `node`.
    pub fn at(&self, element: Id, node: Id) -> Option<f64> {
        let v = match (self.vector.location, &self.nodal) {
            (Location::Node, _) => self.vector.get(node),
            (Location::Element, Some(nodal)) => nodal
                .get(&(node, self.groups.get(&element).copied().unwrap_or(0)))
                .copied(),
            (Location::Element, None) => self.vector.get(element),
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
                let ordered: BTreeMap<(Id, Id), f64> =
                    nodal.iter().map(|(k, v)| (*k, *v)).collect();
                ordered
                    .into_iter()
                    .filter(|(_, v)| v.is_finite())
                    .map(|((n, _), v)| (ValueAt::Node(n), v))
                    .collect()
            }
            (Location::Element, None) => elements()
                .filter_map(|e| finite(self.vector.get(e.id)).map(|v| (ValueAt::Element(e.id), v)))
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
    use sf_model::{ElementExtra, ElementKind, Quantity};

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
