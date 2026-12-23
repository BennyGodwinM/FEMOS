//! A small XY plot painted with egui: the function preview of the analysis
//! forms and the Charting window both use it.

use crate::theme::rgb;
use crate::theme::stroke;
use crate::theme::tokens::data;
use eframe::egui;

pub struct Series {
    pub name: String,
    pub points: Vec<[f64; 2]>,
}

/// Distinct in both themes.
const COLOURS: [[u8; 3]; 6] = data::SERIES;

/// Round steps (1, 2 or 5 times a power of ten) giving about `about` intervals.
pub fn ticks(lo: f64, hi: f64, about: usize) -> Vec<f64> {
    let span = hi - lo;
    if !(span > 0.0 && span.is_finite() && lo.is_finite()) {
        return Vec::new();
    }
    let rough = span / about.max(1) as f64;
    let unit = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * unit)
        .find(|&s| s >= rough)
        .unwrap_or(10.0 * unit);
    if step.is_nan() || step <= 0.0 {
        return Vec::new();
    }
    let first = (lo / step).ceil();
    (0..=64)
        .map(|i| (first + f64::from(i)) * step)
        .take_while(|&v| v <= hi + step * 1e-9)
        .collect()
}

/// The range of one coordinate, widened when it has no width.
fn range(series: &[Series], at: usize) -> Option<(f64, f64)> {
    let mut values = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p[at]))
        .filter(|v| v.is_finite());
    let first = values.next()?;
    let (lo, hi) = values.fold((first, first), |(a, b), v| (a.min(v), b.max(v)));
    if hi - lo > hi.abs().max(lo.abs()) * 1e-9 {
        Some((lo, hi))
    } else {
        let pad = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
        Some((lo - pad, hi + pad))
    }
}

pub fn show(ui: &mut egui::Ui, series: &[Series], x_label: &str, y_label: &str, size: egui::Vec2) {
    let p = crate::icons::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        crate::theme::radii(painter.ctx()).md,
        ui.visuals().extreme_bg_color,
    );
    let font = egui::TextStyle::Small.resolve(ui.style());
    let ink = rgb(p.text);
    let (Some(x), Some(y)) = (range(series, 0), range(series, 1)) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Nothing to plot",
            font,
            ink,
        );
        return;
    };
    let pad = (y.1 - y.0) * 0.05;
    let y = (y.0 - pad, y.1 + pad);
    let area = egui::Rect::from_min_max(
        rect.min + egui::vec2(66.0, 18.0),
        rect.max - egui::vec2(12.0, 32.0),
    );
    let to = |q: [f64; 2]| {
        egui::pos2(
            area.left() + ((q[0] - x.0) / (x.1 - x.0)) as f32 * area.width(),
            area.bottom() - ((q[1] - y.0) / (y.1 - y.0)) as f32 * area.height(),
        )
    };
    let grid = egui::Stroke::new(stroke::THIN, rgb(p.gridline));
    for v in ticks(x.0, x.1, 6) {
        let at = to([v, y.0]).x;
        painter.vline(at, area.y_range(), grid);
        painter.text(
            egui::pos2(at, area.bottom() + 3.0),
            egui::Align2::CENTER_TOP,
            crate::entity::num(v),
            font.clone(),
            ink,
        );
    }
    for v in ticks(y.0, y.1, 5) {
        let at = to([x.0, v]).y;
        painter.hline(area.x_range(), at, grid);
        painter.text(
            egui::pos2(area.left() - 4.0, at),
            egui::Align2::RIGHT_CENTER,
            crate::entity::num(v),
            font.clone(),
            ink,
        );
    }
    painter.text(
        egui::pos2(area.center().x, rect.bottom() - 3.0),
        egui::Align2::CENTER_BOTTOM,
        x_label,
        font.clone(),
        ink,
    );
    painter.text(
        rect.min + egui::vec2(6.0, 3.0),
        egui::Align2::LEFT_TOP,
        y_label,
        font.clone(),
        ink,
    );
    let mut legend = rect.right() - 8.0;
    for (i, s) in series.iter().enumerate() {
        let colour = rgb(COLOURS[i % COLOURS.len()]);
        let line: Vec<egui::Pos2> = s
            .points
            .iter()
            .filter(|q| q.iter().all(|v| v.is_finite()))
            .map(|&q| to(q))
            .collect();
        if line.len() <= 60 {
            for &at in &line {
                painter.circle_filled(at, 2.5, colour);
            }
        }
        painter.add(egui::Shape::line(
            line,
            egui::Stroke::new(crate::theme::stroke::MEDIUM, colour),
        ));
        if series.len() > 1 {
            let drawn = painter.text(
                egui::pos2(legend, rect.top() + 3.0),
                egui::Align2::RIGHT_TOP,
                &s.name,
                font.clone(),
                colour,
            );
            legend = drawn.left() - 10.0;
        }
    }
    // The value under the pointer, from the nearest point in x.
    if let Some(at) = response.hover_pos().filter(|q| area.contains(*q)) {
        let wanted = x.0 + f64::from((at.x - area.left()) / area.width()) * (x.1 - x.0);
        let lines: Vec<String> = series
            .iter()
            .filter_map(|s| {
                let q = s
                    .points
                    .iter()
                    .min_by(|a, b| (a[0] - wanted).abs().total_cmp(&(b[0] - wanted).abs()))?;
                Some(format!(
                    "{}: {} at {}",
                    s.name,
                    crate::entity::num(q[1]),
                    crate::entity::num(q[0])
                ))
            })
            .collect();
        painter.vline(at.x, area.y_range(), egui::Stroke::new(stroke::THIN, ink));
        response.on_hover_text_at_pointer(lines.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_round_and_inside() {
        assert_eq!(ticks(0.0, 10.0, 5), [0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        assert!(ticks(-0.013, 0.029, 5)
            .iter()
            .all(|v| (-0.013..=0.029).contains(v)));
        assert!(ticks(1.0, 1.0, 5).is_empty() && ticks(0.0, f64::INFINITY, 5).is_empty());
    }
}
