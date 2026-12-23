//! The FEMOS scripting API: a versioned object model over `sf_model`,
//! run by the Rhai interpreter in a sandbox. No egui: the application adds its
//! own functions through [`Host::app`].

mod api;
pub mod convert;
pub mod docs;
pub mod entities;
mod host;
pub mod record;
pub mod sandbox;

pub use api::{documented, FnDoc, OBJECTS};
pub use host::{atomic_write, Host, Level, MemoryHost};
pub use sandbox::Grants;

use rhai::{Engine, EvalAltResult, Position, Scope};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The version of the object model. The major number changes when a script
/// written for an older version could stop working; the minor number when
/// functions are added.
pub const API_VERSION: (u32, u32) = (1, 1);

pub fn api_version_text() -> String {
    format!("{}.{}", API_VERSION.0, API_VERSION.1)
}

/// What a script may use up before it is stopped. 0 means no limit.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub max_operations: u64,
    pub max_seconds: u64,
    /// Seconds one run may spend waiting for solvers, in all. Counted apart
    /// from `max_seconds`.
    pub max_solver_seconds: u64,
    /// Bytes in one string (also the largest file `file.read_text` accepts).
    pub max_string: usize,
    pub max_array: usize,
    pub max_map: usize,
    pub max_call_levels: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_operations: 500_000_000,
            max_seconds: 600,
            max_solver_seconds: 3600,
            max_string: 32 << 20,
            max_array: 5_000_000,
            max_map: 1_000_000,
            max_call_levels: 64,
        }
    }
}

impl Limits {
    /// Keeps values the interpreter cannot work with out.
    pub fn sanitise(&mut self) {
        let atleast = |v: &mut usize, lo: usize| *v = if *v == 0 { 0 } else { (*v).max(lo) };
        atleast(&mut self.max_string, 1024);
        atleast(&mut self.max_array, 100);
        atleast(&mut self.max_map, 100);
        self.max_call_levels = self.max_call_levels.clamp(4, 512);
    }
}

