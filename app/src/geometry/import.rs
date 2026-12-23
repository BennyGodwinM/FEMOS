//! File > Import > Geometry: the STEP options dialog and the background job
//! that reads the file.

use super::Action;
use crate::commands::{self, Command};
use crate::entity::{EntityRef, Kind};
use crate::panes::entity_editor::fields;
use crate::state::AppState;
use eframe::egui;
use serde::{Deserialize, Serialize};
use sf_step::{Import, UnitChoice};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

/// The length unit the model is to be in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    AsInFile,
    Millimetre,
    Metre,
    Inch,
    Factor,
}

impl Unit {
    const ALL: [Unit; 5] = [
        Unit::AsInFile,
        Unit::Millimetre,
        Unit::Metre,
        Unit::Inch,
        Unit::Factor,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Unit::AsInFile => "As in the file",
            Unit::Millimetre => "Millimetres",
            Unit::Metre => "Metres",
            Unit::Inch => "Inches",
            Unit::Factor => "Scale factor",
        }
    }
}

/// The choices of the import dialog, remembered in the settings.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    pub unit: Unit,
    pub factor: f64,
    /// 0 takes the accuracy the file states.
    pub heal_tolerance: f64,
    pub solids: bool,
    pub surfaces: bool,
    /// Largest file read, megabytes.
    pub max_megabytes: u32,
    /// Most placements of parts of an assembly.
    pub max_instances: u32,
}

impl Default for ImportSettings {
    fn default() -> Self {
        let o = sf_step::Options::default();
        ImportSettings {
            unit: Unit::AsInFile,
            factor: 1.0,
            heal_tolerance: 0.0,
            solids: true,
            surfaces: true,
            max_megabytes: (o.limits.max_bytes >> 20) as u32,
            max_instances: o.max_instances as u32,
        }
    }
}

impl ImportSettings {
    pub fn sanitise(&mut self) {
        let d = ImportSettings::default();
        if !(self.factor > 0.0 && self.factor.is_finite()) {
            self.factor = d.factor;
        }
        if !(self.heal_tolerance >= 0.0 && self.heal_tolerance.is_finite()) {
            self.heal_tolerance = d.heal_tolerance;
        }
        self.max_megabytes = self.max_megabytes.clamp(1, 4096);
        self.max_instances = self.max_instances.clamp(1, 100_000);
    }

    fn options(&self) -> sf_step::Options {
        let mut o = sf_step::Options {
            unit: match self.unit {
                Unit::AsInFile => UnitChoice::AsInFile,
                Unit::Millimetre => UnitChoice::Millimetre,
                Unit::Metre => UnitChoice::Metre,
                Unit::Inch => UnitChoice::Inch,
                Unit::Factor => UnitChoice::Factor(self.factor),
            },
            heal_tolerance: self.heal_tolerance,
            solids: self.solids,
            surfaces: self.surfaces,
            max_instances: self.max_instances as usize,
            ..sf_step::Options::default()
        };
        o.limits.max_bytes = (self.max_megabytes as usize) << 20;
        o
    }
}

struct Job {
    done: mpsc::Receiver<Result<Import, String>>,
    progress: Arc<Mutex<(f32, String)>>,
    cancel: Arc<AtomicBool>,
}

