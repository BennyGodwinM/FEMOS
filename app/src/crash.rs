//! What happens on a panic. A report is written for every one. On the window's
//! thread the caller then saves a recovery copy, a message box names the report
//! and the program ends. On any other thread only that task stops, and the
//! message is queued for the Messages pane.
//!
//! A report holds the program and system versions, the panic text, a backtrace,
//! the last log lines and the path of the open file, never model contents.

use crate::log;
use std::cell::Cell;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::ThreadId;

/// Set to leave out the message box, for unattended runs and tests.
pub const NO_DIALOG: &str = "FEMOS_NO_CRASH_DIALOG";
/// Its name before the product was renamed; still honoured.
const OLD_NO_DIALOG: &str = "STRESSFIELD_NO_CRASH_DIALOG";

fn dialog_off(set: impl Fn(&str) -> bool) -> bool {
    set(NO_DIALOG) || set(OLD_NO_DIALOG)
}

struct Config {
    dir: Option<PathBuf>,
    open_file: Option<PathBuf>,
    log_lines: usize,
}

static CONFIG: Mutex<Config> = Mutex::new(Config {
    dir: None,
    open_file: None,
    log_lines: 200,
});
static WORKERS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LAST: Mutex<String> = Mutex::new(String::new());
static MAIN: OnceLock<ThreadId> = OnceLock::new();

thread_local! {
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// How a background failure asks the window to draw, so it is seen at once.
pub fn set_waker(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(wake));
}

/// The hidden `--crash-test`: a deliberate panic, for the tests of this module.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Test {
    Ui,
    Worker,
}

impl Test {
    pub fn from_key(s: &str) -> Option<Test> {
        match s {
            "ui" => Some(Test::Ui),
            "worker" => Some(Test::Worker),
            _ => None,
        }
    }

