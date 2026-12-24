//! Offers the work of sessions that did not end cleanly.

use crate::commands::{self, Command};
use crate::safeio::SafetySettings;
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    // The unsaved-changes question, raised by Open, comes first.
    if s.pending.is_some() {
        return;
    }
    let Some(recovery) = s.recovery.as_deref() else {
        return;
    };
    if !recovery.dialog {
        return;
    }
    enum Answer {
        Open(String),
        Keep(String),
        Discard(String),
        Close,
    }
    let mut answer = None;
    let modal = crate::theme::modal(ctx, egui::Id::unique("recovery")).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.heading("Recover unsaved work");
        ui.label("FEMOS did not close normally. These copies of unsaved work were kept.");
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for o in &recovery.orphans {
                    let name = match &o.meta.original {
                        Some(p) => p.display().to_string(),
                        None => "Never saved to a file".into(),
                    };
                    ui.strong(name);
                    let when = if o.meta.saved_at.is_empty() {
                        "unknown time"
                    } else {
                        &o.meta.saved_at
                    };
                    ui.label(format!(
                        "Copied {when}: {} nodes, {} elements.",
                        o.meta.nodes, o.meta.elements
                    ));
                    ui.horizontal(|ui| {
                        if ui.button("Open").clicked() {
                            answer = Some(Answer::Open(o.id.clone()));
                        }
                        if ui.button("Keep for later").clicked() {
                            answer = Some(Answer::Keep(o.id.clone()));
                        }
                        if ui
                            .button("Discard")
                            .on_hover_text("Deletes this copy for good")
                            .clicked()
                        {
                            answer = Some(Answer::Discard(o.id.clone()));
                        }
                    });
                    ui.separator();
                }
            });
        if ui.button("Close and keep all").clicked() {
            answer = Some(Answer::Close);
        }
    });
    if modal.should_close() {
        answer = Some(Answer::Close);
    }
    let Some(recovery) = s.recovery.as_deref_mut() else {
        return;
    };
    match answer {
        Some(Answer::Open(id)) => commands::dispatch(s, Command::OpenRecovery(id)),
        Some(Answer::Keep(id)) => recovery.keep_for_later(&id),
        Some(Answer::Discard(id)) => {
            if let Err(e) = recovery.discard(&id) {
                s.log
                    .error(format!("The recovery copy was not fully removed: {e}"));
            }
        }
        Some(Answer::Close) => {
            recovery.orphans.clear();
            recovery.dialog = false;
        }
        None => {}
    }
}

/// Preferences > Safety.
pub fn preferences(ui: &mut egui::Ui, d: &mut SafetySettings) {
    let company = crate::settings::Settings::company().safety;
    let folder = |ui: &mut egui::Ui, value: &mut String, default: Option<std::path::PathBuf>| {
        ui.horizontal(|ui| {
            let hint = default.map_or_else(|| "not available".into(), |p| p.display().to_string());
            let size = egui::vec2(420.0, ui.spacing().interact_size.y);
            ui.add_sized(size, egui::TextEdit::singleline(value).hint_text(hint));
            if ui.button("Browse...").clicked() {
                if let Some(p) = crate::filedialog::FileDialog::new().pick_folder() {
                    *value = p.display().to_string();
                }
            }
        });
    };
    let defaults = SafetySettings::default();
    egui::Grid::new("safety")
        .num_columns(2)
        .spacing([space::L, 6.0])
        .show(ui, |ui| {
            ui.label("Autosave");
            crate::theme::checkbox(ui, &mut d.autosave, "Keep a recovery copy of unsaved work");
            ui.end_row();
            ui.label("Autosave interval");
            ui.add_enabled(
                d.autosave,
                crate::numbers::drag(ui, &mut d.autosave_seconds)
                    .range(1..=86_400)
                    .suffix(" s"),
            );
            ui.end_row();
            ui.label("Previous versions kept");
            ui.add(
                crate::numbers::drag(ui, &mut d.backups)
                    .range(0..=20)
                    .suffix(" .bak files"),
            );
            ui.end_row();
            ui.label("Recovery folder");
            folder(ui, &mut d.recovery_dir, defaults.recovery_folder());
            ui.end_row();
            ui.label("Log folder");
            folder(ui, &mut d.log_dir, defaults.log_folder());
            ui.end_row();
            ui.label("Crash report folder");
            folder(ui, &mut d.crash_dir, defaults.crash_folder());
            ui.end_row();
            ui.label("Log file size limit");
            ui.add(
                crate::numbers::drag(ui, &mut d.log_max_kb)
                    .range(1..=1_000_000)
                    .suffix(" KB"),
            );
            ui.end_row();
            ui.label("Log files kept");
            ui.add(crate::numbers::drag(ui, &mut d.log_files).range(1..=100));
            ui.end_row();
            ui.label("Log lines in a crash report");
            ui.add(crate::numbers::drag(ui, &mut d.crash_log_lines).range(0..=5000));
            ui.end_row();
            ui.label("Deck includes");
            crate::theme::checkbox(
                ui,
                &mut d.allow_outside_includes,
                "Allow includes outside the deck's folder tree",
            );
            ui.end_row();
        });
    ui.weak("Includes outside the folder can name network shares, which makes Windows sign in to that server.");
    ui.weak("A changed recovery folder is used from the next start.");
    ui.add_space(space::S);
    if ui.button("Restore defaults").clicked() {
        *d = company;
    }
}
