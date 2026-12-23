//! Sorting the output vectors of a set into groups for the pickers, and
//! finding the triples that can deform a model.

use sf_model::results::names;
use sf_model::{OutputVector, Quantity, ResultSet};

/// What kind of element an elemental vector belongs to, from its name.
fn element_type(name: &str) -> &'static str {
    const TYPES: [(&str, &str); 6] = [
        ("Plate", "Plate"),
        ("Solid", "Solid"),
        ("Bar", "Bar"),
        ("Rod", "Rod"),
        ("Spring", "Spring"),
        ("Shear", "Shear panel"),
    ];
    TYPES
        .iter()
        .find(|(p, _)| name.starts_with(p))
        .map_or("Element", |(_, t)| t)
}

/// The group a vector is listed under, and where the group sorts.
pub fn group_of(v: &OutputVector) -> (u8, String) {
    use Quantity as Q;
    let element = v.location == sf_model::Location::Element;
    let what = match v.quantity {
        Q::Displacement | Q::Rotation => (0, "displacements"),
        Q::ConstraintForce | Q::ConstraintMoment => (1, "constraint forces"),
        Q::AppliedForce | Q::AppliedMoment => (2, "applied loads"),
        Q::Temperature => (3, "temperatures"),
        Q::Stress => (4, "stresses"),
        Q::Strain => (5, "strains"),
        Q::Force | Q::Moment => (6, "forces"),
        Q::Energy => (7, "energy"),
        Q::Other => (8, "other"),
    };
    let mut label = what.1.to_string();
    if element {
        label = format!("{} {label}", element_type(&v.name));
    } else if let Some(c) = label.get(..1) {
        label = format!("{}{}", c.to_uppercase(), &label[1..]);
    }
    (what.0, label)
}

/// The vectors of a set as (group name, indices into `set.vectors`).
pub fn grouped(set: &ResultSet) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(u8, String, Vec<usize>)> = Vec::new();
    for (i, v) in set.vectors.iter().enumerate() {
        let (order, label) = group_of(v);
        match out.iter_mut().find(|g| g.1 == label) {
            Some(g) => g.2.push(i),
            None => out.push((order, label, vec![i])),
        }
    }
    out.sort_by_key(|g| g.0);
    out.into_iter().map(|g| (g.1, g.2)).collect()
}

/// Three component vectors that together make a vector in space.
#[derive(Clone, PartialEq, Debug)]
pub struct Triple {
    pub label: String,
    pub names: [String; 3],
}

/// Every complete or partial triple of nodal components in the set.
pub fn triples(set: &ResultSet) -> Vec<Triple> {
    let mut out: Vec<Triple> = Vec::new();
    for v in set
        .vectors
        .iter()
        .filter(|v| v.location == sf_model::Location::Node)
    {
        let Some((first, rest)) = v.name.split_once(' ') else {
            continue;
        };
        let mut chars = first.chars();
        let (Some(axis @ ('T' | 'R')), Some('1'..='3'), None) =
            (chars.next(), chars.next(), chars.next())
        else {
            continue;
        };
        let parts = [1, 2, 3].map(|n| format!("{axis}{n} {rest}"));
        let label = format!("Total {rest}");
        if !out.iter().any(|t| t.label == label) {
            out.push(Triple {
                label,
                names: parts,
            });
        }
    }
    out
}

/// The default deformation: total translation.
pub fn translation_names() -> [String; 3] {
    [names::T1, names::T2, names::T3].map(str::to_string)
}

/// A set whose translations are the chosen triple, for deforming with it.
/// `None` when the set has none of the three.
pub fn deform_set(set: &ResultSet, chosen: &[String; 3]) -> Option<ResultSet> {
    let vectors: Vec<OutputVector> = chosen
        .iter()
        .zip(translation_names())
        .filter_map(|(from, to)| {
            set.vector(from).map(|v| OutputVector {
                name: to,
                ..v.clone()
            })
        })
        .collect();
    (!vectors.is_empty()).then(|| ResultSet {
        title: set.title.clone(),
        subcase: set.subcase,
        kind: set.kind.clone(),
        vectors,
        provenance: set.provenance.clone(),
        grid_forces: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{Location, ResultKind};

    fn v(name: &str, quantity: Quantity, location: Location) -> OutputVector {
        OutputVector {
            name: name.into(),
            quantity,
            location,
            ids: vec![1],
            values: vec![2.0],
        }
    }

    fn set() -> ResultSet {
        use Location::{Element as E, Node as N};
        use Quantity as Q;
        ResultSet {
            title: "s".into(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors: vec![
                v("Plate Top VonMises Stress", Q::Stress, E),
                v("T3 Translation", Q::Displacement, N),
                v("Total Translation", Q::Displacement, N),
                v("Bar Axial Force", Q::Force, E),
                v("T1 Constraint Force", Q::ConstraintForce, N),
                v("Solid VonMises Stress", Q::Stress, E),
                v("Plate Bot VonMises Stress", Q::Stress, E),
            ],
            provenance: None,
            grid_forces: Vec::new(),
        }
    }

    #[test]
    fn vectors_are_grouped_by_quantity_and_element_type() {
        let groups: Vec<(String, usize)> = grouped(&set())
            .into_iter()
            .map(|(g, v)| (g, v.len()))
            .collect();
        let expected = [
            ("Displacements", 2),
            ("Constraint forces", 1),
            ("Plate stresses", 2),
            ("Solid stresses", 1),
            ("Bar forces", 1),
        ];
        assert_eq!(groups, expected.map(|(g, n)| (g.to_string(), n)));
    }

    #[test]
    fn triples_are_found_and_stand_in_for_translation() {
        let s = set();
        let labels: Vec<String> = triples(&s).into_iter().map(|t| t.label).collect();
        assert_eq!(labels, ["Total Translation", "Total Constraint Force"]);
        let t = &triples(&s)[1];
        let d = deform_set(&s, &t.names);
        assert_eq!(
            d.and_then(|d| d.vector(names::T1).map(|v| v.values.clone())),
            Some(vec![2.0])
        );
        assert_eq!(deform_set(&s, &["a".into(), "b".into(), "c".into()]), None);
    }
}
