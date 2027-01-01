//! The Strength Checks pane: the list of checks and their summary, the editor
//! of the selected check, its working, and the stand-alone calculators.

use crate::checks::calc::{self, Calculator};
use crate::checks::report::{self, Entry};
use crate::checks::{
    self, CheckDef, CheckResult, CheckType, Field, FieldKind, Progress, Selection, Value,
};
use crate::entity::{EntityRef, Kind};
use crate::state::AppState;
use crate::theme::space;
use crate::theme::stroke;
use crate::theme::{rgb, Palette};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use sf_model::{Location, Model, PropertyData, Results};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};

type Answer = Result<CheckResult, String>;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Checks,
    Calculators,
}

struct Run {
    answer: Answer,
    /// Document revision the answer belongs to.
    revision: u64,
}

struct Job {
    answers: mpsc::Receiver<Vec<(u32, Answer)>>,
    progress: Arc<Progress>,
    revision: u64,
}

pub struct StrengthState {
    pub tab: Tab,
    pub selected: Option<u32>,
    runs: BTreeMap<u32, Run>,
    job: Option<Job>,
    /// Sorted column and whether ascending.
    sort: Option<(usize, bool)>,
    /// Ids typed for a selection, while being edited.
    id_text: BTreeMap<u32, String>,
    /// Entity whose working is shown, when not the critical one.
    entity_text: String,
    shown: Option<(u32, u32, checks::Trail)>,
    /// The editor's inputs, built once per change: building them scans the selection.
    fields: Option<(u32, u64, Arc<Vec<Field>>)>,
    pub calculator: Calculator,
    calc_values: BTreeMap<&'static str, BTreeMap<String, String>>,
    calc_output: Option<Result<calc::Output, String>>,
    calc_property: u32,
    calc_axis: usize,
}

impl Default for StrengthState {
    fn default() -> Self {
        StrengthState {
            tab: Tab::Checks,
            selected: None,
            runs: BTreeMap::new(),
            job: None,
            sort: None,
            id_text: BTreeMap::new(),
            entity_text: String::new(),
            shown: None,
            fields: None,
            calculator: Calculator::Flexibility,
            calc_values: BTreeMap::new(),
            calc_output: None,
            calc_property: 0,
            calc_axis: 0,
        }
    }
}

