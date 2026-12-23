//! XY data from results: one value at a node or element against time, load
//! factor, frequency or mode number, and its CSV form.

pub mod plot;
pub mod shot;
pub mod table;

use sf_model::results::names;
use sf_model::{Id, ResultKind, ResultSet, Results};

/// What the horizontal axis of an output set measures.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    /// Time, or the load parameter of a nonlinear step.
    Time,
    Frequency,
    ModeFrequency,
    BucklingMode,
    Subcase,
}

impl Axis {
    pub const ALL: [Axis; 5] = [
        Axis::Time,
        Axis::Frequency,
        Axis::ModeFrequency,
        Axis::BucklingMode,
        Axis::Subcase,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Axis::Time => "Time or load factor",
            Axis::Frequency => "Frequency",
            Axis::ModeFrequency => "Mode frequency",
            Axis::BucklingMode => "Buckling mode",
            Axis::Subcase => "Subcase",
        }
    }

    /// Where a set lies on this axis, if it does.
    pub fn of(self, set: &ResultSet) -> Option<f64> {
        match (self, &set.kind) {
            (Axis::Time, ResultKind::Step { time }) => Some(*time),
            (Axis::Frequency, ResultKind::Frequency { frequency_hz })
            | (Axis::ModeFrequency, ResultKind::Mode { frequency_hz, .. }) => Some(*frequency_hz),
            (Axis::BucklingMode, ResultKind::Buckling { index, .. }) => Some(f64::from(*index)),
            (Axis::Subcase, ResultKind::Static) => Some(f64::from(set.subcase)),
            _ => None,
        }
    }
}

/// The axis most of the output sets lie on.
pub fn axis_of(results: &Results) -> Option<Axis> {
    Axis::ALL
        .into_iter()
        .map(|a| (a, results.sets.iter().filter(|s| a.of(s).is_some()).count()))
        .filter(|a| a.1 > 0)
        .fold(None, |best: Option<(Axis, usize)>, a| match best {
            Some(b) if b.1 >= a.1 => Some(b),
            _ => Some(a),
        })
        .map(|a| a.0)
}

/// The vector names found on the sets of an axis, without the suffixes of the
/// parts of a complex result.
pub fn vector_names(results: &Results, axis: Axis) -> Vec<String> {
    let mut out = Vec::new();
    for set in results.sets.iter().filter(|s| axis.of(s).is_some()) {
        for v in &set.vectors {
            let part = [names::IMAGINARY, names::MAGNITUDE, names::PHASE]
                .iter()
                .any(|s| v.name.ends_with(s));
            if !part && !out.contains(&v.name) {
                out.push(v.name.clone());
            }
        }
    }
    out
}

/// The values of one vector at one node or element, along the axis, rising.
pub fn history(results: &Results, axis: Axis, vector: &str, id: Id) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = results
        .sets
        .iter()
        .filter_map(|s| Some([axis.of(s)?, s.vector(vector)?.get(id)?]))
        .collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    out
}

/// One column for the axis and one for each series, rows merged by position.
pub fn csv(axis: Axis, series: &[plot::Series]) -> String {
    let quoted = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut text = quoted(axis.label());
    for s in series {
        text.push(',');
        text.push_str(&quoted(&s.name));
    }
    text.push('\n');
    let mut at: Vec<f64> = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p[0]))
        .collect();
    at.sort_by(f64::total_cmp);
    at.dedup();
    for x in at {
        text.push_str(&format!("{x}"));
        for s in series {
            text.push(',');
            if let Some(p) = s.points.iter().find(|p| p[0] == x) {
                text.push_str(&format!("{}", p[1]));
            }
        }
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{Location, OutputVector, Quantity};

    fn set(time: f64, value: f64) -> ResultSet {
        ResultSet {
            title: String::new(),
            subcase: 1,
            kind: ResultKind::Step { time },
            vectors: vec![OutputVector {
                name: names::T1.into(),
                quantity: Quantity::Displacement,
                location: Location::Node,
                ids: vec![7],
                values: vec![value],
            }],
            provenance: None,
            grid_forces: Vec::new(),
        }
    }

    #[test]
    fn a_history_follows_the_axis_and_becomes_csv() {
        let results = Results {
            sets: vec![set(2.0, 20.0), set(1.0, 10.0)],
        };
        assert_eq!(axis_of(&results), Some(Axis::Time));
        assert_eq!(vector_names(&results, Axis::Time), [names::T1]);
        let points = history(&results, Axis::Time, names::T1, 7);
        assert_eq!(points, [[1.0, 10.0], [2.0, 20.0]]);
        let text = csv(
            Axis::Time,
            &[plot::Series {
                name: "T1 at 7".into(),
                points,
            }],
        );
        assert_eq!(text, "\"Time or load factor\",\"T1 at 7\"\n1,10\n2,20\n");
    }
}
