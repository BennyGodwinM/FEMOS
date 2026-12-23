//! Running Gmsh: its own job folder as working directory, standard input
//! closed, output line by line, cancel, time limit, and the whole process tree
//! taken down (also when Stressfield itself dies).

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::Error;

const POLL: Duration = Duration::from_millis(25);
/// How long output is still awaited after the program has gone.
const DRAIN: Duration = Duration::from_secs(5);

#[cfg(windows)]
mod tree {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub(super) fn prepare(command: &mut Command) {
        command.creation_flags(CREATE_NO_WINDOW);
    }

    /// A job object holding the program and everything it starts. Closing it,
    /// also when this program dies, ends them all.
    pub(super) struct Tree(HANDLE);

    impl Tree {
        pub(super) fn of(child: &Child) -> Option<Tree> {
            // SAFETY: plain Win32 calls on a handle we own (the job) and one
            // borrowed from the live `Child`; `limits` outlives the call.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let tree = Tree(job);
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                );
                let assigned = AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE);
                (set != 0 && assigned != 0).then_some(tree)
            }
        }

        pub(super) fn kill(&self) {
            // SAFETY: the handle is valid until `drop`.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            // SAFETY: the handle was created by us and is closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(not(windows))]
mod tree {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    pub(super) fn prepare(command: &mut Command) {
        command.process_group(0);
    }

    pub(super) struct Tree(u32);

    impl Tree {
        pub(super) fn of(child: &Child) -> Option<Tree> {
            Some(Tree(child.id()))
        }

        pub(super) fn kill(&self) {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", self.0)])
                .status();
        }
    }
}

/// How a run is bounded.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RunSettings {
    /// The run is stopped after this long; `None` waits for ever.
    pub timeout: Option<Duration>,
}

#[derive(Clone, Debug)]
pub struct RunRequest {
    pub program: PathBuf,
    /// The job folder: working directory, holds every file of the run.
    pub folder: PathBuf,
    /// Arguments; file names are relative to the folder.
    pub args: Vec<String>,
    pub settings: RunSettings,
}

/// One line of Gmsh's output.
pub type Line<'a> = &'a mut dyn FnMut(&str);

#[derive(Clone, Debug, Default)]
pub struct RunResult {
    pub log: Vec<String>,
    pub warnings: Vec<String>,
}

/// The process id of the last Gmsh started, for tests.
pub(crate) static LAST_PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn forward(pipe: impl Read + Send + 'static, to: Sender<String>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&bytes);
            for line in text.trim_end_matches(['\n', '\r']).split('\r') {
                if to.send(line.trim_end().to_string()).is_err() {
                    return;
                }
            }
        }
    });
}