impl StrengthState {
    /// Whether checks are running.
    #[cfg(test)]
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Forgets answers that belonged to another document.
    pub fn reset(&mut self) {
        *self = StrengthState {
            tab: self.tab,
            calculator: self.calculator,
            ..StrengthState::default()
        };
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn answer(&self, id: u32) -> Option<&Answer> {
        self.runs.get(&id).map(|r| &r.answer)
    }

    fn stale(&self, id: u32, def: &CheckDef, revision: u64) -> bool {
        self.runs
            .get(&id)
            .is_some_and(|r| r.revision != revision || matches!(&r.answer, Ok(a) if a.def != *def))
    }
}

// ----------------------------------------------------------------- actions

pub fn add(s: &mut AppState, kind: CheckType) -> u32 {
    let id = s.doc.checks.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    s.doc.edit_checks("Add strength check", None, |c| {
        c.push(CheckDef::new(id, kind))
    });
    s.strength.selected = Some(id);
    s.strength.shown = None;
    id
}

fn duplicate(s: &mut AppState, id: u32) {
    let Some(mut copy) = s.doc.checks.iter().find(|c| c.id == id).cloned() else {
        return;
    };
    copy.id = s.doc.checks.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    copy.name.push_str(" (copy)");
    let new = copy.id;
    s.doc
        .edit_checks("Duplicate strength check", None, |c| c.push(copy));
    s.strength.selected = Some(new);
}

fn delete(s: &mut AppState, id: u32) {
    s.doc
        .edit_checks("Delete strength check", None, |c| c.retain(|x| x.id != id));
    s.strength.runs.remove(&id);
    s.strength.selected = s.doc.checks.first().map(|c| c.id);
    s.strength.shown = None;
}

/// Runs the given checks, on another thread when the window is up.
pub fn run(s: &mut AppState, ids: &[u32]) {
    if s.strength.job.is_some() {
        return;
    }
    let defs: Vec<CheckDef> = s
        .doc
        .checks
        .iter()
        .filter(|c| ids.contains(&c.id))
        .cloned()
        .collect();
    if defs.is_empty() {
        return;
    }
    let progress = Arc::new(Progress::default());
    let revision = s.doc.revision();
    if !s.background {
        let answers = defs
            .iter()
            .map(|d| {
                (
                    d.id,
                    checks::run(d, &s.doc.model, &s.doc.results, &progress),
                )
            })
            .collect();
        finish(s, answers, revision);
        return;
    }
    let (send, receive) = mpsc::channel();
    let (model, results): (Model, Results) = (s.doc.model.clone(), s.doc.results.clone());
    let shared = progress.clone();
    let spawned = std::thread::Builder::new()
        .name("strength".into())
        .spawn(move || {
            let answers = defs
                .iter()
                .map(|d| (d.id, checks::run(d, &model, &results, &shared)))
                .collect();
            let _ = send.send(answers);
        });
    match spawned {
        Ok(_) => {
            s.strength.job = Some(Job {
                answers: receive,
                progress,
                revision,
            })
        }
        Err(e) => s
            .log
            .error(format!("The strength run could not start: {e}")),
    }
}

/// Puts finished answers into the document.
fn finish(s: &mut AppState, answers: Vec<(u32, Answer)>, revision: u64) {
    if s.doc.revision() != revision {
        s.log
            .warn("The model changed while the checks ran: run them again.");
        return;
    }
    let mut changed = false;
    for (id, answer) in &answers {
        match answer {
            Ok(r) => {
                checks::apply(&mut s.doc.results, r);
                changed = true;
                let worst = r.critical().map_or_else(String::new, |c| {
                    format!(
                        " Minimum margin {} at {} {}.",
                        margin(c.eval.margin),
                        r.entity_word().to_lowercase(),
                        c.id
                    )
                });
                s.log.info(format!(
                    "Check {id} '{}': {} checked.{worst}",
                    r.def.name,
                    r.outcomes.len()
                ));
                if !r.warnings.is_empty() {
                    s.log.warn(format!(
                        "Check {id} has {} warning(s); see the Strength Checks pane.",
                        r.warnings.len()
                    ));
                }
            }
            Err(why) => s.log.error(format!("Check {id} did not run: {why}")),
        }
        if answer.is_ok() {
            crate::script::record::checked(s, &[*id]);
        }
    }
    let before = s.doc.revision();
    if changed {
        s.doc.results_changed();
        // Earlier answers stay current: only derived sets were added.
        let now = s.doc.revision();
        s.strength
            .runs
            .values_mut()
            .filter(|r| r.revision == before)
            .for_each(|r| r.revision = now);
    }
    let now = s.doc.revision();
    for (id, answer) in answers {
        s.strength.runs.insert(
            id,
            Run {
                answer,
                revision: now,
            },
        );
    }
    s.strength.shown = None;
}

/// The wait for a run on another thread: progress and cancel.
pub fn poll(s: &mut AppState, ctx: &egui::Context) {
    let Some(job) = &s.strength.job else { return };
    match job.answers.try_recv() {
        Ok(answers) => {
            let revision = job.revision;
            s.strength.job = None;
            finish(s, answers, revision);
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            s.strength.job = None;
            s.log.error("The strength run stopped unexpectedly.");
        }
        Err(mpsc::TryRecvError::Empty) => {
            let progress = job.progress.clone();
            crate::theme::modal(ctx, egui::Id::unique("strength-job")).show(ctx, |ui| {
                ui.label("Running strength checks");
                ui.add(
                    egui::ProgressBar::new(progress.fraction())
                        .fill(ui.visuals().selection.stroke.color)
                        .desired_width(260.0)
                        .show_percentage(),
                );
                if ui.button("Cancel").clicked() {
                    progress.cancel.store(true, Ordering::Relaxed);
                }
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

/// Selects a check's critical entity and contours its margin.
pub fn show_result(s: &mut AppState, id: u32) {
    s.strength.selected = Some(id);
    s.strength.shown = None;
    let Some(Run { answer: Ok(r), .. }) = s.strength.runs.get(&id) else {
        return;
    };
    let (location, critical) = (r.location, r.critical().map(|c| c.id));
    if let Some(entity) = critical {
        let kind = if location == Location::Node {
            Kind::Node
        } else {
            Kind::Element
        };
        s.doc.selection.set(EntityRef::new(kind, entity));
    }
    let Some(set) = checks::derived_set(&s.doc.results, id) else {
        return;
    };
    s.doc.active.output_set = Some(set);
    if let Some(v) = s.viewport_mut() {
        v.display.output_set = Some(set);
        v.display.vector = Some(checks::MARGIN.to_string());
        v.display.contour = true;
    }
}

/// Writes the HTML report to `path` and the summary CSV beside it.
pub fn export_report(s: &AppState, path: &Path) -> Result<(), String> {
    let missing = "not run, or changed since it was run".to_string();
    let entries: Vec<Entry> = s
        .doc
        .checks
        .iter()
        .map(|def| {
            let result = match s.strength.runs.get(&def.id) {
                Some(r) if !s.strength.stale(def.id, def, s.doc.revision()) => {
                    r.answer.as_ref().map_err(String::as_str)
                }
                _ => Err(missing.as_str()),
            };
            Entry { def, result }
        })
        .collect();
    let source = s
        .doc
        .path
        .as_ref()
        .or(s.doc.source.as_ref())
        .map_or_else(|| "not saved".to_string(), |p| p.display().to_string());
    let page = report::html(
        &s.doc.file_name(),
        &source,
        &s.doc.model,
        &s.doc.results,
        &entries,
    );
    // As a model is saved: the report being replaced is kept, then renamed over.
    let write = |path: &Path, text: &str| -> Result<(), String> {
        crate::safeio::check_writable(path)?;
        crate::safeio::rotate_backups(path, &[], s.settings.safety.backups).map_err(|e| {
            format!("the previous report could not be backed up, so nothing was written: {e}")
        })?;
        crate::safeio::write_atomic(path, text.as_bytes())
    };
    write(path, &page)?;
    write(&path.with_extension("csv"), &report::csv(&entries))
}

fn export_dialog(s: &mut AppState) {
    let dialog = crate::filedialog::FileDialog::new()
        .add_filter("HTML report", &["html"])
        .set_file_name("strength-report.html");
    let Some(path) = dialog.save_file() else {
        return;
    };
    match export_report(s, &path) {
        Ok(()) => s.log.info(format!(
            "Strength report written to {} (summary CSV beside it).",
            path.display()
        )),
        Err(e) => s.log.error(format!("The report was not written: {e}")),
    }
}

/// `--show` support for pictures.
#[derive(Clone, PartialEq, Debug)]
pub enum Script {
    /// Reads checks from a file, replacing the list.
    Load(String),
    Run,
    Edit(u32),
    Select(u32),
    Calculator(String),
    Report(String),
}

pub fn script(s: &mut AppState, what: &Script) {
    s.settings
        .layout
        .activate(crate::settings::Pane::StrengthChecks);
    s.settings.layout.arrangement.set_extent(
        crate::settings::Pane::StrengthChecks,
        crate::dock::model::Axis::Row,
        520.0,
        true,
    );
    match what {
        Script::Load(path) => match crate::checks::store::load(Path::new(path)) {
            Ok(list) if !list.is_empty() => {
                s.strength.selected = list.first().map(|c| c.id);
                s.doc.checks = list;
            }
            Ok(_) => s.log.error(format!("--show: no checks in '{path}'.")),
            Err(e) => s.log.error(format!("--show: {e}")),
        },
        Script::Run => {
            let ids: Vec<u32> = s.doc.checks.iter().map(|c| c.id).collect();
            run(s, &ids);
        }
        Script::Edit(id) => {
            s.strength.selected = Some(*id);
            s.strength.tab = Tab::Checks;
        }
        Script::Select(id) => show_result(s, *id),
        Script::Calculator(key) => match Calculator::from_key(key) {
            Some(c) => {
                s.strength.tab = Tab::Calculators;
                s.strength.calculator = c;
                load_example(&mut s.strength);
                calculate(&mut s.strength);
            }
            None => s.log.error(format!("--show: no calculator '{key}'.")),
        },
        Script::Report(path) => {
            if let Err(e) = export_report(s, Path::new(path)) {
                s.log.error(format!("--show: {e}"));
            }
        }
    }
}

fn load_example(state: &mut StrengthState) {
    let c = state.calculator;
    let values = state.calc_values.entry(c.key()).or_default();
    for (k, v) in c.example() {
        values.insert((*k).to_string(), (*v).to_string());
    }
    state.calc_output = None;
}

fn calculate(state: &mut StrengthState) {
    let c = state.calculator;
    let values = state.calc_values.entry(c.key()).or_default();
    state.calc_output = Some(c.run(values));
}

// ----------------------------------------------------------------- drawing

fn margin(m: f64) -> String {
    if m == f64::INFINITY {
        "no load".into()
    } else {
        format!("{m:+.3}")
    }
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) {
    let palette = s.palette();
    ui.horizontal(|ui| {
        let tabs = [(Tab::Checks, "Checks"), (Tab::Calculators, "Calculators")];
        crate::theme::tabs(
            ui,
            &mut s.strength.tab,
            tabs.map(|(t, l)| (t, l.to_string())),
        );
    });
    ui.separator();
    match s.strength.tab {
        Tab::Checks => checks_tab(ui, s, &palette),
        Tab::Calculators => calculators_tab(ui, s, &palette),
    }
}

fn checks_tab(ui: &mut egui::Ui, s: &mut AppState, p: &Palette) {
    let selected = s
        .strength
        .selected
        .filter(|id| s.doc.checks.iter().any(|c| c.id == *id));
    let selected = selected.or_else(|| s.doc.checks.first().map(|c| c.id));
    s.strength.selected = selected;
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("Add", |ui| {
            for kind in CheckType::ALL {
                if ui.button(kind.label()).clicked() {
                    add(s, kind);
                    ui.close();
                }
            }
        });
        let one = selected.is_some();
        if ui
            .add_enabled(one, egui::Button::new("Duplicate"))
            .clicked()
        {
            selected.into_iter().for_each(|id| duplicate(s, id));
        }
        if ui.add_enabled(one, egui::Button::new("Delete")).clicked() {
            selected.into_iter().for_each(|id| delete(s, id));
        }
        if ui.add_enabled(one, egui::Button::new("Run")).clicked() {
            selected.into_iter().for_each(|id| run(s, &[id]));
        }
        if ui.add_enabled(one, egui::Button::new("Run all")).clicked() {
            let ids: Vec<u32> = s.doc.checks.iter().map(|c| c.id).collect();
            run(s, &ids);
        }
        if ui
            .add_enabled(one, egui::Button::new("Export report…"))
            .clicked()
        {
            export_dialog(s);
        }
    });
    if s.doc.checks.is_empty() {
        ui.add_space(space::M);
        ui.label("No strength checks yet. Add one, enter its allowables and factors, and run it on the results.");
        return;
    }
    summary(ui, s, p);
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("strength-detail")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let Some(id) = s.strength.selected else {
                return;
            };
            status(ui, s, p, id);
            editor(ui, s, p, id);
            working(ui, s, p, id);
        });
}

fn summary(ui: &mut egui::Ui, s: &mut AppState, p: &Palette) {
    struct Row {
        id: u32,
        name: String,
        entity: Option<u32>,
        word: &'static str,
        margin: Option<f64>,
        mode: String,
        warnings: usize,
    }
    let revision = s.doc.revision();
    let mut rows: Vec<Row> = s
        .doc
        .checks
        .iter()
        .map(|c| {
            let mut row = Row {
                id: c.id,
                name: format!("{}. {}", c.id, c.name),
                entity: None,
                word: "",
                margin: None,
                mode: "not run".into(),
                warnings: 0,
            };
            match s.strength.runs.get(&c.id).map(|r| &r.answer) {
                Some(Ok(r)) => {
                    if let Some(o) = r.critical() {
                        row.entity = Some(o.id);
                        row.word = if r.location == Location::Node {
                            "N"
                        } else {
                            "E"
                        };
                        row.margin = Some(o.eval.margin);
                        row.mode = o.eval.mode.into();
                        if o.eval.ply > 0 {
                            row.mode = format!("{}, ply {}", o.eval.mode, o.eval.ply);
                        }
                    }
                    row.warnings = r.warnings.len();
                }
                Some(Err(_)) => row.mode = "did not run".into(),
                None => {}
            }
            if s.strength.stale(c.id, c, revision) {
                row.mode = format!("out of date ({})", row.mode);
            }
            row
        })
        .collect();
    if let Some((column, up)) = s.strength.sort {
        rows.sort_by(|a, b| {
            let o = match column {
                0 => a.id.cmp(&b.id),
                1 => a.entity.cmp(&b.entity),
                2 => a
                    .margin
                    .unwrap_or(f64::NAN)
                    .total_cmp(&b.margin.unwrap_or(f64::NAN)),
                _ => a.mode.cmp(&b.mode),
            };
            if up {
                o
            } else {
                o.reverse()
            }
        });
    }
    let height = ui.spacing().interact_size.y + 2.0;
    let mut clicked = None;
    TableBuilder::new(ui)
        .id_salt("strength-summary")
        .striped(true)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(
            Column::initial(170.0)
                .at_least(90.0)
                .resizable(true)
                .clip(true),
        )
        .column(Column::auto().at_least(52.0))
        .column(Column::auto().at_least(62.0))
        .column(Column::remainder().at_least(100.0).clip(true))
        .max_scroll_height(150.0)
        .header(height, |mut header| {
            for (i, title) in ["Check", "Critical", "Min MS", "Governing mode"]
                .iter()
                .enumerate()
            {
                header.col(|ui| {
                    let mark = match s.strength.sort {
                        Some((c, up)) if c == i => {
                            if up {
                                " ^"
                            } else {
                                " v"
                            }
                        }
                        _ => "",
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(format!("{title}{mark}")).strong())
                                .frame(false),
                        )
                        .clicked()
                    {
                        s.strength.sort = match s.strength.sort {
                            Some((c, up)) if c == i => Some((i, !up)),
                            _ => Some((i, true)),
                        };
                    }
                });
            }
        })
        .body(|body| {
            body.rows(height, rows.len(), |mut table| {
                let Some(row) = rows.get(table.index()) else {
                    return;
                };
                table.set_selected(s.strength.selected == Some(row.id));
                table.col(|ui| {
                    ui.add(egui::Label::new(&row.name).selectable(false).truncate());
                });
                table.col(|ui| {
                    if let Some(e) = row.entity {
                        ui.add(egui::Label::new(format!("{} {e}", row.word)).selectable(false));
                    }
                });
                table.col(|ui| {
                    if let Some(m) = row.margin {
                        let text = RichText::new(margin(m));
                        let text = if m < 0.0 {
                            text.color(rgb(p.error)).strong()
                        } else {
                            text
                        };
                        ui.add(egui::Label::new(text).selectable(false));
                    }
                });
                table.col(|ui| {
                    let mark = if row.warnings > 0 {
                        format!("{}  ▲{}", row.mode, row.warnings)
                    } else {
                        row.mode.clone()
                    };
                    ui.add(egui::Label::new(mark).selectable(false).truncate());
                });
                if table.response().clicked() {
                    clicked = Some(row.id);
                }
            });
        });
    if let Some(id) = clicked {
        show_result(s, id);
    }
}

fn note(ui: &mut egui::Ui, color: [u8; 3], text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(rgb(color))).wrap());
}

