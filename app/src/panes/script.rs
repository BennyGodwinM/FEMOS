//! The Script pane: a program-file style editor with line numbers, Run, Stop
//! and Record, the output of the last run, and the script settings.

use crate::commands::Command;
use crate::icons::{self, Icon};
use crate::panes::entity_editor::fields::{category, row};
use crate::script::{self, assist, Action, ScriptSettings};
use crate::state::AppState;
use crate::theme::rgb;
use crate::theme::space;
use eframe::egui::{self, Color32, RichText};
use sf_script::{FnDoc, Level};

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
            let mut dialog = crate::filedialog::FileDialog::new()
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
        if button(
            ui,
            Icon::Help,
            "API browser: search the script functions",
            true,
            s.script.assist.browser,
        ) {
            s.script.assist.browser = !s.script.assist.browser;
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

    // The API browser sits beside the editor when there is room, else below it.
    if s.script.assist.browser && ui.available_width() >= 430.0 {
        let room = ui.available_size();
        let side = (room.x * 0.42).clamp(200.0, 340.0);
        ui.horizontal_top(|ui| {
            let left = egui::vec2(room.x - side - ui.spacing().item_spacing.x, room.y);
            ui.allocate_ui_with_layout(left, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(left.x);
                work(ui, s, 0.66);
            });
            ui.allocate_ui_with_layout(
                egui::vec2(side, room.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| browser(ui, s),
            );
        });
    } else if s.script.assist.browser {
        let half = ui.available_height() * 0.55;
        let size = egui::vec2(ui.available_width(), half);
        ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_height(half);
            editor_with_record(ui, s, half);
        });
        browser(ui, s);
    } else {
        work(ui, s, 0.66);
    }
    picked
}

fn editor_with_record(ui: &mut egui::Ui, s: &mut AppState, height: f32) {
    // While recording the box shows the lines as they are written down.
    let recorded = s.script.recorder.as_ref().map(|r| r.text());
    let kept = recorded.map(|text| std::mem::replace(&mut s.script.editor, text));
    editor(ui, s, height, kept.is_some());
    if let Some(text) = kept {
        s.script.editor = text;
    }
}

/// The editor over the output of the last run.
fn work(ui: &mut egui::Ui, s: &mut AppState, share: f32) {
    let editor_height = (ui.available_height() * share).max(80.0);
    editor_with_record(ui, s, editor_height);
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
}

fn save_as(s: &mut AppState) {
    let mut dialog =
        crate::filedialog::FileDialog::new().add_filter("Script", &[script::EXTENSION]);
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

/// The registry, built once: it is the same for the life of the program.
fn documented() -> &'static [FnDoc] {
    static DOCS: std::sync::OnceLock<Vec<FnDoc>> = std::sync::OnceLock::new();
    DOCS.get_or_init(sf_script::documented)
}

const EDITOR: &str = "script-text";
/// Completions listed at once.
const LISTED: usize = 8;

/// The editor's text, the failing line marked.
fn highlighted(
    text: &str,
    font: &egui::FontId,
    color: Color32,
    error: Option<usize>,
    mark: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        let background = if error == Some(n + 1) {
            mark
        } else {
            Color32::TRANSPARENT
        };
        job.append(
            line,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color,
                background,
                ..Default::default()
            },
        );
    }
    if job.sections.is_empty() {
        job = egui::text::LayoutJob::simple(String::new(), font.clone(), color, f32::INFINITY);
    }
    job
}

/// Keys that belong to the completion list while it is open; true to accept.
fn completion_keys(ui: &mut egui::Ui, s: &mut AppState, count: usize) -> bool {
    use egui::{Key, Modifiers};
    ui.input_mut(|i| {
        let assist = &mut s.script.assist;
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            assist.choice = (assist.choice + 1) % count;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            assist.choice = (assist.choice + count - 1) % count;
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            assist.dismissed = Some(assist.cursor);
            return false;
        }
        i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::Enter)
    })
}

