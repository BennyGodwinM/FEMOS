//! Running analyses: the queue of jobs, the questions asked before a run, and
//! attaching results to the document. The pane is `panes/analysis_manager.rs`.

pub mod approve;
pub mod forms;
pub mod formulation;
pub mod optional;
pub mod run;
pub mod scripted;
pub mod setup;
#[cfg(test)]
mod tests;

/// The ceiling of a solver run in tests (FEMOS_TEST_SOLVER_TIMEOUT).
#[cfg(test)]
pub(crate) fn test_timeout() -> f64 {
    run::test_lock::timeout_seconds()
}

use crate::log::Level;
use crate::settings::Pane;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use sf_model::{Analysis, Id, ResultKind, Results, Subcase};
use sf_solve::{Issue, Registry, Severity, Stream};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A program the user has allowed FEMOS to run.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Trusted {
    pub path: String,
    pub size: u64,
    pub modified: u64,
}

/// Choices about running analyses (Preferences > Solvers).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisSettings {
    /// Job folders go here; empty puts `<model>.jobs` beside the model.
    pub scratch_folder: String,
    /// Job folders kept per jobs folder; 0 keeps every one.
    pub keep_jobs: u32,
    /// Jobs running at the same time.
    pub parallel_jobs: u32,
    /// A run is stopped after this long; 0 waits for ever.
    pub timeout_seconds: u32,
    /// Also search parent folders of FEMOS and the current folder, and PATH.
    pub search_elsewhere: bool,
    /// Keep the solver's working files after a good run.
    pub keep_solver_files: bool,
    /// Ask before running when the checks only warn.
    pub ask_on_warnings: bool,
    /// Lines of solver output held for the log view.
    pub log_lines: u32,
    /// Solver of a new analysis.
    pub default_solver: String,
    /// New CalculiX analyses solve linear shells as quadratic ones.
    pub quadratic_shells: bool,
    /// Element formulations of a new analysis, as
    /// `sf_model::SolutionOptions::elements`; no entry is the default.
    pub formulations: BTreeMap<String, String>,
    /// Ask before closing the program or the model while jobs are running.
    pub ask_before_closing_with_jobs: bool,
    /// Rules about known solver weaknesses.
    pub checks: sf_solve::CheckRules,
    pub trusted: Vec<Trusted>,
    /// Programs approved ahead of time by path and SHA-256 (`--trust`).
    pub approved: Vec<approve::Approved>,
}

impl Default for AnalysisSettings {
    fn default() -> Self {
        AnalysisSettings {
            scratch_folder: String::new(),
            keep_jobs: 0,
            parallel_jobs: 1,
            timeout_seconds: 0,
            search_elsewhere: false,
            keep_solver_files: true,
            ask_on_warnings: true,
            log_lines: 100_000,
            default_solver: "mystran".into(),
            quadratic_shells: sf_solve::QUADRATIC_SHELLS_DEFAULT,
            formulations: BTreeMap::new(),
            ask_before_closing_with_jobs: true,
            checks: Default::default(),
            trusted: Vec::new(),
            approved: Vec::new(),
        }
    }
}

impl AnalysisSettings {
    pub fn sanitise(&mut self) {
        self.parallel_jobs = self.parallel_jobs.clamp(1, 64);
        self.log_lines = self.log_lines.clamp(100, 2_000_000);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// The checks warned; waiting for "run anyway".
    AskWarnings,
    Queued,
    /// The program is new; waiting for the user to allow it.
    AskProgram,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::AskWarnings => "Waiting: warnings",
            State::Queued => "Queued",
            State::AskProgram => "Waiting: new program",
            State::Running => "Running",
            State::Done => "Finished",
            State::Failed => "Failed",
            State::Cancelled => "Cancelled",
        }
    }
    pub fn finished(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled)
    }
}

