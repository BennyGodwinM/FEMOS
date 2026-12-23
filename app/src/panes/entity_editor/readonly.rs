//! Results are shown, never edited.

use super::fields::*;
use crate::document::Document;
use crate::entity::{EntityRef, Kind};
use eframe::egui;

pub fn show(ui: &mut egui::Ui, doc: &Document, r: EntityRef) {
    let (headers, rows) = crate::panes::data_table::table(doc, r.kind, &[r]);
    grid(ui, "readonly", |ui| {
        category(ui, "General");
        if let Some(cells) = rows.first() {
            for (h, c) in headers.iter().zip(cells) {
                fixed(ui, h, c.text());
            }
        }
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(4.0);
        ui.weak(match r.kind {
            Kind::Point | Kind::Curve | Kind::Surface | Kind::Solid => {
                "Change geometry with the Geometry menu."
            }
            _ => "Results are read-only.",
        });
    });
}
