//! `results`: output sets and their vectors. Sets are numbered from 1, as in
//! the Model Info tree.

use super::*;
use crate::convert::to_dynamic;
use crate::sandbox::Grants;
use rhai::ImmutableString;
use serde_json::json;
use sf_model::{Location, Model, OutputVector, Quantity, ResultKind, ResultSet, Results};
use std::path::Path;

/// Reads an F06, FRD or DAT file and checks that it belongs to `model`.
pub(crate) fn read_results(path: &Path, model: &Model) -> Result<(Results, Vec<String>), String> {
    if model.nodes.is_empty() {
        return Err(
            "the model has no nodes; open or import the model the results belong to first".into(),
        );
    }
    if !path.is_file() {
        return Err(format!("{}: the file does not exist", path.display()));
    }
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let (results, warnings) = if extension == "f06" {
        sf_f06::read_f06_file(path, Some(model)).map_err(|e| e.to_string())?
    } else {
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let job = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        sf_frd::read_job(dir, &job, Some(model)).map_err(|e| e.to_string())?
    };
    let known = results
        .sets
        .iter()
        .flat_map(|s| &s.vectors)
        .any(|v| match v.location {
            Location::Node => v.ids.iter().any(|i| model.nodes.contains_key(i)),
            Location::Element => v.ids.iter().any(|i| model.elements.contains_key(i)),
        });
    if !known {
        return Err(format!(
            "{}: no result in the file belongs to this model",
            path.display()
        ));
    }
    Ok((results, warnings))
}

fn set_of(r: &Results, n: i64) -> Result<&ResultSet, String> {
    usize::try_from(n)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| r.sets.get(i))
        .ok_or_else(|| format!("there is no output set {n}; there are {}", r.sets.len()))
}

fn vector_of<'a>(r: &'a Results, n: i64, name: &str) -> Result<&'a OutputVector, String> {
    set_of(r, n)?
        .vector(name)
        .ok_or_else(|| format!("output set {n} has no vector '{name}'"))
}

fn describe(set: &ResultSet, id: usize) -> Value {
    let kind = serde_json::to_value(&set.kind).unwrap_or(Value::Null);
    let names: Vec<&str> = set.vectors.iter().map(|v| v.name.as_str()).collect();
    json!({"id": id, "title": set.title, "subcase": set.subcase, "kind": kind, "vectors": names})
}

/// The smallest or largest finite value and where it is.
fn extreme(v: &OutputVector, largest: bool) -> Value {
    let found = v
        .ids
        .iter()
        .zip(&v.values)
        .filter(|(_, x)| x.is_finite())
        .reduce(|best, next| {
            if (largest && next.1 > best.1) || (!largest && next.1 < best.1) {
                next
            } else {
                best
            }
        });
    found.map_or(Value::Null, |(i, x)| json!({"id": i, "value": x}))
}

fn read<H: Host, R>(c: &Ctx<H>, f: impl FnOnce(&Results) -> Result<R, String>) -> Fallible<R> {
    c.host(|h| f(h.results()))
}

pub(crate) fn load<H: Host>(c: &Ctx<H>, grants: &Grants, path: &str) -> Fallible<i64> {
    let path = grants
        .resolve(path, false)
        .map_err(|e| c.failure(format!("{} {e}", crate::REFUSED)))?;
    c.host(|h| {
        let (mut results, warnings) = read_results(&path, h.model())?;
        for w in warnings {
            h.message(crate::Level::Warning, &format!("Results: {w}"));
        }
        let first = h.results().sets.len() as i64 + 1;
        h.results_mut().sets.append(&mut results.sets);
        Ok(first)
    })
}

