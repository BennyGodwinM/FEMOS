//! The output summary (List > Output > Summary): extremes of every vector and
//! the applied-load and reaction totals.

use super::format::NumberFormat;
use super::vectors;
use sf_model::{Id, Location, Quantity, ResultSet};

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub group: String,
    pub vector: String,
    pub entity: &'static str,
    /// (value, id); `None` when the vector holds no finite value.
    pub max: Option<(f64, Id)>,
    pub min: Option<(f64, Id)>,
}

pub fn extremes(set: &ResultSet) -> Vec<Line> {
    vectors::grouped(set)
        .into_iter()
        .flat_map(|(group, list)| {
            list.into_iter().filter_map(move |i| {
                let v = set.vectors.get(i)?;
                let mut max: Option<(f64, Id)> = None;
                let mut min: Option<(f64, Id)> = None;
                for (&id, &x) in v.ids.iter().zip(&v.values).filter(|(_, x)| x.is_finite()) {
                    if max.is_none_or(|m| x > m.0) {
                        max = Some((x, id));
                    }
                    if min.is_none_or(|m| x < m.0) {
                        min = Some((x, id));
                    }
                }
                let entity = if v.location == Location::Node {
                    "node"
                } else {
                    "element"
                };
                Some(Line {
                    group: group.clone(),
                    vector: v.name.clone(),
                    entity,
                    max,
                    min,
                })
            })
        })
        .collect()
}

/// Sums of the component vectors of one quantity: (vector name, sum).
pub fn totals(set: &ResultSet, quantity: [Quantity; 2]) -> Vec<(String, f64)> {
    set.vectors
        .iter()
        .filter(|v| v.location == Location::Node && quantity.contains(&v.quantity))
        // Components only; the magnitudes of a "Total" vector do not add up.
        .filter(|v| !v.name.starts_with("Total"))
        .map(|v| {
            (
                v.name.clone(),
                v.values.iter().filter(|x| x.is_finite()).sum(),
            )
        })
        .collect()
}

/// The summary as lines of text.
pub fn text(id: u32, set: &ResultSet, format: NumberFormat) -> Vec<String> {
    let mut out = vec![format!("Output set {id}: {}", crate::entity::set_name(set))];
    if set.vectors.is_empty() {
        out.push("  The set holds no output vectors.".into());
        return out;
    }
    let mut group = String::new();
    for l in extremes(set) {
        if l.group != group {
            group.clone_from(&l.group);
            out.push(format!("  {group}"));
        }
        let at = |x: Option<(f64, Id)>| match x {
            Some((v, id)) => format!("{} at {} {id}", format.value(v), l.entity),
            None => "no data".into(),
        };
        out.push(format!(
            "    {}: max {}, min {}",
            l.vector,
            at(l.max),
            at(l.min)
        ));
    }
    let kinds = [
        (
            "Applied load totals",
            [Quantity::AppliedForce, Quantity::AppliedMoment],
        ),
        (
            "Reaction totals",
            [Quantity::ConstraintForce, Quantity::ConstraintMoment],
        ),
    ];
    for (title, quantity) in kinds {
        let sums = totals(set, quantity);
        if sums.is_empty() {
            out.push(format!("  {title}: not in this output set."));
            continue;
        }
        // A sum that is zero but for round-off reads as zero.
        let big = sums.iter().map(|s| s.1.abs()).fold(0.0, f64::max);
        out.push(format!("  {title} (sums of nodal components)"));
        for (name, sum) in sums {
            let sum = if sum.abs() < big * 1e-9 { 0.0 } else { sum };
            out.push(format!("    {name}: {}", format.value(sum)));
        }
    }
    if let Some(p) = &set.provenance {
        if !p.equilibrium.is_empty() {
            let mut parts = p.equilibrium.split("; ");
            let first = parts.next().unwrap_or_default();
            out.push(format!("  Applied load versus reactions: {first}"));
            out.extend(parts.map(|part| format!("    {part}")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{OutputVector, ResultKind};

    #[test]
    fn extremes_and_totals_skip_missing_values() {
        let v = |name: &str, quantity, values: Vec<f64>| OutputVector {
            name: name.into(),
            quantity,
            location: Location::Node,
            ids: (1..=values.len() as u32).collect(),
            values,
        };
        let set = ResultSet {
            title: "t".into(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors: vec![
                v(
                    "T3 Constraint Force",
                    Quantity::ConstraintForce,
                    vec![2.0, f64::NAN, -0.5],
                ),
                v(
                    "Total Constraint Force",
                    Quantity::ConstraintForce,
                    vec![2.0, 0.5],
                ),
                v("T1 Translation", Quantity::Displacement, vec![f64::NAN]),
            ],
            provenance: None,
            grid_forces: Vec::new(),
        };
        let lines = extremes(&set);
        assert_eq!(lines[0].vector, "T1 Translation");
        assert_eq!(
            (lines[0].max, lines[1].max, lines[1].min),
            (None, Some((2.0, 1)), Some((-0.5, 3)))
        );
        let r = [Quantity::ConstraintForce, Quantity::ConstraintMoment];
        assert_eq!(totals(&set, r), [("T3 Constraint Force".to_string(), 1.5)]);
        let text = text(1, &set, NumberFormat::default()).join("\n");
        assert!(
            text.contains("max no data")
                && text.contains("Applied load totals: not in this output set.")
        );
    }
}
