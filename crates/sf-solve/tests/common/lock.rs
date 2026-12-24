//! Tests that run a solver take turns, and are given a generous time limit, so
//! that a busy machine cannot fail them.
//!
//! The lock is a file in the temporary folder, so it holds across threads, test
//! programs and separate `cargo test` runs on one PC. It is released when the
//! guard is dropped, and by Windows if a test program dies.
//!
//! Shared by every crate whose tests run a solver:
//! `#[path = ".../sf-solve/tests/common/lock.rs"] mod lock;`

#![allow(dead_code)]

use std::cell::Cell;
use std::fs::{File, OpenOptions};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Seconds a solver may run in a test before it counts as hung.
pub const TIMEOUT_VAR: &str = "FEMOS_TEST_SOLVER_TIMEOUT";
pub const DEFAULT_TIMEOUT: f64 = 3600.0;

/// The ceiling: `FEMOS_TEST_SOLVER_TIMEOUT` when it is a number above zero.
pub fn timeout_seconds() -> f64 {
    std::env::var(TIMEOUT_VAR)
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(DEFAULT_TIMEOUT)
}

/// Why a time limit was hit, for a failure message.
pub fn limit_note() -> String {
    format!(
        "solver tests allow {} s a run ({TIMEOUT_VAR}); solver runs take turns, so a \
         run that hits this is hung or the machine is far slower than usual",
        timeout_seconds()
    )
}

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
}

/// The turn to run a solver; dropping it hands the turn on.
pub struct Guard(Option<File>);

impl Drop for Guard {
    fn drop(&mut self) {
        if self.0.is_some() {
            HELD.with(|h| h.set(false));
        }
    }
}

fn file() -> Option<File> {
    OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(std::env::temp_dir().join("femos-solver-tests.lock"))
        .ok()
}

/// Waits for the turn. A thread that already holds it goes straight on.
pub fn acquire() -> Guard {
    acquire_unless(&AtomicBool::new(false))
}

/// Waits for the turn, or gives up (without it) once `cancel` is set.
pub fn acquire_unless(cancel: &AtomicBool) -> Guard {
    if HELD.with(Cell::get) {
        return Guard(None);
    }
    let Some(file) = file() else {
        eprintln!("the solver test lock could not be opened; running without it");
        return Guard(None);
    };
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if cancel.load(Ordering::SeqCst) {
                    return Guard(None);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::Error(e)) => {
                eprintln!("the solver test lock failed ({e}); running without it");
                return Guard(None);
            }
        }
    }
    HELD.with(|h| h.set(true));
    Guard(Some(file))
}
