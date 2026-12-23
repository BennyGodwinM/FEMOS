//! The Customize Toolbars window and the Save Layout As prompt.

use super::Action;
use crate::commands::Command;
use crate::icons::{self, Icon};
use crate::state::AppState;
use crate::toolbars::{self, menu_item, SEPARATOR};
use eframe::egui::{self, vec2};

/// What the Customize window remembers while open.
#[derive(Default)]
pub struct Customize {
    /// The toolbar being edited.
    pub bar: String,
    pub new_name: String,
    pub search: String,
    /// The user's scripts, listed when the window opens.
    pub scripts: Option<Vec<String>>,
}

/// A change asked for in the window, applied after it is drawn.
enum Change {
    Keys(Vec<String>),
    Create(String),
    Remove,
    Restore,
    Show(bool),
}

fn label_of(key: &str) -> (Option<Icon>, String) {
    if key == SEPARATOR {
        return (None, "------ separator ------".into());
    }
    match toolbars::entry_of(key) {
        Some(e) => {
            let text = match key.strip_prefix("script:") {
                Some(path) => format!(
                    "Script: {}",
                    std::path::Path::new(path)
                        .file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
                None => e.cmd.label(),
            };
            (Some(e.icon), text)
        }
        None => (None, format!("{key} (not available)")),
    }
}

fn columns(ui: &mut egui::Ui, c: &mut Customize, keys: &[String], change: &mut Option<Change>) {
    let height = 300.0;
    // Given its height, or the separator would take all there is.
    let room = vec2(540.0, height + 24.0);
    let across = egui::Layout::left_to_right(egui::Align::Min);
    ui.allocate_ui_with_layout(room, across, |ui| {
        ui.vertical(|ui| {
            ui.set_width(270.0);
            ui.strong("On this toolbar");
            egui::ScrollArea::vertical()
                .id_salt("on-bar")
                .max_height(height)
                .auto_shrink(false)
                .show(ui, |ui| {
                    if keys.is_empty() {
                        ui.weak("Nothing yet. Add commands from the right.");
                    }
                    for (i, key) in keys.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let edit = |f: &dyn Fn(&mut Vec<String>)| {
                                let mut k = keys.to_vec();
                                f(&mut k);
                                Some(Change::Keys(k))
                            };
                            if ui
                                .add_enabled(i > 0, egui::Button::new("Up").small())
                                .clicked()
                            {
                                *change = edit(&|k| k.swap(i - 1, i));
                            }
                            if ui
                                .add_enabled(i + 1 < keys.len(), egui::Button::new("Down").small())
                                .clicked()
                            {
                                *change = edit(&|k| k.swap(i, i + 1));
                            }
                            if icons::small_button(ui, Icon::Close, "Remove")
                                .on_hover_text("Remove")
                                .clicked()
                            {
                                *change = edit(&|k| {
                                    k.remove(i);
                                });
                            }
                            let (icon, text) = label_of(key);
                            if let Some(icon) = icon {
                                icons::image(ui, icon, 16.0);
                            }
                            ui.label(text);
                        });
                    }
                });
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.set_width(250.0);
            ui.strong("Available commands");
            ui.add(
                egui::TextEdit::singleline(&mut c.search)
                    .hint_text("Search")
                    .desired_width(240.0),
            );
            let wanted = c.search.to_lowercase();
            let add = |key: String, change: &mut Option<Change>| {
                let mut k = keys.to_vec();
                k.push(key);
                *change = Some(Change::Keys(k));
            };
            egui::ScrollArea::vertical()
                .id_salt("available")
                .max_height(height - 28.0)
                .auto_shrink(false)
                .show(ui, |ui| {
                    if wanted.is_empty() && menu_item(ui, None, "Separator", true, None).clicked() {
                        add(SEPARATOR.into(), change);
                    }
                    let scripts = c.scripts.iter().flatten().map(|s| format!("script:{s}"));
                    let built_in = toolbars::registry().iter().map(|r| r.0.clone());
                    for key in scripts.chain(built_in) {
                        let (icon, text) = label_of(&key);
                        if !wanted.is_empty() && !text.to_lowercase().contains(&wanted) {
                            continue;
                        }
                        let here = keys.contains(&key);
                        if menu_item(ui, icon, &text, !here, None).clicked() && !here {
                            add(key, change);
                        }
                    }
                });
        });
    });
}