pub struct JobEntry {
    pub id: u64,
    pub title: String,
    pub solver: String,
    pub state: State,
    pub log: VecDeque<(Stream, String)>,
    /// Lines that no longer fit the log view; the job folder has them all.
    pub dropped: u64,
    pub started: Option<Instant>,
    pub elapsed: Duration,
    pub folder: Option<PathBuf>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// Pre-flight warnings, shown with the question.
    pub preflight: Vec<String>,
    pub pid: Option<u32>,
    /// Increment and time reached, and the time at which the run ends.
    pub increment: Option<u32>,
    pub reached: Option<f64>,
    pub end_time: Option<f64>,
    /// The program waiting to be allowed.
    pub program: Option<setup::Found>,
    spec: Option<Box<run::Spec>>,
    cancel: Arc<AtomicBool>,
    rx: Option<Receiver<run::Msg>>,
    thread: Option<JoinHandle<()>>,
    /// Started by a script, which alone collects it.
    pub scripted: bool,
    /// The document the job was taken from, and its state then.
    generation: u64,
    revision: u64,
}

impl JobEntry {
    pub fn time(&self) -> Duration {
        match (self.state, self.started) {
            (State::Running, Some(t)) => t.elapsed(),
            _ => self.elapsed,
        }
    }
}

pub struct SolveState {
    pub registry: Registry,
    /// `--solvers` folders.
    pub solver_dirs: Vec<PathBuf>,
    /// Version probes of optional solvers, by solver key.
    pub probes: BTreeMap<&'static str, optional::Probe>,
    /// Raised whenever another document takes the place of the open one.
    pub generation: u64,
    pub jobs: Vec<JobEntry>,
    next: u64,
    /// Versions learned from the programs' own output, by path, size and time.
    pub versions: BTreeMap<(PathBuf, u64, u64), String>,
    /// A command that would end the jobs, waiting for the user's answer.
    pub closing: Option<crate::commands::Command>,
    /// Set for `--analyze`: nobody is there to answer a question.
    pub unattended: bool,
    pub pane: crate::panes::analysis_manager::PaneState,
    pub chart: crate::panes::charting::State,
}

impl Default for SolveState {
    fn default() -> Self {
        SolveState {
            registry: Registry::builtin(),
            solver_dirs: Vec::new(),
            probes: BTreeMap::new(),
            generation: 0,
            jobs: Vec::new(),
            next: 1,
            versions: BTreeMap::new(),
            closing: None,
            unattended: false,
            pane: Default::default(),
            chart: Default::default(),
        }
    }
}

impl SolveState {
    /// Jobs not yet finished.
    pub fn active(&self) -> usize {
        self.jobs.iter().filter(|j| !j.state.finished()).count()
    }

    /// The text of the status bar.
    pub fn status_text(&self) -> String {
        let running: Vec<&JobEntry> = self
            .jobs
            .iter()
            .filter(|j| j.state == State::Running)
            .collect();
        let waiting = self.active() - running.len();
        match running.as_slice() {
            [] if waiting == 0 => "No job running".into(),
            [] => format!("{waiting} job(s) waiting"),
            [j] if waiting == 0 => format!("Running {} ({:.0} s)", j.title, j.time().as_secs_f64()),
            [j, ..] => format!(
                "Running {} ({:.0} s), {} more",
                j.title,
                j.time().as_secs_f64(),
                waiting + running.len() - 1
            ),
        }
    }

    /// Whether a question is waiting for the user.
    pub fn asking(&self) -> bool {
        let jobs_ask = self
            .jobs
            .iter()
            .any(|j| matches!(j.state, State::AskWarnings | State::AskProgram));
        jobs_ask || self.closing.is_some()
    }
}

/// What the menus and toolbars can ask for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
    /// Open the Analysis Manager.
    Manager,
    /// Open the Charting window.
    Chart,
    New,
    /// Run the selected analysis, or the only one.
    Analyze,
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::Manager => "Analysis Manager...".into(),
            Action::Chart => "Charting...".into(),
            Action::New => "New Analysis...".into(),
            Action::Analyze => "Analyze".into(),
        }
    }
}

