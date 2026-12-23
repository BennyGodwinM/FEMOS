//! Autosave and crash recovery. Each running window is a session with its own
//! files in the recovery folder:
//!
//! * `<id>.lock`: held locked for as long as the session lives. The operating
//!   system releases it when the process ends, however it ends.
//! * `<id>.sfm` (and `.sfm.results`): the recovery copy of unsaved work.
//! * `<id>.json`: what the copy is, for the dialog.
//!
//! A clean exit removes all of them. Copies whose lock can be taken belong to a
//! session that did not end cleanly and are offered at the next start; taking
//! the lock while they are offered keeps a second window from offering them too.

use crate::document::{self, Document};
use crate::log::{self, MessageLog};
use crate::safeio::{self, SafetySettings};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Meta {
    /// The file the work came from, if it had one.
    pub original: Option<PathBuf>,
    pub saved_at: String,
    pub nodes: usize,
    pub elements: usize,
    pub version: String,
}

/// A copy left by a session that did not end cleanly, claimed by this one.
pub struct Orphan {
    pub id: String,
    pub meta: Meta,
    /// Held so that no other window offers or removes it. `None` when only looking.
    _lock: Option<File>,
}

struct Session {
    id: String,
    lock: File,
}

#[derive(Default)]
pub struct Recovery {
    dir: PathBuf,
    /// `None` in a picture run, which only looks.
    session: Option<Session>,
    pub orphans: Vec<Orphan>,
    /// Whether the recovery dialog is showing.
    pub dialog: bool,
    /// The revision of the copy on disk.
    written: Option<u64>,
    has_files: bool,
    pending_since: Option<Instant>,
    writer: Option<(u64, JoinHandle<Result<(), String>>)>,
    last_error: Option<String>,
}

fn open_lock(path: &Path, create: bool) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)
}