/// The errors and warnings of the selected check.
fn status(ui: &mut egui::Ui, s: &AppState, p: &Palette, id: u32) {
    match s.strength.runs.get(&id).map(|r| &r.answer) {
        Some(Ok(r)) => {
            for w in &r.warnings {
                note(ui, p.warning, &format!("▲ {w}"));
            }
        }
        Some(Err(why)) => note(ui, p.error, &format!("Did not run: {why}")),
        None => {}
    }
}

fn band(ui: &mut egui::Ui, p: &Palette, title: &str) {
    let height = ui.spacing().interact_size.y + 1.0;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, crate::theme::tokens::SQUARE, rgb(p.category));
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        font,
        rgb(p.text),
    );
}

/// One property row: name, then the control.
fn row(ui: &mut egui::Ui, p: &Palette, width: f32, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let full = ui.available_width();
    let lw = width.clamp(90.0, (full * 0.58).max(90.0));
    let done = ui.horizontal(|ui| {
        let height = ui.spacing().interact_size.y + 4.0;
        ui.set_min_height(height);
        ui.allocate_ui_with_layout(
            egui::vec2(lw, height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(lw);
                ui.add_space(space::M);
                ui.add(egui::Label::new(label).truncate())
                    .on_hover_text(label);
            },
        );
        add(ui);
    });
    ui.painter().hline(
        done.response.rect.x_range(),
        done.response.rect.bottom(),
        egui::Stroke::new(stroke::THIN, rgb(p.gridline)),
    );
}

