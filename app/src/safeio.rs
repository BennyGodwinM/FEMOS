//! Writing files so that a failure never destroys what was there: everything
//! goes to a temporary file in the same folder, is flushed to disk, and is then
//! renamed over the target. Also the backups of saved models and the "Safety"
//! settings.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Choices about keeping work safe (Preferences > Safety).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetySettings {
    /// Write recovery copies on a timer.
    pub autosave: bool,
    pub autosave_seconds: u32,
    /// Empty means `%LOCALAPPDATA%\Stressfield\recovery`.
    pub recovery_dir: String,
    /// Empty means `%LOCALAPPDATA%\Stressfield\crashes`.
    pub crash_dir: String,
    /// Empty means `%LOCALAPPDATA%\Stressfield\logs`.
    pub log_dir: String,
    /// Previous versions of a model kept when saving; 0 keeps none.
    pub backups: u32,
    pub log_max_kb: u32,
    pub log_files: u32,
    /// Log lines copied into a crash report.
    pub crash_log_lines: u32,
    /// Let deck includes name files outside the deck's folder tree, network shares too.
    pub allow_outside_includes: bool,
}

impl Default for SafetySettings {
    fn default() -> Self {
        SafetySettings {
            autosave: true,
            autosave_seconds: 120,
            recovery_dir: String::new(),
            crash_dir: String::new(),
            log_dir: String::new(),
            backups: 1,
            log_max_kb: 2048,
            log_files: 5,
            crash_log_lines: 200,
            allow_outside_includes: false,
        }
    }
}

impl SafetySettings {
    pub fn sanitise(&mut self) {
        self.autosave_seconds = self.autosave_seconds.clamp(1, 86_400);
        self.backups = self.backups.min(20);
        self.log_max_kb = self.log_max_kb.clamp(1, 1_000_000);
        self.log_files = self.log_files.clamp(1, 100);
        self.crash_log_lines = self.crash_log_lines.min(5000);
    }

    fn folder(set: &str, name: &str) -> Option<PathBuf> {
        if set.trim().is_empty() {
            local_folder().map(|d| d.join(name))
        } else {
            Some(PathBuf::from(set.trim()))
        }
    }
    pub fn recovery_folder(&self) -> Option<PathBuf> {
        Self::folder(&self.recovery_dir, "recovery")
    }
    pub fn crash_folder(&self) -> Option<PathBuf> {
        Self::folder(&self.crash_dir, "crashes")
    }
    pub fn log_folder(&self) -> Option<PathBuf> {
        Self::folder(&self.log_dir, "logs")
    }
}

thread_local! {
    /// What stands in for `%LOCALAPPDATA%\Stressfield` in this run. Per thread:
    /// everything that asks runs on the window's thread, and tests stay apart.
    static DATA_FOLDER: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Makes `dir` the data folder of this run (picture mode, `--settings`,
/// `--data`); `None` gives the user's own folder again.
pub fn set_data_folder(dir: Option<PathBuf>) {
    DATA_FOLDER.with(|d| *d.borrow_mut() = dir);
}

/// The folder given by [`set_data_folder`], if this run has one.
pub fn data_folder() -> Option<PathBuf> {
    DATA_FOLDER.with(|d| d.borrow().clone())
}

/// The data folder of this run, else `%LOCALAPPDATA%\Stressfield` if the
/// variable is set.
pub fn local_folder() -> Option<PathBuf> {
    if let Some(dir) = data_folder() {
        return Some(dir);
    }
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|d| PathBuf::from(d).join("Stressfield"))
}

/// `path` with `suffix` added to the file name.
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

/// A file name beside `path` that no one else is using.
pub fn temp_beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    with_suffix(path, &format!(".{}-{n}.tmp", std::process::id()))
}

fn describe(path: &Path, e: &io::Error) -> String {
    format!("{}: {e}", path.display())
}

/// Refuses to replace a read-only file, which a rename might otherwise do.
pub fn check_writable(path: &Path) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(m) if m.permissions().readonly() => {
            Err(format!("{}: the file is read-only", path.display()))
        }
        Ok(m) if m.is_dir() => Err(format!("{}: this is a folder", path.display())),
        _ => Ok(()),
    }
}

/// Renames a finished temporary file over `target`. On failure the temporary
/// is removed and `target` is as it was.
pub fn commit(temp: &Path, target: &Path) -> Result<(), String> {
    let done = check_writable(target)
        .and_then(|()| fs::rename(temp, target).map_err(|e| describe(target, &e)));
    if done.is_err() {
        // Best effort: the failure above is what matters.
        let _ = fs::remove_file(temp);
    }
    done
}