/// The open dialog and, once started, its job.
pub struct Dialog {
    pub path: PathBuf,
    job: Option<Job>,
    pub(crate) message: Option<String>,
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Asks for a file and opens the dialog for it.
pub fn pick(s: &mut AppState) {
    let found = crate::filedialog::FileDialog::new()
        .add_filter("STEP (.step, .stp)", &["step", "stp"])
        .add_filter("All files", &["*"])
        .pick_file();
    if let Some(path) = found {
        open(s, path);
    }
}

impl Dialog {
    /// Whether the file is being read.
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
}

pub fn open(s: &mut AppState, path: PathBuf) {
    s.geometry.import = Some(Dialog {
        path,
        job: None,
        message: None,
    });
}

fn read(
    path: &Path,
    settings: ImportSettings,
    progress: &dyn Fn(f32, &str) -> bool,
) -> Result<Import, String> {
    let options = settings.options();
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > options.limits.max_bytes as u64 {
        return Err(format!(
            "the file is {} MB; the limit is {} MB",
            size >> 20,
            settings.max_megabytes
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    if matches!(extension.as_deref(), Some("igs" | "iges")) {
        return sf_step::iges::import_iges(&bytes).map_err(|e| e.to_string());
    }
    sf_step::import_step(&bytes, &options, progress).map_err(|e| e.to_string())
}

/// Starts reading the dialog's file, on a thread once the window is up.
pub fn start(s: &mut AppState) {
    s.settings.geometry.import.sanitise();
    let settings = s.settings.geometry.import;
    let background = s.background;
    let Some(d) = s.geometry.import.as_mut() else {
        return;
    };
    if d.job.is_some() {
        return;
    }
    d.message = None;
    let path = d.path.clone();
    let (send, done) = mpsc::channel();
    let progress = Arc::new(Mutex::new((0.0f32, String::from("reading"))));
    let cancel = Arc::new(AtomicBool::new(false));
    let (shared, stop) = (progress.clone(), cancel.clone());
    let work = move || {
        let report = |f: f32, what: &str| {
            if let Ok(mut p) = shared.lock() {
                *p = (f, what.to_string());
            }
            !stop.load(Ordering::Relaxed)
        };
        // The receiver is gone when the dialog was closed; nothing to do then.
        let _ = send.send(read(&path, settings, &report));
    };
    d.job = Some(Job {
        done,
        progress,
        cancel,
    });
    if background {
        std::thread::spawn(work);
    } else {
        work();
        poll(s);
    }
}

pub fn cancel(s: &mut AppState) {
    if let Some(job) = s.geometry.import.as_ref().and_then(|d| d.job.as_ref()) {
        job.cancel.store(true, Ordering::Relaxed);
    } else {
        s.geometry.import = None;
    }
}

/// Puts a finished import into the model.
pub fn poll(s: &mut AppState) {
    let Some(d) = s.geometry.import.as_mut() else {
        return;
    };
    let Some(job) = &d.job else { return };
    let result = match job.done.try_recv() {
        Ok(r) => r,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => Err("the import stopped unexpectedly".to_string()),
    };
    let file = name(&d.path);
    match result {
        Err(e) => {
            d.job = None;
            if e == "cancelled" {
                s.log.info(format!("Import of {file} cancelled."));
                s.geometry.import = None;
            } else {
                d.message = Some(e.clone());
                s.log.error(format!("Import of {file}: {e}."));
            }
        }
        Ok(import) => {
            s.geometry.import = None;
            finish(s, &file, import);
        }
    }
}

fn finish(s: &mut AppState, file: &str, import: Import) {
    let report = &import.report;
    let mut model = s.doc.model.clone();
    let made = match model.geometry.absorb(&import.geometry) {
        Ok(made) => made,
        Err(e) => {
            s.log.error(format!("Import of {file}: {e}."));
            return;
        }
    };
    s.doc.edit("Import Geometry", None, |m| *m = model);
    s.log
        .info(format!("Imported {file}: {}.", report.summary()));
    for (id, title) in made.solids.iter().zip(&import.titles) {
        if let Ok(p) = s.doc.model.geometry.solid_properties(*id) {
            s.log.info(format!(
                "    Solid {id} {title}: volume {}, area {}.",
                crate::entity::num(p.volume),
                crate::entity::num(p.area)
            ));
        }
    }
    for w in &report.warnings {
        s.log.warn(format!("Import: {w}"));
    }
    if report.merged_edges > 0 {
        s.log.info(format!(
            "    {} edge(s) written twice were made one.",
            report.merged_edges
        ));
    }
    if !report.not_translated.is_empty() {
        let list: Vec<String> = report
            .not_translated
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect();
        s.log.info("    Entities not translated:");
        // Several short lines, so none runs off the Messages pane.
        for line in list.chunks(4) {
            s.log.info(format!("        {}", line.join(", ")));
        }
    }
    let kind = if made.solids.is_empty() {
        Kind::Surface
    } else {
        Kind::Solid
    };
    let ids = if made.solids.is_empty() {
        &made.surfaces
    } else {
        &made.solids
    };
    s.doc
        .selection
        .set_many(ids.iter().map(|&i| EntityRef::new(kind, i)));
    commands::dispatch(s, Command::Autoscale);
}

/// The dialog window.
pub fn window(ctx: &egui::Context, s: &mut AppState) {
    poll(s);
    let Some(d) = &s.geometry.import else { return };
    let file = name(&d.path);
    let running = d
        .job
        .as_ref()
        .map(|j| j.progress.lock().map(|p| p.clone()).unwrap_or_default());
    let message = d.message.clone();
    let mut open = true;
    let mut queued: Vec<Command> = Vec::new();
    egui::Window::new("Import STEP Geometry")
        .id(egui::Id::unique("import-step-window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().left_top() + egui::vec2(360.0, 160.0))
        .show(ctx, |ui| {
            ui.set_width(340.0);
            fields::configure(ui, 136.0, s.settings.chrome.row_tint);
            fields::grid(ui, "import-step", |ui| {
                fields::row(ui, "File", |ui| {
                    ui.label(&file);
                });
                let o = &mut s.settings.geometry.import;
                fields::row(ui, "Model units", |ui| {
                    fields::combo(ui, "Model units", o.unit.label().to_string(), |ui| {
                        for u in Unit::ALL {
                            ui.selectable_value(&mut o.unit, u, u.label());
                        }
                    });
                });
                if o.unit == Unit::Factor {
                    fields::number(ui, "Scale factor", &mut o.factor);
                }
                fields::number(ui, "Heal tolerance", &mut o.heal_tolerance);
                fields::row(ui, "Import solids", |ui| {
                    crate::theme::checkbox(ui, &mut o.solids, "");
                });
                fields::row(ui, "Import surfaces", |ui| {
                    crate::theme::checkbox(ui, &mut o.surfaces, "");
                });
                if let Some(why) = &message {
                    let error = crate::theme::rgb(crate::icons::palette(ui.ctx()).error);
                    ui.add(egui::Label::new(egui::RichText::new(why).color(error)).wrap());
                }
                match &running {
                    Some((done, what)) => {
                        let fill = ui.visuals().selection.stroke.color;
                        ui.add(egui::ProgressBar::new(*done).fill(fill).text(what.as_str()));
                        if fields::button(ui, "", "Cancel") {
                            queued.push(Command::Geometry(Action::ImportCancel));
                        }
                        ui.ctx().request_repaint();
                    }
                    None => {
                        if fields::button(ui, "", "Import") {
                            queued.push(Command::Geometry(Action::ImportRun));
                        }
                        if fields::button(ui, "", "Restore defaults") {
                            *o = ImportSettings::default();
                        }
                    }
                }
            });
        });
    if !open {
        queued.push(Command::Geometry(Action::ImportCancel));
    }
    for c in queued {
        commands::dispatch(s, c);
    }
}