    /// Leaves unsaved work behind, then panics as asked. Returns what is still to do.
    #[allow(clippy::panic)]
    pub fn run(self, s: &mut crate::state::AppState) -> Option<Test> {
        s.doc.edit("Crash test", None, |m| {
            let id = m
                .nodes
                .keys()
                .next_back()
                .map_or(1, |i| i.saturating_add(1));
            m.nodes.insert(
                id,
                sf_model::Node {
                    id,
                    ..Default::default()
                },
            );
        });
        match self {
            Test::Ui => panic!("crash test: ui"),
            Test::Worker => {
                let started = std::thread::Builder::new()
                    .name("crash-test".into())
                    .spawn(|| panic!("crash test: worker"));
                if let Err(e) = started {
                    s.log
                        .error(format!("The crash test thread did not start: {e}"));
                }
                None
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes over panics. Call once, on the thread that will run the window.
pub fn install(dir: Option<PathBuf>, log_lines: usize) {
    let _ = MAIN.set(std::thread::current().id());
    set_folder(dir, log_lines);
    std::panic::set_hook(Box::new(hook));
}

pub fn set_folder(dir: Option<PathBuf>, log_lines: usize) {
    let mut c = lock(&CONFIG);
    c.dir = dir;
    c.log_lines = log_lines;
}

/// The file named in a report.
pub fn set_open_file(path: Option<&Path>) {
    let mut c = lock(&CONFIG);
    if c.open_file.as_deref() != path {
        c.open_file = path.map(Path::to_path_buf);
    }
}

/// Messages of panics on background threads since the last call.
pub fn take_worker_failures() -> Vec<String> {
    std::mem::take(&mut lock(&WORKERS))
}

/// Runs work of the window's thread, so that a panic in it comes back here,
/// where the document can still be saved, instead of ending the process.
pub fn guard<T>(work: impl FnOnce() -> T) -> Option<T> {
    if MAIN.get().is_none() {
        return Some(work());
    }
    let outer = GUARDED.replace(true);
    let done = catch_unwind(AssertUnwindSafe(work)).ok();
    GUARDED.set(outer);
    done
}

/// Runs drawing work that the program can do without. A panic in it is reported
/// as any other but comes back as its message, and nothing ends. For work, like
/// the 3D paint callback, that runs where [`guard`] is not on the stack and a
/// panic would take the process down with the unsaved work in it.
pub fn contain<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    let outer = GUARDED.replace(true);
    let done = catch_unwind(AssertUnwindSafe(work));
    GUARDED.set(outer);
    done.map_err(|p| {
        p.downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".into())
    })
}

/// Tells the user and ends the process, after a panic caught by [`guard`].
pub fn die(recovery: Option<Result<PathBuf, String>>) -> ! {
    let mut text = lock(&LAST).clone();
    match recovery {
        Some(Ok(p)) => {
            let _ = write!(text, "\n\nYour unsaved work was saved to:\n{}\nIt will be offered when FEMOS next starts.", p.display());
        }
        Some(Err(e)) => {
            let _ = write!(text, "\n\nYour unsaved work could not be saved: {e}");
        }
        None => {}
    }
    show(&text);
    std::process::exit(101)
}

/// A native message box, on its own thread so that the failed window's messages
/// are not processed while it is up.
fn show(text: &str) {
    if dialog_off(|name| std::env::var_os(name).is_some()) {
        return;
    }
    let text = text.to_string();
    let shown = std::thread::Builder::new()
        .name("crash-message".into())
        .spawn(move || {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("FEMOS has stopped")
                .set_description(text)
                .show();
        });
    if let Ok(t) = shown {
        let _ = t.join();
    }
}

fn payload(info: &PanicHookInfo<'_>) -> String {
    let p = info.payload();
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".into())
}

fn hook(info: &PanicHookInfo<'_>) {
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("unnamed").to_string();
    let message = payload(info);
    let place = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_default();
    let (dir, open_file, lines) = {
        let c = lock(&CONFIG);
        (c.dir.clone(), c.open_file.clone(), c.log_lines)
    };
    let trace = std::backtrace::Backtrace::force_capture().to_string();
    let report = report(
        &name,
        &message,
        &place,
        open_file.as_deref(),
        &log::recent_lines(lines),
        &trace,
    );
    let written = write_report(dir.as_deref(), &report);
    let where_ = match &written {
        Ok(p) => format!("A crash report was written to:\n{}", p.display()),
        Err(e) => format!("A crash report could not be written: {e}"),
    };
    // Console runs still see it; a windowed program has nowhere to print.
    let _ = std::io::Write::write_all(
        &mut std::io::stderr(),
        format!("panic: {message} at {place}\n").as_bytes(),
    );
    if MAIN.get() != Some(&thread.id()) {
        lock(&WORKERS).push(format!(
            "Internal error in the background task '{name}': {message} ({place}). {}",
            where_.replace('\n', " ")
        ));
        if let Some(wake) = WAKER.get() {
            wake();
        }
        return;
    }
    let text = format!("FEMOS met an internal error:\n{message}\n\n{where_}");
    *lock(&LAST) = text.clone();
    if !GUARDED.get() {
        show(&text);
    }
}

fn report(
    thread: &str,
    message: &str,
    place: &str,
    open_file: Option<&Path>,
    log: &[String],
    trace: &str,
) -> String {
    let mut r = String::from("FEMOS crash report\r\n\r\n");
    let _ = write!(r, "{}", system_info());
    let _ = write!(
        r,
        "Thread:    {thread}\r\nPanic:     {message}\r\nLocation:  {place}\r\n"
    );
    let file = open_file.map_or_else(|| "none".into(), |p| p.display().to_string());
    let _ = write!(
        r,
        "Open file: {file}\r\n\r\nBacktrace:\r\n{}\r\n",
        trace.replace('\n', "\r\n")
    );
    let _ = write!(
        r,
        "Last {} log lines:\r\n{}\r\n",
        log.len(),
        log.join("\r\n")
    );
    r
}

fn write_report(dir: Option<&Path>, text: &str) -> Result<PathBuf, String> {
    let name = format!("crash-{}-{}", log::now().compact(), std::process::id());
    let try_in = |dir: &Path| -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut path = dir.join(format!("{name}.txt"));
        let mut n = 1;
        while path.exists() && n < 100 {
            n += 1;
            path = dir.join(format!("{name}-{n}.txt"));
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    };
    match dir {
        Some(d) => try_in(d).or_else(|first| {
            try_in(&std::env::temp_dir()).map_err(|second| format!("{first}; {second}"))
        }),
        None => try_in(&std::env::temp_dir()),
    }
}

/// Program, build and system, as lines for a report.
pub fn system_info() -> String {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let built = std::env::current_exe()
        .and_then(std::fs::metadata)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let cpus = std::thread::available_parallelism().map_or(0, usize::from);
    format!(
        "Time:      {}\r\nVersion:   {}\r\nBuild:     {build}, {}-{}, program file time {built}\r\nSystem:    {}\r\n\
         Processors: {cpus}\r\nSession:   {}\r\n",
        log::now().long(),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS,
        os_version(),
        log::session_id(),
    )
}

#[cfg(windows)]
fn os_version() -> String {
    #[repr(C)]
    struct VersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(name: *const u8) -> *mut core::ffi::c_void;
        fn GetProcAddress(
            module: *mut core::ffi::c_void,
            name: *const u8,
        ) -> *mut core::ffi::c_void;
    }
    type RtlGetVersion = unsafe extern "system" fn(*mut VersionInfo) -> i32;
    let mut v = VersionInfo {
        size: std::mem::size_of::<VersionInfo>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service_pack: [0; 128],
    };
    // SAFETY: ntdll is always loaded; RtlGetVersion has this signature and only
    // fills the structure whose size it is given.
    let ok = unsafe {
        let proc = GetProcAddress(
            GetModuleHandleA(c"ntdll.dll".as_ptr().cast()),
            c"RtlGetVersion".as_ptr().cast(),
        );
        !proc.is_null()
            && std::mem::transmute::<*mut core::ffi::c_void, RtlGetVersion>(proc)(&mut v) == 0
    };
    if ok {
        format!("Windows {}.{} build {}", v.major, v.minor, v.build)
    } else {
        "Windows (version unknown)".into()
    }
}

#[cfg(not(windows))]
fn os_version() -> String {
    std::env::consts::OS.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_name_of_the_no_dialog_switch_still_works() {
        assert!(dialog_off(|name| name == "STRESSFIELD_NO_CRASH_DIALOG"));
        assert!(dialog_off(|name| name == "FEMOS_NO_CRASH_DIALOG"));
        assert!(!dialog_off(|_| false));
    }
    use crate::safeio::test_dir::TestDir;

    #[test]
    #[allow(clippy::panic)]
    fn a_contained_panic_comes_back_as_its_message() {
        assert_eq!(contain(|| 4), Ok(4));
        let state = Mutex::new(0);
        let mut held = lock(&state);
        let done = contain(|| {
            *held += 1;
            panic!("bad vertex buffer");
        });
        assert_eq!(done, Err::<(), _>("bad vertex buffer".to_string()));
        drop(held);
        assert!(state.lock().is_ok(), "a lock taken outside is not poisoned");
    }

    #[test]
    fn a_report_is_written_with_what_is_needed() {
        let d = TestDir::new("crash");
        let text = report(
            "main",
            "boom",
            "a.rs:1:2",
            Some(Path::new("part.sfm")),
            &["one".into()],
            "trace",
        );
        for want in [
            "boom",
            "a.rs:1:2",
            "part.sfm",
            "Version:",
            "System:    Windows",
            "one",
            "trace",
        ] {
            assert!(text.contains(want), "{want} in {text}");
        }
        let first = write_report(Some(&d.0), &text).unwrap_or_else(|e| panic!("{e}"));
        let second = write_report(Some(&d.0), &text).unwrap_or_else(|e| panic!("{e}"));
        assert!(first != second && d.names().len() == 2);
    }
}
