//! Help > About.

use crate::state::AppState;
use eframe::egui;

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    if !s.about_open {
        return;
    }
    let modal = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            ui.heading("Stressfield");
            ui.weak(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(8.0);
            ui.label("Finite element pre- and post-processor for open-source solvers.");
            ui.add_space(8.0);
            ui.weak("MIT licence. Written in Rust with egui.");
            ui.hyperlink(env!("CARGO_PKG_REPOSITORY"));
            ui.add_space(10.0);
            ui.button("Close").clicked()
        })
        .inner
    });
    if modal.inner || modal.should_close() {
        s.about_open = false;
    }
}
