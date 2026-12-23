//! "Save changes?" before a command that would lose them.

use crate::commands::{self, Command};
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    let Some(pending) = s.pending.clone() else {
        return;
    };
    enum Answer {
        Save,
        Discard,
        Cancel,
    }
    let mut answer = None;
    let modal = crate::theme::modal(ctx, egui::Id::unique("unsaved")).show(ctx, |ui| {
        ui.set_width(340.0);
        ui.strong("Unsaved changes");
        ui.add_space(space::XS);
        ui.label(format!("Save changes to {}?", s.doc.file_name()));
        ui.add_space(space::L);
        ui.horizontal(|ui| {
            if crate::theme::primary(ui, "Save").clicked() {
                answer = Some(Answer::Save);
            }
            if ui.button("Don't Save").clicked() {
                answer = Some(Answer::Discard);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if modal.should_close() {
        answer = Some(Answer::Cancel);
    }
    match answer {
        Some(Answer::Save) => {
            s.pending = None;
            commands::dispatch(s, Command::Save);
            // Still dirty means the save was cancelled or failed: keep the document.
            if !s.needs_saving() {
                commands::run(s, pending);
            }
        }
        Some(Answer::Discard) => {
            s.pending = None;
            commands::run(s, pending);
        }
        Some(Answer::Cancel) => s.pending = None,
        None => {}
    }
}
