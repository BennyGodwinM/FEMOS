//! The message log behind the Messages pane. Every line is also appended to a
//! rotating log file, when one is attached, and the last lines are remembered
//! for a crash report.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Warning,
    Error,
    Command,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Info, Level::Warning, Level::Error, Level::Command];
    pub fn label(self) -> &'static str {
        match self {
            Level::Info => "Info",
            Level::Warning => "Warning",
            Level::Error => "Error",
            Level::Command => "Command",
        }
    }
    /// Shown beside the colour, so level is never told by colour alone.
    pub fn symbol(self) -> &'static str {
        match self {
            Level::Info => "●",
            Level::Warning => "▲",
            Level::Error => "×",
            Level::Command => "›",
        }
    }
}

pub struct Entry {
    pub time: String,
    pub level: Level,
    pub text: String,
}

impl Entry {
    pub fn line(&self) -> String {
        format!("{}  {:<7}  {}", self.time, self.level.label(), self.text)
    }
}

/// Oldest entries are dropped beyond this many.
const LIMIT: usize = 5000;
/// Lines remembered for a crash report, whatever the setting asks.
const RECENT_LIMIT: usize = 5000;
/// Written in place of a line that quotes the model.
const CONTENT: &str = "(model data, not written to files)";

static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// The last `count` lines logged by this process, oldest first.
pub fn recent_lines(count: usize) -> Vec<String> {
    let recent = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
    recent
        .iter()
        .skip(recent.len().saturating_sub(count))
        .cloned()
        .collect()
}

/// Tells runs apart in a log file shared by several.
pub fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!(
            "{}-{}-{:04x}",
            now().compact(),
            std::process::id(),
            (nanos / 100) & 0xffff
        )
    })
}

/// `stressfield.log`, with `stressfield.1.log`, `.2.log` ... behind it.
pub struct LogFile {
    dir: PathBuf,
    max_bytes: u64,
    files: u32,
}

impl LogFile {
    pub fn new(dir: PathBuf, max_bytes: u64, files: u32) -> LogFile {
        LogFile {
            dir,
            max_bytes: max_bytes.max(1),
            files: files.max(1),
        }
    }

    pub fn path(dir: &Path, n: u32) -> PathBuf {
        dir.join(if n == 0 {
            "stressfield.log".into()
        } else {
            format!("stressfield.{n}.log")
        })
    }

    /// Opened for each line, so several instances can share it and rotate it.
    fn append(&self, line: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let current = Self::path(&self.dir, 0);
        let size = std::fs::metadata(&current).map(|m| m.len()).unwrap_or(0);
        if size > 0 && size.saturating_add(line.len() as u64) > self.max_bytes {
            // Another instance may hold or have moved a file; rotation is best effort.
            let _ = std::fs::remove_file(Self::path(&self.dir, self.files - 1));
            for n in (0..self.files - 1).rev() {
                let _ = std::fs::rename(Self::path(&self.dir, n), Self::path(&self.dir, n + 1));
            }
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current)?;
        f.write_all(line.as_bytes())
    }
}

#[derive(Default)]
pub struct MessageLog {
    pub entries: Vec<Entry>,
    file: Option<LogFile>,
}

impl MessageLog {
    pub fn push(&mut self, level: Level, text: impl Into<String>) {
        self.add(level, text.into(), false);
    }

    fn add(&mut self, level: Level, text: String, content: bool) {
        let stamp = now();
        let kept = if content { CONTENT } else { text.as_str() };
        let line = format!(
            "{}  {:<7}  [{}]  {}",
            stamp.long(),
            level.label(),
            session_id(),
            kept.replace(['\r', '\n'], " ")
        );
        {
            let mut recent = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
            recent.push_back(line.clone());
            while recent.len() > RECENT_LIMIT {
                recent.pop_front();
            }
        }
        self.entries.push(Entry {
            time: stamp.clock(),
            level,
            text,
        });
        if self.entries.len() > LIMIT {
            let extra = self.entries.len() - LIMIT;
            self.entries.drain(..extra);
        }
        self.write(&format!("{line}\r\n"));
    }

