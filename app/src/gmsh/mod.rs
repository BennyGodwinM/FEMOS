//! Gmsh in the application: finding it, asking before its first run, running
//! it on a thread, and putting what it made into the model. Gmsh is a separate
//! program (GPL); FEMOS only writes its input and reads its output.

pub mod cad;
pub mod prefs;
pub mod settings;
pub mod shot;
#[cfg(test)]
mod tests;
pub mod view;

pub use settings::{Engine, GmshSettings};
pub use view::CadDisplay;

use crate::geometry::{self, FormKind, Op};
use crate::log::Level;
use crate::settings::Pane;
use crate::solve::setup::{self, How};
use crate::state::AppState;
use eframe::egui;
use sf_gmsh::{GeoJob, RunSettings};
use sf_model::Model;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// Lines of Gmsh output kept for the log window.
const KEPT_LINES: usize = 5000;

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    /// Asks for a CAD file and reads it through Gmsh.
    ImportPick,
    ImportFile(PathBuf),
    MeshCad,
    DeleteCadMesh,
    CloseCad,
    Cancel,
    /// The answer to "may this program be run?".
    Allow(bool),
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::ImportPick => "Geometry - Gmsh / OpenCASCADE (STEP, IGES, BREP)...".into(),
            Action::ImportFile(_) => "Import CAD with Gmsh".into(),
            Action::MeshCad => "Mesh CAD with Gmsh".into(),
            Action::DeleteCadMesh => "Delete CAD Mesh".into(),
            Action::CloseCad => "Close CAD Shape".into(),
            Action::Cancel => "Cancel Gmsh".into(),
            Action::Allow(_) => "Allow Gmsh to Run".into(),
        }
    }
}

/// Something for Gmsh to do, decided before it is started.
#[derive(Clone)]
pub enum Task {
    /// Native geometry; `source` is the model as it was.
    Geo {
        source: Box<Model>,
        job: Box<GeoJob>,
        options: sf_gmsh::Options,
        label: String,
    },
    Import {
        path: PathBuf,
        heal: sf_gmsh::HealOptions,
    },
    MeshCad {
        shape: Arc<sf_gmsh::CadShape>,
        request: sf_gmsh::CadMesh,
        options: sf_gmsh::Options,
    },
}

impl Task {
    fn name(&self) -> &'static str {
        match self {
            Task::Geo { .. } => "mesh",
            Task::Import { .. } => "import",
            Task::MeshCad { .. } => "cad-mesh",
        }
    }
    fn title(&self) -> String {
        match self {
            Task::Geo { label, .. } => label.clone(),
            Task::Import { path, .. } => format!("Import {}", file_name(path)),
            Task::MeshCad { shape, .. } => format!("Mesh {}", file_name(&shape.source)),
        }
    }
}

enum Done {
    Geo {
        prepared: Box<sf_gmsh::Prepared>,
        source: Box<Model>,
        msh: Box<sf_gmsh::Msh>,
        warnings: Vec<String>,
        label: String,
    },
    Import(Box<sf_gmsh::CadShape>),
    MeshCad {
        shape: Arc<sf_gmsh::CadShape>,
        request: sf_gmsh::CadMesh,
        options: sf_gmsh::Options,
        msh: Box<sf_gmsh::Msh>,
        warnings: Vec<String>,
    },
}

enum Message {
    Line(String),
    Done {
        version: String,
        result: Result<Done, sf_gmsh::Error>,
    },
}

