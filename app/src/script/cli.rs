//! `stressfield --run <script>`: no window. Output is lines on standard output,
//! or with `--json` one document.

use crate::state::AppState;
use serde_json::{json, Value};
use sf_script::{ErrorKind, Level, ScriptError};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

/// The script ran to its end.
pub const EXIT_OK: u8 = 0;
/// A syntax error, an error raised while running, a version the program does
/// not provide, or a script or model file that cannot be read.
pub const EXIT_SCRIPT: u8 = 1;
/// The command line was not understood (also used before any script runs).
#[allow(dead_code)]
pub const EXIT_USAGE: u8 = 2;
/// The sandbox or the executable rules refused something.
pub const EXIT_REFUSED: u8 = 3;
/// A solver run failed, was refused by the pre-flight check or timed out.
pub const EXIT_SOLVER: u8 = 4;
/// A resource limit was passed.
pub const EXIT_LIMIT: u8 = 5;

/// A release build is a windowed program; started from a console it has to ask
/// for that console before anything can be printed.
#[cfg(windows)]
pub fn attach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // Fails harmlessly when there is a console already or none to take.
    unsafe {
        AttachConsole(PARENT);
    }
}

#[cfg(not(windows))]
pub fn attach_console() {}

/// How the run is reported.
#[derive(Clone, Copy, Default)]
pub struct How {
    pub json: bool,
    /// The model or results named on the command line could not be read.
    pub unread: bool,
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Output => "output",
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
    }
}

fn code_of(kind: ErrorKind) -> u8 {
    match kind {
        ErrorKind::Sandbox => EXIT_REFUSED,
        ErrorKind::Solver => EXIT_SOLVER,
        ErrorKind::Limit => EXIT_LIMIT,
        _ => EXIT_SCRIPT,
    }
}

fn kind_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Syntax => "syntax",
        ErrorKind::Script => "script",
        ErrorKind::Stopped => "stopped",
        ErrorKind::Limit => "limit",
        ErrorKind::Version => "version",
        ErrorKind::Internal => "internal",
        ErrorKind::Sandbox => "refused",
        ErrorKind::Solver => "solver",
    }
}

/// The one document of `--json`.
fn document(code: u8, messages: Vec<Value>, result: Value, error: Option<&ScriptError>) -> Value {
    json!({
        "ok": code == EXIT_OK,
        "exit_code": code,
        "api": sf_script::api_version_text(),
        "messages": messages,
        "result": result,
        "error": error.map(|e| json!({
            "kind": kind_name(e.kind),
            "message": e.message,
            "line": e.line,
            "column": e.column,
        })),
    })
}

/// Runs the script file. Returns the exit code; everything is printed.
pub fn run(s: &mut AppState, script: &Path, args: &[(String, String)], how: How) -> u8 {
    let mut messages: Vec<Value> = Vec::new();
    let mut print = |level: Level, text: &str| {
        if how.json {
            messages.push(json!({"level": level_name(level), "text": text}));
            return;
        }
        let mut out = std::io::stdout().lock();
        // No console is not a failure.
        let _ = match level {
            Level::Output => writeln!(out, "{text}"),
            _ => writeln!(out, "{}: {text}", level_name(level)),
        };
    };
    let fail = |message: String| ScriptError::new(ErrorKind::Script, message);
    let outcome = if how.unread {
        for e in &s.log.entries {
            if e.level == crate::log::Level::Error {
                print(Level::Error, &e.text);
            }
        }
        Err(fail(
            "a file named on the command line could not be read".into(),
        ))
    } else {
        super::read_script(script).map_err(fail).and_then(|source| {
            let args: BTreeMap<String, String> = args.iter().cloned().collect();
            super::run_blocking(s, source, Some(script.to_path_buf()), args, &mut print)
        })
    };
    let code = outcome
        .as_ref()
        .map_or_else(|e| code_of(e.kind), |()| EXIT_OK);
    if let Err(e) = &outcome {
        let _ = writeln!(std::io::stderr(), "stressfield: {}: {e}", script.display());
    }
    if how.json {
        let result = std::mem::take(&mut s.script.returned);
        let out = document(code, messages, result, outcome.as_ref().err());
        let _ = writeln!(std::io::stdout(), "{out}");
    }
    code
}
