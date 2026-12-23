//! The results table: values of chosen vectors for a list of nodes or
//! elements, with sorting, footer statistics and text output.

use sf_model::{Id, Location, ResultSet};
use std::collections::BTreeSet;

/// One row per id, one column per vector. A missing value is NaN.
#[derive(Clone, Debug, Default)]
pub struct Data {
    /// "Node" or "Element", then the vector names.
    pub headers: Vec<String>,
    pub ids: Vec<Id>,
    pub columns: Vec<Vec<f64>>,
}

/// Collects the values. `only` limits the rows; without it every id any of
/// the vectors has is listed.
pub fn build(
    set: &ResultSet,
    location: Location,
    names: &[String],
    only: Option<&BTreeSet<Id>>,
) -> Data {
    let vectors: Vec<_> = names
        .iter()
        .filter_map(|n| set.vector(n))
        .filter(|v| v.location == location)
        .collect();
    let ids: Vec<Id> = match only {
        Some(chosen) => chosen.iter().copied().collect(),
        None => {
            let all: BTreeSet<Id> = vectors.iter().flat_map(|v| v.ids.iter().copied()).collect();
            all.into_iter().collect()
        }
    };
    let columns = vectors
        .iter()
        .map(|v| {
            ids.iter()
                .map(|id| v.get(*id).unwrap_or(f64::NAN))
                .collect()
        })
        .collect();
    let first = match location {
        Location::Node => "Node",
        Location::Element => "Element",
    };
    let headers = std::iter::once(first.to_string())
        .chain(vectors.iter().map(|v| v.name.clone()))
        .collect();
    Data {
        headers,
        ids,
        columns,
    }
}

/// Row indices in display order. `sort` is (column, ascending), column 0 being
/// the id. Rows without a value come last either way.
pub fn order(data: &Data, sort: Option<(usize, bool)>) -> Vec<u32> {
    let mut rows: Vec<u32> = (0..u32::try_from(data.ids.len()).unwrap_or(u32::MAX)).collect();
    let Some((column, up)) = sort else {
        return rows;
    };
    if column == 0 {
        if !up {
            rows.reverse();
        }
        return rows;
    }
    let Some(values) = data.columns.get(column - 1) else {
        return rows;
    };
    rows.sort_by(|&a, &b| {
        let (x, y) = (values[a as usize], values[b as usize]);
        x.is_nan()
            .cmp(&y.is_nan())
            .then_with(|| if up { x.total_cmp(&y) } else { y.total_cmp(&x) })
    });
    rows
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stats {
    pub count: usize,
    pub min: f64,
    pub max: f64,
    pub sum: f64,
    pub average: f64,
}

/// Over the finite values; `None` when there are none.
pub fn stats(values: &[f64]) -> Option<Stats> {
    let mut s = Stats {
        count: 0,
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        sum: 0.0,
        average: 0.0,
    };
    for &v in values.iter().filter(|v| v.is_finite()) {
        s.count += 1;
        s.min = s.min.min(v);
        s.max = s.max.max(v);
        s.sum += v;
    }
    (s.count > 0).then(|| {
        s.average = s.sum / s.count as f64;
        s
    })
}

fn field(text: &str, separator: char) -> String {
    if text.contains([separator, '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The table with a heading line, values in full precision. Missing values are
/// empty fields.
pub fn text(data: &Data, rows: &[u32], separator: char) -> String {
    let sep = separator.to_string();
    let mut out = data
        .headers
        .iter()
        .map(|h| field(h, separator))
        .collect::<Vec<_>>()
        .join(&sep);
    out.push_str("\r\n");
    for &r in rows {
        let r = r as usize;
        let Some(id) = data.ids.get(r) else { continue };
        out.push_str(&id.to_string());
        for c in &data.columns {
            out.push(separator);
            if let Some(v) = c.get(r).filter(|v| v.is_finite()) {
                out.push_str(&v.to_string());
            }
        }
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::{OutputVector, Quantity, ResultKind};

    fn set() -> ResultSet {
        let v = |name: &str, ids: Vec<Id>, values: Vec<f64>| OutputVector {
            name: name.into(),
            quantity: Quantity::Other,
            location: Location::Node,
            ids,
            values,
        };
        ResultSet {
            title: "s".into(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors: vec![
                v("a,b", vec![1, 2, 3], vec![3.0, -1.0, 4.0]),
                v("c", vec![2], vec![f64::NAN]),
            ],
            provenance: None,
            grid_forces: Vec::new(),
        }
    }

    #[test]
    fn rows_sort_with_missing_values_last_and_statistics_skip_them() {
        let names = ["a,b".to_string(), "c".to_string(), "none".to_string()];
        let d = build(&set(), Location::Node, &names, None);
        assert_eq!((d.headers.len(), d.ids.len()), (3, 3));
        assert_eq!(order(&d, Some((1, true))), [1, 0, 2]);
        assert_eq!(order(&d, Some((1, false))), [2, 0, 1]);
        assert_eq!(order(&d, Some((0, false))), [2, 1, 0]);
        let s = stats(&d.columns[0]);
        assert_eq!(
            s,
            Some(Stats {
                count: 3,
                min: -1.0,
                max: 4.0,
                sum: 6.0,
                average: 2.0
            })
        );
        assert_eq!(stats(&d.columns[1]), None);
    }

    #[test]
    fn csv_text_quotes_headings_and_leaves_missing_values_empty() {
        let only = BTreeSet::from([2, 9]);
        let d = build(
            &set(),
            Location::Node,
            &["a,b".into(), "c".into()],
            Some(&only),
        );
        assert_eq!(
            text(&d, &order(&d, None), ','),
            "Node,\"a,b\",c\r\n2,-1,\r\n9,,\r\n"
        );
        assert_eq!(text(&d, &[0], '\t'), "Node\ta,b\tc\r\n2\t-1\t\r\n");
    }
}