/// The run going on. Dropping it cancels it; the process is also in a job
/// object that the system ends with FEMOS.
pub struct Running {
    pub title: String,
    pub folder: PathBuf,
    cancel: Arc<AtomicBool>,
    messages: mpsc::Receiver<Message>,
    lines: Vec<String>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub struct GmshState {
    pub cad: Option<cad::Session>,
    pub job: Option<Running>,
    /// A program waiting for the user's yes, with what it was to do.
    pub ask: Option<(setup::Found, Task)>,
    versions: BTreeMap<(PathBuf, u64, u64), String>,
}

impl GmshState {
    /// A different model was opened.
    pub fn document_replaced(&mut self) {
        self.cad = None;
        self.job = None;
        self.ask = None;
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn say(s: &mut AppState, level: Level, text: String) {
    s.log.push(level, text);
    s.settings.layout.activate(Pane::Messages);
}

/// The Gmsh that would be run now, searched for exactly as the solvers are.
pub fn locate(
    settings: &crate::settings::Settings,
    command_line: &[PathBuf],
) -> Result<setup::Found, String> {
    let path = settings.gmsh.executable.trim().trim_matches('"');
    let environment = sf_solve::solvers_env().0;
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("solvers")));
    let mut search_dirs = command_line.to_vec();
    search_dirs.extend(environment.clone());
    search_dirs.extend(beside.clone());
    let elsewhere = settings.analysis.search_elsewhere;
    let config = sf_gmsh::FindConfig {
        executable: (!path.is_empty()).then(|| PathBuf::from(path)),
        search_dirs,
        search_standard: false,
        search_parents: elsewhere,
        search_path: elsewhere,
    };
    let found = sf_gmsh::find(&config).map_err(|e| {
        if config.executable.is_some() {
            e
        } else {
            "Gmsh is not installed: put gmsh.exe in solvers\\gmsh beside FEMOS, or set its \
             path in Preferences > Solvers"
                .to_string()
        }
    })?;
    let inside = |dir: &Path| std::path::absolute(dir).is_ok_and(|d| found.path.starts_with(d));
    let how = if config.executable.is_some() {
        How::Configured
    } else if command_line.iter().any(|d| inside(d)) {
        How::CommandLine
    } else if environment.is_some_and(|d| inside(&d)) {
        How::Environment
    } else if beside.is_some_and(|d| inside(&d)) {
        How::BesideProgram
    } else {
        How::Elsewhere
    };
    let (size, modified) = setup::stamp(&found.path)?;
    Ok(setup::Found {
        path: found.path,
        how,
        size,
        modified,
    })
}

fn trusted(s: &AppState, found: &setup::Found) -> bool {
    found.how.named_by_caller()
        || setup::is_trusted(&s.settings.analysis.trusted, found)
        || crate::solve::approve::is_approved(&s.settings.analysis.approved, &found.path)
}

/// The version, asked once, and only of a program allowed to run.
pub fn version_of(s: &mut AppState, found: &setup::Found) -> Option<String> {
    let at = (found.path.clone(), found.size, found.modified);
    if let Some(v) = s.gmsh.versions.get(&at) {
        return (!v.is_empty()).then(|| v.clone());
    }
    if !trusted(s, found) {
        return None;
    }
    let folder = version_folder();
    let version = sf_gmsh::version(&found.path, &folder).unwrap_or_default();
    let _ = std::fs::remove_dir_all(folder);
    s.gmsh.versions.insert(at, version.clone());
    (!version.is_empty()).then_some(version)
}

/// A folder for one version question. Two questions asked at once must not share
/// it: the first to finish removes it, and the other would get no answer.
fn version_folder() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("femos-gmsh-{}-{n}", std::process::id()))
}

/// Whether geometry is to be meshed by Gmsh now.
pub fn in_use(s: &AppState) -> bool {
    s.settings.gmsh.engine == Engine::Gmsh && locate(&s.settings, &s.solve.solver_dirs).is_ok()
}

/// Geometry commands come through here: those Gmsh takes are started, the
/// rest go to the built-in tools.
pub fn geometry(s: &mut AppState, action: geometry::Action) {
    match action {
        geometry::Action::Run(op)
            if matches!(*op, Op::MeshSurface { .. } | Op::MeshSolid { .. }) && in_use(s) =>
        {
            s.geometry.message = None;
            match geo_task(s, &op) {
                Ok(task) => start(s, task),
                Err(e) => {
                    say(s, Level::Error, format!("{}: {e}.", op.label()));
                    s.geometry.message = Some(e);
                }
            }
        }
        // BREP has no built-in reader, so it goes to Gmsh even when Gmsh cannot
        // be used, and Gmsh says why.
        geometry::Action::ImportOpen(path)
            if sf_gmsh::is_cad_file(&path) && (in_use(s) || is_brep(&path)) =>
        {
            run(s, Action::ImportFile(path));
        }
        other => geometry::run(s, other),
    }
}

fn is_brep(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("brep") || e.eq_ignore_ascii_case("brp"))
}

/// For a run that cannot ask or press a button: finishes the import that a CAD
/// file on the command line began. What goes wrong is logged as an error.
pub fn finish_unattended_import(s: &mut AppState) {
    if let Some((found, task)) = s.gmsh.ask.take() {
        let why = crate::solve::approve::refusal(&found.path);
        say(s, Level::Error, format!("{}: not run. {why}", task.title()));
    }
    // The built-in reader's options window: the same as pressing Import.
    if s.geometry.import.is_some() {
        geometry::import::start(s);
        s.geometry.import = None;
    }
}

