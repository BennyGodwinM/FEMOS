//! The Script pane: a program-file style editor with line numbers, Run, Stop
//! and Record, the output of the last run, and the script settings.

use crate::commands::Command;
use crate::icons::{self, Icon};
use crate::panes::entity_editor::fields::{category, row};
use crate::script::{self, Action, ScriptSettings};
use crate::state::AppState;
use eframe::egui::{self, Color32, RichText};
use sf_script::Level;

fn button(ui: &mut egui::Ui, icon: Icon, hint: &str, enabled: bool, on: bool) -> bool {
    icons::tool_button(ui, icon, 16.0, hint, enabled, on)
        .on_hover_text(hint)
        .clicked()
}

/// Draws the pane; a command chosen in it is returned.
pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let mut picked = None;
    let running = s.script.running();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        if button(ui, Icon::New, "New script", !running, false) {
            s.script.editor = script::template();
            s.script.saved = s.script.editor.clone();
            s.script.file = None;
            s.script.error_line = None;
        }
        if button(ui, Icon::Open, "Open script file", !running, false) {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("Script", &[script::EXTENSION])
                .add_filter("All files", &["*"]);
            if let Some(dir) = s.settings.script.scripts_dir() {
                dialog = dialog.set_directory(dir);
            }
            if let Some(p) = dialog.pick_file() {
                script::open_in_editor(s, p);
            }
        }
        if button(ui, Icon::Save, "Save script", !running, false) {
            match s.script.file.clone() {
                Some(p) => script::save_editor(s, p),
                None => save_as(s),
            }
        }
        if button(ui, Icon::SaveAs, "Save script as", !running, false) {
            save_as(s);
        }
        ui.separator();
        if button(ui, Icon::Play, "Run script", !running, false) {
            picked = Some(Command::Script(Action::Run));
        }
        if button(ui, Icon::Stop, "Stop script", running, false) {
            picked = Some(Command::Script(Action::Stop));
        }
        let recording = s.script.recording();
        let hint = if recording {
            "Stop recording"
        } else {
            "Record what you do as a script"
        };
        if button(ui, Icon::Record, hint, !running, recording) {
            picked = Some(Command::Script(Action::ToggleRecord));
        }
        ui.separator();
        let pinned = s
            .script
            .file
            .as_ref()
            .is_some_and(|f| s.settings.script.toolbar.contains(f));
        let hint = if pinned {
            "Remove from the script toolbar"
        } else {
            "Put this file on the script toolbar"
        };
        if button(
            ui,
            if pinned { Icon::Unpin } else { Icon::Pin },
            hint,
            s.script.file.is_some(),
            false,
        ) {
            if let Some(f) = s.script.file.clone() {
                if pinned {
                    s.settings.script.toolbar.retain(|p| *p != f);
                } else {
                    s.settings.script.toolbar.push(f);
                }
                s.save_settings();
            }
        }
        if button(
            ui,
            Icon::Preferences,
            "Script settings",
            true,
            s.script.show_settings,
        ) {
            s.script.show_settings = !s.script.show_settings;
        }
    });

    if s.script.show_settings {
        egui::ScrollArea::vertical()
            .id_salt("script-settings")
            .auto_shrink(false)
            .show(ui, |ui| settings(ui, s));
        return picked;
    }

    user_scripts(ui, s, &mut picked);
    let title = match &s.script.file {
        Some(f) => f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        None => "Not saved to a file".into(),
    };
    let changed = if s.script.editor == s.script.saved {
        ""
    } else {
        " *"
    };
    let recording = if s.script.recording() {
        "  (recording)"
    } else {
        ""
    };
    ui.add(
        egui::Label::new(RichText::new(format!("{title}{changed}{recording}")).weak()).truncate(),
    );

    let room = ui.available_height();
    let editor_height = (room * 0.66).max(80.0);
    // While recording the box shows the lines as they are written down.
    let recorded = s.script.recorder.as_ref().map(|r| r.text());
    let kept = recorded.map(|text| std::mem::replace(&mut s.script.editor, text));
    editor(ui, s, editor_height, kept.is_some());
    if let Some(text) = kept {
        s.script.editor = text;
    }
    ui.horizontal(|ui| {
        ui.strong("Output");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::small_button(ui, Icon::Delete, "Clear output").clicked() {
                s.script.console.clear();
            }
            if icons::small_button(ui, Icon::Copy, "Copy output").clicked() {
                let text: Vec<&str> = s.script.console.iter().map(|l| l.1.as_str()).collect();
                ui.ctx().copy_text(text.join("\n"));
            }
        });
    });
    console(ui, s);
    picked
}

