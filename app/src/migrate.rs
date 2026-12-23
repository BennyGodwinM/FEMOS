//! The first start under the product's new name. What was kept under the old
//! one is copied to the new folders; nothing of the old one is moved, changed
//! or deleted.
//!
//! * `%APPDATA%`: everything (settings, scripts).
//! * `%LOCALAPPDATA%`: the recovery copies of sessions that are no longer
//!   running, so that unsaved work is still offered. Logs and crash reports
//!   stay where they are.
//!
//! Nothing happens once the new folder exists.

use std::fs;
use std::path::{Path, PathBuf};

/// The folder name under the old product name.
pub const OLD_FOLDER: &str = "Stressfield";
/// The folder name now.
pub const FOLDER: &str = "FEMOS";

/// One line for the message log.
#[derive(Debug, PartialEq)]
pub enum Note {
    Done(String),
    Failed(String),
}

/// Copies a folder, leaving links and the files of `skip` sessions behind.
fn copy_tree(from: &Path, to: &Path, skip: &[String]) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if skip.iter().any(|id| text.starts_with(&format!("{id}."))) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(&name), &[])?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// The recovery sessions in `dir` that are still running: their lock is held.
fn running_sessions(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".lock")?.to_string();
            let free = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(entry.path())
                .is_ok_and(|f| f.try_lock().is_ok());
            (!free).then_some(id)
        })
        .collect()
}

/// Builds `new` beside its place and renames it there, so that a copy which
/// fails half way leaves nothing and is tried again at the next start.
fn copy_into(new: &Path, fill: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    let mut name = new.as_os_str().to_owned();
    name.push(format!(".copying-{}", std::process::id()));
    let temp = PathBuf::from(name);
    let done = fill(&temp).and_then(|()| fs::rename(&temp, new));
    if done.is_err() {
        // Best effort: the failure itself is what gets reported.
        let _ = fs::remove_dir_all(&temp);
    }
    done
}

fn carry(from: &Path, new: &Path, what: &str, skip: &[String]) -> Option<Note> {
    let inside = from.strip_prefix(from.parent()?).ok()?.to_path_buf();
    // `from` is the old folder itself, or a folder inside it.
    let whole = inside.as_os_str() == OLD_FOLDER;
    if new.exists() || !from.is_dir() {
        return None;
    }
    let made = copy_into(new, |temp| {
        let to = if whole {
            temp.to_path_buf()
        } else {
            temp.join(&inside)
        };
        copy_tree(from, &to, skip)
    });
    Some(match made {
        Ok(()) => Note::Done(format!(
            "Copied your {what} from {} (the product's earlier name) to {}. The old folder is \
             left as it was.",
            from.display(),
            new.display()
        )),
        Err(e) => Note::Failed(format!(
            "Could not copy your {what} from {} to {}: {e}. The old folder is untouched.",
            from.display(),
            new.display()
        )),
    })
}

/// Carries over what exists under the old name. `appdata` and `local` are the
/// folders named by the variables of the same kind; `None` leaves that one.
pub fn first_start(appdata: Option<&Path>, local: Option<&Path>) -> Vec<Note> {
    let mut notes = Vec::new();
    if let Some(root) = appdata {
        notes.extend(carry(
            &root.join(OLD_FOLDER),
            &root.join(FOLDER),
            "settings and scripts",
            &[],
        ));
    }
    if let Some(root) = local {
        let recovery = root.join(OLD_FOLDER).join("recovery");
        let running = running_sessions(&recovery);
        notes.extend(carry(
            &recovery,
            &root.join(FOLDER),
            "recovery copies",
            &running,
        ));
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safeio::test_dir::TestDir;

    fn put(path: &Path, text: &str) {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn settings_and_recovery_copies_are_copied_once_and_the_old_ones_kept() {
        let d = TestDir::new("migrate");
        let (roaming, local) = (d.path("roaming"), d.path("local"));
        put(&roaming.join("Stressfield/settings.json"), "{\"a\":1}");
        put(&roaming.join("Stressfield/scripts/mine.rhai"), "print(1);");
        put(&local.join("Stressfield/recovery/dead.sfm"), "work");
        put(&local.join("Stressfield/recovery/dead.lock"), "");
        put(&local.join("Stressfield/recovery/live.sfm"), "in use");
        put(&local.join("Stressfield/logs/stressfield.log"), "old");
        let held = local.join("Stressfield/recovery/live.lock");
        put(&held, "");
        let running = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&held)
            .unwrap_or_else(|e| panic!("{e}"));
        running.try_lock().unwrap_or_else(|e| panic!("{e}"));

        let notes = first_start(Some(&roaming), Some(&local));
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes.iter().all(|n| matches!(n, Note::Done(_))),
            "{notes:?}"
        );
        assert_eq!(read(&roaming.join("FEMOS/settings.json")), "{\"a\":1}");
        assert_eq!(read(&roaming.join("FEMOS/scripts/mine.rhai")), "print(1);");
        assert_eq!(read(&local.join("FEMOS/recovery/dead.sfm")), "work");
        assert!(!local.join("FEMOS/recovery/live.sfm").exists());
        assert!(!local.join("FEMOS/logs").exists());
        assert_eq!(
            read(&roaming.join("Stressfield/settings.json")),
            "{\"a\":1}"
        );
        assert_eq!(read(&local.join("Stressfield/recovery/dead.sfm")), "work");

        // Once the new folder exists, the old one is not looked at again.
        put(&roaming.join("Stressfield/settings.json"), "{\"a\":2}");
        assert!(first_start(Some(&roaming), Some(&local)).is_empty());
        assert_eq!(read(&roaming.join("FEMOS/settings.json")), "{\"a\":1}");
    }

    #[test]
    fn nothing_to_carry_makes_nothing() {
        let d = TestDir::new("migrate-none");
        let root = d.path("roaming");
        assert!(first_start(Some(&root), Some(&root)).is_empty());
        assert!(!root.join(FOLDER).exists());
        assert!(first_start(None, None).is_empty());
    }
}
