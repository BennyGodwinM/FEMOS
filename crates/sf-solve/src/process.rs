//! Running one external program: output line by line, cancel, time limit, and
//! the whole process tree taken down.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Which pipe a line came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stream {
    Out,
    Err,
}

/// Why the program is no longer running.
pub(crate) enum Ended {
    Exited(Option<ExitStatus>),
    Cancelled,
    TimedOut,
}

/// How often the cancel flag and the time limit are looked at.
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

    /// The program's process group.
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

fn forward(pipe: impl Read + Send + 'static, stream: Stream, to: Sender<(Stream, String)>) {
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
            // A bare carriage return (progress counters) also ends a line.
            for line in text.trim_end_matches(['\n', '\r']).split('\r') {
                if to.send((stream, line.to_string())).is_err() {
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

/// Starts `command` with stdin closed and watches it until it ends, is
/// cancelled or runs out of time. `on_start` gets the process id.
pub(crate) fn run(
    mut command: Command,
    cancel: &AtomicBool,
    timeout: Option<Duration>,
    on_start: &mut dyn FnMut(u32),
    on_line: &mut dyn FnMut(Stream, String),
) -> std::io::Result<Ended> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    tree::prepare(&mut command);
    let started = Instant::now();
    let mut child = command.spawn()?;
    let tree = tree::Tree::of(&child);
    on_start(child.id());

    let (send, lines) = channel();
    if let Some(pipe) = child.stdout.take() {
        forward(pipe, Stream::Out, send.clone());
    }
    if let Some(pipe) = child.stderr.take() {
        forward(pipe, Stream::Err, send.clone());
    }
    drop(send);

    let mut exited: Option<(Option<ExitStatus>, Instant)> = None;
    let mut open = true;
    loop {
        if exited.is_none() {
            if cancel.load(Ordering::SeqCst) {
                stop(&mut child, tree.as_ref());
                return Ok(Ended::Cancelled);
            }
            if timeout.is_some_and(|t| started.elapsed() >= t) {
                stop(&mut child, tree.as_ref());
                return Ok(Ended::TimedOut);
            }
            if let Some(status) = child.try_wait()? {
                exited = Some((Some(status), Instant::now()));
            }
        }
        if let Some((status, since)) = &exited {
            if !open || since.elapsed() > DRAIN {
                return Ok(Ended::Exited(*status));
            }
        }
        if !open {
            std::thread::sleep(POLL);
            continue;
        }
        match lines.recv_timeout(POLL) {
            Ok((stream, line)) => {
                on_line(stream, line);
                // Take what is waiting, but come back to look at the flags.
                for (stream, line) in lines.try_iter().take(500) {
                    on_line(stream, line);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => open = false,
        }
    }
}