/// How one run is set up.
#[derive(Clone, Default)]
pub struct Options {
    /// Shown in errors: the file name, or "editor".
    pub name: String,
    /// `--arg k=v`, read with `arg("k")`.
    pub args: BTreeMap<String, String>,
    pub limits: Limits,
    pub grants: Grants,
    /// Set from another thread to end the run.
    pub stop: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorKind {
    Syntax,
    Script,
    Stopped,
    Limit,
    Version,
    Internal,
    /// The sandbox or the executable rules refused something.
    Sandbox,
    /// A solver or mesher run failed.
    Solver,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ScriptError {
    pub kind: ErrorKind,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl ScriptError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> ScriptError {
        ScriptError {
            kind,
            message: message.into(),
            line: None,
            column: None,
        }
    }
    fn at(mut self, p: Position) -> ScriptError {
        self.line = p.line();
        self.column = p.position();
        self
    }
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.line, self.column) {
            (Some(l), Some(c)) => write!(f, "line {l}, column {c}: {}", self.message),
            (Some(l), None) => write!(f, "line {l}: {}", self.message),
            _ => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ScriptError {}

/// Parses "1.0" or "1".
pub(crate) fn parse_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split('.');
    let major = parts.next()?.trim().parse().ok()?;
    let minor = match parts.next() {
        Some(m) => m.trim().parse().ok()?,
        None => 0,
    };
    parts.next().is_none().then_some((major, minor))
}

/// Whether this host can run a script that asks for `wanted`.
pub(crate) fn supports(wanted: (u32, u32)) -> Result<(), String> {
    let have = API_VERSION;
    if wanted.0 == have.0 && wanted.1 <= have.1 {
        return Ok(());
    }
    let what = if wanted > have {
        "Update FEMOS to run it."
    } else {
        "Update the script for the newer API."
    };
    Err(format!(
        "the script needs scripting API {}.{}, but this FEMOS provides API {}. {what}",
        wanted.0,
        wanted.1,
        api_version_text()
    ))
}

/// The `// femos-api: 1.0` line of the leading comment block, checked
/// before anything runs so that a too-new script has no effect at all.
fn check_header(source: &str) -> Result<(), ScriptError> {
    for (i, line) in source.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(comment) = line.strip_prefix("//") else {
            break;
        };
        if let Some(v) = comment
            .trim_start_matches(['/', '!', ' '])
            .strip_prefix("femos-api:")
            // Written before the product was renamed.
            .or_else(|| {
                comment
                    .trim_start_matches(['/', '!', ' '])
                    .strip_prefix("stressfield-api:")
            })
        {
            let mut error = match parse_version(v) {
                Some(wanted) => match supports(wanted) {
                    Ok(()) => return Ok(()),
                    Err(m) => ScriptError::new(ErrorKind::Version, m),
                },
                None => ScriptError::new(
                    ErrorKind::Version,
                    format!("'{}' is not an API version", v.trim()),
                ),
            };
            error.line = Some(i + 1);
            return Err(error);
        }
    }
    Ok(())
}

pub(crate) const STOPPED: &str = "stopped";
/// Ends the run: the solver waiting limit was passed.
pub(crate) const SOLVER_TIME: &str = "solver-time";
/// What a message about a sandbox or executable refusal begins with.
pub const REFUSED: &str = "refused:";
/// What a message about a failed solver or mesher run begins with.
pub const SOLVER: &str = "solver:";

/// Shared by every registered function.
pub(crate) struct Ctx<H: Host> {
    host: Rc<RefCell<H>>,
    grants: Rc<Grants>,
    limits: Limits,
    stop: Arc<AtomicBool>,
    /// Moved back by the time spent waiting for a solver.
    deadline: Rc<Cell<Option<Instant>>>,
    operations: Rc<Cell<u64>>,
    /// Time spent waiting for solvers so far.
    waited: Rc<Cell<Duration>>,
    /// The last refusal or solver failure, to classify the error it becomes.
    refused: Rc<RefCell<Option<(ErrorKind, String)>>>,
}

impl<H: Host> Clone for Ctx<H> {
    fn clone(&self) -> Self {
        Ctx {
            host: self.host.clone(),
            grants: self.grants.clone(),
            limits: self.limits.clone(),
            stop: self.stop.clone(),
            deadline: self.deadline.clone(),
            operations: self.operations.clone(),
            waited: self.waited.clone(),
            refused: self.refused.clone(),
        }
    }
}

impl<H: Host> Ctx<H> {
    pub(crate) fn host<R>(
        &self,
        f: impl FnOnce(&mut H) -> Result<R, String>,
    ) -> Result<R, Box<EvalAltResult>> {
        let mut host = self
            .host
            .try_borrow_mut()
            .map_err(|_| api::fail("the host is busy"))?;
        f(&mut host).map_err(|m| self.failure(m))
    }
    /// The script error for a failure message. Messages that begin with
    /// `refused:` or `solver:` keep that class to the end of the run.
    pub(crate) fn failure(&self, message: String) -> Box<EvalAltResult> {
        let kind = if message.starts_with(REFUSED) {
            Some(ErrorKind::Sandbox)
        } else if message.starts_with(SOLVER) {
            Some(ErrorKind::Solver)
        } else {
            None
        };
        if let Some(kind) = kind {
            *self.refused.borrow_mut() = Some((kind, message.clone()));
        }
        api::fail(message)
    }
    /// A path the script named, checked against the grants.
    pub(crate) fn path(
        &self,
        text: &str,
        write: bool,
    ) -> Result<std::path::PathBuf, Box<EvalAltResult>> {
        self.grants
            .resolve(text, write)
            .map_err(|e| self.failure(format!("{REFUSED} {e}")))
    }
    /// Why the run must end now, if it must.
    pub(crate) fn halt(&self) -> Option<&'static str> {
        if self.stop.load(Ordering::Relaxed) {
            return Some(STOPPED);
        }
        if self.deadline.get().is_some_and(|d| Instant::now() > d) {
            return Some("time");
        }
        None
    }
}

fn engine<H: Host>(ctx: &Ctx<H>) -> Engine {
    let mut engine = Engine::new();
    let limits = &ctx.limits;
    engine.disable_symbol("eval");
    engine.set_max_string_size(limits.max_string);
    engine.set_max_array_size(limits.max_array);
    engine.set_max_map_size(limits.max_map);
    engine.set_max_call_levels(limits.max_call_levels);
    engine.set_max_expr_depths(128, 64);
    let watch = ctx.clone();
    let most = limits.max_operations;
    engine.on_progress(move |count| {
        watch.operations.set(count);
        if most > 0 && count > most {
            return Some("operations".into());
        }
        // The clock is read every so often; the stop flag every time.
        if watch.stop.load(Ordering::Relaxed) {
            return Some(STOPPED.into());
        }
        if count % 256 == 0 {
            return watch.halt().map(Into::into);
        }
        None
    });
    let out = ctx.clone();
    engine.on_print(move |text| {
        if let Ok(mut h) = out.host.try_borrow_mut() {
            h.message(Level::Output, text);
        }
    });
    let out = ctx.clone();
    engine.on_debug(move |text, _, pos| {
        if let Ok(mut h) = out.host.try_borrow_mut() {
            let line = pos.line().map_or(String::new(), |l| format!("line {l}: "));
            h.message(Level::Output, &format!("{line}{text}"));
        }
    });
    api::register(&mut engine, ctx);
    engine
}