fn save_as(s: &mut AppState) {
    let mut dialog = rfd::FileDialog::new().add_filter("Script", &[script::EXTENSION]);
    if let Some(dir) = s.settings.script.scripts_dir() {
        // So that a first script has somewhere to go.
        if std::fs::create_dir_all(&dir).is_ok() {
            dialog = dialog.set_directory(dir);
        }
    }
    let name = s
        .script
        .file
        .as_ref()
        .and_then(|f| f.file_name())
        .map_or_else(
            || "script.rhai".into(),
            |n| n.to_string_lossy().into_owned(),
        );
    if let Some(p) = dialog.set_file_name(name).save_file() {
        script::save_editor(s, p);
    }
}

fn user_scripts(ui: &mut egui::Ui, s: &mut AppState, picked: &mut Option<Command>) {
    if s.script.files.is_none() {
        s.script.files = Some(script::list_scripts(s));
    }
    let files = s.script.files.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("My scripts");
        let now = format!("{} in the scripts folder", files.len());
        let mut open = None;
        let r = egui::ComboBox::from_id_salt("user-scripts")
            .selected_text(now)
            .width(ui.available_width() - 60.0)
            .show_ui(ui, |ui| {
                if files.is_empty() {
                    ui.weak("Save a script in the scripts folder to list it here.");
                }
                for f in &files {
                    let name = f
                        .file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if ui
                        .selectable_label(s.script.file.as_ref() == Some(f), name)
                        .clicked()
                    {
                        open = Some(f.clone());
                    }
                }
            });
        // Read the folder again when the list is opened.
        if r.response.clicked() {
            s.script.files = None;
        }
        if let Some(f) = open {
            script::open_in_editor(s, f);
        }
        if ui
            .add_enabled(
                !s.script.running() && s.script.file.is_some(),
                egui::Button::new("Run file"),
            )
            .clicked()
        {
            *picked = s
                .script
                .file
                .clone()
                .map(|f| Command::Script(Action::RunFile(f)));
        }
    });
}

fn editor(ui: &mut egui::Ui, s: &mut AppState, height: f32, read_only: bool) {
    let settings = &s.settings.script;
    let font = egui::FontId::monospace(settings.editor_font_size);
    let numbers = settings.line_numbers;
    let error = s.script.error_line;
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("script-editor")
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        if numbers {
                            let lines = s.script.editor.split('\n').count().max(1);
                            let digits = lines.to_string().len().max(2);
                            let mut job = egui::text::LayoutJob::default();
                            let weak = ui.visuals().weak_text_color();
                            for n in 1..=lines {
                                let marked = error == Some(n);
                                let format = egui::TextFormat {
                                    font_id: font.clone(),
                                    color: if marked { Color32::WHITE } else { weak },
                                    background: if marked {
                                        Color32::from_rgb(190, 50, 50)
                                    } else {
                                        Color32::TRANSPARENT
                                    },
                                    ..Default::default()
                                };
                                job.append(&format!("{n:>digits$}"), 0.0, format);
                                if n < lines {
                                    job.append(
                                        "\n",
                                        0.0,
                                        egui::TextFormat {
                                            font_id: font.clone(),
                                            ..Default::default()
                                        },
                                    );
                                }
                            }
                            ui.vertical(|ui| {
                                // The text box's inner margin.
                                ui.add_space(2.0);
                                ui.add(egui::Label::new(job).extend().selectable(false));
                            });
                        }
                        // No wrapping, so that the numbers stay beside their lines.
                        let mut unwrapped = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
                            let color = ui.visuals().text_color();
                            let job = egui::text::LayoutJob::simple(
                                text.as_str().to_owned(),
                                font.clone(),
                                color,
                                f32::INFINITY,
                            );
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                        let rows = ((height / (settings.editor_font_size * 1.3)) as usize).max(4);
                        let locked = read_only || s.script.running();
                        let edit = egui::TextEdit::multiline(&mut s.script.editor)
                            .id_salt("script-text")
                            .font(font.clone())
                            .code_editor()
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .desired_rows(rows)
                            .layouter(&mut unwrapped);
                        if ui.add_enabled(!locked, edit).changed() {
                            s.script.error_line = None;
                        }
                    });
                });
        });
}