fn meta_of(doc: &Document) -> Meta {
    Meta {
        original: doc.path.clone().or_else(|| doc.source.clone()),
        saved_at: log::now().long(),
        nodes: doc.model.nodes.len(),
        elements: doc.model.elements.len(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

fn write_copy(
    dir: &Path,
    id: &str,
    model: &sf_model::Model,
    results: &sf_model::Results,
    checks: &[crate::checks::CheckDef],
    meta: &Meta,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    document::write_document(model, results, checks, &dir.join(format!("{id}.sfm")), 0)?;
    let text = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    safeio::write_atomic(&dir.join(format!("{id}.json")), text.as_bytes())
}

/// Removes every file of one session. `lock` must already be released.
fn remove_files(dir: &Path, id: &str, keep_lock: bool) -> Result<(), String> {
    let mut failed = None;
    let prefix = format!("{id}.");
    let lock = format!("{id}.lock");
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    // The lock goes last, so a half-removed session is still seen as this one.
    names.sort_by_key(|n| *n == lock);
    for name in names
        .iter()
        .filter(|n| n.starts_with(&prefix) && !(keep_lock && **n == lock))
    {
        if let Err(e) = std::fs::remove_file(dir.join(name)) {
            failed = Some(format!("cannot remove {}: {e}", dir.join(name).display()));
        }
    }
    failed.map_or(Ok(()), Err)
}

impl Recovery {
    /// Starts a session in `dir`.
    pub fn start(dir: PathBuf) -> Result<Recovery, String> {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let id = log::session_id().to_string();
        // Tests run several sessions in one process.
        let mut n = 0;
        loop {
            let id = if n == 0 {
                id.clone()
            } else {
                format!("{id}-{n}")
            };
            let path = dir.join(format!("{id}.lock"));
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(lock) => {
                    lock.try_lock()
                        .map_err(|e| format!("cannot lock {}: {e}", path.display()))?;
                    return Ok(Recovery {
                        dir,
                        session: Some(Session { id, lock }),
                        ..Recovery::default()
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
    }

    /// Looks without creating, claiming or removing anything.
    pub fn look(dir: PathBuf) -> Recovery {
        Recovery {
            dir,
            ..Recovery::default()
        }
    }

    /// Finds the copies of sessions that are no longer running.
    pub fn scan(&mut self) {
        self.orphans.clear();
        let own = self.session.as_ref().map(|s| s.id.clone());
        let claim = own.is_some();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let names: Vec<String> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        for name in &names {
            let Some(id) = name.strip_suffix(".sfm") else {
                if claim {
                    self.sweep_lock(name, &names, own.as_deref());
                }
                continue;
            };
            if own.as_deref() == Some(id) {
                continue;
            }
            let path = self.dir.join(format!("{id}.lock"));
            let lock = match open_lock(&path, claim) {
                Ok(f) => {
                    if f.try_lock().is_err() {
                        continue;
                    }
                    claim.then_some(f)
                }
                Err(e) if !claim && e.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => continue,
            };
            let meta = std::fs::read_to_string(self.dir.join(format!("{id}.json")))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            self.orphans.push(Orphan {
                id: id.to_string(),
                meta,
                _lock: lock,
            });
        }
        self.orphans
            .sort_by(|a, b| b.meta.saved_at.cmp(&a.meta.saved_at));
    }

    /// Removes the lock of a dead session that left no copy. A new one is left
    /// alone, as its session may be about to lock it.
    fn sweep_lock(&self, name: &str, names: &[String], own: Option<&str>) {
        let Some(id) = name.strip_suffix(".lock") else {
            return;
        };
        if own == Some(id) || names.iter().any(|n| *n == format!("{id}.sfm")) {
            return;
        }
        let path = self.dir.join(name);
        let old = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > Duration::from_secs(60)));
        if old && open_lock(&path, false).is_ok_and(|f| f.try_lock().is_ok()) {
            let _ = remove_files(&self.dir, id, false);
        }
    }

    fn take(&mut self, id: &str) -> Option<Orphan> {
        let i = self.orphans.iter().position(|o| o.id == id)?;
        let orphan = self.orphans.remove(i);
        if self.orphans.is_empty() {
            self.dialog = false;
        }
        Some(orphan)
    }

    /// Releases a copy, to be offered again at the next start.
    pub fn keep_for_later(&mut self, id: &str) {
        self.take(id);
    }

    pub fn discard(&mut self, id: &str) -> Result<(), String> {
        match self.take(id) {
            Some(orphan) if self.session.is_some() => {
                drop(orphan);
                remove_files(&self.dir, id, false)
            }
            _ => Ok(()),
        }
    }

    /// Reads a claimed copy as a document marked unsaved. The copy stays on disk
    /// until [`Recovery::adopted`].
    pub fn read(&self, id: &str, undo_levels: usize) -> Result<(Document, Option<String>), String> {
        let orphan = self
            .orphans
            .iter()
            .find(|o| o.id == id)
            .ok_or("that recovery copy is no longer available")?;
        let path = self.dir.join(format!("{id}.sfm"));
        let mut doc = Document::new(document::read_model(&path)?, undo_levels);
        let (results, warning) = document::read_results(&path);
        doc.results = results;
        let (checks, checks_warning) = document::read_checks(&path);
        doc.checks = checks;
        doc.activate_defaults();
        doc.recovered(orphan.meta.original.clone());
        Ok((doc, warning.or(checks_warning)))
    }

    /// The recovered document is now open: writes this session's own copy of it,
    /// and only then removes the old one.
    pub fn adopted(&mut self, id: &str, doc: &Document) -> Result<(), String> {
        self.dialog = false;
        let written = self.write_now(doc);
        if written.is_ok() {
            self.discard(id)?;
        }
        // Copies not chosen are kept for another time.
        self.orphans.clear();
        written.map(|_| ())
    }

    /// Writes the copy on this thread and returns its path.
    pub fn write_now(&mut self, doc: &Document) -> Result<PathBuf, String> {
        self.wait();
        let session = self
            .session
            .as_ref()
            .ok_or("this run keeps no recovery copies")?;
        self.has_files = true;
        write_copy(
            &self.dir,
            &session.id,
            &doc.model,
            &doc.results,
            &doc.checks,
            &meta_of(doc),
        )?;
        self.written = Some(doc.revision());
        self.pending_since = None;
        Ok(self.dir.join(format!("{}.sfm", session.id)))
    }

    /// Saves unsaved work while the program is failing. If the recovery folder
    /// cannot take it, tries the temporary folder.
    pub fn emergency(&mut self, doc: &Document) -> Option<Result<PathBuf, String>> {
        if !doc.dirty() {
            return None;
        }
        Some(self.write_now(doc).or_else(|first| {
            let dir = std::env::temp_dir().join("stressfield-emergency");
            let id = log::session_id();
            write_copy(
                &dir,
                id,
                &doc.model,
                &doc.results,
                &doc.checks,
                &meta_of(doc),
            )
            .map(|()| dir.join(format!("{id}.sfm")))
            .map_err(|second| format!("{first}; {second}"))
        }))
    }

    /// Starts writing a copy on another thread, if one is wanted and none is under way.
    fn start_write(&mut self, doc: &Document, log: &mut MessageLog) {
        let Some(session) = &self.session else { return };
        if self.writer.is_some() || self.written == Some(doc.revision()) {
            return;
        }
        let (dir, id, meta) = (self.dir.clone(), session.id.clone(), meta_of(doc));
        let (model, results, checks) = (doc.model.clone(), doc.results.clone(), doc.checks.clone());
        let spawned = std::thread::Builder::new()
            .name("autosave".into())
            .spawn(move || write_copy(&dir, &id, &model, &results, &checks, &meta));
        match spawned {
            Ok(handle) => {
                self.writer = Some((doc.revision(), handle));
                self.has_files = true;
                self.pending_since = None;
            }
            Err(e) => log.error(format!("Autosave failed: cannot start a thread: {e}")),
        }
    }

    fn finish(&mut self) -> Option<Result<(), String>> {
        let (revision, handle) = self.writer.take()?;
        let done = handle
            .join()
            .unwrap_or_else(|_| Err("the autosave task stopped unexpectedly".into()));
        if done.is_ok() {
            self.written = Some(revision);
        }
        Some(done)
    }

    /// Waits for a write under way.
    pub fn wait(&mut self) {
        let _ = self.finish();
    }

    fn collect(&mut self, log: &mut MessageLog) {
        if !self.writer.as_ref().is_some_and(|w| w.1.is_finished()) {
            return;
        }
        match self.finish() {
            Some(Err(e)) => {
                // Say so once, not on every retry.
                if self.last_error.as_ref() != Some(&e) {
                    log.error(format!("Autosave failed: {e}"));
                    self.last_error = Some(e);
                }
            }
            Some(Ok(())) => self.last_error = None,
            None => {}
        }
    }

    /// Call once per frame. `busy` while a file is being read, `typing` while
    /// the user is working the mouse or keys, `left` when the window has just
    /// lost the focus. Returns when to be called again, if it matters.
    pub fn tick(
        &mut self,
        doc: &Document,
        settings: &SafetySettings,
        busy: bool,
        typing: bool,
        left: bool,
        log: &mut MessageLog,
    ) -> Option<Duration> {
        const SOON: Duration = Duration::from_millis(250);
        self.collect(log);
        if self.writer.is_some() {
            return Some(SOON);
        }
        if !doc.dirty() {
            self.pending_since = None;
            // Saved or deliberately thrown away: the copy is stale. It stays while
            // a file is being read, in case the read takes the program down.
            if self.has_files && !busy {
                self.remove_copy(log);
            }
            return None;
        }
        if !settings.autosave || self.session.is_none() || self.written == Some(doc.revision()) {
            self.pending_since = None;
            return None;
        }
        let interval = Duration::from_secs(u64::from(settings.autosave_seconds.max(1)));
        let waited = self
            .pending_since
            .get_or_insert_with(Instant::now)
            .elapsed();
        if !left && waited < interval {
            return Some(interval - waited);
        }
        // Wait for a pause in the work, but not for ever.
        if !left && typing && waited < interval.saturating_mul(2) {
            return Some(SOON);
        }
        self.start_write(doc, log);
        Some(SOON)
    }

    /// Writes a copy now, ahead of something that might take the program down.
    pub fn checkpoint(&mut self, doc: &Document, log: &mut MessageLog) {
        if doc.dirty() {
            self.collect(log);
            self.start_write(doc, log);
        }
    }

    fn remove_copy(&mut self, log: &mut MessageLog) {
        let Some(session) = &self.session else { return };
        match remove_files(&self.dir, &session.id, true) {
            Ok(()) => {
                self.has_files = false;
                self.written = None;
            }
            Err(e) => {
                self.has_files = false;
                log.warn(format!("Recovery copy not removed: {e}"));
            }
        }
    }

    /// Ends the session. A clean end leaves nothing behind.
    pub fn close(&mut self, clean: bool) {
        self.wait();
        self.orphans.clear();
        if let Some(session) = self.session.take() {
            drop(session.lock);
            if clean {
                // Nothing to report to: the window is gone.
                let _ = remove_files(&self.dir, &session.id, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safeio::test_dir::TestDir;
    use sf_model::Node;

    fn edited() -> Document {
        let mut d = Document::default();
        d.edit("add", None, |m| {
            m.nodes.insert(
                1,
                Node {
                    id: 1,
                    ..Node::default()
                },
            );
        });
        d
    }

    fn settle(r: &mut Recovery, d: &Document, s: &SafetySettings) {
        let mut log = MessageLog::default();
        let started = Instant::now();
        while r.tick(d, s, false, false, false, &mut log).is_some()
            && started.elapsed() < Duration::from_secs(20)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            log.entries.is_empty(),
            "{:?}",
            log.entries.last().map(|e| &e.text)
        );
    }

    fn start(d: &TestDir) -> Recovery {
        Recovery::start(d.0.clone()).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn autosave_writes_after_the_interval_and_a_clean_exit_removes_it() {
        let dir = TestDir::new("autosave");
        let mut r = start(&dir);
        let doc = edited();
        let settings = SafetySettings {
            autosave_seconds: 1,
            ..SafetySettings::default()
        };
        let mut log = MessageLog::default();
        assert!(r
            .tick(&doc, &settings, false, false, false, &mut log)
            .is_some());
        assert_eq!(dir.names().len(), 1, "nothing before the interval");
        settle(&mut r, &doc, &settings);
        let names = dir.names();
        assert!(
            names.iter().any(|n| n.ends_with(".sfm")) && names.iter().any(|n| n.ends_with(".json")),
            "{names:?}"
        );
        r.close(true);
        assert!(dir.names().is_empty(), "{:?}", dir.names());
    }

    #[test]
    fn a_saved_document_leaves_no_copy() {
        let dir = TestDir::new("autosave-saved");
        let mut r = start(&dir);
        let mut doc = edited();
        r.write_now(&doc).unwrap_or_else(|e| panic!("{e}"));
        doc.mark_saved(dir.path("elsewhere"));
        settle(&mut r, &doc, &SafetySettings::default());
        assert_eq!(dir.names().len(), 1, "only the lock: {:?}", dir.names());
        r.close(true);
    }

    #[test]
    fn a_live_session_is_left_alone_and_a_dead_one_is_offered_once() {
        let dir = TestDir::new("recover");
        let mut first = start(&dir);
        first.write_now(&edited()).unwrap_or_else(|e| panic!("{e}"));
        let mut second = start(&dir);
        second.scan();
        assert!(second.orphans.is_empty(), "the first is still running");

        first.close(false);
        second.scan();
        assert_eq!(second.orphans.len(), 1);
        assert_eq!(
            (
                second.orphans[0].meta.nodes,
                second.orphans[0].meta.elements
            ),
            (1, 0)
        );
        let mut third = start(&dir);
        third.scan();
        assert!(third.orphans.is_empty(), "claimed by the second");

        let id = second.orphans[0].id.clone();
        let (doc, warning) = second.read(&id, 5).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            doc.dirty() && doc.path.is_none() && doc.model.nodes.len() == 1 && warning.is_none()
        );
        assert_eq!(second.adopted(&id, &doc), Ok(()));
        assert!(!dir.path(&format!("{id}.sfm")).exists());
        assert_eq!(
            dir.names().iter().filter(|n| n.ends_with(".sfm")).count(),
            1,
            "the second's own copy"
        );
        second.close(true);
        third.close(true);
        assert!(dir.names().is_empty(), "{:?}", dir.names());
    }

    #[test]
    fn keep_and_discard() {
        let dir = TestDir::new("recover-keep");
        let mut dead = start(&dir);
        dead.write_now(&edited()).unwrap_or_else(|e| panic!("{e}"));
        dead.close(false);
        let mut r = start(&dir);
        r.scan();
        let id = r.orphans[0].id.clone();
        r.keep_for_later(&id);
        r.scan();
        assert_eq!(r.orphans.len(), 1);
        assert_eq!(r.discard(&id), Ok(()));
        r.scan();
        assert!(r.orphans.is_empty());
        r.close(true);
        assert!(dir.names().is_empty(), "{:?}", dir.names());
    }

    #[test]
    fn looking_changes_nothing() {
        let dir = TestDir::new("recover-look");
        let mut dead = start(&dir);
        dead.write_now(&edited()).unwrap_or_else(|e| panic!("{e}"));
        dead.close(false);
        let before = dir.names();
        let mut r = Recovery::look(dir.0.clone());
        r.scan();
        assert_eq!(r.orphans.len(), 1);
        r.close(true);
        assert_eq!(dir.names(), before);
    }
}