fn describe(e: EvalAltResult, limits: &Limits) -> ScriptError {
    match e {
        EvalAltResult::ErrorInFunctionCall(name, _, inner, pos) => {
            let mut inner = describe(*inner, limits);
            // The line inside the function is the useful one; keep the call too.
            match inner.line {
                Some(_) => {
                    inner.message = format!(
                        "{} (in {name}, called at line {})",
                        inner.message,
                        pos.line().unwrap_or(0)
                    )
                }
                None => inner = inner.at(pos),
            }
            inner
        }
        EvalAltResult::ErrorTerminated(why, pos) => {
            let why = why.into_string().unwrap_or_default();
            let (kind, message) = match why.as_str() {
                "operations" => (
                    ErrorKind::Limit,
                    format!(
                        "the script passed the limit of {} operations (Script settings)",
                        limits.max_operations
                    ),
                ),
                "time" => (
                    ErrorKind::Limit,
                    format!(
                        "the script passed the time limit of {} s (Script settings)",
                        limits.max_seconds
                    ),
                ),
                SOLVER_TIME => (
                    ErrorKind::Limit,
                    format!(
                        "the script waited for solvers longer than {} s (Script settings)",
                        limits.max_solver_seconds
                    ),
                ),
                _ => (ErrorKind::Stopped, "stopped".to_string()),
            };
            ScriptError::new(kind, message).at(pos)
        }
        EvalAltResult::ErrorParsing(p, pos) => {
            ScriptError::new(ErrorKind::Syntax, p.to_string()).at(pos)
        }
        mut other => {
            let pos = other.take_position();
            let message = match &other {
                EvalAltResult::ErrorRuntime(v, _) => v.to_string(),
                EvalAltResult::ErrorFunctionNotFound(sig, _) => {
                    format!("there is no function {sig} (see docs/scripting-api.md)")
                }
                c => c.to_string(),
            };
            ScriptError::new(ErrorKind::Script, message).at(pos)
        }
    }
}

/// Runs a script against `host`. The caller keeps the other handle on `host`
/// and decides what to do with what the script changed.
pub fn run<H: Host>(
    host: &Rc<RefCell<H>>,
    source: &str,
    options: &Options,
) -> Result<(), ScriptError> {
    run_value(host, source, options).map(drop)
}

/// As [`run`], giving what the script returned as plain data (`null` when it
/// returned nothing or something that is not data).
pub fn run_value<H: Host>(
    host: &Rc<RefCell<H>>,
    source: &str,
    options: &Options,
) -> Result<serde_json::Value, ScriptError> {
    check_header(source)?;
    let mut limits = options.limits.clone();
    limits.sanitise();
    let deadline = (limits.max_seconds > 0)
        .then(|| Instant::now().checked_add(Duration::from_secs(limits.max_seconds)))
        .flatten();
    let ctx = Ctx {
        host: host.clone(),
        grants: Rc::new(options.grants.clone()),
        limits,
        stop: options.stop.clone(),
        deadline: Rc::new(Cell::new(deadline)),
        operations: Rc::default(),
        waited: Rc::default(),
        refused: Rc::default(),
    };
    let engine = engine(&ctx);
    let mut scope = Scope::new();
    api::scope(&mut scope, &options.args);
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ast = engine.compile(source).map_err(|e| {
            ScriptError::new(ErrorKind::Syntax, e.err_type().to_string()).at(e.position())
        })?;
        let value = |d: &rhai::Dynamic| convert::to_json(d).unwrap_or_default();
        match engine.eval_ast_with_scope::<rhai::Dynamic>(&mut scope, &ast) {
            Ok(v) => Ok(value(&v)),
            Err(e) => match *e {
                // `exit()` is an ordinary end.
                EvalAltResult::Exit(v, _) => Ok(value(&v)),
                other => {
                    let mut error = describe(other, &ctx.limits);
                    if let Some((kind, message)) = ctx.refused.borrow().as_ref() {
                        if error.kind == ErrorKind::Script && error.message.contains(message) {
                            error.kind = *kind;
                        }
                    }
                    Err(error)
                }
            },
        }
    }));
    ran.unwrap_or_else(|_| {
        Err(ScriptError::new(
            ErrorKind::Internal,
            "the script engine failed internally",
        ))
    })
}