/// The analysis "Analyze" means: the one in the manager, the one selected in
/// the model, else the first.
fn chosen(s: &AppState) -> Option<Id> {
    let exists = |id: &Id| s.doc.model.analyses.contains_key(id);
    let selected = s
        .doc
        .selection
        .primary
        .filter(|r| r.kind == crate::entity::Kind::Analysis)
        .map(|r| r.id);
    let in_pane = s.solve.pane.selected.filter(|_| s.solve.pane.open);
    in_pane
        .filter(exists)
        .or(selected.filter(exists))
        .or_else(|| s.doc.model.analyses.keys().next().copied())
}

pub fn command(s: &mut AppState, action: Action) {
    match action {
        Action::Manager => {
            s.solve.pane.open = true;
            if let Some(id) = chosen(s) {
                s.solve.pane.selected = Some(id);
            }
        }
        Action::Chart => s.solve.chart.open = true,
        Action::New => {
            new_analysis(s);
            s.solve.pane.open = true;
        }
        Action::Analyze => match chosen(s) {
            Some(id) => {
                s.solve.pane.open = true;
                s.solve.pane.selected = Some(id);
                analyze(s, id);
            }
            None => {
                s.log
                    .warn("The model has no analysis yet: make one in the Analysis Manager.");
                s.solve.pane.open = true;
            }
        },
    }
}

fn next_id(s: &AppState) -> Id {
    s.doc
        .model
        .analyses
        .keys()
        .next_back()
        .map_or(1, |i| i.saturating_add(1))
}

