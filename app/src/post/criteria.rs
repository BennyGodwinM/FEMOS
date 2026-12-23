//! Pass or fail of every element against a limit on one output vector.

use serde::{Deserialize, Serialize};
use sf_model::{Id, Location, Model, OutputVector};

/// Which values fail.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Condition {
    /// Above the upper limit.
    #[default]
    Above,
    /// Below the lower limit.
    Below,
    /// From the lower to the upper limit.
    Between,
    /// Below the lower or above the upper limit.
    Outside,
}

impl Condition {
    pub const ALL: [Condition; 4] = [
        Condition::Above,
        Condition::Below,
        Condition::Between,
        Condition::Outside,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Condition::Above => "Above the upper limit",
            Condition::Below => "Below the lower limit",
            Condition::Between => "Between the limits",
            Condition::Outside => "Outside the limits",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Limits {
    pub condition: Condition,
    pub lower: f64,
    pub upper: f64,
}

impl Limits {
    fn ordered(self) -> (f64, f64) {
        (self.lower.min(self.upper), self.lower.max(self.upper))
    }

    /// How far into failing a value is; the largest is an element's worst.
    fn severity(self, v: f64) -> f64 {
        let (lo, hi) = self.ordered();
        match self.condition {
            Condition::Above => v - self.upper,
            Condition::Below => self.lower - v,
            Condition::Between => (v - lo).min(hi - v),
            Condition::Outside => (lo - v).max(v - hi),
        }
    }

    pub fn fails(self, v: f64) -> bool {
        match self.condition {
            // Both limits belong to the band.
            Condition::Between => self.severity(v) >= 0.0,
            _ => self.severity(v) > 0.0,
        }
    }

    /// "above 250", with the numbers written by `number`.
    pub fn words(self, number: impl Fn(f64) -> String) -> String {
        let (lo, hi) = self.ordered();
        match self.condition {
            Condition::Above => format!("above {}", number(self.upper)),
            Condition::Below => format!("below {}", number(self.lower)),
            Condition::Between => format!("from {} to {}", number(lo), number(hi)),
            Condition::Outside => format!("outside {} to {}", number(lo), number(hi)),
        }
    }
}

/// One element's verdict and the value it rests on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Verdict {
    pub element: Id,
    pub value: f64,
    pub fails: bool,
}

/// Judges every element `visible` takes that has a value. A nodal vector is
/// judged by the worst of the element's nodes.
pub fn evaluate(
    model: &Model,
    vector: &OutputVector,
    limits: Limits,
    visible: impl Fn(Id) -> bool,
) -> Vec<Verdict> {
    let worst = |values: &mut dyn Iterator<Item = f64>| {
        values
            .filter(|v| v.is_finite())
            .max_by(|a, b| limits.severity(*a).total_cmp(&limits.severity(*b)))
    };
    model
        .elements
        .values()
        .filter(|e| visible(e.id))
        .filter_map(|e| {
            let value = match vector.location {
                Location::Element => worst(&mut vector.get(e.id).into_iter()),
                Location::Node => worst(&mut e.nodes.iter().filter_map(|&n| vector.get(n))),
            }?;
            Some(Verdict {
                element: e.id,
                value,
                fails: limits.fails(value),
            })
        })
        .collect()
}

/// The line for the Messages pane.
pub fn summary(
    verdicts: &[Verdict],
    vector: &str,
    set: u32,
    limits: Limits,
    number: impl Fn(f64) -> String,
) -> String {
    let failing = verdicts.iter().filter(|v| v.fails).count();
    format!(
        "Criteria: {failing} of {} elements fail ({vector} {}), output set {set}.",
        verdicts.len(),
        limits.words(number)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{Element, ElementExtra, ElementKind, Quantity};

    fn model() -> Model {
        let mut m = Model::default();
        for (id, nodes) in [(1, [1, 2]), (2, [2, 3])] {
            m.elements.insert(
                id,
                Element {
                    id,
                    kind: ElementKind::Rod,
                    pid: 1,
                    nodes: nodes.to_vec(),
                    extra: ElementExtra::None,
                },
            );
        }
        m
    }

    fn vector(location: Location, ids: Vec<Id>, values: Vec<f64>) -> OutputVector {
        OutputVector {
            name: "v".into(),
            quantity: Quantity::Stress,
            location,
            ids,
            values,
        }
    }

    fn failing(v: &OutputVector, condition: Condition) -> Vec<Id> {
        let limits = Limits {
            condition,
            lower: 10.0,
            upper: 20.0,
        };
        evaluate(&model(), v, limits, |_| true)
            .into_iter()
            .filter(|x| x.fails)
            .map(|x| x.element)
            .collect()
    }

    #[test]
    fn each_condition_picks_its_elements() {
        let v = vector(Location::Element, vec![1, 2], vec![5.0, 25.0]);
        assert_eq!(failing(&v, Condition::Above), [2]);
        assert_eq!(failing(&v, Condition::Below), [1]);
        assert_eq!(failing(&v, Condition::Between), Vec::<Id>::new());
        assert_eq!(failing(&v, Condition::Outside), [1, 2]);
        let edge = vector(Location::Element, vec![1, 2], vec![10.0, 20.0]);
        assert_eq!(failing(&edge, Condition::Between), [1, 2]);
        assert_eq!(failing(&edge, Condition::Above), Vec::<Id>::new());
    }

    #[test]
    fn a_nodal_vector_is_judged_by_the_worst_node() {
        let v = vector(Location::Node, vec![1, 2, 3], vec![0.0, 15.0, 30.0]);
        assert_eq!(failing(&v, Condition::Above), [2]);
        assert_eq!(failing(&v, Condition::Below), [1]);
        assert_eq!(failing(&v, Condition::Between), [1, 2]);
    }
}
