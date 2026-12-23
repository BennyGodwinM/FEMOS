//! `--show icons`: every icon with its name at 16 and 20 points, for checking.

use super::{paint, Icon};
use eframe::egui::{self, Align2, Rect};

pub fn sheet(ui: &mut egui::Ui) {
    let area = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(area, crate::theme::tokens::SQUARE, ui.visuals().panel_fill);
    let text = ui.visuals().text_color();
    let columns = 6;
    let rows = Icon::ALL.len().div_ceil(columns);
    let cell = egui::vec2(
        area.width() / columns as f32,
        (area.height() / rows as f32).min(34.0),
    );
    for (i, &icon) in Icon::ALL.iter().enumerate() {
        let min = area.min
            + egui::vec2(
                (i / rows) as f32 * cell.x + 8.0,
                (i % rows) as f32 * cell.y + 2.0,
            );
        let mid = min.y + cell.y / 2.0;
        let at = |x: f32, side: f32| {
            Rect::from_min_size(
                egui::pos2(min.x + x, mid - side / 2.0),
                egui::Vec2::splat(side),
            )
        };
        paint(painter, at(0.0, 16.0), icon, true);
        paint(painter, at(24.0, 20.0), icon, true);
        paint(painter, at(52.0, 16.0), icon, false);
        painter.text(
            egui::pos2(min.x + 76.0, mid),
            Align2::LEFT_CENTER,
            format!("{icon:?}"),
            egui::TextStyle::Body.resolve(ui.style()),
            text,
        );
    }
}