fn stop(child: &mut Child, tree: Option<&tree::Tree>) {
    if let Some(tree) = tree {
        tree.kill();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn after(line: &str, prefix: &str) -> Option<String> {
    let rest = line.strip_prefix(prefix)?.trim_start();
    Some(rest.strip_prefix(':')?.trim().to_string())
}

/// Runs Gmsh to the end. The log is also written to `gmsh.log` in the folder.
pub fn run_gmsh(
    request: &RunRequest,
    cancel: &AtomicBool,
    on_line: Line<'_>,
) -> Result<RunResult, Error> {
    if cancel.load(Ordering::SeqCst) {
        return Err(Error::Cancelled);
    }
    let mut command = Command::new(&request.program);
    command
        .args(&request.args)
        .current_dir(&request.folder)
        // Keeps the user's own Gmsh option files out of the run.
        .env("GMSH_HOME", &request.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    tree::prepare(&mut command);
    let started = Instant::now();
    let mut child = command.spawn().map_err(|e| {
        Error::NotFound(format!(
            "{} could not be started: {e}",
            request.program.display()
        ))
    })?;
    let tree = tree::Tree::of(&child);
    LAST_PID.store(child.id(), Ordering::SeqCst);

    let (send, lines) = channel::<String>();
    if let Some(pipe) = child.stdout.take() {
        forward(pipe, send.clone());
    }
    if let Some(pipe) = child.stderr.take() {
        forward(pipe, send.clone());
    }
    drop(send);

    let mut result = RunResult::default();
    let mut errors = Vec::new();
    let mut take = |line: String, result: &mut RunResult| {
        on_line(&line);
        if let Some(e) = after(&line, "Error") {
            errors.push(e);
        } else if let Some(w) = after(&line, "Warning") {
            result.warnings.push(w);
        }
        result.log.push(line);
    };
    let mut exited = None;
    let mut open = true;
    let mut stopped = None;
    loop {
        if exited.is_none() {
            if cancel.load(Ordering::SeqCst) {
                stop(&mut child, tree.as_ref());
                stopped = Some(Error::Cancelled);
                break;
            }
            if request
                .settings
                .timeout
                .is_some_and(|t| started.elapsed() >= t)
            {
                stop(&mut child, tree.as_ref());
                stopped = Some(Error::TimedOut);
                break;
            }
            match child.try_wait() {
                Ok(Some(status)) => exited = Some((status, Instant::now())),
                Ok(None) => {}
                Err(e) => {
                    stop(&mut child, tree.as_ref());
                    return Err(Error::Io(format!("Gmsh could not be watched: {e}")));
                }
            }
        }
        if let Some((_, since)) = &exited {
            if !open || since.elapsed() > DRAIN {
                break;
            }
        }
        if !open {
            std::thread::sleep(POLL);
            continue;
        }
        match lines.recv_timeout(POLL) {
            Ok(line) => {
                take(line, &mut result);
                for line in lines.try_iter().take(500) {
                    take(line, &mut result);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => open = false,
        }
    }
    write_log(&request.folder, &result.log);
    if let Some(e) = stopped {
        return Err(e);
    }
    match exited {
        Some((status, _)) if status.success() => Ok(result),
        status => Err(Error::Failed {
            code: status.and_then(|(s, _)| s.code()),
            errors,
        }),
    }
}

fn write_log(folder: &Path, log: &[String]) {
    // The log is a convenience; the run's outcome does not depend on it.
    let _ = std::fs::write(folder.join("gmsh.log"), log.join("\n"));
}

/// What `gmsh -version` prints, run in `folder`.
pub fn version(program: &Path, folder: &Path) -> Result<String, Error> {
    std::fs::create_dir_all(folder).map_err(|e| Error::Io(format!("{}: {e}", folder.display())))?;
    let request = RunRequest {
        program: program.to_path_buf(),
        folder: folder.to_path_buf(),
        args: vec!["-version".into()],
        settings: RunSettings {
            timeout: Some(Duration::from_secs(30)),
        },
    };
    let result = run_gmsh(&request, &AtomicBool::new(false), &mut |_| {})?;
    result
        .log
        .iter()
        .map(|l| l.trim())
        .find(|l| l.starts_with(|c: char| c.is_ascii_digit()) && l.contains('.'))
        .map(str::to_string)
        .ok_or_else(|| Error::Io(format!("{} did not say its version", program.display())))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    fn alive(pid: u32) -> bool {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
    }

    /// Cancel and the time limit both leave no Gmsh process behind.
    #[test]
    fn cancel_and_time_limit_leave_no_process() {
        let program =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../solvers/gmsh/gmsh.exe");
        if !cfg!(windows) || !program.is_file() {
            eprintln!("SKIPPED: no Gmsh at {}", program.display());
            return;
        }
        let folder = std::env::temp_dir().join(format!("cancel é {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Far more tetrahedra than can be made in the time allowed.
        std::fs::write(
            folder.join("long.geo"),
            "SetFactory(\"OpenCASCADE\");\nBox(1) = {0,0,0,100,100,100};\nMesh.MeshSizeMax = 0.7;\n",
        )
        .unwrap();
        let request = |timeout| RunRequest {
            program: program.clone(),
            folder: folder.clone(),
            args: vec!["long.geo".into(), "-3".into(), "-nopopup".into()],
            settings: RunSettings { timeout },
        };
        let cancel = AtomicBool::new(false);
        let mut seen = 0;
        let result = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(1500));
                cancel.store(true, Ordering::SeqCst);
            });
            let r = run_gmsh(&request(None), &cancel, &mut |_| {});
            seen = LAST_PID.load(Ordering::SeqCst);
            r
        });
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
        assert!(seen != 0 && !alive(seen), "process {seen} still runs");

        let never = AtomicBool::new(false);
        let result = run_gmsh(
            &request(Some(Duration::from_millis(800))),
            &never,
            &mut |_| {},
        );
        assert!(matches!(result, Err(Error::TimedOut)), "{result:?}");
        let pid = LAST_PID.load(Ordering::SeqCst);
        assert!(!alive(pid), "process {pid} still runs");
        let _ = std::fs::remove_dir_all(folder);
    }
}
