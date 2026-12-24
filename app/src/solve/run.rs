//! One job from deck to results, with its record `job.json`. Runs on whatever
//! thread calls it and reports through a callback.

use crate::log;
use serde_json::{json, Value};
use sf_model::{Analysis, Model, ResultKind, ResultSet};
use sf_solve::{Job, JobEnd, JobEvent, JobOutcome, JobSettings, Registry, SolverConfig, Stream};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::setup::{self, Found};

/// Tests take turns at the solvers, across every test program on the PC.
#[cfg(test)]
#[path = "../../../crates/sf-solve/tests/common/lock.rs"]
pub(crate) mod test_lock;

pub const RECORD: &str = "job.json";
/// Marks a folder as one this program made, so only those are ever removed.
const MARK: &str = "femos_job";
/// The mark of folders made before the product was renamed.
const OLD_MARK: &str = "stressfield_job";

/// Everything a job needs; it shares nothing with the window.
pub struct Spec {
    pub registry: Registry,
    pub model: Arc<Model>,
    pub analysis: Analysis,
    pub config: SolverConfig,
    pub settings: JobSettings,
    pub program: Found,
    /// Job folders kept in the jobs folder; 0 keeps all.
    pub keep_jobs: u32,
}

pub enum Msg {
    Folder(PathBuf),
    Started { pid: u32, command: String },
    Line(Stream, String),
    Done(Box<Done>),
}

pub struct Done {
    pub outcome: JobOutcome,
    /// The program that was run.
    pub program: Option<Found>,
    /// As the solver printed it.
    pub version: Option<String>,
    /// Local date and time of the start.
    pub started: log::Stamp,
    /// Trouble with the record or the clean-up; not with the solver.
    pub notes: Vec<String>,
}

fn status_word(outcome: &JobOutcome) -> &'static str {
    match outcome.end {
        JobEnd::Cancelled => "cancelled",
        JobEnd::TimedOut => "timed out",
        JobEnd::NotStarted => "not started",
        JobEnd::Completed if outcome.status.ok => "succeeded",
        JobEnd::Completed => "failed",
    }
}

fn write_record(folder: &Path, record: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).map_err(|e| e.to_string())?;
    crate::safeio::write_atomic(&folder.join(RECORD), text.as_bytes())
}

/// What is known before the solver starts.
fn record(spec: &Spec, deck: &Path, started: log::Stamp) -> Value {
    let a = &spec.analysis;
    let inherited: BTreeMap<String, String> = std::env::vars_os()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .filter(|(k, _)| k.starts_with("OMP_") || k.starts_with("CCX_"))
        .collect();
    json!({
        MARK: 1,
        "femos_version": env!("CARGO_PKG_VERSION"),
        "analysis": { "id": a.id, "title": a.title, "kind": format!("{:?}", a.kind) },
        "solver": {
            "key": spec.config.key,
            "executable": spec.program.path.display().to_string(),
            "found_by": spec.program.how.text(),
            "size": spec.program.size,
            "modified_unix": spec.program.modified,
            "version": Value::Null,
        },
        "deck": deck.display().to_string(),
        "command": Value::Null,
        "extra_arguments": spec.config.extra_args,
        "options": {
            "solution": spec.settings.solution,
            "params": a.params,
            "outputs": a.outputs,
            "extra_lines": a.extra_lines,
        },
        "environment": setup::environment(&spec.registry, &spec.config, &spec.settings),
        "inherited_environment": inherited,
        "timeout_seconds": spec.config.timeout_seconds,
        "checks": spec.settings.checks,
        "started": started.long(),
        "started_order": started.compact(),
        "ended": Value::Null,
        "seconds": Value::Null,
        "exit_code": Value::Null,
        "status": "running",
        "errors": [],
        "warnings": [],
    })
}

