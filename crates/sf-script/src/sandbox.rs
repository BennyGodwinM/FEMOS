//! Which files a script may touch. Paths are judged by their text first
//! (nothing outside the granted folders is even looked at), then the existing
//! part is resolved so that a junction or link cannot lead outside.

use std::path::{Component, Path, PathBuf, Prefix};

#[derive(Clone, Default, Debug)]
pub struct Grants {
    /// Folders (with everything below them) scripts may read and write.
    pub folders: Vec<PathBuf>,
    /// What a relative path is relative to.
    pub base: Option<PathBuf>,
    /// Whether network paths (`\\server\share`) may be used at all.
    pub allow_unc: bool,
    /// Extensions (without dot) that may not be written: programs and scripts
    /// Windows would run.
    pub blocked_extensions: Vec<String>,
    /// Files never written, such as the settings file.
    pub protected: Vec<PathBuf>,
}

/// The extensions blocked unless the settings say otherwise.
pub fn default_blocked_extensions() -> Vec<String> {
    [
        "exe", "dll", "com", "scr", "bat", "cmd", "ps1", "psm1", "vbs", "js", "wsf", "msi", "lnk",
        "reg", "sys", "hta",
    ]
    .map(String::from)
    .to_vec()
}

/// A path as drive and names with `.` and `..` worked out.
struct Plain {
    drive: String,
    unc: bool,
    names: Vec<String>,
}

fn plain(path: &Path) -> Result<Plain, String> {
    let mut out = Plain {
        drive: String::new(),
        unc: false,
        names: Vec::new(),
    };
    let mut rooted = false;
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    out.drive = char::from(d).to_ascii_uppercase().to_string()
                }
                Prefix::UNC(s, h) | Prefix::VerbatimUNC(s, h) => {
                    out.unc = true;
                    rooted = true;
                    out.drive =
                        format!(r"{}\{}", s.to_string_lossy(), h.to_string_lossy()).to_uppercase();
                }
                _ => return Err("device paths are not allowed".into()),
            },
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => {
                if out.names.pop().is_none() {
                    return Err("the path climbs above its drive".into());
                }
            }
            Component::Normal(n) => out.names.push(n.to_string_lossy().into_owned()),
        }
    }
    if !rooted || out.drive.is_empty() {
        return Err("the path is not a full path".into());
    }
    Ok(out)
}

fn device_name(name: &str) -> bool {
    let stem = name
        .split('.')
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

/// Names Windows would read as something other than what is written.
fn check_name(name: &str) -> Result<(), String> {
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(format!("'{name}': a name may not end in a dot or a space"));
    }
    if name.contains([':', '*', '?', '<', '>', '|', '"']) || name.chars().any(char::is_control) {
        return Err(format!("'{name}' is not a file name"));
    }
    if device_name(name) {
        return Err(format!("'{name}' is a device name"));
    }
    Ok(())
}

fn within(root: &Plain, p: &Plain) -> bool {
    root.drive == p.drive
        && root.unc == p.unc
        && p.names.len() >= root.names.len()
        && root
            .names
            .iter()
            .zip(&p.names)
            .all(|(a, b)| a.to_lowercase() == b.to_lowercase())
}