/// The completion list and signature help at the cursor.
fn assistance(ui: &mut egui::Ui, s: &mut AppState, at: egui::Pos2) -> Option<egui::Rect> {
    let docs = documented();
    let cursor = s.script.assist.cursor;
    let (start, found) = assist::completions(docs, &s.script.editor, cursor);
    let found = if s.script.assist.dismissed == Some(cursor) {
        Vec::new()
    } else {
        found
    };
    let calls = assist::signatures(docs, &s.script.editor, cursor);
    if found.is_empty() && calls.is_empty() {
        return None;
    }
    let choice = s.script.assist.choice.min(found.len().saturating_sub(1));
    let mut accepted = None;
    let area = egui::Area::new(egui::Id::unique("script-assist"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(380.0);
                let first = choice.saturating_sub(LISTED - 1);
                for (i, c) in found.iter().enumerate().skip(first).take(LISTED) {
                    let text = RichText::new(&c.label).monospace();
                    if ui.selectable_label(i == choice, text).clicked() {
                        accepted = Some(c.insert.clone());
                    }
                }
                if found.len() > LISTED {
                    ui.weak(format!("{} of {}; type to narrow", choice + 1, found.len()));
                }
                if let Some(c) = found.get(choice).filter(|c| !c.about.is_empty()) {
                    ui.separator();
                    ui.label(&c.about);
                }
                if found.is_empty() {
                    for d in calls.iter().take(3) {
                        ui.label(RichText::new(assist::call_text(d)).monospace().strong());
                        if let Some((_, result)) = d.signature.split_once("->") {
                            ui.weak(format!("returns {}", result.trim()));
                        }
                        ui.label(d.about);
                    }
                }
            });
        });
    if let Some(with) = accepted {
        accept(s, start, &with);
    }
    Some(area.response.rect)
}

fn accept(s: &mut AppState, start: usize, with: &str) {
    let cursor = s.script.assist.cursor;
    s.script.assist.cursor = assist::replace(&mut s.script.editor, start, cursor, with);
    s.script.assist.choice = 0;
    s.script.assist.place = true;
    s.script.error_line = None;
}

/// The searchable function list; picking one writes its call at the cursor.
fn browser(ui: &mut egui::Ui, s: &mut AppState) {
    ui.horizontal(|ui| {
        ui.strong("API");
        ui.add(
            egui::TextEdit::singleline(&mut s.script.assist.filter)
                .hint_text("Search functions")
                .desired_width(ui.available_width()),
        );
    });
    let found = assist::search(documented(), &s.script.assist.filter);
    ui.weak(format!("{} functions; click one to insert it", found.len()));
    let mut insert = None;
    let row = ui.text_style_height(&egui::TextStyle::Body) * 2.0 + 4.0;
    egui::ScrollArea::vertical()
        .id_salt("script-api")
        .auto_shrink(false)
        .show_rows(ui, row, found.len(), |ui, rows| {
            for d in found.get(rows).unwrap_or_default() {
                let name = if d.object.is_empty() {
                    d.signature.to_string()
                } else {
                    format!("{}.{}", d.object, d.signature)
                };
                ui.vertical(|ui| {
                    ui.set_height(row);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let title = egui::Button::new(RichText::new(name).monospace())
                        .frame(false)
                        .truncate();
                    if ui
                        .add(title)
                        .on_hover_text(format!("{}\n\nExample: {}", d.about, d.example))
                        .clicked()
                    {
                        insert = Some(assist::call_text(d));
                    }
                    ui.add(egui::Label::new(RichText::new(d.about).weak()).truncate());
                });
            }
        });
    if let Some(text) = insert {
        if !s.script.running() && !s.script.recording() {
            let at = s.script.assist.cursor.min(s.script.editor.chars().count());
            s.script.assist.cursor = at;
            accept(s, at, &text);
        }
    }
}

