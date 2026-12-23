//! A look through a deck's include statements before the reader follows them.
//! An include may name a network share (`\\server\...`), which makes Windows
//! sign in to that server, or any file on the computer. Unless allowed in the
//! settings, only files inside the deck's own folder tree are accepted.
//!
//! The reader crates resolve includes themselves and offer no hook, so this
//! repeats their rules (`sf-nastran/src/deck.rs`, `sf-calculix/src/deck.rs`).
//! Targets are judged by their text before anything touches the file system,
//! because even asking whether a network file exists contacts the server.
//! `..` is worked out from the text too: what matters is where it ends up.

use crate::interop::Format;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};

const DEEPEST: usize = 33;
const MOST_FILES: usize = 10_000;

/// A path as drive and names, with `.` and `..` worked out. `None` when it
/// climbs above its start.
#[derive(Debug, PartialEq)]
struct Plain {
    /// Drive letter or `server\share`, upper case; empty for a relative path.
    drive: String,
    rooted: bool,
    names: Vec<OsString>,
}

fn plain(p: &Path) -> Option<Plain> {
    let mut out = Plain {
        drive: String::new(),
        rooted: false,
        names: Vec::new(),
    };
    for c in p.components() {
        match c {
            Component::Prefix(x) => {
                out.drive = match x.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                        format!("{}:", char::from(d).to_ascii_uppercase())
                    }
                    Prefix::UNC(s, h) | Prefix::VerbatimUNC(s, h) => {
                        format!(r"\\{}\{}", s.to_string_lossy(), h.to_string_lossy()).to_uppercase()
                    }
                    _ => x.as_os_str().to_string_lossy().to_uppercase(),
                }
            }
            Component::RootDir => out.rooted = true,
            Component::CurDir => {}
            Component::ParentDir => {
                out.names.pop()?;
            }
            Component::Normal(n) => out.names.push(n.to_os_string()),
        }
    }
    Some(out)
}

fn same_name(a: &OsString, b: &OsString) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// `p` made absolute by its text alone (no file or server is looked at).
fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Whether `target` (already joined to its including file's folder) stays in
/// `root`. Both absolute; anything that cannot be worked out is outside.
fn inside(root: &Path, target: &Path) -> bool {
    let (Some(r), Some(t)) = (plain(root), plain(&absolute(target))) else {
        return false;
    };
    r.drive == t.drive
        && r.rooted == t.rooted
        && t.names.len() > r.names.len()
        && r.names.iter().zip(&t.names).all(|(a, b)| same_name(a, b))
}

fn nastran_rest(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let head = t.get(..7)?;
    let rest = &t[7..];
    (head.eq_ignore_ascii_case("INCLUDE") && rest.starts_with([' ', '\t', '\'', '"']))
        .then(|| rest.trim())
}

/// The file named at `lines[start]`, which may run over several lines.
fn nastran_target(lines: &[&str], start: usize) -> Option<String> {
    let mut rest = nastran_rest(lines.get(start)?)?.to_string();
    let mut used = 1;
    if rest.is_empty() {
        rest = lines.get(start + used)?.trim().to_string();
        used += 1;
    }
    match rest.chars().next() {
        Some(quote @ ('\'' | '"')) => {
            let mut body = rest[1..].to_string();
            loop {
                if let Some(end) = body.find(quote) {
                    body.truncate(end);
                    return Some(body);
                }
                body = body.trim_end().to_string();
                body.push_str(lines.get(start + used)?.trim());
                used += 1;
            }
        }
        _ => Some(rest.split('$').next().unwrap_or("").trim().to_string()),
    }
}

fn calculix_target(line: &str) -> Option<String> {
    let t = line.trim();
    if !t.starts_with('*') || t.starts_with("**") {
        return None;
    }
    let normal = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_uppercase()
    };
    let mut parts = t.trim_start_matches('*').split(',');
    if normal(parts.next().unwrap_or("")) != "INCLUDE" {
        return None;
    }
    parts
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| normal(k) == "INPUT")
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
}

/// The targets one deck file includes, as written.
fn targets(text: &str, format: Format) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    match format {
        Format::Nastran => (0..lines.len())
            .filter_map(|i| nastran_target(&lines, i))
            .collect(),
        Format::CalculiX => lines.iter().filter_map(|l| calculix_target(l)).collect(),
    }
}