fn customize(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut c) = s.dock.customize.take() else {
        return;
    };
    if c.scripts.is_none() {
        let mut list: Vec<String> = s
            .settings
            .script
            .toolbar
            .iter()
            .cloned()
            .chain(crate::script::list_scripts(s))
            .map(|p| p.display().to_string())
            .collect();
        list.sort();
        list.dedup();
        c.scripts = Some(list);
    }
    let bars = s.settings.toolbars.all_bars();
    if !bars.iter().any(|b| b.id == c.bar) {
        c.bar = bars.first().map(|b| b.id.clone()).unwrap_or_default();
    }
    let keys = s.settings.toolbars.keys_of(&c.bar);
    let custom = s.settings.toolbars.custom.iter().any(|b| b.id == c.bar);
    let mut shown = s.settings.toolbars.shows(&c.bar);
    let mut change = None;
    let mut open = true;
    let mut closed = false;
    egui::Window::new("Customize Toolbars")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Toolbar");
                let title = bars
                    .iter()
                    .find(|b| b.id == c.bar)
                    .map_or("", |b| b.title.as_str());
                egui::ComboBox::from_id_salt("customize-bar")
                    .width(180.0)
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        for b in &bars {
                            ui.selectable_value(&mut c.bar, b.id.clone(), &b.title);
                        }
                    });
                if crate::theme::checkbox(ui, &mut shown, "Shown").changed() {
                    change = Some(Change::Show(shown));
                }
                if custom {
                    if ui.button("Delete toolbar").clicked() {
                        change = Some(Change::Remove);
                    }
                } else if ui.button("Restore this toolbar").clicked() {
                    change = Some(Change::Restore);
                }
            });
            ui.horizontal(|ui| {
                ui.label("New toolbar");
                let field = ui.add(
                    egui::TextEdit::singleline(&mut c.new_name)
                        .hint_text("Name")
                        .desired_width(180.0),
                );
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ok = !c.new_name.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new("Create")).clicked() || entered && ok {
                    change = Some(Change::Create(c.new_name.trim().to_string()));
                }
            });
            ui.separator();
            columns(ui, &mut c, &keys, &mut change);
            ui.separator();
            if ui
                .add(egui::Button::new("Close").min_size(vec2(80.0, 0.0)))
                .clicked()
            {
                closed = true;
            }
        });
    if let Some(change) = change {
        let t = &mut s.settings.toolbars;
        match change {
            Change::Keys(keys) => {
                t.contents.insert(c.bar.clone(), keys);
            }
            Change::Create(name) => {
                if let Some(id) = t.create(&name) {
                    c.bar = id;
                    c.new_name.clear();
                }
            }
            Change::Remove => t.remove_custom(&c.bar),
            Change::Restore => {
                t.contents.remove(&c.bar);
            }
            Change::Show(on) => {
                if t.shows(&c.bar) != on {
                    t.toggle(&c.bar);
                }
            }
        }
        s.save_settings();
    }
    if open && !closed {
        s.dock.customize = Some(c);
    }
}

fn naming(ctx: &egui::Context, s: &mut AppState, commands: &mut Vec<Command>) {
    let Some(mut name) = s.dock.naming.take() else {
        return;
    };
    let mut done = None;
    let modal = crate::theme::modal(ctx, egui::Id::unique("save-layout")).show(ctx, |ui| {
        ui.set_width(300.0);
        ui.strong("Save Layout As");
        let field = ui.add(
            egui::TextEdit::singleline(&mut name)
                .hint_text("Name of the layout")
                .desired_width(f32::INFINITY),
        );
        field.request_focus();
        let entered = ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            let ok = !name.trim().is_empty();
            if ui.add_enabled(ok, egui::Button::new("Save")).clicked() || entered && ok {
                done = Some(true);
            }
            if ui.button("Cancel").clicked() {
                done = Some(false);
            }
        });
    });
    match done {
        Some(true) => commands.push(Command::Window(Action::SaveLayout(name))),
        Some(false) => {}
        None if modal.should_close() => {}
        None => s.dock.naming = Some(name),
    }
}

/// Draws whichever of the two windows is open.
pub fn windows(ctx: &egui::Context, s: &mut AppState) -> Vec<Command> {
    let mut commands = Vec::new();
    customize(ctx, s);
    naming(ctx, s, &mut commands);
    commands
}
