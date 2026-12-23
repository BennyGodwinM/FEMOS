//! What a click on a contoured model reports.

use super::format::NumberFormat;
use crate::entity::{EntityRef, Kind};
use sf_model::{Location, Model, OutputVector};
use sf_scene::{ContourValues, Conversion, Split};

/// The contoured value at a picked node or element, as one line. `None` for
/// anything else.
pub fn describe(
    model: &Model,
    vector: &OutputVector,
    corners: &[&OutputVector],
    conversion: Conversion,
    split: Split,
    picked: EntityRef,
    format: NumberFormat,
) -> Option<String> {
    let name = &vector.name;
    let values = ContourValues::with_corners(model, vector, corners, conversion, split, &|_| true);
    let span = |v: &[f64]| {
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if lo == hi {
            format.value(lo)
        } else {
            let mean = v.iter().sum::<f64>() / v.len() as f64;
            format!(
                "{} to {} (mean {})",
                format.value(lo),
                format.value(hi),
                format.value(mean)
            )
        }
    };
    match picked.kind {
        Kind::Node => {
            let found: Vec<f64> = match vector.location {
                Location::Node => vector
                    .get(picked.id)
                    .filter(|v| v.is_finite())
                    .into_iter()
                    .collect(),
                Location::Element => model
                    .elements
                    .values()
                    .filter(|e| e.nodes.contains(&picked.id))
                    .filter_map(|e| values.at(e.id, picked.id))
                    .collect(),
            };
            Some(match found.is_empty() {
                true => format!("Node {}: no value of {name}", picked.id),
                false => format!("Node {}: {name} = {}", picked.id, span(&found)),
            })
        }
        Kind::Element => {
            let e = model.elements.get(&picked.id)?;
            if vector.location == Location::Element {
                let own = vector.get(picked.id).filter(|v| v.is_finite());
                return Some(match own {
                    Some(v) => format!("Element {}: {name} = {}", picked.id, format.value(v)),
                    None => format!("Element {}: no value of {name}", picked.id),
                });
            }
            let found: Vec<f64> = e.nodes.iter().filter_map(|n| values.at(e.id, *n)).collect();
            Some(match found.is_empty() {
                true => format!("Element {}: no value of {name}", picked.id),
                false => format!(
                    "Element {}: {name} at its nodes = {}",
                    picked.id,
                    span(&found)
                ),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{Element, ElementExtra, ElementKind, Quantity};

    #[test]
    fn nodes_and_elements_report_values_or_say_there_are_none() {
        let mut m = Model::default();
        let e = Element {
            id: 4,
            kind: ElementKind::Rod,
            pid: 1,
            nodes: vec![1, 2],
            extra: ElementExtra::None,
        };
        m.elements.insert(4, e);
        let v = OutputVector {
            name: "T3".into(),
            quantity: Quantity::Displacement,
            location: Location::Node,
            ids: vec![1, 2],
            values: vec![1.0, 3.0],
        };
        let say = |r| {
            describe(
                &m,
                &v,
                &[],
                Conversion::Average,
                Split::None,
                r,
                NumberFormat::auto(3),
            )
        };
        assert_eq!(
            say(EntityRef::new(Kind::Node, 2)).as_deref(),
            Some("Node 2: T3 = 3.00")
        );
        assert_eq!(
            say(EntityRef::new(Kind::Node, 9)).as_deref(),
            Some("Node 9: no value of T3")
        );
        assert_eq!(
            say(EntityRef::new(Kind::Element, 4)).as_deref(),
            Some("Element 4: T3 at its nodes = 1.00 to 3.00 (mean 2.00)")
        );
        assert_eq!(say(EntityRef::new(Kind::Element, 5)), None);
    }
}