/// Draws fields over a value map and returns the changes.
fn field_rows(
    ui: &mut egui::Ui,
    p: &Palette,
    width: f32,
    fields: &[Field],
    values: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let mut changes = Vec::new();
    let mut group = "";
    for f in fields {
        if f.group != group {
            group = f.group;
            band(ui, p, group);
        }
        let current = values
            .get(&f.key)
            .cloned()
            .unwrap_or_else(|| f.default.clone().into_owned());
        row(ui, p, width, &f.label, |ui| match &f.kind {
            FieldKind::Choice(options) => {
                let mut chosen = current.clone();
                egui::ComboBox::from_id_salt(&f.key)
                    .width((ui.available_width() - 12.0).clamp(90.0, 260.0))
                    .selected_text(&chosen)
                    .show_ui(ui, |ui| {
                        for o in *options {
                            ui.selectable_value(&mut chosen, (*o).to_string(), *o);
                        }
                    });
                if chosen != current {
                    changes.push((f.key.clone(), chosen));
                }
            }
            FieldKind::Flag => {
                let mut on = current == "yes";
                if crate::theme::checkbox(ui, &mut on, "").changed() {
                    changes.push((f.key.clone(), if on { "yes" } else { "no" }.to_string()));
                }
            }
            FieldKind::Number | FieldKind::Text => {
                let mut text = current.clone();
                let hint = f
                    .from_model
                    .as_ref()
                    .map_or_else(String::new, |v| format!("{v} (model)"));
                let edit = egui::TextEdit::singleline(&mut text)
                    .id_salt(&f.key)
                    .hint_text(hint)
                    .desired_width((ui.available_width() - 16.0).clamp(80.0, 250.0));
                if ui.add(edit).changed() {
                    changes.push((f.key.clone(), text));
                }
            }
        });
    }
    changes
}

