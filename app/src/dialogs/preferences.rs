//! File > Preferences. Edits a copy; Apply or OK makes it take effect.

use crate::settings::{Settings, SolverEntry, Startup};
use crate::state::AppState;
use crate::theme::{Palette, ThemeChoice};
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Appearance,
    General,
    Solvers,
    Graphics,
    Layout,
    Safety,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Appearance, Tab::General, Tab::Solvers, Tab::Graphics, Tab::Layout, Tab::Safety];
    pub fn label(self) -> &'static str {
        match self {
            Tab::Appearance => "Appearance",
            Tab::General => "General",
            Tab::Solvers => "Solvers",
            Tab::Graphics => "Graphics",
            Tab::Layout => "Layout",
            Tab::Safety => "Safety",
        }
    }
    pub fn from_key(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s))
    }
}

pub struct Preferences {
    pub tab: Tab,
    draft: Settings,
}

impl Preferences {
    pub fn new(settings: &Settings) -> Self {
        Preferences { tab: Tab::default(), draft: settings.clone() }
    }
}

fn swatch(ui: &mut egui::Ui, label: &str, c: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(c);
        ui.label(label);
    });
}

fn appearance(ui: &mut egui::Ui, d: &mut Settings) {
    egui::Grid::new("appearance").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
        ui.label("Theme");
        ui.horizontal(|ui| {
            ui.radio_value(&mut d.theme, ThemeChoice::Dark, "Dark");
            ui.radio_value(&mut d.theme, ThemeChoice::Light, "Light");
        });
        ui.end_row();
        ui.label("UI scale");
        ui.add(egui::Slider::new(&mut d.ui_scale, 0.6..=2.5).step_by(0.05).update_while_editing(false));
        ui.end_row();
        ui.label("Font size");
        ui.add(egui::Slider::new(&mut d.font_size, 9.0..=22.0).step_by(0.5));
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.columns(2, |cols| {
        for (ui, (title, palette, reset)) in cols.iter_mut().zip([
            ("Dark theme colours", &mut d.dark, Palette::dark()),
            ("Light theme colours", &mut d.light, Palette::light()),
        ]) {
            ui.strong(title);
            ui.add_space(2.0);
            ui.push_id(title, |ui| {
                for (label, c) in palette.colors_mut() {
                    swatch(ui, label, c);
                }
                ui.add_space(4.0);
                if ui.button("Restore defaults").clicked() {
                    *palette = reset;
                }
            });
        }
    });
}

fn general(ui: &mut egui::Ui, d: &mut Settings) {
    egui::Grid::new("general").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label("Undo levels");
        ui.add(egui::DragValue::new(&mut d.undo_levels).range(0..=1000));
        ui.end_row();
        ui.label("Recent files kept");
        ui.add(egui::DragValue::new(&mut d.recent_count).range(0..=30));
        ui.end_row();
        ui.label("When Stressfield starts");
        ui.vertical(|ui| {
            for s in Startup::ALL {
                ui.radio_value(&mut d.startup, s, s.label());
            }
        });
        ui.end_row();
        ui.label("Unsaved imports");
        ui.checkbox(&mut d.ask_save_imported, "Ask to save imported models that were not edited");
        ui.end_row();
    });
    ui.add_space(6.0);
    if ui.button("Restore defaults").clicked() {
        let company = Settings::company();
        d.undo_levels = company.undo_levels;
        d.recent_count = company.recent_count;
        d.startup = company.startup;
        d.ask_save_imported = company.ask_save_imported;
    }
}

/// A text box of a set width, which a grid cell would otherwise shrink.
fn field(ui: &mut egui::Ui, value: &mut String, width: f32, hint: &str) {
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    ui.add_sized(size, egui::TextEdit::singleline(value).hint_text(hint));
}

