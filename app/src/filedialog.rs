//! The system's file and folder pickers, behind one seam so that a test never
//! opens a real window: under test they answer from a queue (`None`, as if the
//! user had cancelled, when it is empty) and record that they were asked.

use std::path::PathBuf;

#[derive(Default)]
pub struct FileDialog {
    #[cfg(not(test))]
    inner: rfd::FileDialog,
}

#[cfg(not(test))]
impl FileDialog {
    pub fn new() -> Self {
        FileDialog::default()
    }
    pub fn add_filter(self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        FileDialog {
            inner: self.inner.add_filter(name, extensions),
        }
    }
    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        FileDialog {
            inner: self.inner.set_file_name(name),
        }
    }
    pub fn set_directory(self, dir: impl AsRef<std::path::Path>) -> Self {
        FileDialog {
            inner: self.inner.set_directory(dir),
        }
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        self.inner.pick_file()
    }
    pub fn save_file(self) -> Option<PathBuf> {
        self.inner.save_file()
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        self.inner.pick_folder()
    }
}

#[cfg(test)]
impl FileDialog {
    pub fn new() -> Self {
        FileDialog::default()
    }
    pub fn add_filter(self, _: impl Into<String>, _: &[impl ToString]) -> Self {
        self
    }
    pub fn set_file_name(self, _: impl Into<String>) -> Self {
        self
    }
    pub fn set_directory(self, _: impl AsRef<std::path::Path>) -> Self {
        self
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        answers::next()
    }
    pub fn save_file(self) -> Option<PathBuf> {
        answers::next()
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        answers::next()
    }
}

/// Shows a folder in Explorer. Under test nothing is started.
pub fn show_folder(dir: &std::path::Path) -> std::io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    std::process::Command::new("explorer.exe")
        .arg(dir)
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
pub mod answers {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::PathBuf;

    thread_local! {
        static QUEUE: RefCell<VecDeque<PathBuf>> = const { RefCell::new(VecDeque::new()) };
        static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// The path the next dialog on this thread returns.
    pub fn push(path: PathBuf) {
        QUEUE.with(|q| q.borrow_mut().push_back(path));
    }
    /// How many dialogs were opened on this thread.
    pub fn asked() -> usize {
        ASKED.with(std::cell::Cell::get)
    }
    pub(super) fn next() -> Option<PathBuf> {
        ASKED.with(|a| a.set(a.get() + 1));
        QUEUE.with(|q| q.borrow_mut().pop_front())
    }
}