/// A static analysis with one subcase from the active sets.
pub fn new_analysis(s: &mut AppState) -> Id {
    let id = next_id(s);
    let m = &s.doc.model;
    let load_set = s
        .doc
        .active
        .load_set
        .or_else(|| m.load_sets.keys().next().copied());
    let constraint_set = s
        .doc
        .active
        .constraint_set
        .or_else(|| m.constraint_sets.keys().next().copied());
    let analysis = Analysis {
        id,
        title: format!("Analysis {id}"),
        solver: s.settings.analysis.default_solver.clone(),
        solution: sf_model::SolutionOptions {
            quadratic_shells: Some(s.settings.analysis.quadratic_shells),
            elements: s.settings.analysis.formulations.clone(),
            ..Default::default()
        },
        subcases: vec![Subcase {
            id: 1,
            load_set,
            constraint_set,
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    s.doc.edit("New Analysis", None, |m| {
        m.analyses.insert(id, analysis);
    });
    s.solve.pane.selected = Some(id);
    s.log.info(format!("Created analysis {id}."));
    id
}

pub fn copy_analysis(s: &mut AppState, from: Id) {
    let Some(mut copy) = s.doc.model.analyses.get(&from).cloned() else {
        return;
    };
    copy.id = next_id(s);
    copy.title = format!("{} (copy)", copy.title);
    let id = copy.id;
    s.doc.edit("Copy Analysis", None, |m| {
        m.analyses.insert(id, copy);
    });
    s.solve.pane.selected = Some(id);
}

pub fn delete_analysis(s: &mut AppState, id: Id) {
    if s.doc.edit("Delete Analysis", None, |m| {
        m.analyses.remove(&id);
    }) {
        s.solve.pane.selected = s.doc.model.analyses.keys().next().copied();
        s.solve.pane.checked.remove(&id);
        s.doc.prune_selection();
        s.log.info(format!("Deleted analysis {id}."));
    }
}

/// Where the open document's job folders go.
pub fn jobs_root(s: &AppState) -> PathBuf {
    let model = s.doc.path.as_deref().or(s.doc.source.as_deref());
    setup::jobs_root(&s.settings.analysis.scratch_folder, model)
}

fn say(s: &mut AppState, level: Level, text: String) {
    s.log.push(level, text);
    s.settings.layout.activate(Pane::Messages);
}

/// Checks analysis `id` and puts it in the queue. Returns false, having said
/// why, when it cannot run.
pub fn analyze(s: &mut AppState, id: Id) -> bool {
    crate::script::record::analyzed(s, id);
    queue(s, id, false)
}

fn queue(s: &mut AppState, id: Id, scripted: bool) -> bool {
    let Some(analysis) = s.doc.model.analyses.get(&id).cloned() else {
        say(s, Level::Error, format!("Analysis {id} does not exist."));
        return false;
    };
    // A recovery copy before anything that starts another program.
    s.checkpoint();
    let issues = setup::check(
        &s.solve.registry,
        &s.doc.model,
        &analysis,
        &s.settings,
        &s.solve.solver_dirs,
    );
    let errors = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .count();
    if errors > 0 {
        say(
            s,
            Level::Error,
            format!("Analysis {id} was not started: the check found {errors} error(s)."),
        );
        report(s, &issues);
        s.solve.pane.issues = Some((id, issues));
        return false;
    }
    let warnings: Vec<String> = issues.iter().map(ToString::to_string).collect();
    report(s, &issues);
    s.solve.pane.issues = (!issues.is_empty()).then_some((id, issues));
    let Some(solver) = s.solve.registry.get(&analysis.solver) else {
        say(
            s,
            Level::Error,
            format!("No solver is registered as \"{}\".", analysis.solver),
        );
        return false;
    };
    let def = solver.def();
    let program = match setup::locate(&s.settings, &s.solve.solver_dirs, def) {
        Ok(p) => p,
        Err(e) => {
            say(s, Level::Error, e);
            return false;
        }
    };
    let mut settings = setup::job_settings(&s.settings, &analysis);
    settings.folder = jobs_root(s);
    let title: String = if analysis.title.trim().is_empty() {
        format!("analysis_{id}")
    } else {
        analysis.title.chars().take(40).collect()
    };
    settings.name = Some(format!("{title}-{}", crate::log::now().compact()));
    let (prepared, notes) = crate::connect::prepared(&s.doc.model, &analysis.solver);
    let prepared = prepared.into_owned();
    for note in notes {
        say(s, Level::Warning, note);
    }
    let spec = run::Spec {
        registry: s.solve.registry.clone(),
        model: Arc::new(prepared),
        config: setup::solver_config(&s.settings, &s.solve.solver_dirs, def.key),
        analysis,
        settings,
        program,
        keep_jobs: s.settings.analysis.keep_jobs,
    };
    let entry = JobEntry {
        id: s.solve.next,
        title: format!(
            "{id}..{}",
            if spec.analysis.title.trim().is_empty() {
                crate::entity::analysis_kind_name(&spec.analysis.kind)
            } else {
                &spec.analysis.title
            }
        ),
        solver: def.name.to_string(),
        state: if !warnings.is_empty()
            && s.settings.analysis.ask_on_warnings
            && !s.solve.unattended
            && !scripted
        {
            State::AskWarnings
        } else {
            State::Queued
        },
        log: VecDeque::new(),
        dropped: 0,
        started: None,
        elapsed: Duration::ZERO,
        folder: None,
        errors: Vec::new(),
        warnings: Vec::new(),
        preflight: warnings,
        pid: None,
        increment: None,
        reached: None,
        end_time: sf_solve::end_time(&spec.analysis),
        program: None,
        spec: Some(Box::new(spec)),
        cancel: Arc::default(),
        rx: None,
        thread: None,
        scripted,
        generation: s.solve.generation,
        revision: s.doc.revision(),
    };
    s.solve.next += 1;
    s.log.info(format!(
        "Analysis {} queued for {}.",
        entry.title, entry.solver
    ));
    if let Some(reason) = def.maturity.reason() {
        s.log
            .info(format!("{} is experimental: {reason}.", def.name));
    }
    s.solve.pane.job = Some(entry.id);
    s.solve.jobs.push(entry);
    true
}

fn report(s: &mut AppState, issues: &[Issue]) {
    for i in issues {
        let level = if i.severity == Severity::Error {
            Level::Error
        } else {
            Level::Warning
        };
        s.log.push(level, format!("Check: {i}"));
    }
}

fn entry(s: &mut AppState, id: u64) -> Option<&mut JobEntry> {
    s.solve.jobs.iter_mut().find(|j| j.id == id)
}

/// "Run anyway".
pub fn accept_warnings(s: &mut AppState, job: u64) {
    if let Some(j) = entry(s, job).filter(|j| j.state == State::AskWarnings) {
        j.state = State::Queued;
    }
}

/// The user allows the program a job waits for.
pub fn allow_program(s: &mut AppState, job: u64) {
    let Some(j) = entry(s, job).filter(|j| j.state == State::AskProgram) else {
        return;
    };
    let Some(program) = j.program.clone() else {
        return;
    };
    j.state = State::Queued;
    setup::trust(&mut s.settings.analysis.trusted, &program);
    s.save_settings();
    s.log
        .info(format!("{} is now allowed to run.", program.path.display()));
}

pub fn cancel(s: &mut AppState, job: u64) {
    let Some(j) = entry(s, job) else { return };
    match j.state {
        State::Running => j.cancel.store(true, Ordering::SeqCst),
        State::Queued | State::AskProgram | State::AskWarnings => {
            j.state = State::Cancelled;
            j.spec = None;
            let title = j.title.clone();
            s.log
                .info(format!("Analysis {title} cancelled before it started."));
        }
        _ => {}
    }
}

/// Whether `command` must wait for the user because jobs would be left behind.
/// Remembers it so that the question is asked.
pub fn hold_for_jobs(s: &mut AppState, command: &crate::commands::Command) -> bool {
    let ask = s.settings.analysis.ask_before_closing_with_jobs
        && !s.solve.unattended
        && s.solve.active() > 0;
    if ask {
        s.solve.closing = Some(command.clone());
    }
    ask
}

/// The answer to that question: cancel the jobs and carry on, or keep waiting.
pub fn answer_closing(s: &mut AppState, cancel_jobs: bool) {
    let Some(command) = s.solve.closing.take() else {
        return;
    };
    if !cancel_jobs {
        return;
    }
    let ids: Vec<u64> = s
        .solve
        .jobs
        .iter()
        .filter(|j| !j.state.finished())
        .map(|j| j.id)
        .collect();
    for id in ids {
        cancel(s, id);
    }
    // Running jobs end on their own threads; wait so that nothing is left.
    shutdown(s);
    collect(s, false);
    crate::commands::dispatch(s, command);
}

/// How long closing waits for the job threads. Tests run many at once on a busy
/// machine and must not depend on its load, so they wait far longer.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 600 } else { 5 });
/// How long a program may take to say its version, as above. It is asked on the
/// window's thread.
const VERSION_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 600 } else { 3 });

/// Stops every job and waits for the solvers to be gone. Closing the job
/// objects ends them in any case; this lets the records be written too.
pub fn shutdown(s: &mut AppState) {
    for j in &mut s.solve.jobs {
        j.cancel.store(true, Ordering::SeqCst);
        if !j.state.finished() && j.state != State::Running {
            j.state = State::Cancelled;
        }
    }
    let until = Instant::now() + SHUTDOWN_LIMIT;
    for j in &mut s.solve.jobs {
        let Some(t) = j.thread.take() else { continue };
        while !t.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        if t.is_finished() {
            // A panic in it has been reported by the crash handler already.
            let _ = t.join();
        }
    }
}

/// Whether the job next in line may start: it is allowed, or asks first.
fn permitted(s: &mut AppState, index: usize) -> bool {
    let Some(program) = s.solve.jobs[index]
        .spec
        .as_ref()
        .map(|sp| sp.program.clone())
    else {
        return false;
    };
    // The file may have been swapped since it was looked at.
    let unchanged = setup::stamp(&program.path)
        .is_ok_and(|(size, modified)| (size, modified) == (program.size, program.modified));
    if !unchanged {
        let j = &mut s.solve.jobs[index];
        j.state = State::Failed;
        j.spec = None;
        j.errors.push(format!(
            "{} changed while the job was waiting; start the analysis again.",
            program.path.display()
        ));
        let text = j.errors.join(" ");
        say(s, Level::Error, text);
        return false;
    }
    if setup::is_trusted(&s.settings.analysis.trusted, &program)
        || ((s.solve.unattended || s.solve.jobs[index].scripted) && program.how.named_by_caller())
        || approve::is_approved(&s.settings.analysis.approved, &program.path)
    {
        return true;
    }
    let j = &mut s.solve.jobs[index];
    j.program = Some(program.clone());
    if s.solve.unattended {
        j.state = State::Failed;
        j.spec = None;
        let text = approve::refusal(&program.path);
        j.errors.push(text.clone());
        say(s, Level::Error, text);
    } else {
        j.state = State::AskProgram;
    }
    false
}

/// Starts queued jobs up to the parallel limit. `inline` runs them on this
/// thread, for unattended runs.
fn start_queued(s: &mut AppState, inline: bool) {
    loop {
        let busy = s
            .solve
            .jobs
            .iter()
            .filter(|j| matches!(j.state, State::Running | State::AskProgram))
            .count();
        if busy >= s.settings.analysis.parallel_jobs.max(1) as usize {
            return;
        }
        let Some(index) = s.solve.jobs.iter().position(|j| j.state == State::Queued) else {
            return;
        };
        if !permitted(s, index) {
            continue;
        }
        let j = &mut s.solve.jobs[index];
        let Some(spec) = j.spec.take() else {
            j.state = State::Failed;
            continue;
        };
        let (send, rx) = std::sync::mpsc::channel();
        let cancel = j.cancel.clone();
        let work = move || {
            // The receiver is gone only when the program is closing.
            run::run(*spec, &cancel, &mut |m| {
                let _ = send.send(m);
            });
        };
        j.state = State::Running;
        j.started = Some(Instant::now());
        j.rx = Some(rx);
        let what = format!("Analysis {} started ({}).", j.title, j.solver);
        if inline {
            s.log.info(what);
            work();
            return;
        }
        match std::thread::Builder::new()
            .name("solver-job".into())
            .spawn(work)
        {
            Ok(t) => {
                j.thread = Some(t);
                s.log.info(what);
            }
            Err(e) => {
                j.state = State::Failed;
                j.rx = None;
                j.errors.push(format!("cannot start a thread: {e}"));
                say(
                    s,
                    Level::Error,
                    format!("Analysis was not started: cannot start a thread: {e}"),
                );
            }
        }
    }
}

/// Takes what the running jobs have sent.
fn collect(s: &mut AppState, scripted: bool) {
    let keep = s.settings.analysis.log_lines as usize;
    let mut finished = Vec::new();
    for j in s
        .solve
        .jobs
        .iter_mut()
        .filter(|j| j.state == State::Running && j.scripted == scripted)
    {
        let Some(rx) = &j.rx else { continue };
        // Bounded, so a solver that prints without end cannot hold the window.
        for _ in 0..20_000 {
            match rx.try_recv() {
                Ok(run::Msg::Folder(f)) => j.folder = Some(f),
                Ok(run::Msg::Started { pid, command }) => {
                    j.pid = Some(pid);
                    j.log.push_back((Stream::Out, format!("> {command}")));
                }
                Ok(run::Msg::Line(stream, line)) => {
                    match sf_solve::progress(&line) {
                        Some(sf_solve::Progress::Increment(n)) => j.increment = Some(n),
                        Some(sf_solve::Progress::Time(t)) => j.reached = Some(t),
                        None => {}
                    }
                    j.log.push_back((stream, line));
                    while j.log.len() > keep {
                        j.log.pop_front();
                        j.dropped += 1;
                    }
                }
                Ok(run::Msg::Done(done)) => {
                    finished.push((j.id, Some(done)));
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished.push((j.id, None));
                    break;
                }
            }
        }
    }
    for (id, done) in finished {
        finish(s, id, done);
    }
}

fn finish(s: &mut AppState, id: u64, done: Option<Box<run::Done>>) {
    let generation = s.solve.generation;
    let Some(j) = s.solve.jobs.iter_mut().find(|j| j.id == id) else {
        return;
    };
    j.elapsed = j.started.map_or(Duration::ZERO, |t| t.elapsed());
    j.rx = None;
    if let Some(t) = j.thread.take() {
        // It has sent its last message; a panic was reported by the crash handler.
        let _ = t.join();
    }
    let (title, solver) = (j.title.clone(), j.solver.clone());
    let Some(done) = done else {
        j.state = State::Failed;
        j.errors.push("the job stopped unexpectedly".into());
        say(
            s,
            Level::Error,
            format!("Analysis {title} failed: the job stopped unexpectedly."),
        );
        return;
    };
    if let (Some(version), Some(program)) = (&done.version, &done.program) {
        s.solve.versions.insert(
            (program.path.clone(), program.size, program.modified),
            version.clone(),
        );
    }
    let outcome = &done.outcome;
    j.elapsed = outcome.duration;
    j.state = match outcome.end {
        sf_solve::JobEnd::Cancelled => State::Cancelled,
        _ if outcome.status.ok => State::Done,
        _ => State::Failed,
    };
    j.errors = outcome.status.errors.clone();
    j.warnings = outcome
        .deck_warnings
        .iter()
        .chain(&outcome.status.warnings)
        .chain(&outcome.reader_warnings)
        .cloned()
        .collect();
    let folder = j.folder.clone();
    let (state, errors, warnings) = (j.state, j.errors.clone(), j.warnings.clone());
    let (same, revision) = (j.generation == generation, j.revision);
    for note in &done.notes {
        s.log.info(note.clone());
    }
    for w in warnings.iter().take(20) {
        s.log.warn(format!("{solver}: {w}"));
    }
    if warnings.len() > 20 {
        s.log.warn(format!(
            "{solver}: {} more warnings; see the job log.",
            warnings.len() - 20
        ));
    }
    let place = folder
        .as_ref()
        .map_or_else(String::new, |f| format!(" Job folder: {}", f.display()));
    match state {
        State::Cancelled => say(
            s,
            Level::Warning,
            format!("Analysis {title} was cancelled.{place}"),
        ),
        State::Done => {
            let version = done
                .version
                .clone()
                .unwrap_or_else(|| "(version not reported)".into());
            say(
                s,
                Level::Info,
                format!(
                    "Analysis {title} finished: {solver} {version}, {:.1} s.{place}",
                    outcome.duration.as_secs_f64()
                ),
            );
            if !done.outcome.deck_path.as_os_str().is_empty() {
                s.log
                    .info(format!("Deck: {}", done.outcome.deck_path.display()));
            }
            attach(s, &solver, &title, &done, same, revision);
        }
        _ => {
            say(
                s,
                Level::Error,
                format!("Analysis {title} failed ({solver}).{place}"),
            );
            for e in errors.iter().take(12) {
                s.log.error(format!("  {e}"));
            }
        }
    }
}

fn attach(
    s: &mut AppState,
    solver: &str,
    title: &str,
    done: &run::Done,
    same_document: bool,
    revision: u64,
) {
    if !same_document {
        s.log.warn(format!("The results of {title} were not attached: another model is open now. They are in the job folder."));
        return;
    }
    if done.outcome.results.sets.is_empty() {
        s.log.warn(format!("Analysis {title} gave no output sets."));
        return;
    }
    if s.doc.revision() != revision && !s.script.running() {
        s.log.warn(
            "The model was changed while the job ran; the results belong to the model as it was.",
        );
    }
    let mut results = Results {
        sets: done.outcome.results.sets.clone(),
    };
    for set in &mut results.sets {
        set.title = run::traced_title(set, solver, done);
    }
    for (i, set) in results.sets.iter().enumerate().take(12) {
        s.log.info(format!(
            "  Set {}: {}",
            i + 1,
            headline(set, s.settings.post.value_format)
        ));
    }
    let count = results.sets.len();
    s.doc.add_results(results);
    s.views
        .iter_mut()
        .for_each(|v| v.viewport.display.output_set = None);
    s.log
        .info(format!("{count} output set(s) added from {title}."));
    if s.settings.post.show_results_after_analyze {
        crate::panes::postprocessing::show_results(s);
    }
}

/// The one number to look at first in an output set.
fn headline(set: &sf_model::ResultSet, format: crate::post::format::NumberFormat) -> String {
    match set.kind {
        ResultKind::Mode { frequency_hz, .. } => {
            format!("frequency {} Hz", format.value(frequency_hz))
        }
        ResultKind::Buckling { factor, .. } => format!("buckling factor {}", format.value(factor)),
        ResultKind::Frequency { frequency_hz } => {
            format!("response at {} Hz", format.value(frequency_hz))
        }
        ResultKind::Static | ResultKind::Step { .. } => {
            let largest = set.vector(sf_model::names::T_TOTAL).and_then(|v| {
                v.ids
                    .iter()
                    .zip(&v.values)
                    .filter(|(_, x)| x.is_finite())
                    .max_by(|a, b| a.1.total_cmp(b.1))
            });
            match largest {
                Some((node, x)) => {
                    format!("largest translation {} at node {node}", format.value(*x))
                }
                None => "no nodal translations".into(),
            }
        }
    }
}

/// Keeps the queue moving. Call once per frame.
pub fn poll(s: &mut AppState) {
    if s.solve.active() == 0 {
        return;
    }
    collect(s, false);
    start_queued(s, false);
}

/// The version of an allowed program: as learned from a run, else asked of
/// CalculiX, which answers `-v` at once. `None` when it cannot be had cheaply.
pub fn version_of(s: &mut AppState, key: &str, program: &setup::Found) -> Option<String> {
    let at = (program.path.clone(), program.size, program.modified);
    if let Some(v) = s.solve.versions.get(&at) {
        return (!v.is_empty()).then(|| v.clone());
    }
    if key != "calculix" || !setup::is_trusted(&s.settings.analysis.trusted, program) {
        return None;
    }
    let asked = ask_version(&program.path);
    // Asked once, whatever the answer.
    s.solve
        .versions
        .insert(at, asked.clone().unwrap_or_default());
    asked
}

fn ask_version(program: &std::path::Path) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command
        .arg("-v")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let until = Instant::now() + VERSION_LIMIT;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut text).ok()?;
    text.lines().find_map(sf_solve::version_in)
}

/// Which analyses `--analyze` asks for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Which {
    All,
    One(Id),
}

/// Runs analyses one after another on this thread, for scripted use. Returns
/// whether every one of them succeeded.
pub fn run_blocking(s: &mut AppState, which: &[Which]) -> bool {
    s.solve.unattended = true;
    let mut ids = Vec::new();
    for w in which {
        match w {
            Which::All => ids.extend(s.doc.model.analyses.keys().copied()),
            Which::One(id) => ids.push(*id),
        }
    }
    let mut ok = !ids.is_empty();
    if ids.is_empty() {
        s.log.error("--analyze: the model has no analysis.");
    }
    // Each is checked against the model as loaded, not as the one before left it.
    for id in ids {
        let first = s.solve.jobs.len();
        ok &= analyze(s, id);
        while s.solve.jobs.iter().skip(first).any(|j| !j.state.finished()) {
            start_queued(s, true);
            collect(s, false);
        }
        ok &= s
            .solve
            .jobs
            .iter()
            .skip(first)
            .all(|j| j.state == State::Done);
    }
    s.solve.unattended = false;
    ok
}