/// Refuses the deck when an include, at any depth, leaves its folder tree.
/// With `allow` nothing is checked.
pub fn check(deck: &Path, format: Format, allow: bool) -> Result<(), String> {
    if allow {
        return Ok(());
    }
    // A deck named relatively ("..\decks\main.bdf") still has one real folder.
    let deck = absolute(deck);
    let root = deck.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut blocked = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut queue = vec![(deck, 0)];
    while let Some((file, depth)) = queue.pop() {
        if depth > DEEPEST || seen.len() > MOST_FILES || !seen.insert(file.clone()) {
            continue;
        }
        // A file that cannot be read is left for the reader to report.
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let here = file.parent().map(Path::to_path_buf).unwrap_or_default();
        for name in targets(&String::from_utf8_lossy(&bytes), format) {
            let mut child = here.join(&name);
            if !inside(&root, &child) {
                blocked.insert(name);
                continue;
            }
            if format == Format::CalculiX && !child.exists() {
                child = root.join(&name);
                if !inside(&root, &child) {
                    blocked.insert(name);
                    continue;
                }
            }
            queue.push((child, depth + 1));
        }
    }
    if blocked.is_empty() {
        return Ok(());
    }
    let list: Vec<PathBuf> = blocked.iter().take(5).map(PathBuf::from).collect();
    let list: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
    let more = blocked.len().saturating_sub(list.len());
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    Err(format!(
        "blocked include(s) outside the deck's folder tree: {}{more}. If you trust this deck, turn on \
         \"Allow includes outside the deck's folder tree\" in Preferences > Safety",
        list.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safeio::test_dir::TestDir;

    fn refused(d: &TestDir, format: Format, line: &str) -> bool {
        let deck = d.path("main.bdf");
        std::fs::write(&deck, format!("{line}\n")).unwrap_or_else(|e| panic!("{e}"));
        check(&deck, format, false).is_err()
    }

    #[test]
    fn shares_and_paths_outside_the_folder_are_refused() {
        let d = TestDir::new("includes");
        for line in [
            r"INCLUDE '\\server\share\x.bdf'",
            "include '//server/share/x.bdf'",
            r"INCLUDE \\server\share\x.bdf",
            "INCLUDE '\\\\server\\sha\nre\\x.bdf'",
            r"INCLUDE '\\?\UNC\server\share\x.bdf'",
            r"INCLUDE 'Q:\x.bdf'",
            r"INCLUDE '\windows\x.bdf'",
            r"INCLUDE '..\x.bdf'",
            r"INCLUDE 'sub\..\..\x.bdf'",
        ] {
            assert!(refused(&d, Format::Nastran, line), "{line}");
        }
        for line in [
            r"*INCLUDE, INPUT=\\server\share\x.inp",
            "* include , input = \"//server/share/x.inp\"",
        ] {
            assert!(refused(&d, Format::CalculiX, line), "{line}");
        }
        let deck = d.path("main.bdf");
        assert_eq!(check(&deck, Format::CalculiX, true), Ok(()));
    }

    #[test]
    fn dot_dot_is_allowed_while_it_stays_in_the_decks_tree() {
        let d = TestDir::new("includes-dots");
        for folder in ["model/parts/wing", "model/common"] {
            std::fs::create_dir_all(d.path(folder)).unwrap_or_else(|e| panic!("{e}"));
        }
        let write = |name: &str, text: &str| {
            std::fs::write(d.path(name), text).unwrap_or_else(|e| panic!("{e}"))
        };
        write("model/common/mat.bdf", "$ materials\n");
        write(
            "model/parts/wing/w.bdf",
            "INCLUDE '..\\..\\common\\mat.bdf'\n",
        );
        write("model/main.bdf", "INCLUDE 'parts/../parts/wing/w.bdf'\n");
        let deck = d.path("model").join("main.bdf");
        assert_eq!(check(&deck, Format::Nastran, false), Ok(()));
        // The same deck named through `..`, as on a command line.
        let around = d.path("model").join("common").join("..").join("main.bdf");
        assert_eq!(check(&around, Format::Nastran, false), Ok(()));
        // One step too far, from a file two folders down.
        write("model/parts/wing/w.bdf", "INCLUDE '..\\..\\..\\x.bdf'\n");
        assert!(check(&deck, Format::Nastran, false).is_err());
        assert_eq!(check(&deck, Format::Nastran, true), Ok(()));
    }

    #[test]
    fn a_relative_include_is_allowed_and_followed() {
        let d = TestDir::new("includes-ok");
        std::fs::create_dir_all(d.path("sub")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(d.path("sub").join("a.bdf"), "GRID,1,,0.,0.,0.\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!refused(&d, Format::Nastran, r"INCLUDE 'sub\a.bdf'"));
        assert!(!refused(&d, Format::CalculiX, "*INCLUDE, INPUT=sub/a.bdf"));
        // A share named by an included file is found too.
        std::fs::write(
            d.path("sub").join("a.bdf"),
            "INCLUDE '\\\\server\\share\\y.bdf'\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(refused(&d, Format::Nastran, r"INCLUDE 'sub\a.bdf'"));
    }
}
