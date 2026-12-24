//! Solver jobs started by a script: checked like any other, never asked about
//! (a refusal says how to allow the program), collected only by the script and
//! ended with it.

use super::*;
use serde_json::{json, Value};

/// Checks and queues an analysis for a script. Returns the job number.
pub fn start(s: &mut AppState, id: Id) -> Result<u64, String> {
    let errors_before = s.log.entries.len();
    if !queue(s, id, true) {
        let why: Vec<String> = s
            .log
            .entries
            .iter()
            .skip(errors_before)
            .filter(|e| e.level == Level::Error)
            .map(|e| e.text.trim().to_string())
            .collect();
        return Err(format!("solver: {}", why.join(" ")));
    }
    let Some(job) = s.solve.jobs.last_mut() else {
        return Err("solver: the job was not queued".into());
    };
    let number = job.id;
    let Some(program) = job.spec.as_ref().map(|sp| sp.program.clone()) else {
        return Err("solver: the job has nothing to run".into());
    };
    // Nobody is asked while a script runs: the program is allowed or it is not.
    let allowed = setup::is_trusted(&s.settings.analysis.trusted, &program)
        || program.how.named_by_caller()
        || approve::is_approved(&s.settings.analysis.approved, &program.path);
    if !allowed {
        job.state = State::Cancelled;
        job.spec = None;
        return Err(format!("refused: {}", approve::refusal(&program.path)));
    }
    start_queued(s, false);
    Ok(number)
}

fn describe(j: &JobEntry) -> Value {
    let state = match j.state {
        State::AskWarnings | State::Queued | State::AskProgram => "queued",
        State::Running => "running",
        State::Done => "done",
        State::Failed => "failed",
        State::Cancelled => "cancelled",
    };
    json!({
        "job": j.id,
        "title": j.title,
        "solver": j.solver,
        "state": state,
        "finished": j.state.finished(),
        "seconds": j.time().as_secs_f64(),
        "increment": j.increment,
        "time_reached": j.reached,
        "message": j.errors.join(" "),
        "errors": j.errors,
        "warnings": j.warnings,
        "preflight": j.preflight,
        "folder": j.folder.as_ref().map(|f| f.display().to_string()),
    })
}

/// Moves the queue on and says how a job stands. Results of a finished job are
/// added to the script's document here.
pub fn status(s: &mut AppState, job: u64) -> Result<Value, String> {
    start_queued(s, false);
    collect(s, true);
    s.solve
        .jobs
        .iter()
        .find(|j| j.id == job)
        .map(describe)
        .ok_or_else(|| format!("there is no job {job}"))
}

pub fn all(s: &mut AppState) -> Value {
    collect(s, true);
    Value::Array(s.solve.jobs.iter().map(describe).collect())
}

pub fn log(s: &AppState, job: u64) -> Result<Value, String> {
    s.solve
        .jobs
        .iter()
        .find(|j| j.id == job)
        .map(|j| Value::Array(j.log.iter().map(|l| json!(l.1)).collect()))
        .ok_or_else(|| format!("there is no job {job}"))
}

/// Stops what a script started and did not wait for, and waits until the
/// solvers are gone. Returns how many jobs were cut short.
pub fn end(s: &mut AppState) -> usize {
    let open: Vec<u64> = s
        .solve
        .jobs
        .iter()
        .filter(|j| j.scripted && !j.state.finished())
        .map(|j| j.id)
        .collect();
    for &id in &open {
        cancel(s, id);
        // The document is the window's again: nothing may be added to it.
        if let Some(j) = entry(s, id) {
            j.generation = u64::MAX;
        }
    }
    let until = Instant::now() + Duration::from_secs(if cfg!(test) { 600 } else { 10 });
    while Instant::now() < until
        && s.solve
            .jobs
            .iter()
            .any(|j| j.scripted && !j.state.finished())
    {
        collect(s, true);
        std::thread::sleep(Duration::from_millis(10));
    }
    open.len()
}
