//! Reading limits, and which files an `INCLUDE` may open.

use std::fmt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;

/// Which files the `*INCLUDE` statements of a deck may open. Paths are resolved
/// as text, before the file system or the network is touched.
#[derive(Clone, Default)]
pub enum IncludePolicy {
    /// Only files inside the folder of the top-level deck, or below it.
    #[default]
    DeckFolder,
    /// The deck's folder, and these.
    Folders(Vec<PathBuf>),
    /// Any path, network shares included. For decks the user trusts.
    Anywhere,
    /// Follow no include.
    Nothing,
    /// The caller decides, given the absolute path with `.` and `..` resolved.
    Custom(Arc<dyn Fn(&Path) -> bool + Send + Sync>),
}

impl fmt::Debug for IncludePolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IncludePolicy::DeckFolder => f.write_str("DeckFolder"),
            IncludePolicy::Folders(v) => f.debug_tuple("Folders").field(v).finish(),
            IncludePolicy::Anywhere => f.write_str("Anywhere"),
            IncludePolicy::Nothing => f.write_str("Nothing"),
            IncludePolicy::Custom(_) => f.write_str("Custom"),
        }
    }
}

/// Limits on what a deck may make the reader do.
#[derive(Clone, Debug)]
pub struct ReadOptions {
    pub includes: IncludePolicy,
    /// Files open inside one another.
    pub max_include_depth: usize,
    /// Includes followed in one deck, repeats counted.
    pub max_include_files: usize,
    /// Bytes read over the deck and all its includes, repeats counted.
    pub max_deck_bytes: u64,
    /// Entries a deck may generate beyond what it spells out: ids of
    /// `GENERATE` ranges, members taken from named sets, and what is carried
    /// from step to step. Eight per deck line are allowed on top.
    pub max_generated: usize,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions {
            includes: IncludePolicy::DeckFolder,
            max_include_depth: 16,
            max_include_files: 10_000,
            max_deck_bytes: 2 << 30,
            max_generated: 20_000_000,
        }
    }
}

/// `path` made absolute without consulting the file system.
fn absolute(path: &Path) -> PathBuf {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    normalize(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Removes `.` and resolves `..` as text; `..` never climbs above the root.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c.as_os_str().to_str() {
            Some(".") => {}
            Some("..") => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            _ => out.push(c.as_os_str()),
        }
    }
    out
}

/// Comparable form of a path, one entry per component.
fn key(path: &Path) -> Vec<String> {
    path.components()
        .map(|c| {
            let text = match c {
                Component::Prefix(p) => match p.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", d as char),
                    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                        format!(
                            r"\\{}\{}",
                            server.to_string_lossy(),
                            share.to_string_lossy()
                        )
                    }
                    _ => p.as_os_str().to_string_lossy().into_owned(),
                },
                other => other.as_os_str().to_string_lossy().into_owned(),
            };
            if cfg!(windows) {
                text.to_lowercase()
            } else {
                text
            }
        })
        .collect()
}

fn is_device_name(component: &str) -> bool {
    let stem = component
        .split(['.', ':'])
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.ends_with(|c: char| c.is_ascii_digit()))
}

/// The folder includes are confined to.
pub(crate) struct Guard<'a> {
    policy: &'a IncludePolicy,
    root: PathBuf,
}

impl<'a> Guard<'a> {
    pub(crate) fn new(deck: &Path, policy: &'a IncludePolicy) -> Guard<'a> {
        Guard {
            policy,
            root: absolute(deck.parent().unwrap_or_else(|| Path::new(""))),
        }
    }

    /// The top-level deck's folder.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The file `target` names when written in a file of folder `here`, or why
    /// it may not be opened.
    pub(crate) fn resolve(&self, here: &Path, target: &str) -> Result<PathBuf, String> {
        if target.contains('\0') {
            return Err("the file name holds a null character".into());
        }
        let network = target.starts_with(['\\', '/']) && target[1..].starts_with(['\\', '/']);
        let path = normalize(&absolute(here).join(target));
        let refuse = |why: &str| Err(format!("refused to open '{target}': {why}"));
        let inside = |folder: &Path| key(&path).starts_with(&key(folder));
        let allowed = match self.policy {
            IncludePolicy::Anywhere => return Ok(path),
            IncludePolicy::Nothing => return refuse("includes are switched off"),
            IncludePolicy::Custom(allow) => {
                return if allow(&path) {
                    Ok(path)
                } else {
                    refuse("not an allowed target")
                }
            }
            IncludePolicy::DeckFolder => inside(&self.root),
            IncludePolicy::Folders(more) => {
                inside(&self.root) || more.iter().any(|f| inside(&absolute(f)))
            }
        };
        if !allowed {
            let other_drive = key(&path).first() != key(&self.root).first();
            return refuse(if network {
                "it is a network (UNC) path outside the deck's folder"
            } else if other_drive {
                "it is on another drive than the deck's folder"
            } else {
                "it is outside the deck's folder"
            });
        }
        let below = path.components().skip(self.root.components().count());
        if cfg!(windows)
            && below
                .into_iter()
                .any(|c| is_device_name(&c.as_os_str().to_string_lossy()))
        {
            return refuse("it names a device");
        }
        Ok(path)
    }
}