fn console(ui: &mut egui::Ui, s: &AppState) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(3.0)
        .show(ui, |ui| {
            let area = egui::ScrollArea::both()
                .id_salt("script-output")
                .auto_shrink(false)
                .stick_to_bottom(true);
            area.show(ui, |ui| {
                for (level, text) in &s.script.console {
                    let color = match level {
                        Level::Output => ui.visuals().text_color(),
                        Level::Info => ui.visuals().weak_text_color(),
                        Level::Warning if dark => Color32::from_rgb(230, 180, 80),
                        Level::Warning => Color32::from_rgb(150, 100, 0),
                        Level::Error => ui.visuals().error_fg_color,
                    };
                    let text = RichText::new(text).monospace().color(color);
                    // A long error message has to be readable in a narrow pane.
                    let label = egui::Label::new(text);
                    ui.add(if *level == Level::Error {
                        label.wrap()
                    } else {
                        label.extend()
                    });
                }
            });
        });
}

fn folders_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) -> bool {
    let mut changed = false;
    row(ui, label, |ui| {
        let edit = egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(ui.available_width() - 28.0);
        changed = ui.add(edit).changed();
        if icons::small_button(ui, Icon::Open, &format!("Choose {label}")).clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                *value = dir.display().to_string();
                changed = true;
            }
        }
    });
    changed
}

fn tick(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let mut changed = false;
    row(ui, label, |ui| {
        let r = ui.checkbox(value, "");
        let on = *value;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
        changed = r.changed();
    });
    changed
}

fn whole(ui: &mut egui::Ui, label: &str, value: &mut u64, speed: f64) -> bool {
    let mut changed = false;
    row(ui, label, |ui| {
        changed = ui
            .add(egui::DragValue::new(value).speed(speed))
            .on_hover_text("0 means no limit")
            .changed();
    });
    changed
}

/// Script settings. Only the user can reach them: scripts cannot.
fn settings(ui: &mut egui::Ui, s: &mut AppState) {
    let running = s.script.running();
    ui.add_enabled_ui(!running, |ui| {
        let c = &mut s.settings.script;
        let mut changed = false;
        category(ui, "Folders scripts may use");
        let default = ScriptSettings::default()
            .scripts_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        changed |= folders_row(ui, "Scripts folder", &mut c.scripts_folder, &default);
        changed |= tick(ui, "Model's folder", &mut c.grant_model_folder);
        changed |= tick(ui, "Scripts folder", &mut c.grant_scripts_folder);
        changed |= tick(ui, "Script file's folder", &mut c.grant_script_folder);
        changed |= tick(ui, "Network (UNC) paths", &mut c.allow_unc);
        let mut remove = None;
        for (i, f) in c.folders.iter_mut().enumerate() {
            changed |= folders_row(ui, &format!("Folder {}", i + 1), f, "a folder");
            row(ui, "", |ui| {
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            c.folders.remove(i);
            changed = true;
        }
        row(ui, "", |ui| {
            if ui.button("Add folder").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    c.folders.push(dir.display().to_string());
                    changed = true;
                }
            }
        });
        let mut blocked = c.blocked_extensions.join(" ");
        row(ui, "Never write", |ui| {
            if ui
                .add(egui::TextEdit::singleline(&mut blocked).desired_width(ui.available_width()))
                .changed()
            {
                c.blocked_extensions = blocked.split(' ').map(str::to_string).collect();
                changed = true;
            }
        });

        category(ui, "Limits of one run");
        changed |= whole(ui, "Operations", &mut c.limits.max_operations, 100_000.0);
        changed |= whole(ui, "Seconds", &mut c.limits.max_seconds, 1.0);
        row(ui, "Output lines", |ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut c.output_lines)
                        .speed(10.0)
                        .range(100..=1_000_000),
                )
                .changed();
        });

        category(ui, "Editor");
        changed |= tick(ui, "Line numbers", &mut c.line_numbers);
        row(ui, "Font size", |ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut c.editor_font_size)
                        .speed(0.1)
                        .range(8.0..=30.0),
                )
                .changed();
        });

        category(ui, "Script toolbar");
        let mut drop = None;
        for (i, p) in c.toolbar.iter().enumerate() {
            row(ui, &format!("Button {}", i + 1), |ui| {
                if ui.button("Remove").clicked() {
                    drop = Some(i);
                }
                let name = p
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(name).on_hover_text(p.display().to_string());
            });
        }
        if let Some(i) = drop {
            c.toolbar.remove(i);
            changed = true;
        }

        ui.add_space(6.0);
        if ui.button("Restore defaults").clicked() {
            *c = crate::settings::Settings::company().script;
            changed = true;
        }
        if changed {
            s.script.files = None;
            s.save_settings();
        }
    });
}