fn editor(ui: &mut egui::Ui, s: &mut AppState, height: f32, read_only: bool) {
    let settings = &s.settings.script;
    let font = egui::FontId::monospace(settings.editor_font_size);
    let font_size = settings.editor_font_size;
    let numbers = settings.line_numbers;
    let error = s.script.error_line;
    let id = egui::Id::unique(EDITOR);
    let locked = read_only || s.script.running();
    let focused = ui.memory(|m| m.has_focus(id)) || s.script.assist.place;
    let popup = ui.data(|d| d.get_temp::<egui::Rect>(id));
    let over_popup = popup.is_some_and(|r| {
        ui.input(|i| i.pointer.interact_pos())
            .is_some_and(|p| r.contains(p))
    });
    if focused && !locked && s.script.assist.dismissed != Some(s.script.assist.cursor) {
        let (start, found) =
            assist::completions(documented(), &s.script.editor, s.script.assist.cursor);
        if !found.is_empty() && completion_keys(ui, s, found.len()) {
            let choice = s.script.assist.choice.min(found.len() - 1);
            if let Some(c) = found.get(choice) {
                accept(s, start, &c.insert.clone());
            }
        }
    }
    if s.script.assist.place {
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let at = egui::text::CCursor::new(s.script.assist.cursor);
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(at)));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
        s.script.assist.place = false;
    }
    let mut at = None;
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
                            line_numbers(ui, s, &font, error);
                        }
                        // No wrapping, so that the numbers stay beside their lines.
                        let t = crate::theme::current(ui.ctx());
                        let mark = rgb(crate::theme::tokens::mix(t.p.input, t.p.error, 0.3));
                        let mut unwrapped = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
                            let color = ui.visuals().text_color();
                            let job = highlighted(text.as_str(), &font, color, error, mark);
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                        let rows = ((height / (font_size * 1.3)) as usize).max(4);
                        let edit = egui::TextEdit::multiline(&mut s.script.editor)
                            .id(id)
                            .font(font.clone())
                            .code_editor()
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .desired_rows(rows)
                            .layouter(&mut unwrapped);
                        let out = ui.add_enabled_ui(!locked, |ui| edit.show(ui)).inner;
                        if out.response.changed() {
                            s.script.error_line = None;
                            s.script.assist.choice = 0;
                            s.script.assist.dismissed = None;
                        }
                        if let Some(range) = out.cursor_range {
                            let cursor = range.primary.index.0;
                            if s.script.assist.cursor != cursor {
                                s.script.assist.cursor = cursor;
                                s.script.assist.choice = 0;
                            }
                        }
                        if !locked && (ui.memory(|m| m.has_focus(id)) || over_popup) {
                            let c = egui::text::CCursor::new(s.script.assist.cursor);
                            let rect = out.galley.pos_from_cursor(c);
                            at = Some(out.galley_pos + rect.left_bottom().to_vec2());
                        }
                    });
                });
        });
    let shown = at.and_then(|at| assistance(ui, s, at));
    ui.data_mut(|d| match shown {
        Some(r) => {
            d.insert_temp(id, r);
        }
        None => d.remove::<egui::Rect>(id),
    });
}

fn line_numbers(ui: &mut egui::Ui, s: &AppState, font: &egui::FontId, error: Option<usize>) {
    let lines = s.script.editor.split('\n').count().max(1);
    let digits = lines.to_string().len().max(2);
    let mut job = egui::text::LayoutJob::default();
    let weak = ui.visuals().weak_text_color();
    let format = |color, background| egui::TextFormat {
        font_id: font.clone(),
        color,
        background,
        ..Default::default()
    };
    let t = crate::theme::current(ui.ctx());
    for n in 1..=lines {
        let (color, background) = if error == Some(n) {
            (rgb(t.p.on_accent), rgb(t.p.error))
        } else {
            (weak, Color32::TRANSPARENT)
        };
        job.append(&format!("{n:>digits$}"), 0.0, format(color, background));
        if n < lines {
            job.append("\n", 0.0, format(weak, Color32::TRANSPARENT));
        }
    }
    ui.vertical(|ui| {
        // The text box's inner margin.
        ui.add_space(space::XXS);
        ui.add(egui::Label::new(job).extend().selectable(false));
    });
}

fn console(ui: &mut egui::Ui, s: &AppState) {
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(space::XS)
        .corner_radius(crate::theme::radii(ui.ctx()).md)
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
                        Level::Warning => ui.visuals().warn_fg_color,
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
            if let Some(dir) = crate::filedialog::FileDialog::new().pick_folder() {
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
        let r = crate::theme::checkbox(ui, value, "");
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
            .add(crate::numbers::drag(ui, value).speed(speed))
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
                if let Some(dir) = crate::filedialog::FileDialog::new().pick_folder() {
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
        changed |= whole(
            ui,
            "Solver wait, seconds",
            &mut c.limits.max_solver_seconds,
            10.0,
        );
        row(ui, "Output lines", |ui| {
            changed |= ui
                .add(
                    crate::numbers::drag(ui, &mut c.output_lines)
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
                    crate::numbers::drag(ui, &mut c.editor_font_size)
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

        ui.add_space(space::S);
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
