//! What is painted by egui over the 3D drawing: the legend, the view axes and
//! the entity labels.

use super::config::Extra;
use super::geometry::{Built, ContourInfo};
use crate::post::format::NumberFormat;
use crate::post::settings::PostSettings;
use crate::settings::Graphics;
use crate::theme::stroke;
use crate::theme::{radii, rgb, Palette};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke};
use glam::{Vec2, Vec3};
use sf_model::Id;
use sf_scene::ValueAt;
use sf_scene::{Camera, ColorScale, PickMode, PickWhat, Picker};

/// Width in points the legend needs at the right of the window.
pub fn legend_room(g: &Graphics) -> f32 {
    g.view.legend_width + 110.0
}

/// `intervals + 1` evenly spaced values from `min` to `max`.
pub fn legend_ticks(min: f64, max: f64, intervals: u32) -> Vec<f64> {
    let n = intervals.max(1);
    (0..=n)
        .map(|i| {
            if i == n {
                max
            } else {
                min + (max - min) * f64::from(i) / f64::from(n)
            }
        })
        .collect()
}

/// A legend value, with enough digits to tell neighbouring ticks apart.
/// `span` is the whole range shown.
pub fn format_value(v: f64, span: f64) -> String {
    if !v.is_finite() {
        return "-".into();
    }
    let size = if span.abs() > 0.0 {
        span.abs()
    } else {
        v.abs()
    };
    if size == 0.0 {
        return "0".into();
    }
    let big = v.abs().max(size);
    if !(1e-3..1e6).contains(&big) {
        return if v == 0.0 {
            "0".into()
        } else {
            format!("{v:.3e}")
        };
    }
    // Three significant figures across the range.
    let decimals = (2 - size.log10().floor() as i32).clamp(0, 8) as usize;
    let s = format!("{v:.decimals$}");
    if s.starts_with('-') && s.trim_start_matches(['-', '0', '.']).is_empty() {
        s[1..].to_string()
    } else {
        s
    }
}

pub fn format_scale(s: f32) -> String {
    format!("x {}", format_value(f64::from(s), f64::from(s)))
}

/// The legend of a colour-by view: a title and a colour square per entry, in
/// the top right corner.
pub fn swatches(
    painter: &Painter,
    rect: Rect,
    title: &str,
    rows: &[([u8; 3], String)],
    p: &Palette,
    size: f32,
) {
    let font = FontId::proportional(size);
    let title = painter.layout_no_wrap(title.to_string(), font.clone(), rgb(p.text));
    let texts: Vec<_> = rows
        .iter()
        .map(|r| painter.layout_no_wrap(r.1.clone(), font.clone(), rgb(p.text)))
        .collect();
    let line = size + 6.0;
    let width = texts
        .iter()
        .map(|t| t.size().x + size + 6.0)
        .fold(title.size().x, f32::max)
        + 16.0;
    let panel = Rect::from_min_size(
        Pos2::new(rect.right() - width - 8.0, rect.top() + 8.0),
        egui::vec2(width, line * (rows.len() as f32 + 1.0) + 10.0),
    );
    painter.rect_filled(
        panel,
        radii(painter.ctx()).lg,
        rgb(p.elevated).gamma_multiply(0.88),
    );
    let mut at = panel.min + egui::vec2(8.0, 5.0);
    painter.galley(at, title, rgb(p.text));
    for (row, text) in rows.iter().zip(texts) {
        at.y += line;
        let [r, g, b] = row.0;
        let square = Rect::from_min_size(at + egui::vec2(0.0, 1.0), egui::vec2(size, size));
        painter.rect_filled(
            square,
            radii(painter.ctx()).xs,
            egui::Color32::from_rgb(r, g, b),
        );
        painter.galley(at + egui::vec2(size + 6.0, 0.0), text, rgb(p.text));
    }
}