/// The Gmsh job for a mesh operation on native geometry.
pub fn geo_task(s: &AppState, op: &Op) -> Result<Task, String> {
    let model = &s.doc.model;
    let mut options = s.settings.gmsh.options.clone();
    let job = match op {
        Op::MeshSurface {
            surfaces,
            options: o,
        } => {
            if surfaces.is_empty() {
                return Err("pick at least one surface".into());
            }
            GeoJob {
                surfaces: surfaces.clone(),
                size: o.size,
                quads: o.quads,
                mapped: o.method == sf_automesh::Method::Mapped,
                pid: o.pid,
                seeding: *o,
                ..GeoJob::default()
            }
        }
        Op::MeshSolid {
            solids,
            options: tet,
            ..
        } => {
            if solids.is_empty() {
                return Err("pick at least one solid".into());
            }
            let volumes = solids
                .iter()
                .map(|&id| {
                    let solid = model.geometry.solid(id).map_err(|e| e.to_string())?;
                    Ok((id, solid.surfaces.clone()))
                })
                .collect::<Result<Vec<_>, String>>()?;
            options.parabolic = tet.quadratic;
            GeoJob {
                volumes,
                size: tet.size,
                quads: false,
                pid: tet.pid,
                seeding: s.settings.geometry.mesh,
                ..GeoJob::default()
            }
        }
        _ => return Err("this operation is not meshed by Gmsh".into()),
    };
    Ok(Task::Geo {
        source: Box::new(model.clone()),
        job: Box::new(job),
        options,
        label: op.label(),
    })
}

/// Starts a task, asking first when the program is new.
pub fn start(s: &mut AppState, task: Task) {
    if s.gmsh.job.is_some() {
        say(
            s,
            Level::Warning,
            "Gmsh is still running; wait for it or cancel it first.".into(),
        );
        return;
    }
    match locate(&s.settings, &s.solve.solver_dirs) {
        Err(e) => say(s, Level::Error, format!("{}: {e}.", task.title())),
        Ok(found) if !trusted(s, &found) => s.gmsh.ask = Some((found, task)),
        Ok(found) => launch(s, &found, task),
    }
}

/// A new job folder `<name>_<n>` under the jobs folder of the model.
fn job_folder(s: &AppState, name: &str) -> Result<PathBuf, String> {
    let root = crate::solve::jobs_root(s).join("gmsh");
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    for n in 1..100_000 {
        let folder = root.join(format!("{name}_{n}"));
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", folder.display())),
        }
    }
    Err(format!("{} is full", root.display()))
}