/// Applies a change to one check as an undo step; typing in one box merges.
fn change(s: &mut AppState, id: u32, key: &str, f: impl FnOnce(&mut CheckDef)) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("strength", id, key).hash(&mut h);
    s.doc
        .edit_checks("Edit strength check", Some(h.finish()), |list| {
            if let Some(c) = list.iter_mut().find(|c| c.id == id) {
                f(c);
            }
        });
}

fn editor(ui: &mut egui::Ui, s: &mut AppState, p: &Palette, id: u32) {
    let Some(def) = s.doc.checks.iter().find(|c| c.id == id).cloned() else {
        return;
    };
    let width = s.settings.chrome.property_label_width + 70.0;
    band(ui, p, &format!("Check {id}: {}", def.kind().label()));
    row(ui, p, width, "Name", |ui| {
        let mut name = def.name.clone();
        if ui
            .add(
                egui::TextEdit::singleline(&mut name)
                    .id_salt("name")
                    .desired_width(250.0),
            )
            .changed()
        {
            change(s, id, "name", |c| c.name = name);
        }
    });
    let kinds = ["Whole model", "Group", "Elements", "Nodes"];
    let current = match def.selection {
        Selection::All => 0,
        Selection::Group(_) => 1,
        Selection::Elements(_) => 2,
        Selection::Nodes(_) => 3,
    };
    row(ui, p, width, "Selection", |ui| {
        let mut chosen = current;
        egui::ComboBox::from_id_salt("selection-kind")
            .selected_text(kinds[current])
            .show_ui(ui, |ui| {
                for (i, k) in kinds.iter().enumerate() {
                    ui.selectable_value(&mut chosen, i, *k);
                }
            });
        if chosen != current {
            let group = s
                .doc
                .active
                .group
                .or_else(|| s.doc.model.groups.keys().next().copied())
                .unwrap_or(0);
            let selection = match chosen {
                1 => Selection::Group(group),
                2 => Selection::Elements(Vec::new()),
                3 => Selection::Nodes(Vec::new()),
                _ => Selection::All,
            };
            s.strength.id_text.remove(&id);
            change(s, id, "selection", |c| c.selection = selection);
        }
    });
    match &def.selection {
        Selection::Group(g) => row(ui, p, width, "Group", |ui| {
            let title = |g: u32| {
                s.doc.model.groups.get(&g).map_or_else(
                    || format!("{g} (missing)"),
                    |x| {
                        format!(
                            "{g} {}",
                            crate::entity::shown_title(
                                &s.doc.model,
                                crate::entity::Kind::Group,
                                x.id
                            )
                        )
                    },
                )
            };
            let mut chosen = *g;
            egui::ComboBox::from_id_salt("group")
                .selected_text(title(chosen))
                .show_ui(ui, |ui| {
                    for &k in s.doc.model.groups.keys() {
                        ui.selectable_value(&mut chosen, k, title(k));
                    }
                });
            if chosen != *g {
                change(s, id, "group", |c| c.selection = Selection::Group(chosen));
            }
        }),
        Selection::Elements(v) | Selection::Nodes(v) => {
            let nodes = matches!(def.selection, Selection::Nodes(_));
            let make = move |v: Vec<u32>| {
                if nodes {
                    Selection::Nodes(v)
                } else {
                    Selection::Elements(v)
                }
            };
            row(
                ui,
                p,
                width,
                if nodes { "Node ids" } else { "Element ids" },
                |ui| {
                    let mut text = s
                        .strength
                        .id_text
                        .get(&id)
                        .filter(|t| {
                            checks::parse_ids(t).ok().as_ref() == Some(v)
                                || checks::parse_ids(t).is_err()
                        })
                        .cloned()
                        .unwrap_or_else(|| {
                            v.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
                        });
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut text)
                                .id_salt("ids")
                                .hint_text("1, 4-9")
                                .desired_width(170.0),
                        )
                        .changed()
                    {
                        if let Ok(ids) = checks::parse_ids(&text) {
                            change(s, id, "ids", |c| c.selection = make(ids));
                        }
                        s.strength.id_text.insert(id, text);
                    }
                    if ui.button("Use selected").clicked() {
                        let kind = if nodes { Kind::Node } else { Kind::Element };
                        let ids: Vec<u32> = s
                            .doc
                            .selection
                            .items
                            .iter()
                            .filter(|r| r.kind == kind)
                            .map(|r| r.id)
                            .collect();
                        s.strength.id_text.remove(&id);
                        change(s, id, "ids-selected", |c| c.selection = make(ids));
                    }
                },
            );
        }
        Selection::All => {}
    }
    let sets: Vec<(u32, String)> = s
        .doc
        .results
        .sets
        .iter()
        .zip(1u32..)
        .filter(|(r, _)| !checks::is_derived(r))
        .map(|(r, n)| (n, crate::entity::set_name(r).to_string()))
        .collect();
    row(ui, p, width, "Output sets", |ui| {
        let label = if def.sets.is_empty() {
            "All static and step sets".to_string()
        } else {
            format!(
                "Envelope of {}",
                def.sets
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        egui::ComboBox::from_id_salt("sets")
            .selected_text(label)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let mut chosen = def.sets.clone();
                if ui
                    .selectable_label(chosen.is_empty(), "All static and step sets")
                    .clicked()
                {
                    chosen.clear();
                }
                for (n, title) in &sets {
                    let mut on = chosen.contains(n);
                    if crate::theme::checkbox(ui, &mut on, format!("{n} {title}")).changed() {
                        if on {
                            chosen.push(*n);
                            chosen.sort_unstable();
                        } else {
                            chosen.retain(|x| x != n);
                        }
                    }
                }
                if chosen != def.sets {
                    change(s, id, "sets", |c| c.sets = chosen);
                }
            });
    });
    let revision = s.doc.revision();
    let fields = match &s.strength.fields {
        Some((i, r, f)) if *i == id && *r == revision => f.clone(),
        _ => {
            let f = Arc::new(checks::fields(&def, &s.doc.model));
            s.strength.fields = Some((id, revision, f.clone()));
            f
        }
    };
    for (key, value) in field_rows(ui, p, width, &fields, &def.values) {
        let k = key.clone();
        change(s, id, &key, |c| {
            c.values.insert(k, value);
        });
    }
}