/// Draws the legend in the top right corner and returns the width it takes.
pub fn legend(
    painter: &Painter,
    rect: Rect,
    info: &ContourInfo,
    g: &Graphics,
    numbers: NumberFormat,
    p: &Palette,
    size: f32,
) -> f32 {
    let v = &g.view;
    let font = FontId::proportional(size);
    let small = FontId::proportional(size - 1.0);
    let title = painter.layout_no_wrap(info.title.clone(), font.clone(), rgb(p.text));
    let lines = match info.note.as_str() {
        "" => info.set_title.clone(),
        note => format!("{}\n{note}", info.set_title),
    };
    let set = painter.layout_no_wrap(lines, small.clone(), rgb(p.weak));
    let span = info.max - info.min;
    let levels = if v.contour_levels > 0 {
        v.contour_levels
    } else {
        8
    };
    let values = legend_ticks(info.min, info.max, levels);
    let texts: Vec<String> = values.iter().map(|x| numbers.within(*x, span)).collect();
    let widest = texts
        .iter()
        .map(|t| {
            painter
                .layout_no_wrap(t.clone(), small.clone(), rgb(p.text))
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);

    let head = title.size().y + set.size().y + 10.0;
    let height = (rect.height() * v.legend_height)
        .min(rect.height() - head - 30.0)
        .max(40.0);
    let width = (v.legend_width + 8.0 + widest)
        .max(title.size().x)
        .max(set.size().x)
        + 16.0;
    let panel = Rect::from_min_size(
        Pos2::new(rect.right() - width - 8.0, rect.top() + 8.0),
        egui::vec2(width, head + height + 14.0),
    );
    painter.rect_filled(
        panel,
        radii(painter.ctx()).lg,
        rgb(p.elevated).gamma_multiply(0.88),
    );
    painter.rect_stroke(
        panel,
        radii(painter.ctx()).lg,
        Stroke::new(stroke::THIN, rgb(p.border)),
        egui::StrokeKind::Inside,
    );
    let left = panel.left() + 8.0;
    let title_height = title.size().y;
    painter.galley(Pos2::new(left, panel.top() + 6.0), title, rgb(p.text));
    painter.galley(
        Pos2::new(left, panel.top() + 6.0 + title_height),
        set,
        rgb(p.weak),
    );

    let top = panel.top() + head + 6.0;
    let scale = ColorScale {
        map: v.contour_map.map(),
        reversed: v.contour_reversed,
        no_data: [0; 4],
    };
    let bands = if v.contour_levels > 0 {
        v.contour_levels
    } else {
        64
    };
    let step = height / bands as f32;
    for i in 0..bands {
        // Band 0 is the lowest and sits at the bottom.
        let t = if bands == 1 {
            0.5
        } else {
            i as f32 / (bands - 1) as f32
        };
        let c = scale.color(t);
        let y1 = top + height - step * i as f32;
        let band = Rect::from_min_max(
            Pos2::new(left, y1 - step),
            Pos2::new(left + v.legend_width, y1),
        );
        painter.rect_filled(
            band,
            crate::theme::tokens::SQUARE,
            Color32::from_rgb(c[0], c[1], c[2]),
        );
    }
    // Every tick is marked; values are skipped where they would overlap.
    let gap = height / levels as f32;
    let every = ((small.size + 2.0) / gap).ceil().max(1.0) as usize;
    let last = texts.len() - 1;
    for (i, text) in texts.into_iter().enumerate() {
        let y = top + height - gap * i as f32;
        let x = left + v.legend_width;
        painter.line_segment(
            [Pos2::new(x, y), Pos2::new(x + 4.0, y)],
            Stroke::new(stroke::THIN, rgb(p.weak)),
        );
        if i == last || (i % every == 0 && last - i >= every) {
            painter.text(
                Pos2::new(x + 8.0, y),
                Align2::LEFT_CENTER,
                text,
                small.clone(),
                rgb(p.text),
            );
        }
    }
    width + 8.0
}

/// The arrows and value labels of the criteria plot, the vector plot and the
/// freebody display. `morph` is the animation's vertex shift.
#[allow(clippy::too_many_arguments)]
pub fn plots(
    painter: &Painter,
    rect: Rect,
    camera: &Camera,
    built: &Built,
    morph: f32,
    post: &PostSettings,
    p: &Palette,
    size: f32,
) {
    let area = Vec2::new(rect.width(), rect.height());
    let project = |world: Vec3| {
        camera
            .project(world, area)
            .map(|s| rect.min + egui::vec2(s.x, s.y))
    };
    let painter = painter.with_clip_rect(rect);
    let width = post.vector_width;
    let color32 = |c: [u8; 4]| Color32::from_rgb(c[0], c[1], c[2]);
    for a in &built.plots.arrows {
        let shift = a.delta * morph;
        let (Some(from), Some(to)) = (project(a.from + shift), project(a.to + shift)) else {
            continue;
        };
        let color = color32(a.color);
        painter.line_segment([from, to], Stroke::new(width, color));
        let along = to - from;
        let length = along.length();
        if length < 1.0 {
            // Seen end on: a ring marks the place.
            painter.circle_stroke(to, width * 3.0, Stroke::new(width, color));
            continue;
        }
        let unit = along / length;
        let side = egui::vec2(-unit.y, unit.x);
        let head = (width * 4.0).max(7.0).min(length * 0.45);
        let tips = if a.double { 2 } else { 1 };
        for k in 0..tips {
            let tip = to - unit * head * 0.7 * k as f32;
            let back = tip - unit * head;
            painter.add(egui::Shape::convex_polygon(
                vec![tip, back + side * head * 0.4, back - side * head * 0.4],
                color,
                Stroke::NONE,
            ));
        }
    }
    let font = FontId::proportional(size - 1.0);
    for t in &built.plots.tags {
        let Some(at) = project(t.at + t.delta * morph) else {
            continue;
        };
        let galley = painter.layout_no_wrap(t.text.clone(), font.clone(), rgb(p.text));
        let centre = at + egui::vec2(t.offset[0], t.offset[1]);
        let boxed = Rect::from_center_size(centre, galley.size() + egui::vec2(6.0, 2.0));
        painter.rect_filled(
            boxed,
            radii(painter.ctx()).xs,
            rgb(p.elevated).gamma_multiply(0.85),
        );
        painter.rect_stroke(
            boxed,
            radii(painter.ctx()).xs,
            Stroke::new(stroke::THIN, color32(t.color)),
            egui::StrokeKind::Inside,
        );
        painter.galley(boxed.min + egui::vec2(3.0, 1.0), galley, rgb(p.text));
    }
}

/// The minimum and maximum of the contour, marked and labelled. `morph` is the
/// animation's vertex shift.
#[allow(clippy::too_many_arguments)]
pub fn markers(
    painter: &Painter,
    rect: Rect,
    camera: &Camera,
    built: &Built,
    morph: f32,
    post: &PostSettings,
    p: &Palette,
    size: f32,
    legend_width: f32,
) {
    let area = Vec2::new(rect.width(), rect.height());
    let font = FontId::proportional(size - 1.0);
    // Labels stay clear of the legend.
    let right = (rect.right() - legend_width - 6.0).max(rect.center().x);
    let mut placed: Vec<Rect> = Vec::new();
    for m in &built.markers {
        let Some(s) = camera.project(m.pos + m.delta * morph, area) else {
            continue;
        };
        let at = rect.min + egui::vec2(s.x, s.y);
        let color = rgb(if m.is_max {
            post.max_color
        } else {
            post.min_color
        });
        let diamond =
            [(0.0, -5.0), (5.0, 0.0), (0.0, 5.0), (-5.0, 0.0)].map(|(x, y)| at + egui::vec2(x, y));
        painter.add(egui::Shape::convex_polygon(
            diamond.to_vec(),
            color,
            Stroke::new(stroke::THIN, rgb(p.panel)),
        ));
        let (entity, id) = match m.at {
            ValueAt::Node(id) => ("Node", id),
            ValueAt::Element(id) => ("Elem", id),
        };
        let extreme = if m.is_max { "Max" } else { "Min" };
        let text = post.marker(extreme, &post.value_format.value(m.value), entity, id);
        let galley = painter.layout_no_wrap(text, font.clone(), rgb(p.text));
        let extent = galley.size() + egui::vec2(10.0, 4.0);
        // Above and to the right, kept inside the window and off the other label.
        let mut corner = at + egui::vec2(14.0, if m.is_max { -30.0 } else { 14.0 });
        corner.x = corner.x.min(right - extent.x - 2.0).max(rect.left() + 2.0);
        corner.y = corner
            .y
            .min(rect.bottom() - extent.y - 2.0)
            .max(rect.top() + 2.0);
        let mut boxed = Rect::from_min_size(corner, extent);
        if placed.iter().any(|r| r.intersects(boxed)) {
            boxed = boxed.translate(egui::vec2(0.0, extent.y + 4.0));
        }
        placed.push(boxed);
        painter.line_segment([at, boxed.left_center()], Stroke::new(stroke::THIN, color));
        painter.rect_filled(
            boxed,
            radii(painter.ctx()).sm,
            rgb(p.elevated).gamma_multiply(0.92),
        );
        painter.rect_stroke(
            boxed,
            radii(painter.ctx()).lg,
            Stroke::new(stroke::THIN, color),
            egui::StrokeKind::Inside,
        );
        painter.galley(boxed.min + egui::vec2(5.0, 2.0), galley, rgb(p.text));
    }
}

/// The view-axes triad in the lower left corner.
pub fn axes(painter: &Painter, rect: Rect, camera: &Camera, g: &Graphics, size: f32) {
    let v = &g.view;
    let length = v.axes_size;
    let centre = Pos2::new(rect.left() + length + 16.0, rect.bottom() - length - 16.0);
    let inverse = camera.orientation.inverse();
    let mut axes: Vec<(Vec3, [u8; 3], &str)> = [Vec3::X, Vec3::Y, Vec3::Z]
        .into_iter()
        .zip(v.axis_colors)
        .zip(["X", "Y", "Z"])
        .map(|((axis, color), name)| (inverse * axis, color, name))
        .collect();
    // Farthest first.
    axes.sort_by(|a, b| a.0.z.total_cmp(&b.0.z));
    for (d, color, name) in axes {
        let tip = centre + egui::vec2(d.x, -d.y) * length;
        painter.line_segment([centre, tip], Stroke::new(stroke::THICK, rgb(color)));
        let beyond = centre + egui::vec2(d.x, -d.y) * (length + size * 0.7);
        painter.text(
            beyond,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(size - 1.0),
            rgb(color),
        );
    }
}

#[derive(Clone, PartialEq)]
struct LabelKey {
    camera: Camera,
    size: egui::Vec2,
    version: u64,
    nodes: bool,
    elements: bool,
    visible_only: bool,
    limit: usize,
}

/// Which entity labels are on screen, worked out again only when the view moves.
#[derive(Default)]
pub struct LabelCache {
    key: Option<LabelKey>,
    nodes: Vec<(Vec2, Id)>,
    elements: Vec<(Vec2, Id)>,
    crowded: bool,
}

/// Text with a one-point shadow.
fn shadowed(
    p: &Painter,
    at: Pos2,
    align: Align2,
    text: String,
    font: &FontId,
    color: [u8; 3],
    halo: [u8; 3],
) {
    p.text(
        at + egui::vec2(1.0, 1.0),
        align,
        &text,
        font.clone(),
        rgb(halo),
    );
    p.text(at, align, text, font.clone(), rgb(color));
}

/// Screen positions of each element's centre (mean of its drawn parts).
fn element_centres(built: &Built) -> std::collections::BTreeMap<Id, (Vec3, f32)> {
    let mut sums: std::collections::BTreeMap<Id, (Vec3, f32)> = Default::default();
    let mut add = |id: Id, p: [f32; 3]| {
        if id != 0 {
            let s = sums.entry(id).or_insert((Vec3::ZERO, 0.0));
            s.0 += Vec3::from_array(p);
            s.1 += 1.0;
        }
    };
    let scene = &built.scene;
    for (tri, id) in scene.tris.as_chunks::<3>().0.iter().zip(&scene.tri_element) {
        tri.iter().for_each(|v| add(*id, v.pos));
    }
    for ((ends, id), kind) in scene
        .lines
        .as_chunks::<2>()
        .0
        .iter()
        .zip(&scene.line_element)
        .zip(&scene.line_kind)
    {
        if *kind != sf_scene::LineKind::Edge {
            ends.iter().for_each(|v| add(*id, v.pos));
        }
    }
    for (p, id) in scene.points.iter().zip(&scene.point_element) {
        add(*id, p.pos);
    }
    sums
}

impl LabelCache {
    /// The wanted labels that are on screen, or `None` for a kind over the limit.
    fn gather(&mut self, camera: &Camera, built: &Built, size: Vec2, k: &LabelKey) {
        self.nodes.clear();
        self.elements.clear();
        self.crowded = false;
        let on_screen = |p: Vec3| {
            camera
                .project(p, size)
                .map(|s| s.truncate())
                .filter(|s| s.cmpge(Vec2::ZERO).all() && s.cmple(size).all())
        };
        let picker = Picker::new(&built.scene, camera, size);
        let whole = sf_scene::Rect::from_corners(Vec2::ZERO, size);
        if k.nodes {
            let found: Vec<(Vec2, Id)> = built
                .scene
                .nodes
                .iter()
                .filter_map(|(id, p)| on_screen(*p).map(|s| (s, *id)))
                .collect();
            if found.len() > k.limit {
                self.crowded = true;
            } else if k.visible_only && !built.faces.is_empty() {
                let seen = picker.pick_box(whole, PickMode::Inside, PickWhat::Nodes, true);
                self.nodes = found
                    .into_iter()
                    .filter(|(_, id)| seen.binary_search(id).is_ok())
                    .collect();
            } else {
                self.nodes = found;
            }
        }
        if k.elements {
            let found: Vec<(Vec2, Id)> = element_centres(built)
                .into_iter()
                .filter_map(|(id, (sum, n))| on_screen(sum / n).map(|s| (s, id)))
                .collect();
            if found.len() > k.limit {
                self.crowded = true;
            } else if k.visible_only && !built.faces.is_empty() {
                let seen = picker.pick_box(whole, PickMode::Touching, PickWhat::Elements, true);
                self.elements = found
                    .into_iter()
                    .filter(|(_, id)| seen.binary_search(id).is_ok())
                    .collect();
            } else {
                self.elements = found;
            }
        }
    }

    /// Draws symbol, node and element labels. Returns a note when some were left out.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        painter: &Painter,
        rect: Rect,
        camera: &Camera,
        built: &Built,
        version: u64,
        g: &Graphics,
        colors: &Extra,
    ) -> Option<String> {
        let v = &g.view;
        let size = Vec2::new(rect.width(), rect.height());
        let font = FontId::proportional(v.label_size);
        let at = |s: Vec2| rect.min + egui::vec2(s.x, s.y);
        if built.symbol_labels.len() <= v.label_limit {
            for l in &built.symbol_labels {
                if let Some(s) = camera.project(l.pos, size) {
                    let c = Color32::from_rgb(l.color[0], l.color[1], l.color[2]);
                    painter.text(
                        at(s.truncate()),
                        Align2::LEFT_BOTTOM,
                        &l.text,
                        font.clone(),
                        c,
                    );
                }
            }
        }
        if !(v.show_node_labels || v.show_element_labels) {
            return None;
        }
        let key = LabelKey {
            camera: *camera,
            size: rect.size(),
            version,
            nodes: v.show_node_labels,
            elements: v.show_element_labels,
            visible_only: v.labels_visible_only,
            limit: v.label_limit,
        };
        if self.key.as_ref() != Some(&key) {
            self.gather(camera, built, size, &key);
            self.key = Some(key);
        }
        for (s, id) in &self.nodes {
            let p = at(*s) + egui::vec2(3.0, -2.0);
            shadowed(
                painter,
                p,
                Align2::LEFT_BOTTOM,
                id.to_string(),
                &font,
                colors.label,
                colors.label_halo,
            );
        }
        for (s, id) in &self.elements {
            let (p, c) = (at(*s), colors.element_label);
            shadowed(
                painter,
                p,
                Align2::CENTER_CENTER,
                id.to_string(),
                &font,
                c,
                colors.label_halo,
            );
        }
        self.crowded.then(|| {
            format!(
                "Labels are not drawn: more than {} on screen. Zoom in.",
                v.label_limit
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legend_ticks_span_the_range_exactly() {
        assert_eq!(
            legend_ticks(0.0, 0.16, 4),
            vec![0.0, 0.04, 0.08, 0.12, 0.16]
        );
        assert_eq!(legend_ticks(-1.0, 1.0, 0), vec![-1.0, 1.0]);
    }

    #[test]
    fn values_keep_the_digits_that_matter() {
        assert_eq!(format_value(0.04, 0.16), "0.040");
        assert_eq!(format_value(0.16, 0.16), "0.160");
        assert_eq!(format_value(1234.4, 2000.0), "1234");
        assert_eq!(format_value(12.5, 25.0), "12.5");
        assert_eq!(format_value(0.0, 1e-7), "0");
        assert_eq!(format_value(2.5e-7, 1e-6), "2.500e-7");
        assert_eq!(format_value(-0.0001, 10.0), "0.0");
        assert_eq!(format_value(f64::NAN, 1.0), "-");
    }
}
