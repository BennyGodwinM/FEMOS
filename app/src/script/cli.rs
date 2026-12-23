//! `stressfield --run <script>`: no window, output on standard output.

use crate::state::AppState;
use sf_script::Level;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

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

/// Runs the script file. Returns whether it succeeded; everything is printed.
pub fn run(s: &mut AppState, script: &Path, args: &[(String, String)]) -> bool {
    let source = match super::read_script(script) {
        Ok(t) => t,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "stressfield: {e}");
            return false;
        }
    };
    let args: BTreeMap<String, String> = args.iter().cloned().collect();
    let mut print = |level: Level, text: &str| {
        let mut out = std::io::stdout().lock();
        // No console is not a failure.
        let _ = match level {
            Level::Output => writeln!(out, "{text}"),
            Level::Info => writeln!(out, "info: {text}"),
            Level::Warning => writeln!(out, "warning: {text}"),
            Level::Error => writeln!(out, "error: {text}"),
        };
    };
    match super::run_blocking(s, source, Some(script.to_path_buf()), args, &mut print) {
        Ok(()) => true,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "stressfield: {}: {e}", script.display());
            false
        }
    }
}
