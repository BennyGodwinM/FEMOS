//! Where the Gmsh program is. The rule is the solvers' one (`docs/SOLVERS.md`):
//! a configured path, else folders the user named, `FEMOS_SOLVERS` and
//! `solvers` beside the running program. Parent folders and `PATH` only when
//! asked for.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment variable naming a `solvers` folder to look in.
pub const SOLVERS_ENV: &str = "FEMOS_SOLVERS";
/// Its name before the product was renamed; used when the new one is not set.
pub const OLD_SOLVERS_ENV: &str = "STRESSFIELD_SOLVERS";

/// The new variable wins; an empty one counts as not set.
fn solvers_variable(read: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    [SOLVERS_ENV, OLD_SOLVERS_ENV]
        .into_iter()
        .filter_map(read)
        .find(|v| !v.is_empty())
}

const NAMES: [&str; 2] = ["gmsh.exe", "gmsh"];

#[derive(Clone, Debug)]
pub struct FindConfig {
    /// The program to run. When set, nothing else is searched.
    pub executable: Option<PathBuf>,
    /// Folders named by the user (the folder and its `gmsh` subfolder).
    pub search_dirs: Vec<PathBuf>,
    pub search_standard: bool,
    pub search_parents: bool,
    pub search_path: bool,
}

impl Default for FindConfig {
    fn default() -> Self {
        FindConfig {
            executable: None,
            search_dirs: Vec::new(),
            search_standard: true,
            search_parents: false,
            search_path: false,
        }
    }
}

/// How the program was found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    Configured,
    Named,
    Environment,
    BesideProgram,
    Parent,
    Path,
}

impl How {
    pub fn text(self) -> &'static str {
        match self {
            How::Configured => "path set in Preferences",
            How::Named => "folder given on the command line",
            How::Environment => "FEMOS_SOLVERS",
            How::BesideProgram => "solvers folder beside FEMOS",
            How::Parent => "a parent folder",
            How::Path => "PATH",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub how: How,
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn in_folder(dir: &Path) -> Option<PathBuf> {
    [dir.to_path_buf(), dir.join("gmsh")]
        .iter()
        .flat_map(|d| NAMES.iter().map(|n| d.join(n)))
        .find(|p| p.is_file())
}

/// The program to run as an absolute path, or where it was looked for.
pub fn find(config: &FindConfig) -> Result<Found, String> {
    let program = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let environment = solvers_variable(|name| std::env::var_os(name));
    find_from(
        config,
        program.as_deref(),
        environment.map(PathBuf::from).as_deref(),
    )
}

/// [`find`] with the program's folder and the environment given.
pub(crate) fn find_from(
    config: &FindConfig,
    program: Option<&Path>,
    environment: Option<&Path>,
) -> Result<Found, String> {
    let found = |path: PathBuf, how| {
        Ok(Found {
            path: absolute(&path),
            how,
        })
    };
    if let Some(path) = &config.executable {
        return if path.is_file() {
            found(path.clone(), How::Configured)
        } else {
            Err(format!(
                "the configured Gmsh program {} does not exist",
                path.display()
            ))
        };
    }
    let mut dirs: Vec<(PathBuf, How)> = config
        .search_dirs
        .iter()
        .map(|d| (d.clone(), How::Named))
        .collect();
    if config.search_standard {
        dirs.extend(environment.map(|d| (d.to_path_buf(), How::Environment)));
        dirs.extend(program.map(|d| (d.join("solvers"), How::BesideProgram)));
    }
    if config.search_parents {
        let here = std::env::current_dir().ok();
        for start in program
            .map(Path::to_path_buf)
            .into_iter()
            .chain(here)
            .collect::<Vec<_>>()
        {
            dirs.extend(start.ancestors().map(|a| (a.join("solvers"), How::Parent)));
        }
    }
    for (dir, how) in &dirs {
        if let Some(path) = in_folder(dir) {
            return found(path, *how);
        }
    }
    if config.search_path {
        for folder in std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths)
        {
            if let Some(path) = NAMES.iter().map(|n| folder.join(n)).find(|p| p.is_file()) {
                return found(path, How::Path);
            }
        }
    }
    let places: Vec<String> = dirs
        .iter()
        .map(|(d, _)| d.display().to_string())
        .take(6)
        .collect();
    Err(format!(
        "Gmsh was not found. Put gmsh.exe in a folder named gmsh inside the solvers folder beside \
         FEMOS, or set its path in Preferences > Solvers. Looked in: {}",
        if places.is_empty() {
            "no folder".to_string()
        } else {
            places.join(", ")
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sf_gmsh_find_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn put(dir: &Path) {
        std::fs::create_dir_all(dir).ok();
        std::fs::write(dir.join("gmsh.exe"), b"x").ok();
    }

    #[test]
    fn the_old_solvers_variable_is_honoured_and_the_new_one_wins() {
        let env = |new: &str, old: &str| {
            solvers_variable(|name| {
                Some(OsString::from(if name == SOLVERS_ENV { new } else { old }))
            })
        };
        assert_eq!(env("a", "b"), Some(OsString::from("a")));
        assert_eq!(env("", "b"), Some(OsString::from("b")));
        assert_eq!(env("", ""), None);
    }

    #[test]
    fn default_search_leaves_path_and_parents_alone() {
        let root = folder("default é x");
        // A planted program in a parent `solvers` folder and nowhere allowed.
        put(&root.join("solvers").join("gmsh"));
        let program = root.join("a").join("b");
        std::fs::create_dir_all(&program).ok();
        let config = FindConfig::default();
        assert!(!config.search_path && !config.search_parents);
        assert!(find_from(&config, Some(&program), None).is_err());
        let parents = FindConfig {
            search_parents: true,
            ..FindConfig::default()
        };
        assert_eq!(
            find_from(&parents, Some(&program), None).map(|f| f.how),
            Ok(How::Parent)
        );
        // Beside the program, and the environment first.
        put(&program.join("solvers").join("gmsh"));
        assert_eq!(
            find_from(&config, Some(&program), None).map(|f| f.how),
            Ok(How::BesideProgram)
        );
        put(&root.join("env folder é"));
        let f = find_from(&config, Some(&program), Some(&root.join("env folder é")));
        assert_eq!(f.map(|f| f.how), Ok(How::Environment));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_configured_path_is_the_only_one() {
        let config = FindConfig {
            executable: Some(PathBuf::from("nowhere/gmsh.exe")),
            ..FindConfig::default()
        };
        assert!(find(&config).is_err());
    }
}
