//! What the criteria plot, the vector plot and the freebody display add to the
//! drawn scene: element colours, arrows, value labels and their keys.

use super::geometry::{Built, ContourInfo, Inputs};
use crate::post::criteria::{self, Verdict};
use crate::post::freebody;
use crate::post::vectorplot::{self, At, Sense, VectorKind};
use glam::Vec3;
use sf_model::{Id, ResultSet};
use sf_scene::ColorScale;
use std::collections::HashMap;

/// A line with a head at its far end.
#[derive(Clone, PartialEq, Debug)]
pub struct PlotArrow {
    pub from: Vec3,
    pub to: Vec3,
    /// Animation shift of the grid or element it belongs to.
    pub delta: Vec3,
    pub color: [u8; 4],
    /// Two heads: a moment.
    pub double: bool,
}

/// A value written in the window.
#[derive(Clone, PartialEq, Debug)]
pub struct Tag {
    pub at: Vec3,
    pub delta: Vec3,
    pub text: String,
    pub color: [u8; 4],
    /// Screen offset in points, to keep clear of an arrow head.
    pub offset: [f32; 2],
}

/// Colour and words of each line of a key.
pub type Rows = Vec<([u8; 3], String)>;

#[derive(Clone, Debug, Default)]
pub struct Plots {
    pub arrows: Vec<PlotArrow>,
    pub tags: Vec<Tag>,
    /// Lines written under the view title.
    pub notes: Vec<String>,
    /// A colour key: heading and rows.
    pub key: Option<(String, Rows)>,
    /// A colour bar for arrows coloured by size.
    pub bar: Option<ContourInfo>,
}

