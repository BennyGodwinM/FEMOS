//! Every styled component in every state on one screen, for checking the look
//! (`--show components`). Hover, pressed and focused states are drawn with the
//! visuals of that state, as no pointer is there to make them.

use super::tokens::space;
use super::widgets::{self, Variant};
use super::{current, rgb, semibold};
use eframe::egui::{self, Ui};

/// What a widget looks like in a state, forced on for one row.
#[derive(Clone, Copy)]
enum State {
    Normal,
    Hover,
    Pressed,
    Disabled,
}

fn forced<R>(ui: &mut Ui, state: State, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        match state {
            State::Hover => w.inactive = w.hovered,
            State::Pressed => w.inactive = w.active,
            State::Disabled => ui.disable(),
            State::Normal => {}
        }
        add(ui)
    })
    .inner
}

const STATES: [(State, &str); 4] = [
    (State::Normal, "Default"),
    (State::Hover, "Hover"),
    (State::Pressed, "Focus"),
    (State::Disabled, "Disabled"),
];

fn buttons(ui: &mut Ui) {
    egui::Grid::new("gallery-buttons")
        .num_columns(7)
        .spacing([space::M, space::S])
        .show(ui, |ui| {
            for (state, name) in STATES {
                ui.weak(name);
                for (variant, label) in [
                    (Variant::Solid, "Solid"),
                    (Variant::Outline, "Outline"),
                    (Variant::Soft, "Soft"),
                    (Variant::Subtle, "Subtle"),
                    (Variant::Ghost, "Ghost"),
                    (Variant::Link, "Link"),
                ] {
                    forced(ui, state, |ui| widgets::button(ui, variant, label));
                }
                ui.end_row();
            }
        });
}

fn fields(ui: &mut Ui) {
    let mut text = String::from("Aluminium 7075-T6");
    let mut empty = String::new();
    let mut number = 42.5_f64;
    egui::Grid::new("gallery-fields")
        .num_columns(5)
        .spacing([space::M, space::S])
        .show(ui, |ui| {
            for (state, name) in STATES {
                ui.weak(name);
                forced(ui, state, |ui| {
                    let size = egui::vec2(132.0, ui.spacing().interact_size.y);
                    ui.add_sized(size, egui::TextEdit::singleline(&mut text));
                });
                forced(ui, state, |ui| {
                    ui.add_sized(
                        egui::vec2(64.0, ui.spacing().interact_size.y),
                        egui::TextEdit::singleline(&mut empty).hint_text("Title..."),
                    );
                });
                forced(ui, state, |ui| {
                    egui::ComboBox::from_id_salt(("gallery", name))
                        .selected_text("CalculiX")
                        .show_ui(ui, |_| {});
                });
                forced(ui, state, |ui| {
                    ui.add(crate::numbers::drag(ui, &mut number))
                });
                ui.end_row();
            }
        });
}

fn toggles(ui: &mut Ui) {
    let (mut on, mut off) = (true, false);
    egui::Grid::new("gallery-toggles")
        .num_columns(7)
        .spacing([space::M, space::S])
        .show(ui, |ui| {
            for (state, name) in STATES {
                ui.weak(name);
                forced(ui, state, |ui| widgets::checkbox(ui, &mut on, "On"));
                forced(ui, state, |ui| widgets::checkbox(ui, &mut off, "Off"));
                forced(ui, state, |ui| widgets::switch(ui, &mut on, "On"));
                forced(ui, state, |ui| widgets::switch(ui, &mut off, "Off"));
                forced(ui, state, |ui| widgets::radio(ui, true, "Chosen"));
                forced(ui, state, |ui| widgets::radio(ui, false, "Not"));
                ui.end_row();
            }
        });
}

fn menu(ui: &mut Ui) {
    egui::Frame::popup(ui.style()).show(ui, |ui| {
        ui.set_width(220.0);
        for (label, key, on) in [("Open...", "Ctrl+O", false), ("Save", "Ctrl+S", true)] {
            let item = egui::Button::selectable(on, label)
                .min_size(egui::vec2(220.0, 0.0))
                .right_text(egui::RichText::new(format!(" {key} ")).monospace().small());
            let r = ui.add(item);
            chip_behind_key(ui, &r, key);
        }
        ui.separator();
        ui.add_enabled(
            false,
            egui::Button::selectable(false, "Disabled entry").min_size(egui::vec2(220.0, 0.0)),
        );
    });
}

