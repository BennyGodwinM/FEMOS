//! The View Select and Rotate windows.

use super::config::DisplayMode;
use super::geometry::{shown_set, DeformScale, Range};
use crate::document::Document;
use crate::settings::Graphics;
use crate::theme::space;
use crate::viewport::Viewport;
use eframe::egui::{self, Rect};

pub fn show(
    ui: &egui::Ui,
    rect: Rect,
    view: &mut Viewport,
    doc: &Document,
    graphics: &mut Graphics,
) {
    let corner = rect.left_top() + egui::vec2(12.0, 70.0);
    if view.view_select_open {
        let mut open = true;
        egui::Window::new("View Select")
            .open(&mut open)
            .default_pos(corner)
            .resizable(false)
            .show(ui.ctx(), |ui| view_select(ui, view, doc, graphics));
        view.view_select_open = open;
    }
    if view.rotate_open {
        let mut open = true;
        egui::Window::new("Rotate View")
            .open(&mut open)
            .default_pos(corner)
            .resizable(false)
            .show(ui.ctx(), |ui| rotate(ui, view, graphics));
        view.rotate_open = open;
    }
}

fn rotate(ui: &mut egui::Ui, view: &mut Viewport, graphics: &mut Graphics) {
    let step = &mut graphics.view.rotate_step_deg;
    ui.horizontal(|ui| {
        ui.label("Step, degrees");
        ui.add(crate::numbers::drag(ui, step).range(1.0..=180.0));
    });
    let step = *step;
    egui::Grid::new("rotate").num_columns(3).show(ui, |ui| {
        for (axis, name) in ["Screen X", "Screen Y", "Screen Z"].into_iter().enumerate() {
            ui.label(name);
            if ui.button("-").clicked() {
                view.rotate_screen(axis, -step);
            }
            if ui.button("+").clicked() {
                view.rotate_screen(axis, step);
            }
            ui.end_row();
        }
    });
}

fn view_select(ui: &mut egui::Ui, view: &mut Viewport, doc: &Document, graphics: &mut Graphics) {
    let v = &mut graphics.view;
    egui::Grid::new("view-select")
        .num_columns(2)
        .spacing([space::L, 5.0])
        .show(ui, |ui| {
            ui.label("Model style");
            egui::ComboBox::from_id_salt("mode")
                .selected_text(v.display_mode.label())
                .show_ui(ui, |ui| {
                    for m in DisplayMode::ALL {
                        ui.selectable_value(&mut v.display_mode, *m, m.label());
                    }
                });
            ui.end_row();
            ui.label("Projection");
            ui.horizontal(|ui| {
                crate::theme::radio_value(ui, &mut v.perspective, false, "Orthographic");
                crate::theme::radio_value(ui, &mut v.perspective, true, "Perspective");
            });
            ui.end_row();
        });
    ui.separator();
    if doc.results.sets.is_empty() {
        ui.weak("The model has no results.");
        return;
    }
    let d = &mut view.display;
    egui::Grid::new("results")
        .num_columns(2)
        .spacing([space::L, 5.0])
        .show(ui, |ui| {
            let current = d.output_set.or(doc.active.output_set).unwrap_or(1);
            let title = |id: u32| match doc.results.sets.get((id as usize).saturating_sub(1)) {
                Some(s) => format!("{id}..{}", crate::entity::set_name(s)),
                None => "none".into(),
            };
            ui.label("Output set");
            egui::ComboBox::from_id_salt("set")
                .selected_text(title(current))
                .show_ui(ui, |ui| {
                    for id in 1..=doc.results.sets.len() as u32 {
                        if ui.selectable_label(current == id, title(id)).clicked() {
                            d.output_set = Some(id);
                        }
                    }
                });
            ui.end_row();

            ui.label("Deformed shape");
            ui.horizontal(|ui| {
                crate::theme::checkbox(ui, &mut d.deform, "On");
                let mut auto = d.deform_scale == DeformScale::Auto;
                if crate::theme::checkbox(ui, &mut auto, "Auto scale").changed() {
                    d.deform_scale = if auto {
                        DeformScale::Auto
                    } else {
                        DeformScale::Factor(1.0)
                    };
                }
                if let DeformScale::Factor(f) = &mut d.deform_scale {
                    ui.add(crate::numbers::drag(ui, f).speed(0.5));
                }
            });
            ui.end_row();

            ui.label("Contour");
            crate::theme::checkbox(ui, &mut d.contour, "On");
            ui.end_row();

            let set = shown_set(&doc.results, d, doc.active);
            let first = set
                .and_then(|s| s.vectors.first())
                .map(|v| v.name.clone())
                .unwrap_or_default();
            let name = d.vector.clone().unwrap_or(first);
            ui.label("Vector");
            egui::ComboBox::from_id_salt("vector")
                .selected_text(&name)
                .show_ui(ui, |ui| {
                    for vector in set.map(|s| s.vectors.as_slice()).unwrap_or_default() {
                        if ui
                            .selectable_label(vector.name == name, &vector.name)
                            .clicked()
                        {
                            d.vector = Some(vector.name.clone());
                        }
                    }
                });
            ui.end_row();

            ui.label("Colour range");
            ui.horizontal(|ui| {
                let mut auto = d.range == Range::Auto;
                if crate::theme::checkbox(ui, &mut auto, "Auto").changed() {
                    let now = set
                        .and_then(|s| s.vector(&name))
                        .and_then(|v| v.range())
                        .unwrap_or((0.0, 1.0));
                    d.range = if auto {
                        Range::Auto
                    } else {
                        Range::Manual(now.0, now.1)
                    };
                }
                if let Range::Manual(lo, hi) = &mut d.range {
                    let speed = ((*hi - *lo).abs() / 200.0).max(1e-9);
                    ui.add(crate::numbers::drag(ui, lo).speed(speed).max_decimals(8));
                    ui.label("to");
                    ui.add(crate::numbers::drag(ui, hi).speed(speed).max_decimals(8));
                }
            });
            ui.end_row();
        });
}