fn rgba(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

/// The verdicts of the criteria plot, when it is on and can be made.
pub fn judge(
    i: &Inputs<'_>,
    set: Option<&ResultSet>,
    visible: impl Fn(Id) -> bool,
) -> Option<(String, Vec<Verdict>)> {
    if !i.display.criteria {
        return None;
    }
    let set = set?;
    let vector = match &i.display.vector {
        Some(name) => set.vector(name),
        None => set.vectors.first(),
    }?;
    let verdicts = criteria::evaluate(i.model, vector, i.post.limits(), visible);
    Some((vector.name.clone(), verdicts))
}

/// Colour of every judged element; the rest take `no_data`.
pub fn colors(
    i: &Inputs<'_>,
    verdicts: &[Verdict],
    no_data: [u8; 3],
) -> impl Fn(Id) -> Option<[u8; 4]> {
    let by_element: HashMap<Id, bool> = verdicts.iter().map(|v| (v.element, v.fails)).collect();
    let (pass, fail) = (
        rgba(i.post.criteria_pass_color),
        rgba(i.post.criteria_fail_color),
    );
    let none = rgba(no_data);
    move |id| {
        Some(match by_element.get(&id) {
            Some(true) => fail,
            Some(false) => pass,
            None => none,
        })
    }
}

/// The middle of an element as drawn, and its animation shift.
fn centre(built: &Built, i: &Inputs<'_>, element: Id) -> Option<(Vec3, Vec3)> {
    let nodes = &i.model.elements.get(&element)?.nodes;
    let mut sum = (Vec3::ZERO, Vec3::ZERO, 0.0_f32);
    for id in nodes {
        if let Some(p) = built.positions.get(id) {
            sum.0 += *p;
            sum.1 += built.node_delta.get(id).copied().unwrap_or(Vec3::ZERO);
            sum.2 += 1.0;
        }
    }
    (sum.2 > 0.0).then(|| (sum.0 / sum.2, sum.1 / sum.2))
}

fn node(built: &Built, id: Id) -> Option<(Vec3, Vec3)> {
    let delta = built.node_delta.get(&id).copied().unwrap_or(Vec3::ZERO);
    built.positions.get(&id).map(|p| (*p, delta))
}

fn model_size(built: &Built) -> f32 {
    let mut points = built.positions.values().filter(|p| p.is_finite());
    let Some(&first) = points.next() else {
        return 0.0;
    };
    let (lo, hi) = points.fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    (hi - lo).length()
}

pub fn add(
    built: &mut Built,
    i: &Inputs<'_>,
    set: Option<&ResultSet>,
    verdicts: Option<&(String, Vec<Verdict>)>,
) {
    let Some(set) = set else {
        return;
    };
    if let Some((vector, verdicts)) = verdicts {
        add_criteria(built, i, vector, verdicts);
    }
    if i.display.vectors {
        add_vectors(built, i, set);
    }
    if let Some(fb) = &i.display.freebody {
        add_freebody(built, i, set, fb);
    }
}

fn add_criteria(built: &mut Built, i: &Inputs<'_>, vector: &str, verdicts: &[Verdict]) {
    let post = i.post;
    let number = |v: f64| post.value_format.value(v);
    let failing = verdicts.iter().filter(|v| v.fails).count();
    let words = post.limits().words(number);
    built.plots.notes.push(format!(
        "Criteria: {vector} fails {words}\n{failing} of {} elements fail",
        verdicts.len()
    ));
    let mut rows = vec![(post.criteria_fail_color, format!("Fails ({words})"))];
    if !post.criteria_failing_only {
        rows.push((post.criteria_pass_color, "Passes".to_string()));
    }
    built.plots.key = Some(("Criteria".to_string(), rows));
    if !post.criteria_labels {
        return;
    }
    let failed = verdicts.iter().filter(|v| v.fails);
    let passed = verdicts
        .iter()
        .filter(|v| !v.fails && !post.criteria_failing_only);
    for v in failed.chain(passed).take(post.criteria_max_labels) {
        if let Some((at, delta)) = centre(built, i, v.element) {
            built.plots.tags.push(Tag {
                at,
                delta,
                text: number(v.value),
                offset: [0.0; 2],
                color: rgba(if v.fails {
                    post.criteria_fail_color
                } else {
                    post.criteria_pass_color
                }),
            });
        }
    }
}

fn add_vectors(built: &mut Built, i: &Inputs<'_>, set: &ResultSet) {
    let post = i.post;
    let kind = post.vector_quantity;
    let mut list = match vectorplot::arrows(i.model, set, kind, post.vector_face) {
        Ok(list) => list,
        Err(why) => {
            built.plots.notes.push(format!("Vector plot: {why}"));
            return;
        }
    };
    list.sort_by(|a, b| b.size.total_cmp(&a.size));
    let total = list.len();
    list.truncate(post.vector_max_arrows);
    let (largest, smallest) = (
        list.first().map_or(0.0, |a| a.size),
        list.last().map_or(0.0, |a| a.size),
    );
    let length = post.vector_scale * model_size(built);
    let number = |v: f64| post.value_format.value(v);
    let v = &i.graphics.view;
    let scale = ColorScale {
        map: v.contour_map.map(),
        reversed: v.contour_reversed,
        no_data: rgba(v.no_data),
    };
    let span = largest - smallest;
    let principal = kind == VectorKind::Principal;
    for a in &list {
        let place = match a.at {
            At::Node(id) => node(built, id),
            At::Element(id) => centre(built, i, id),
        };
        let Some((at, delta)) = place else {
            continue;
        };
        let reach = length * (a.size / largest) as f32;
        let along = Vec3::from_array(a.direction.map(|x| x as f32)) * reach;
        let color = match a.sense {
            Sense::Tension => rgba(post.tension_color),
            Sense::Compression => rgba(post.compression_color),
            Sense::Along => {
                let t = if span > 0.0 {
                    (a.size - smallest) / span
                } else {
                    1.0
                };
                scale.color(t as f32)
            }
        };
        let arrow = |from: Vec3, to: Vec3| PlotArrow {
            from,
            to,
            delta,
            color,
            double: false,
        };
        let half = along * 0.5;
        let tip = match a.sense {
            Sense::Along => {
                built.plots.arrows.push(arrow(at, at + along));
                at + along
            }
            Sense::Tension => {
                built.plots.arrows.push(arrow(at, at + half));
                built.plots.arrows.push(arrow(at, at - half));
                at + half
            }
            Sense::Compression => {
                built.plots.arrows.push(arrow(at + half, at));
                built.plots.arrows.push(arrow(at - half, at));
                at + half
            }
        };
        built.fit_points.push(tip);
        if post.vector_labels && built.plots.tags.len() < post.criteria_max_labels {
            built.plots.tags.push(Tag {
                at: tip,
                delta,
                text: number(a.size),
                offset: [0.0; 2],
                color,
            });
        }
    }
    let what = if principal {
        format!("{}, {} face", kind.label(), post.vector_face.label())
    } else {
        kind.label().to_string()
    };
    let mut note = format!(
        "Vectors: {what}, {} to {}",
        number(smallest),
        number(largest)
    );
    if total > list.len() {
        note.push_str(&format!(" (the {} largest of {total})", list.len()));
    }
    built.plots.notes.push(note);
    if principal {
        built.plots.key = Some((
            "Principal stress".to_string(),
            vec![
                (post.tension_color, "Tension".to_string()),
                (post.compression_color, "Compression".to_string()),
            ],
        ));
    } else {
        built.plots.bar = Some(ContourInfo {
            title: kind.label().to_string(),
            set_title: set.title.clone(),
            min: smallest,
            max: largest,
            note: "arrow colour".to_string(),
        });
    }
}

fn add_freebody(built: &mut Built, i: &Inputs<'_>, set: &ResultSet, fb: &freebody::Freebody) {
    let post = i.post;
    let point = (!post.freebody_auto_point).then_some(post.freebody_point);
    let b = match freebody::balance(i.model, set, fb, point) {
        Ok(b) => b,
        Err(why) => {
            built.plots.notes.push(format!("Freebody: {why}"));
            return;
        }
    };
    let number = |v: f64| post.value_format.value(v);
    built
        .plots
        .notes
        .push(freebody::lines(&b, number).join("\n"));
    let size = |v: [f64; 3]| v[0].hypot(v[1]).hypot(v[2]);
    let largest_force = b.forces.iter().map(|f| size(f.force)).fold(0.0, f64::max);
    let largest_moment = b.forces.iter().map(|f| size(f.moment)).fold(0.0, f64::max);
    let length = post.vector_scale * model_size(built);
    // Round-off from the balance is not a force.
    let noise = 1e-6;
    for f in &b.forces {
        let Some((at, delta)) = node(built, f.node) else {
            continue;
        };
        let mut draw = |value: [f64; 3], largest: f64, color: [u8; 3], double: bool| {
            let n = size(value);
            if largest <= 0.0 || n <= noise * largest {
                return;
            }
            let along =
                Vec3::from_array(value.map(|x| (x / n) as f32)) * (length * (n / largest) as f32);
            // The head of the arrow ends on the grid.
            built.plots.arrows.push(PlotArrow {
                from: at - along,
                to: at,
                delta,
                color: rgba(color),
                double,
            });
            built.fit_points.push(at - along);
            if post.freebody_labels && built.plots.tags.len() < post.criteria_max_labels {
                built.plots.tags.push(Tag {
                    at: at - along,
                    delta,
                    text: number(n),
                    offset: if double { [34.0, 16.0] } else { [0.0; 2] },
                    color: rgba(color),
                });
            }
        };
        draw(f.force, largest_force, post.freebody_force_color, false);
        if post.freebody_moments {
            draw(f.moment, largest_moment, post.freebody_moment_color, true);
        }
    }
    let mut rows = vec![(post.freebody_force_color, "Force".to_string())];
    if post.freebody_moments && largest_moment > 0.0 {
        rows.push((post.freebody_moment_color, "Moment".to_string()));
    }
    built.plots.key = Some(("Freebody".to_string(), rows));
}