/// Replaces `path` with whatever `fill` writes; on any failure `path` is untouched.
pub fn write_atomic_with(
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), String> {
    check_writable(path)?;
    let temp = temp_beside(path);
    let written = (|| {
        let mut f = File::create(&temp)?;
        fill(&mut f)?;
        f.flush()?;
        f.sync_all()
    })();
    match written {
        Ok(()) => commit(&temp, path),
        Err(e) => {
            let _ = fs::remove_file(&temp);
            Err(describe(path, &e))
        }
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic_with(path, |f| f.write_all(bytes))
}

pub fn copy_atomic(from: &Path, to: &Path) -> Result<(), String> {
    let mut source = File::open(from).map_err(|e| describe(from, &e))?;
    write_atomic_with(to, |f| io::copy(&mut source, f).map(|_| ()))
}

/// `name.sfm.bak`, then `name.sfm.bak2`, `name.sfm.bak3`, ...
pub fn backup_path(path: &Path, n: u32) -> PathBuf {
    with_suffix(
        path,
        &if n <= 1 {
            ".bak".into()
        } else {
            format!(".bak{n}")
        },
    )
}

/// Copies the file at `path` (and its companions, each named by adding one of
/// `companions`) to `.bak`, moving older backups up and keeping `count` of them.
pub fn rotate_backups(path: &Path, companions: &[&str], count: u32) -> Result<(), String> {
    if count == 0 || !path.is_file() {
        return Ok(());
    }
    let move_over = |from: &Path, to: &Path| -> Result<(), String> {
        if from.is_file() {
            check_writable(to)?;
            fs::rename(from, to).map_err(|e| describe(to, &e))
        } else if to.is_file() {
            fs::remove_file(to).map_err(|e| describe(to, &e))
        } else {
            Ok(())
        }
    };
    for n in (2..=count).rev() {
        let (from, to) = (backup_path(path, n - 1), backup_path(path, n));
        if from.is_file() {
            move_over(&from, &to)?;
            for companion in companions {
                move_over(&with_suffix(&from, companion), &with_suffix(&to, companion))?;
            }
        }
    }
    let first = backup_path(path, 1);
    copy_atomic(path, &first)?;
    for companion in companions {
        let beside = with_suffix(path, companion);
        let beside_backup = with_suffix(&first, companion);
        if beside.is_file() {
            copy_atomic(&beside, &beside_backup)?;
        } else if beside_backup.is_file() {
            fs::remove_file(&beside_backup).map_err(|e| describe(&beside_backup, &e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod test_dir {
    use std::path::PathBuf;

    /// A folder under the system temporary directory, removed when dropped.
    pub struct TestDir(pub PathBuf);

    impl TestDir {
        pub fn new(name: &str) -> TestDir {
            // Two tests of one name may run side by side.
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "stressfield-test-{name}-{}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap_or_else(|e| panic!("{e}"));
            TestDir(p)
        }
        pub fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
        pub fn names(&self) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&self.0)
                .map(|d| {
                    d.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            v.sort();
            v
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            for e in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
                if let Ok(m) = e.metadata() {
                    let mut p = m.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    p.set_readonly(false);
                    let _ = std::fs::set_permissions(e.path(), p);
                }
            }
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_dir::TestDir;
    use super::*;

    #[test]
    fn a_write_that_fails_midway_leaves_the_old_file() {
        let d = TestDir::new("atomic-fail");
        let p = d.path("a.txt");
        assert_eq!(write_atomic(&p, b"old"), Ok(()));
        let e = write_atomic_with(&p, |f| {
            f.write_all(b"half of the new")?;
            Err(io::Error::other("disk full"))
        });
        assert!(e.is_err_and(|e| e.contains("disk full")));
        assert_eq!(fs::read(&p).ok().as_deref(), Some(&b"old"[..]));
        assert_eq!(d.names(), ["a.txt"]);
    }

    #[test]
    fn a_read_only_target_is_refused() {
        let d = TestDir::new("atomic-readonly");
        let p = d.path("a.txt");
        assert_eq!(write_atomic(&p, b"old"), Ok(()));
        if let Ok(m) = fs::metadata(&p) {
            let mut perm = m.permissions();
            perm.set_readonly(true);
            let _ = fs::set_permissions(&p, perm);
        }
        assert!(write_atomic(&p, b"new").is_err_and(|e| e.contains("read-only")));
        assert_eq!(fs::read(&p).ok().as_deref(), Some(&b"old"[..]));
        assert_eq!(d.names(), ["a.txt"]);
    }

    #[test]
    fn a_folder_that_cannot_be_written_gives_a_message() {
        let d = TestDir::new("atomic-nofolder");
        assert!(write_atomic(&d.path("missing").join("a.txt"), b"x").is_err());
    }

    #[test]
    fn backups_rotate_and_keep_the_count() {
        let d = TestDir::new("backups");
        let p = d.path("m.sfm");
        for i in 0..5 {
            assert_eq!(rotate_backups(&p, &[".results"], 3), Ok(()));
            assert_eq!(write_atomic(&p, format!("v{i}").as_bytes()), Ok(()));
            assert_eq!(
                write_atomic(&with_suffix(&p, ".results"), format!("r{i}").as_bytes()),
                Ok(())
            );
        }
        let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
        assert_eq!(read(backup_path(&p, 1)), "v3");
        assert_eq!(read(backup_path(&p, 2)), "v2");
        assert_eq!(read(backup_path(&p, 3)), "v1");
        assert_eq!(read(with_suffix(&backup_path(&p, 2), ".results")), "r2");
        assert!(!backup_path(&p, 4).exists());
        assert_eq!(
            rotate_backups(&d.path("none.sfm"), &[".results"], 3),
            Ok(())
        );
    }
}
