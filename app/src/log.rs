//! The message log behind the Messages pane.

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

#[derive(Default)]
pub struct MessageLog {
    pub entries: Vec<Entry>,
}

impl MessageLog {
    pub fn push(&mut self, level: Level, text: impl Into<String>) {
        self.entries.push(Entry { time: clock(), level, text: text.into() });
        if self.entries.len() > LIMIT {
            let extra = self.entries.len() - LIMIT;
            self.entries.drain(..extra);
        }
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

/// Local wall-clock time, HH:MM:SS.
#[cfg(windows)]
fn clock() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    // SAFETY: GetLocalTime only writes one SYSTEMTIME through the pointer.
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
}

#[cfg(not(windows))]
fn clock() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}
