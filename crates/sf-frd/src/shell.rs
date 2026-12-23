//! Shells that CalculiX expands through their thickness: mapping the nodes of
//! layered (composite) expansions back to the shell, and the rotations of shell
//! nodes, which CalculiX does not print.
//!
//! A composite shell is written to the `.frd` as one solid per ply, numbered
//! apart from the deck, so its nodes are found by geometry: each lies on the
//! normal of a shell node, within half the thickness of it.
//!
//! The rotation of a node follows from the displacements of its expanded nodes.
//! A straight line along the normal `n`, at height `s`, moves as
//! `u(s) = u0 + s d` with `d = θ × n`; `d` is fitted to the expanded nodes by
//! least squares and `θ = n × d`. The rotation about `n` cannot be seen and is
//! zero.

use crate::expand::{self, Link, Map, Part};
use crate::frd::Frd;
use sf_model::{Element, ElementExtra, Id, Model, PropertyData, V3};
use std::collections::{BTreeMap, HashMap};

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Thickness and reference offset of a layered shell element.
fn layered(model: &Model, e: &Element) -> Option<(f64, f64)> {
    let PropertyData::Laminate { plies, layup, .. } = &model.properties.get(&e.pid)?.data else {
        return None;
    };
    let mut thickness: f64 = plies.iter().map(|p| p.thickness).sum();
    if layup.eq_ignore_ascii_case("SYM") {
        thickness *= 2.0;
    }
    let offset = match e.extra {
        ElementExtra::Shell { z_offset, .. } => z_offset,
        _ => 0.0,
    };
    (thickness > 0.0 && thickness.is_finite()).then_some((thickness, offset))
}

/// A node of a layered shell: where it is, its normal, thickness and offset.
struct Site {
    node: Id,
    at: V3,
    normal: V3,
    half: f64,
    offset: f64,
}

/// Adds links for the expanded nodes of layered shells.
pub(crate) fn map_layered(frd: &Frd, model: &Model, map: &mut Map) {
    let positions = model.node_positions();
    let mut sums: BTreeMap<Id, (V3, f64, f64)> = BTreeMap::new();
    for e in model.elements.values() {
        let corners = expand::corner_total(e.kind);
        if corners == 0 {
            continue;
        }
        let Some((thickness, offset)) = layered(model, e) else {
            continue;
        };
        let points: Vec<V3> = e
            .nodes
            .iter()
            .take(corners)
            .filter_map(|n| positions.get(n).copied())
            .collect();
        let Some(n) = expand::normal(&points) else {
            continue;
        };
        for node in &e.nodes {
            let entry = sums.entry(*node).or_insert(([0.0; 3], 0.0, offset));
            let sign = if dot(entry.0, n) < 0.0 { -1.0 } else { 1.0 };
            entry.0 = std::array::from_fn(|k| entry.0[k] + sign * n[k]);
            entry.1 = f64::max(entry.1, 0.5 * thickness);
        }
    }
    let sites: Vec<Site> = sums
        .into_iter()
        .filter_map(|(node, (sum, half, offset))| {
            Some(Site {
                node,
                at: *positions.get(&node)?,
                normal: expand::unit(sum)?,
                half,
                offset,
            })
        })
        .collect();
    let reach = sites
        .iter()
        .fold(0.0_f64, |m, s| m.max(s.half + s.offset.abs()))
        * 1.01;
    if reach <= 0.0 {
        return;
    }
    let cell = |p: V3| p.map(|v| (v / reach).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, s) in sites.iter().enumerate() {
        grid.entry(cell(s.at)).or_default().push(i);
    }
    for (&id, &p) in &frd.nodes {
        if model.nodes.contains_key(&id) || map.contains_key(&id) {
            continue;
        }
        let home = cell(p);
        let mut best: Option<(f64, usize, f64)> = None;
        for d in 0..27_i64 {
            let shift = [d % 3 - 1, d / 3 % 3 - 1, d / 9 - 1];
            let key: [i64; 3] = std::array::from_fn(|k| home[k].saturating_add(shift[k]));
            for &i in grid.get(&key).into_iter().flatten() {
                let Some(site) = sites.get(i) else { continue };
                let r = sub(p, site.at);
                let s = dot(r, site.normal);
                let off = (dot(r, r) - s * s).max(0.0).sqrt();
                // The file holds coordinates to six figures.
                let tol = 0.02 * site.half + 2e-5 * dot(site.at, site.at).sqrt();
                if off <= tol
                    && (s - site.offset).abs() <= site.half + tol
                    && best.is_none_or(|(b, _, _)| off < b)
                {
                    best = Some((off, i, s - site.offset));
                }
            }
        }
        let Some((_, i, s)) = best else { continue };
        let Some(site) = sites.get(i) else { continue };
        // Only the outer faces count as top and bottom: the rest are interfaces.
        let part = if s > 0.99 * site.half {
            Part::Top
        } else if s < -0.99 * site.half {
            Part::Bottom
        } else {
            Part::Mid
        };
        map.insert(
            id,
            Link {
                node: site.node,
                part,
            },
        );
    }
}