fn trail_rows(ui: &mut egui::Ui, p: &Palette, width: f32, trail: &checks::Trail) {
    for step in &trail.0 {
        match &step.value {
            Value::Heading => band(ui, p, &step.label),
            Value::Num(v) => row(ui, p, width, &step.label, |ui| {
                ui.label(checks::format_number(*v));
            }),
            Value::Text(t) => row(ui, p, width, &step.label, |ui| {
                ui.add(egui::Label::new(t).wrap());
            }),
        }
    }
}

/// The intermediate values of the critical entity, or of one asked for.
fn working(ui: &mut egui::Ui, s: &mut AppState, p: &Palette, id: u32) {
    let width = s.settings.chrome.property_label_width + 70.0;
    let Some(Run { answer: Ok(r), .. }) = s.strength.runs.get(&id) else {
        return;
    };
    ui.add_space(space::S);
    let critical = r.critical().map(|c| c.id);
    let word = r.entity_word();
    let mut wanted = None;
    ui.horizontal(|ui| {
        ui.label(format!("Working for {}", word.to_lowercase()));
        let hint = critical.map_or_else(String::new, |c| c.to_string());
        ui.add(
            egui::TextEdit::singleline(&mut s.strength.entity_text)
                .id_salt("working-id")
                .hint_text(hint)
                .desired_width(60.0),
        );
        if ui.button("Show").clicked() {
            wanted = s
                .strength
                .entity_text
                .trim()
                .parse::<u32>()
                .ok()
                .or(critical);
        }
    });
    if let Some(entity) = wanted {
        match checks::explain(r, &s.doc.model, &s.doc.results, entity) {
            Ok(t) => s.strength.shown = Some((id, entity, t)),
            Err(e) => s.log.warn(format!("Check {id}, {entity}: {e}")),
        }
    }
    match &s.strength.shown {
        Some((check, entity, t)) if *check == id => {
            ui.label(format!("{word} {entity}"));
            trail_rows(ui, p, width, t);
        }
        _ => trail_rows(ui, p, width, &r.trail),
    }
    if r.skipped_count > 0 {
        band(ui, p, &format!("Not checked: {}", r.skipped_count));
        for (e, why) in r.skipped.iter().take(20) {
            note(ui, p.weak, &format!("{word} {e}: {why}"));
        }
    }
}