pub(crate) fn register<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! f {
        ($signature:literal, $about:literal, $example:literal, |$c:ident $(, $a:ident : $t:ty)*| -> $out:ty $body:block) => {{
            let $c = ctx.clone();
            def!(r, $signature, $about, $example, move |_: ResultsObj $(, $a: $t)*| -> Fallible<$out> { $body });
        }};
    }
    type S = ImmutableString;
    f!("load(path) -> first set", "Reads an F06, FRD or DAT file onto the model and returns the number of the first new output set.", "let first = results.load(\"plate.f06\");", |c, p: S| -> i64 { load(&c, &c.grants, &p) });
    f!(
        "count() -> int",
        "Number of output sets.",
        "print(results.count());",
        |c| -> i64 { read(&c, |r| Ok(r.sets.len() as i64)) }
    );
    f!(
        "clear()",
        "Discards every output set.",
        "results.clear();",
        |c| -> () {
            c.host(|h| {
                h.results_mut().sets.clear();
                Ok(())
            })
        }
    );
    f!(
        "sets() -> array",
        "All output sets as #{id, title, subcase, kind, vectors}.",
        "for s in results.sets() { print(s.title); }",
        |c| -> Array {
            read(&c, |r| {
                Ok(r.sets
                    .iter()
                    .enumerate()
                    .map(|(i, s)| to_dynamic(&describe(s, i + 1)))
                    .collect())
            })
        }
    );
    f!(
        "vectors(set) -> array",
        "Names of the vectors of a set.",
        "print(results.vectors(1));",
        |c, n: i64| -> Array {
            read(&c, |r| {
                Ok(set_of(r, n)?
                    .vectors
                    .iter()
                    .map(|v| Dynamic::from(v.name.clone()))
                    .collect())
            })
        }
    );
    f!(
        "has(set, vector) -> bool",
        "Whether the set has that vector.",
        "if results.has(1, \"T3 Translation\") { print(\"ok\"); }",
        |c, n: i64, v: S| -> bool { read(&c, |r| Ok(set_of(r, n)?.vector(&v).is_some())) }
    );
    f!(
        "location(set, vector) -> string",
        "\"node\" or \"element\".",
        "print(results.location(1, \"T3 Translation\"));",
        |c, n: i64, v: S| -> String {
            read(&c, |r| {
                Ok(match vector_of(r, n, &v)?.location {
                    Location::Node => "node".into(),
                    Location::Element => "element".into(),
                })
            })
        }
    );
    f!(
        "ids(set, vector) -> array",
        "Node or element ids of a vector, ascending.",
        "let ids = results.ids(1, \"T3 Translation\");",
        |c, n: i64, v: S| -> Array {
            read(&c, |r| {
                Ok(vector_of(r, n, &v)?
                    .ids
                    .iter()
                    .map(|i| Dynamic::from(i64::from(*i)))
                    .collect())
            })
        }
    );
    f!(
        "values(set, vector) -> array",
        "Values of a vector, in the order of `ids`.",
        "let t3 = results.values(1, \"T3 Translation\");",
        |c, n: i64, v: S| -> Array {
            read(&c, |r| {
                Ok(vector_of(r, n, &v)?
                    .values
                    .iter()
                    .map(|x| Dynamic::from(*x))
                    .collect())
            })
        }
    );
    f!(
        "value(set, vector, id) -> float or ()",
        "The value at one node or element.",
        "let uz = results.value(1, \"T3 Translation\", 22);",
        |c, n: i64, v: S, i: i64| -> Dynamic {
            let i = id(i)?;
            read(&c, |r| {
                Ok(vector_of(r, n, &v)?
                    .get(i)
                    .map_or(Dynamic::UNIT, Dynamic::from))
            })
        }
    );
    f!(
        "max(set, vector) -> #{id, value}",
        "Largest value and where it is, or () if there is none.",
        "let m = results.max(1, \"Total Translation\"); print(m.value);",
        |c, n: i64, v: S| -> Dynamic {
            read(&c, |r| Ok(to_dynamic(&extreme(vector_of(r, n, &v)?, true))))
        }
    );
    f!(
        "min(set, vector) -> #{id, value}",
        "Smallest value and where it is, or () if there is none.",
        "print(results.min(1, \"T3 Translation\").value);",
        |c, n: i64, v: S| -> Dynamic {
            read(&c, |r| {
                Ok(to_dynamic(&extreme(vector_of(r, n, &v)?, false)))
            })
        }
    );
    f!(
        "translation(set, node) -> [x, y, z] or ()",
        "Displacement of a node in the basic system.",
        "let u = results.translation(1, 22);",
        |c, n: i64, node: i64| -> Dynamic {
            let node = id(node)?;
            read(&c, |r| {
                Ok(set_of(r, n)?.translation(node).map_or(Dynamic::UNIT, |t| {
                    Dynamic::from_array(t.map(Dynamic::from).to_vec())
                }))
            })
        }
    );
    f!(
        "add_set(title) -> set",
        "A new, empty output set for values the script works out.",
        "let s = results.add_set(\"Margins\");",
        |c, title: S| -> i64 {
            c.host(|h| {
                h.results_mut().sets.push(ResultSet {
                    title: title.to_string(),
                    subcase: 0,
                    kind: ResultKind::Static,
                    vectors: Vec::new(),
                    provenance: None,
                    grid_forces: Vec::new(),
                });
                Ok(h.results().sets.len() as i64)
            })
        }
    );
    f!(
        "add_vector(set, name, location, ids, values)",
        "Adds a vector over \"node\" or \"element\" ids to a set, so that it can be contoured.",
        "results.add_vector(s, \"Margin\", \"element\", [1, 2], [0.4, 0.1]);",
        |c, n: i64, name: S, location: S, ids: Array, values: Array| -> () {
            let location = match location.as_str() {
                "node" => Location::Node,
                "element" => Location::Element,
                _ => return Err(fail("the location is \"node\" or \"element\"")),
            };
            let ids = id_list(&ids, "ids")?;
            let values = numbers(&values, "values")?;
            if ids.len() != values.len() {
                return Err(fail("ids and values must have the same length"));
            }
            let mut pairs: Vec<(u32, f64)> = ids.into_iter().zip(values).collect();
            pairs.sort_by_key(|p| p.0);
            pairs.dedup_by_key(|p| p.0);
            c.host(|h| {
                let count = h.results().sets.len();
                let set = usize::try_from(n)
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .and_then(|i| h.results_mut().sets.get_mut(i));
                let set =
                    set.ok_or_else(|| format!("there is no output set {n}; there are {count}"))?;
                set.vectors.retain(|v| v.name != name.as_str());
                set.vectors.push(OutputVector {
                    name: name.to_string(),
                    quantity: Quantity::Other,
                    location,
                    ids: pairs.iter().map(|p| p.0).collect(),
                    values: pairs.iter().map(|p| p.1).collect(),
                });
                Ok(())
            })
        }
    );
}