    fn write(&mut self, line: &str) {
        let Some(file) = &self.file else { return };
        if let Err(e) = file.append(line) {
            // Say so once, then carry on without the file.
            let why = format!(
                "The log file in {} cannot be written: {e}",
                file.dir.display()
            );
            self.file = None;
            self.warn(why);
        }
    }

    /// Starts appending to `file`, beginning with what was logged before.
    pub fn attach(&mut self, file: LogFile) {
        self.file = Some(file);
        let so_far: String = recent_lines(self.entries.len())
            .iter()
            .map(|l| format!("{l}\r\n"))
            .collect();
        self.write(&so_far);
    }

    /// New limits or folder, when a file is attached.
    pub fn reconfigure(&mut self, file: LogFile) {
        if self.file.is_some() {
            self.file = Some(file);
        }
    }

    /// A line that quotes the model: shown, but kept out of files.
    pub fn content(&mut self, t: impl Into<String>) {
        self.add(Level::Info, t.into(), true);
    }
    pub fn info(&mut self, t: impl Into<String>) {
        self.push(Level::Info, t);
    }
    pub fn warn(&mut self, t: impl Into<String>) {
        self.push(Level::Warning, t);
    }
    pub fn error(&mut self, t: impl Into<String>) {
        self.push(Level::Error, t);
    }
}

/// Local wall-clock time.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Stamp {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

impl Stamp {
    /// HH:MM:SS
    pub fn clock(self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
    /// YYYY-MM-DD HH:MM:SS
    pub fn long(self) -> String {
        format!(
            "{:04}-{:02}-{:02} {}",
            self.year,
            self.month,
            self.day,
            self.clock()
        )
    }
    /// YYYYMMDD-HHMMSS, for file names.
    pub fn compact(self) -> String {
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(windows)]
pub fn now() -> Stamp {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut Stamp);
    }
    let mut t = Stamp::default();
    // SAFETY: GetLocalTime only writes one SYSTEMTIME, which `Stamp` mirrors.
    unsafe { GetLocalTime(&mut t) };
    t
}

#[cfg(not(windows))]
pub fn now() -> Stamp {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Stamp {
        year: 1970,
        month: 1,
        day: 1,
        hour: (s / 3600 % 24) as u16,
        minute: (s / 60 % 60) as u16,
        second: (s % 60) as u16,
        ..Stamp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safeio::test_dir::TestDir;

    #[test]
    fn the_log_file_rotates_and_keeps_the_count() {
        let d = TestDir::new("logs");
        let mut log = MessageLog::default();
        log.info("before the file");
        log.attach(LogFile::new(d.0.clone(), 400, 3));
        for i in 0..40 {
            log.info(format!("line {i}"));
        }
        assert_eq!(
            d.names(),
            ["stressfield.1.log", "stressfield.2.log", "stressfield.log"]
        );
        let newest = std::fs::read_to_string(LogFile::path(&d.0, 0)).unwrap_or_default();
        assert!(
            newest.contains("line 39") && newest.contains(session_id()) && newest.len() <= 400,
            "{newest}"
        );
    }

    #[test]
    fn model_data_stays_out_of_the_file() {
        let d = TestDir::new("logs-content");
        let mut log = MessageLog::default();
        log.attach(LogFile::new(d.0.clone(), 1_000_000, 2));
        log.content("GRID,1,,123.456");
        assert_eq!(
            log.entries.last().map(|e| e.text.as_str()),
            Some("GRID,1,,123.456")
        );
        let text = std::fs::read_to_string(LogFile::path(&d.0, 0)).unwrap_or_default();
        assert!(text.contains("model data") && !text.contains("123.456"));
    }

    #[test]
    fn a_log_folder_that_cannot_be_written_is_reported_once() {
        let d = TestDir::new("logs-bad");
        let blocker = d.path("file");
        let _ = std::fs::write(&blocker, "x");
        let mut log = MessageLog::default();
        log.attach(LogFile::new(blocker.join("logs"), 1000, 2));
        log.info("a");
        log.info("b");
        assert_eq!(
            log.entries
                .iter()
                .filter(|e| e.text.contains("cannot be written"))
                .count(),
            1
        );
    }
}
