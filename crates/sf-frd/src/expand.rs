//! Which original node, and which face, each node of CalculiX's expanded mesh
//! belongs to. Two sources: the `.12d` log (exact) and the model (by element
//! number, then nearest node).

use crate::frd::Frd;
use sf_model::{ElementKind, Id, Model, V3};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    /// Shell face on the -normal side.
    Bottom,
    /// Shell face on the +normal side.
    Top,
    /// Mid-thickness node of a shell.
    Mid,
    /// Any section node of a beam or truss.
    Line,
}

#[derive(Clone, Copy)]
pub(crate) struct Link {
    pub node: Id,
    pub part: Part,
}

/// Expanded node number to its origin.
pub(crate) type Map = BTreeMap<Id, Link>;

/// The `.12d` topology is in CalculiX node order, so the position of an
/// expanded node says which original node (by index) and face it came from.
fn layout(line: bool, originals: usize, expanded: usize) -> Option<Vec<(usize, Part)>> {
    use Part::{Bottom, Line, Mid, Top};
    let run = |n: usize, part: Part| (0..n).map(move |i| (i, part));
    let line_nodes = |ix: &[usize]| ix.iter().map(|&i| (i, Line)).collect();
    Some(match (line, originals, expanded) {
        // B31, T3D2 as C3D8.
        (true, 2, 8) => line_nodes(&[0, 1, 1, 0, 0, 1, 1, 0]),
        // B32, T3D3 as C3D20: originals are end, middle, end.
        (true, 3, 20) => line_nodes(&[0, 2, 2, 0, 0, 2, 2, 0, 1, 2, 1, 0, 1, 2, 1, 0, 0, 2, 2, 0]),
        // S3 as C3D6, S4 as C3D8.
        (false, k @ (3 | 4), e) if e == 2 * k => run(k, Bottom).chain(run(k, Top)).collect(),
        // S6 as C3D15, S8 as C3D20.
        (false, k @ (6 | 8), e) if 2 * e == 5 * k => {
            let c = k / 2;
            let mids = |part: Part| (c..k).map(move |i| (i, part));
            run(c, Bottom)
                .chain(run(c, Top))
                .chain(mids(Bottom))
                .chain(mids(Top))
                .chain(run(c, Mid))
                .collect()
        }
        _ => return None,
    })
}

/// Reads the expansion log. Only nodes present in the `.frd` are kept, so a log
/// read against 2D output maps nothing.
pub(crate) fn from_log(text: &str, present: &BTreeMap<Id, V3>, warnings: &mut Vec<String>) -> Map {
    let mut map = Map::new();
    let mut unknown = BTreeSet::new();
    let mut label = String::new();
    let (mut originals, mut expanded): (Vec<Id>, Vec<Id>) = (Vec::new(), Vec::new());
    let mut state = 0; // 0 idle, 1 original nodes, 2 expanded topology
    let text = crate::normalize(text);
    let mut skips = crate::Skips::default();
    for (n, line) in text.lines().chain(std::iter::once("")).enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("ELEMENT") && trimmed.contains("with label") {
            label = trimmed
                .split('"')
                .nth(1)
                .unwrap_or("")
                .trim()
                .chars()
                .take(20)
                .collect();
            originals.clear();
            expanded.clear();
            state = 1;
        } else if trimmed.starts_with("is expanded into") {
            state = 2;
        } else if state > 0 && !trimmed.is_empty() {
            let into = if state == 1 {
                &mut originals
            } else {
                &mut expanded
            };
            for token in trimmed.split_whitespace() {
                match token.parse::<Id>() {
                    Ok(0) => {}
                    Ok(id) => into.push(id),
                    Err(_) => skips.add("expansion log: unreadable node numbers", n),
                }
            }
        } else if state == 2 {
            state = 0;
            let is_line = label.starts_with('B') || label.starts_with("T3D");
            let Some(places) = layout(is_line, originals.len(), expanded.len()) else {
                unknown.insert(label.clone());
                continue;
            };
            for (id, (index, part)) in expanded.iter().zip(places) {
                if let (true, Some(&node)) = (present.contains_key(id), originals.get(index)) {
                    map.entry(*id).or_insert(Link { node, part });
                }
            }
        }
    }
    skips.report(warnings);
    if !unknown.is_empty() {
        let list: Vec<String> = unknown.into_iter().collect();
        warnings.push(format!(
            "expansion log: element types not understood: {}",
            list.join(", ")
        ));
    }
    map
}

fn is_line(kind: ElementKind) -> bool {
    matches!(
        kind,
        ElementKind::Rod | ElementKind::Bar | ElementKind::Beam
    )
}

pub(crate) fn corner_total(kind: ElementKind) -> usize {
    match kind {
        ElementKind::Tria3 | ElementKind::Tria6 => 3,
        ElementKind::Quad4 | ElementKind::Quad8 | ElementKind::Shear => 4,
        _ => 0,
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn unit(v: V3) -> Option<V3> {
    let len = dot(v, v).sqrt();
    (len > 0.0 && len.is_finite()).then(|| [v[0] / len, v[1] / len, v[2] / len])
}

/// Newell normal of a polygon.
pub(crate) fn normal(points: &[V3]) -> Option<V3> {
    let mut n = [0.0; 3];
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    unit(n)
}

/// Adds links for expanded nodes the log did not cover. CalculiX keeps element
/// numbers, so each FRD element with a shell or line element's number and
/// different nodes is that element's expansion; each of its nodes belongs to
/// the nearest node of the element.
pub(crate) fn from_model(frd: &Frd, model: &Model, positions: &BTreeMap<Id, V3>, map: &mut Map) {
    for solid in &frd.elements {
        let Some(element) = model.elements.get(&solid.id) else {
            continue;
        };
        let line = is_line(element.kind);
        if !line && corner_total(element.kind) == 0 {
            continue;
        }
        if solid.nodes.iter().all(|n| element.nodes.contains(n)) {
            continue; // 2D output: the original element
        }
        let own: Vec<(Id, V3)> = element
            .nodes
            .iter()
            .filter_map(|&n| positions.get(&n).map(|&p| (n, p)))
            .collect();
        let corners: Vec<V3> = own
            .iter()
            .take(corner_total(element.kind))
            .map(|c| c.1)
            .collect();
        let up = if line { None } else { normal(&corners) };
        let mut groups: BTreeMap<Id, (V3, Vec<(Id, V3)>)> = BTreeMap::new();
        for &id in &solid.nodes {
            let Some(&p) = frd.nodes.get(&id) else {
                continue;
            };
            let distance = |q: V3| dot(sub(p, q), sub(p, q));
            if let Some(&(node, at)) = own
                .iter()
                .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
            {
                groups
                    .entry(node)
                    .or_insert((at, Vec::new()))
                    .1
                    .push((id, p));
            }
        }
        for (node, (_, members)) in groups {
            let count = members.len() as f64;
            let mean: V3 =
                std::array::from_fn(|k| members.iter().map(|m| m.1[k]).sum::<f64>() / count);
            let heights: Vec<f64> = members
                .iter()
                .map(|m| up.map_or(0.0, |u| dot(sub(m.1, mean), u)))
                .collect();
            let tol = heights.iter().fold(0.0f64, |a, h| a.max(h.abs())) * 0.5;
            for ((id, _), h) in members.iter().zip(&heights) {
                let part = if line {
                    Part::Line
                } else if *h > tol {
                    Part::Top
                } else if *h < -tol {
                    Part::Bottom
                } else {
                    Part::Mid
                };
                map.entry(*id).or_insert(Link { node, part });
            }
        }
    }
}