fn solvers(ui: &mut egui::Ui, d: &mut Settings) {
    ui.weak("Stored for the solver runner; not used yet.");
    ui.add_space(4.0);
    let mut remove = None;
    egui::Grid::new("solvers").num_columns(5).striped(true).spacing([6.0, 5.0]).show(ui, |ui| {
        for h in ["Key", "Name", "Executable", "Extra arguments", ""] {
            ui.strong(h);
        }
        ui.end_row();
        for (i, s) in d.solvers.iter_mut().enumerate() {
            field(ui, &mut s.key, 76.0, "");
            field(ui, &mut s.name, 130.0, "");
            ui.horizontal(|ui| {
                field(ui, &mut s.path, 200.0, "Path to program");
                if ui.button("Browse...").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Programs", &["exe", "bat", "cmd"]).pick_file() {
                        s.path = p.display().to_string();
                    }
                }
            });
            field(ui, &mut s.extra_args, 130.0, "");
            if ui.button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        d.solvers.remove(i);
    }
    ui.add_space(4.0);
    if ui.button("Add solver").clicked() {
        d.solvers.push(SolverEntry::default());
    }
}

fn graphics(ui: &mut egui::Ui, d: &mut Settings) {
    crate::gfx::prefs::show(ui, &mut d.graphics);
}

/// Toolbars, caption bars, tree and property grid.
fn layout(ui: &mut egui::Ui, d: &mut Settings) {
    ui.columns(2, |cols| {
        cols[0].strong("Toolbars");
        crate::toolbars::preferences(&mut cols[0], &mut d.toolbars);
        cols[1].strong("Panes");
        crate::panes::chrome::preferences(&mut cols[1], &mut d.chrome);
    });
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut prefs) = s.prefs.take() else { return };
    let (mut apply, mut close) = (false, false);
    let height = (ctx.content_rect().height() - 130.0).clamp(200.0, 470.0);
    let modal = egui::Modal::new(egui::Id::unique("preferences")).show(ctx, |ui| {
        ui.set_width(720.0);
        ui.heading("Preferences");
        ui.horizontal(|ui| {
            for t in Tab::ALL {
                ui.selectable_value(&mut prefs.tab, t, t.label());
            }
        });
        ui.separator();
        egui::ScrollArea::both().id_salt(prefs.tab.label()).min_scrolled_height(height).max_height(height).auto_shrink([false, false]).show(
            ui,
            |ui| match prefs.tab {
                Tab::Appearance => appearance(ui, &mut prefs.draft),
                Tab::General => general(ui, &mut prefs.draft),
                Tab::Solvers => solvers(ui, &mut prefs.draft),
                Tab::Graphics => graphics(ui, &mut prefs.draft),
                Tab::Layout => layout(ui, &mut prefs.draft),
                Tab::Safety => crate::dialogs::recovery::preferences(ui, &mut prefs.draft.safety),
            },
        );
        ui.separator();
        egui::Sides::new().show(
            ui,
            |ui| {
                let note = match &s.settings_path {
                    Some(p) => p.display().to_string(),
                    None => "Settings are not being saved in this run.".into(),
                };
                ui.weak(note);
            },
            |ui| {
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                if ui.button("Apply").clicked() {
                    apply = true;
                }
                if ui.button("OK").clicked() {
                    apply = true;
                    close = true;
                }
            },
        );
    });
    if apply {
        // Layout and recent files may have changed since the copy was made.
        let mut new = prefs.draft.clone();
        new.layout = s.settings.layout.clone();
        new.recent = s.settings.recent.clone();
        new.export = s.settings.export.clone();
        new.recent.truncate(new.recent_count);
        new.sanitise();
        if new.theme != s.settings.theme {
            s.theme_override = None;
        }
        s.doc.undo_levels = new.undo_levels;
        new.safety.sanitise();
        s.settings = new;
        s.save_settings();
        s.apply_safety_settings();
        s.log.info("Preferences applied.");
    }
    if !(close || modal.should_close()) {
        s.prefs = Some(prefs);
    }
}