fn calculators_tab(ui: &mut egui::Ui, s: &mut AppState, p: &Palette) {
    let width = s.settings.chrome.property_label_width + 70.0;
    let mut c = s.strength.calculator;
    ui.horizontal(|ui| {
        ui.label("Calculator");
        egui::ComboBox::from_id_salt("calculator")
            .width(220.0)
            .selected_text(c.label())
            .show_ui(ui, |ui| {
                for x in Calculator::ALL {
                    ui.selectable_value(&mut c, x, x.label());
                }
            });
    });
    if c != s.strength.calculator {
        s.strength.calculator = c;
        s.strength.calc_output = None;
    }
    ui.horizontal(|ui| {
        if ui.button("Calculate").clicked() {
            calculate(&mut s.strength);
        }
        if ui.button("Load example").clicked() {
            load_example(&mut s.strength);
        }
        if ui.button("Clear").clicked() {
            s.strength.calc_values.remove(c.key());
            s.strength.calc_output = None;
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("calculator-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let values = s.strength.calc_values.entry(c.key()).or_default();
            let fields = c.fields(values);
            // The result comes first so that it is in view without scrolling.
            match &s.strength.calc_output {
                Some(Ok(out)) => {
                    for w in &out.warnings {
                        note(ui, p.warning, &format!("▲ {w}"));
                    }
                    trail_rows(ui, p, width, &out.steps);
                    if let Some(k) = out.stiffness {
                        write_back(ui, s, p, width, k);
                    }
                    ui.add_space(space::M);
                }
                Some(Err(e)) => note(ui, p.error, e),
                None => {}
            }
            let values = s.strength.calc_values.entry(c.key()).or_default();
            let changes = field_rows(ui, p, width, &fields, values);
            if !changes.is_empty() {
                for (key, value) in changes {
                    c.set(values, key, value);
                }
                s.strength.calc_output = None;
            }
        });
}

fn write_back(ui: &mut egui::Ui, s: &mut AppState, p: &Palette, width: f32, k: f64) {
    let properties: Vec<(u32, String)> = s
        .doc
        .model
        .properties
        .values()
        .filter(|x| {
            matches!(
                x.data,
                PropertyData::Spring { .. } | PropertyData::Bush { .. }
            )
        })
        .map(|x| {
            (
                x.id,
                format!(
                    "{} {}",
                    x.id,
                    crate::entity::shown_title(&s.doc.model, crate::entity::Kind::Property, x.id)
                ),
            )
        })
        .collect();
    if properties.is_empty() {
        note(
            ui,
            p.weak,
            "The model has no spring or bush property to write this stiffness to.",
        );
        return;
    }
    if !properties.iter().any(|x| x.0 == s.strength.calc_property) {
        s.strength.calc_property = properties[0].0;
    }
    row(ui, p, width, "Write to property", |ui| {
        let current = properties
            .iter()
            .find(|x| x.0 == s.strength.calc_property)
            .map_or("", |x| x.1.as_str());
        egui::ComboBox::from_id_salt("write-property")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (id, title) in &properties {
                    ui.selectable_value(&mut s.strength.calc_property, *id, title);
                }
            });
    });
    row(ui, p, width, "Bush axis of the fastener", |ui| {
        for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
            ui.selectable_value(&mut s.strength.calc_axis, i, *a);
        }
        if ui.button("Write stiffness").clicked() {
            let (pid, axis) = (s.strength.calc_property, s.strength.calc_axis);
            let mut outcome = Ok(());
            s.doc.edit("Write fastener stiffness", None, |m| {
                outcome = calc::write_stiffness(m, pid, axis, k)
            });
            match outcome {
                Ok(()) => s.log.info(format!(
                    "Wrote shear stiffness {} to property {pid}.",
                    checks::format_number(k)
                )),
                Err(e) => s.log.error(e),
            }
        }
    });
}