fn chip_behind_key(ui: &Ui, r: &egui::Response, key: &str) {
    crate::menus::kbd_chip(ui, r, key);
}

pub fn show(ui: &mut Ui) {
    let t = current(ui.ctx());
    egui::Frame::new()
        .fill(rgb(t.p.panel))
        .inner_margin(egui::Margin::same(space::XL as i8))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.label(
                egui::RichText::new("Components")
                    .font(semibold(t.font_size + space::M))
                    .color(rgb(t.p.highlighted)),
            );
            ui.add_space(space::M);
            ui.columns(3, |c| {
                let ui = &mut c[0];
                widgets::card(ui, "Buttons", buttons);
                ui.add_space(space::L);
                widgets::card(ui, "Inputs and selects", fields);
                ui.add_space(space::L);
                widgets::card(ui, "Checkbox, switch, radio", toggles);

                let ui = &mut c[1];
                widgets::card(ui, "Tabs", |ui| {
                    let mut tab = 0;
                    widgets::tabs(
                        ui,
                        &mut tab,
                        ["Appearance", "General", "Solvers"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, l)| (i, l.to_string())),
                    );
                });
                ui.add_space(space::L);
                widgets::card(ui, "Badges and keys", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        widgets::badge(ui, "12", t.p.accent);
                        widgets::badge(ui, "Done", t.p.success);
                        widgets::badge(ui, "Running", t.p.info);
                        widgets::badge(ui, "3 warnings", t.p.warning);
                        widgets::badge(ui, "Failed", t.p.error);
                        widgets::kbd(ui, "Ctrl");
                        widgets::kbd(ui, "S");
                        ui.button("Hover me").on_hover_text("A tooltip");
                    });
                });
                ui.add_space(space::L);
                widgets::card(ui, "Selection and rows", |ui| {
                    let _ = ui.selectable_label(true, "Selected row");
                    let _ = ui.selectable_label(false, "Other row");
                    egui::CollapsingHeader::new("Tree branch")
                        .default_open(true)
                        .show(ui, |ui| {
                            let _ = ui.selectable_label(true, "Node 1");
                            let _ = ui.selectable_label(false, "Node 2");
                        });
                });
                ui.add_space(space::L);
                widgets::card(ui, "Slider and progress", |ui| {
                    let mut v = 0.6;
                    ui.add(crate::numbers::slider(ui, &mut v, 0.0..=1.0));
                    ui.add(
                        egui::ProgressBar::new(0.45)
                            .fill(rgb(t.p.accent))
                            .desired_height(space::M),
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Muted text");
                        let _ = ui.link("A link");
                    });
                });

                let ui = &mut c[2];
                widgets::alert(ui, t.p.success, "Analysis finished", "1 output set read.");
                widgets::alert(ui, t.p.info, "Information", "Deck written.");
                widgets::alert(ui, t.p.warning, "Warning", "Two nodes coincide.");
                widgets::alert(ui, t.p.error, "Solver failed", "See the job log.");
                ui.add_space(space::L);
                widgets::card(ui, "Menu", menu);
                ui.add_space(space::L);
                widgets::card(ui, "Table", |ui| {
                    egui::Grid::new("gallery-table")
                        .striped(true)
                        .num_columns(3)
                        .spacing([space::XL, space::XS])
                        .show(ui, |ui| {
                            for h in ["Node", "X", "T3"] {
                                ui.label(
                                    egui::RichText::new(h)
                                        .font(semibold(t.font_size))
                                        .color(rgb(t.p.highlighted)),
                                );
                            }
                            ui.end_row();
                            for i in 1..4 {
                                ui.label(i.to_string());
                                ui.monospace(format!("{:.3}", f64::from(i) * 12.5));
                                ui.monospace(format!("{:.3e}", f64::from(i) * -1.2e-3));
                                ui.end_row();
                            }
                        });
                });
            });
        });
}