fn launch(s: &mut AppState, found: &setup::Found, task: Task) {
    let title = task.title();
    let folder = match job_folder(s, task.name()) {
        Ok(f) => f,
        Err(e) => return say(s, Level::Error, format!("{title}: {e}.")),
    };
    // Geometry that cannot be written is refused before anything runs.
    let prepared = match &task {
        Task::Geo {
            source,
            job,
            options,
            ..
        } => match sf_gmsh::prepare(source, job, options) {
            Ok(p) => Some(p),
            Err(e) => {
                s.geometry.message = Some(e.to_string());
                return say(s, Level::Error, format!("{title}: {e}."));
            }
        },
        _ => None,
    };
    let limit = s.settings.gmsh.time_limit_seconds;
    let settings = RunSettings {
        timeout: (limit > 0).then(|| Duration::from_secs(u64::from(limit))),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let (send, messages) = mpsc::channel();
    let (program, dir, stop) = (found.path.clone(), folder.clone(), cancel.clone());
    let work = move || {
        let version = sf_gmsh::version(&program, &dir).unwrap_or_default();
        let lines = send.clone();
        // A receiver that is gone means nobody is waiting any more.
        let mut on_line = move |l: &str| {
            let _ = lines.send(Message::Line(l.to_string()));
        };
        let result = match task {
            Task::Geo { source, label, .. } => match prepared {
                Some(prepared) => {
                    sf_gmsh::run_prepared(&prepared, &program, &dir, settings, &stop, &mut on_line)
                        .map(|(msh, warnings)| Done::Geo {
                            prepared: Box::new(prepared),
                            source,
                            msh: Box::new(msh),
                            warnings,
                            label,
                        })
                }
                None => Err(sf_gmsh::Error::Invalid("nothing was prepared".into())),
            },
            Task::Import { path, heal } => {
                sf_gmsh::run_cad_import(&program, &path, &heal, &dir, settings, &stop, &mut on_line)
                    .map(|shape| Done::Import(Box::new(shape)))
            }
            Task::MeshCad {
                shape,
                request,
                options,
            } => sf_gmsh::run_cad_mesh(
                &program,
                &shape,
                &request,
                &options,
                &dir,
                settings,
                &stop,
                &mut on_line,
            )
            .map(|(msh, warnings)| Done::MeshCad {
                shape,
                request,
                options,
                msh: Box::new(msh),
                warnings,
            }),
        };
        let _ = send.send(Message::Done { version, result });
    };
    say(
        s,
        Level::Info,
        format!("{title}: Gmsh started in {}.", folder.display()),
    );
    s.gmsh.job = Some(Running {
        title,
        folder,
        cancel,
        messages,
        lines: Vec::new(),
    });
    if s.background && !s.script.running() {
        std::thread::spawn(work);
    } else {
        work();
        poll(s);
    }
}

/// Takes in what the running job has said, and its result once it is done.
pub fn poll(s: &mut AppState) {
    let Some(job) = s.gmsh.job.as_mut() else {
        return;
    };
    let finished = loop {
        match job.messages.try_recv() {
            Ok(Message::Line(l)) => {
                if job.lines.len() >= KEPT_LINES {
                    job.lines.drain(..KEPT_LINES / 10);
                }
                job.lines.push(l);
            }
            Ok(Message::Done { version, result }) => break Some((version, result)),
            Err(mpsc::TryRecvError::Empty) => break None,
            Err(mpsc::TryRecvError::Disconnected) => {
                let why = sf_gmsh::Error::Io("the run stopped unexpectedly".into());
                break Some((String::new(), Err(why)));
            }
        }
    };
    let Some((version, result)) = finished else {
        return;
    };
    let title = job.title.clone();
    let folder = job.folder.clone();
    s.gmsh.job = None;
    let mesher = format!("Gmsh {version}").trim_end().to_string();
    match result {
        Err(sf_gmsh::Error::Cancelled) => say(s, Level::Info, format!("{title}: cancelled.")),
        Err(e) => {
            let log = folder.join("gmsh.log");
            say(
                s,
                Level::Error,
                format!("{title}: {e}. Log: {}", log.display()),
            );
            s.geometry.message = Some(e.to_string());
        }
        Ok(done) => finish(s, &title, &mesher, done),
    }
}

fn finish(s: &mut AppState, title: &str, mesher: &str, done: Done) {
    match done {
        Done::Geo {
            prepared,
            source,
            msh,
            warnings,
            label,
        } => {
            if s.doc.model != *source {
                return say(
                    s,
                    Level::Error,
                    format!("{title}: the model changed while Gmsh ran; mesh again."),
                );
            }
            match sf_gmsh::apply(&prepared, &msh, mesher) {
                Ok((model, report)) => {
                    s.doc.edit(&label, None, |m| *m = model);
                    say(
                        s,
                        Level::Info,
                        format!("{label}: Meshed with {mesher}: {}.", report.summary()),
                    );
                    s.log.info(format!("    Worst: {}.", report.quality_text()));
                    s.log
                        .info(format!("    Options: {}.", prepared.options.summary()));
                    for w in warnings.iter().chain(&report.warnings) {
                        s.log.warn(format!("{label}: {w}"));
                    }
                }
                Err(e) => say(s, Level::Error, format!("{title}: {e}.")),
            }
        }
        Done::Import(shape) => {
            say(
                s,
                Level::Info,
                format!(
                    "Imported {} with {mesher}: {}.",
                    file_name(&shape.source),
                    shape.summary()
                ),
            );
            s.gmsh.cad = Some(cad::Session::new(*shape));
            crate::commands::dispatch(s, crate::commands::Command::Autoscale);
        }
        Done::MeshCad {
            shape,
            request,
            options,
            msh,
            warnings,
        } => cad::meshed(s, &shape, &request, &options, &msh, warnings, mesher),
    }
}

pub fn run(s: &mut AppState, action: Action) {
    match action {
        Action::ImportPick => {
            let found = crate::filedialog::FileDialog::new()
                .add_filter("CAD (STEP, IGES, BREP)", &sf_gmsh::CAD_EXTENSIONS)
                .pick_file();
            if let Some(path) = found {
                run(s, Action::ImportFile(path));
            }
        }
        Action::ImportFile(path) => {
            s.settings.gmsh.sanitise();
            let heal = s.settings.gmsh.heal.clone();
            start(s, Task::Import { path, heal });
        }
        Action::MeshCad => cad::mesh(s),
        Action::DeleteCadMesh => cad::delete_mesh(s),
        Action::CloseCad => s.gmsh.cad = None,
        Action::Cancel => {
            if let Some(job) = &s.gmsh.job {
                job.cancel.store(true, Ordering::SeqCst);
            }
        }
        Action::Allow(yes) => {
            if let Some((found, task)) = s.gmsh.ask.take() {
                if yes {
                    setup::trust(&mut s.settings.analysis.trusted, &found);
                    s.save_settings();
                    launch(s, &found, task);
                } else {
                    let title = task.title();
                    say(s, Level::Info, format!("{title}: not run."));
                }
            }
        }
    }
}

/// The mesher choice, for wherever geometry is meshed.
pub fn mesher_row(ui: &mut egui::Ui, s: &mut AppState) {
    let found = locate(&s.settings, &s.solve.solver_dirs);
    let shown = match &found {
        Ok(_) => s.settings.gmsh.engine,
        Err(_) => Engine::BuiltIn,
    };
    ui.horizontal(|ui| {
        ui.label("Mesh with");
        let gmsh = crate::theme::Radio::new(shown == Engine::Gmsh, Engine::Gmsh.label());
        let r = ui.add_enabled(found.is_ok(), gmsh);
        let r = match &found {
            Ok(f) => r.on_hover_text(f.path.display().to_string()),
            Err(why) => r.on_disabled_hover_text(why.as_str()),
        };
        if r.clicked() {
            s.settings.gmsh.engine = Engine::Gmsh;
        }
        if ui
            .add(crate::theme::Radio::new(
                shown == Engine::BuiltIn,
                Engine::BuiltIn.label(),
            ))
            .clicked()
        {
            s.settings.gmsh.engine = Engine::BuiltIn;
        }
        if ui.small_button("Options...").clicked() {
            let mut p = crate::dialogs::preferences::Preferences::new(&s.settings);
            p.tab = crate::dialogs::preferences::Tab::Meshing;
            s.prefs = Some(p);
        }
    });
    if let Err(why) = &found {
        ui.add(egui::Label::new(egui::RichText::new(why.as_str()).weak()).wrap());
    }
}

fn meshes(kind: FormKind) -> bool {
    matches!(kind, FormKind::MeshSurface | FormKind::MeshSolid)
}

/// The row above a meshing form docked in the Meshing Toolbox.
pub fn docked_row(ui: &mut egui::Ui, s: &mut AppState, kind: FormKind) {
    if meshes(kind) {
        mesher_row(ui, s);
    }
}

/// Gmsh's windows: the mesher choice under a floating meshing form, the
/// running job, the first-run question and the CAD shape.
pub fn windows(ctx: &egui::Context, s: &mut AppState) {
    poll(s);
    let floating = s
        .geometry
        .open
        .is_some_and(|k| meshes(k) && !s.geometry.docked);
    if floating {
        let form = ctx.memory(|m| m.area_rect(egui::Id::unique("geometry-window")));
        if let Some(form) = form {
            egui::Area::new(egui::Id::unique("gmsh-mesher-row"))
                .fixed_pos(form.left_bottom() + egui::vec2(0.0, 2.0))
                .show(ctx, |ui| {
                    egui::Frame::window(ui.style()).show(ui, |ui| {
                        ui.set_width(form.width() - 16.0);
                        mesher_row(ui, s);
                    });
                });
        }
    }
    let mut queued = Vec::new();
    if let Some(job) = &s.gmsh.job {
        egui::Window::new("Gmsh")
            .id(egui::Id::unique("gmsh-job"))
            .collapsible(true)
            .resizable(true)
            .default_width(520.0)
            .default_pos(ctx.content_rect().left_bottom() + egui::vec2(340.0, -300.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&job.title);
                    if ui.button("Cancel").clicked() {
                        queued.push(Action::Cancel);
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show_rows(ui, 14.0, job.lines.len(), |ui, range| {
                        for line in job.lines.get(range).unwrap_or_default() {
                            ui.monospace(line);
                        }
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    if let Some((found, _)) = &s.gmsh.ask {
        crate::theme::modal(ctx, egui::Id::unique("gmsh-question")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading("Run this program?");
            ui.label("FEMOS has not run this Gmsh before, or it has changed since.");
            ui.monospace(found.path.display().to_string());
            ui.label(format!("Found by: {}", found.how.text()));
            ui.horizontal(|ui| {
                if ui.button("Allow").clicked() {
                    queued.push(Action::Allow(true));
                }
                if ui.button("Do not run").clicked() {
                    queued.push(Action::Allow(false));
                }
            });
        });
    }
    cad::window(ctx, s, &mut queued);
    for a in queued {
        crate::commands::dispatch(s, crate::commands::Command::Gmsh(a));
    }
    view::sync(ctx, s);
}