fn rebuild(p: &Plain) -> PathBuf {
    let mut s = if p.unc {
        format!(r"\\{}\", p.drive)
    } else {
        format!(r"{}:\", p.drive)
    };
    s.push_str(&p.names.join(r"\"));
    PathBuf::from(s)
}

impl Grants {
    /// The full path a script's `text` stands for, or why it is refused.
    pub fn resolve(&self, text: &str, write: bool) -> Result<PathBuf, String> {
        let refused = |why: String| format!("refused '{text}': {why}");
        if text.trim().is_empty() {
            return Err("an empty path".into());
        }
        let slashed = text.replace('/', r"\");
        if slashed.starts_with(r"\\?\")
            || slashed.starts_with(r"\\.\")
            || slashed.starts_with(r"\??\")
        {
            return Err(refused("device paths are not allowed".into()));
        }
        if slashed.starts_with(r"\\") && !self.allow_unc {
            return Err(refused(
                "network (UNC) paths are not allowed (Script settings)".into(),
            ));
        }
        let given = Path::new(&slashed);
        let first = given.components().next();
        let full = match first {
            Some(Component::Prefix(_)) if !given.has_root() => {
                return Err(refused("give a full path or a relative one".into()))
            }
            Some(Component::Prefix(_)) => given.to_path_buf(),
            Some(Component::RootDir) => return Err(refused("give the drive letter".into())),
            _ => match &self.base {
                Some(base) => base.join(given),
                None => {
                    return Err(refused(
                        "there is no folder to take a relative path from".into(),
                    ))
                }
            },
        };
        let p = plain(&full).map_err(refused)?;
        if p.unc && !self.allow_unc {
            return Err(refused(
                "network (UNC) paths are not allowed (Script settings)".into(),
            ));
        }
        for name in &p.names {
            check_name(name).map_err(refused)?;
        }
        let roots: Vec<(Plain, &PathBuf)> = self
            .folders
            .iter()
            .filter_map(|f| {
                std::path::absolute(f)
                    .ok()
                    .and_then(|a| plain(&a).ok())
                    .map(|x| (x, f))
            })
            .collect();
        let holding: Vec<&(Plain, &PathBuf)> =
            roots.iter().filter(|(r, _)| within(r, &p)).collect();
        if holding.is_empty() {
            return Err(refused(format!(
                "it is outside the folders scripts may use ({}). Add the folder under Script settings, or with --allow",
                self.list()
            )));
        }
        let out = rebuild(&p);
        if !p.unc
            && !stays_inside(
                &out,
                &holding.iter().map(|(_, f)| f.as_path()).collect::<Vec<_>>(),
            )
        {
            return Err(refused(
                "a link in it leads outside the allowed folders".into(),
            ));
        }
        if write {
            let extension = out
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if self
                .blocked_extensions
                .iter()
                .any(|b| b.trim_start_matches('.').eq_ignore_ascii_case(&extension))
            {
                return Err(refused(format!(
                    "scripts may not write .{extension} files (Script settings)"
                )));
            }
            let protected = self
                .protected
                .iter()
                .filter_map(|f| std::path::absolute(f).ok().and_then(|a| plain(&a).ok()));
            if protected
                .into_iter()
                .any(|x| within(&x, &p) && x.names.len() == p.names.len())
            {
                return Err(refused(
                    "this file belongs to the program's own settings".into(),
                ));
            }
        }
        Ok(out)
    }

    pub fn list(&self) -> String {
        if self.folders.is_empty() {
            return "none".into();
        }
        self.folders
            .iter()
            .map(|f| f.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Resolves the part of `path` that exists and checks it is still below one of
/// the granted folders. A granted folder that does not exist yet has no links.
fn stays_inside(path: &Path, roots: &[&Path]) -> bool {
    let Some(existing) = path.ancestors().find(|a| a.symlink_metadata().is_ok()) else {
        return true;
    };
    let real = existing.canonicalize();
    roots.iter().any(|root| match root.canonicalize() {
        Ok(root) => real.as_ref().is_ok_and(|r| {
            r.starts_with(&root)
                // The existing part may be an ancestor of the granted folder.
                || root.starts_with(r)
        }),
        Err(_) => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grants() -> Grants {
        Grants {
            folders: vec![PathBuf::from(r"C:\work\models")],
            base: Some(PathBuf::from(r"C:\work\models\a")),
            blocked_extensions: default_blocked_extensions(),
            protected: vec![PathBuf::from(r"C:\work\models\settings.json")],
            ..Grants::default()
        }
    }

    #[test]
    fn inside_is_allowed() {
        let g = grants();
        for p in [
            "x.txt",
            r"..\b\x.txt",
            r"c:\WORK\Models\x.txt",
            "./sub/x.csv",
        ] {
            assert!(g.resolve(p, true).is_ok(), "{p}: {:?}", g.resolve(p, true));
        }
    }

    #[test]
    fn escapes_shares_and_devices_are_refused() {
        let g = grants();
        for p in [
            r"..\..\x.txt",
            r"..\..\..\..\x.txt",
            r"C:\work\x.txt",
            r"C:\work\models2\x.txt",
            r"D:\work\models\x.txt",
            r"\\server\share\x.txt",
            "//server/share/x.txt",
            r"\\?\C:\work\models\x.txt",
            r"\windows\x.txt",
            "C:x.txt",
            "x.txt:stream",
            "nul",
            r"sub\com1.txt",
            r".. \x.txt",
            "run.exe",
            "run.BAT",
            r"C:\work\models\settings.json",
            "",
        ] {
            assert!(g.resolve(p, true).is_err(), "{p}");
        }
        assert!(
            g.resolve("run.exe", false).is_ok(),
            "reading is not running"
        );
    }
}