/// Runs the job. `settings.folder` and `settings.name` say where.
pub fn run(spec: Spec, cancel: &AtomicBool, send: &mut dyn FnMut(Msg)) {
    let started = log::now();
    let mut notes = Vec::new();
    let mut config = spec.config.clone();
    // Run exactly the program that was checked and allowed.
    config.executable = Some(spec.program.path.clone());
    let made = Job::new(
        &spec.registry,
        spec.model.clone(),
        spec.analysis.clone(),
        config,
        spec.settings.clone(),
    );
    let mut job = match made {
        Ok(j) => j,
        Err(e) => return fail(e.to_string(), started, send),
    };
    if let Err(e) = job.prepare() {
        return fail(e.to_string(), started, send);
    }
    let folder = job.folder().map(Path::to_path_buf).unwrap_or_default();
    let deck = job.deck_path().map(Path::to_path_buf).unwrap_or_default();
    send(Msg::Folder(folder.clone()));
    let mut kept = record(&spec, &deck, started);
    if let Err(e) = write_record(&folder, &kept) {
        notes.push(format!("job.json was not written: {e}"));
    }
    let mut version = None;
    let mut command = None;
    #[cfg(test)]
    let _turn = test_lock::acquire_unless(cancel);
    let mut outcome = job.run(
        &mut |event| match event {
            JobEvent::Started { pid, command: line } => {
                command = Some(line.clone());
                send(Msg::Started { pid, command: line });
            }
            JobEvent::Output { stream, line } => {
                if version.is_none() {
                    version = sf_solve::version_in(&line);
                }
                send(Msg::Line(stream, line));
            }
        },
        cancel,
    );
    let ended = log::now();
    for set in &mut outcome.results.sets {
        if let Some(p) = &mut set.provenance {
            p.started = started.long();
            p.ended = ended.long();
        }
    }
    kept["solver"]["version"] = json!(version);
    kept["command"] = json!(command);
    kept["ended"] = json!(ended.long());
    kept["seconds"] = json!(outcome.duration.as_secs_f64());
    kept["exit_code"] = json!(outcome.exit_code);
    kept["status"] = json!(status_word(&outcome));
    kept["errors"] = json!(outcome.status.errors);
    let warnings: Vec<&String> = outcome
        .deck_warnings
        .iter()
        .chain(&outcome.status.warnings)
        .chain(&outcome.reader_warnings)
        .collect();
    kept["warnings"] = json!(warnings);
    if let Err(e) = write_record(&folder, &kept) {
        notes.push(format!("job.json was not written: {e}"));
    }
    if let Some(root) = folder.parent() {
        notes.extend(retain(root, spec.keep_jobs, &folder));
    }
    send(Msg::Done(Box::new(Done {
        outcome,
        program: Some(spec.program.clone()),
        version,
        started,
        notes,
    })));
}

/// A job that could not be set up at all.
fn fail(why: String, started: log::Stamp, send: &mut dyn FnMut(Msg)) {
    let mut outcome = JobOutcome {
        end: JobEnd::NotStarted,
        status: Default::default(),
        results: Default::default(),
        reader_warnings: Vec::new(),
        deck_warnings: Vec::new(),
        deck_path: PathBuf::new(),
        log_path: PathBuf::new(),
        files: Vec::new(),
        duration: Default::default(),
        exit_code: None,
    };
    outcome.status.errors.push(why);
    send(Msg::Done(Box::new(Done {
        outcome,
        program: None,
        version: None,
        started,
        notes: Vec::new(),
    })));
}

/// Removes the oldest finished job folders beyond `keep` (0 keeps all). Only
/// folders holding a record of this program are touched, never `current`.
pub fn retain(root: &Path, keep: u32, current: &Path) -> Vec<String> {
    if keep == 0 {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut jobs: Vec<(bool, String, PathBuf)> = Vec::new();
    for dir in entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
    {
        let Ok(text) = std::fs::read_to_string(dir.join(RECORD)) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if (v.get(MARK).is_none() && v.get(OLD_MARK).is_none()) || v["status"] == "running" {
            continue;
        }
        let order = v["started_order"].as_str().unwrap_or_default().to_string();
        jobs.push((dir == current, order, dir));
    }
    // Newest first, the job just run ahead of all.
    jobs.sort_by(|a, b| b.cmp(a));
    let mut notes = Vec::new();
    for (_, _, dir) in jobs.into_iter().skip(keep as usize) {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => notes.push(format!(
                "Old job folder removed (retention setting): {}",
                dir.display()
            )),
            Err(e) => notes.push(format!(
                "Old job folder {} was not removed: {e}",
                dir.display()
            )),
        }
    }
    notes
}

/// The title of an output set with the solver, version, date and run time in
/// it. It goes before a trailing frequency or factor, which the window
/// rewrites in its own number format.
pub fn traced_title(set: &ResultSet, solver: &str, done: &Done) -> String {
    let when = done.started.long();
    let when = when.get(..16).unwrap_or(&when);
    let version = done.version.as_deref().unwrap_or("(version not reported)");
    let quadratic = if set
        .provenance
        .as_ref()
        .is_some_and(|p| p.solved_as_quadratic)
    {
        ", solved as quadratic"
    } else {
        ""
    };
    let trace = format!(
        "[{solver} {version}, {when}, {:.1} s{quadratic}]",
        done.outcome.duration.as_secs_f64()
    );
    let title = set.title.trim();
    let cut = match set.kind {
        ResultKind::Mode { .. } => title.ends_with(" Hz").then(|| title.rfind(", ")).flatten(),
        ResultKind::Buckling { .. } => title.rfind(", factor ").or_else(|| title.rfind(" = ")),
        ResultKind::Frequency { .. } => title.ends_with(" Hz").then(|| title.rfind(", ")).flatten(),
        ResultKind::Static | ResultKind::Step { .. } => None,
    };
    match cut {
        Some(at) => format!("{} {trace}{}", &title[..at], &title[at..]),
        None => format!("{title} {trace}"),
    }
}
