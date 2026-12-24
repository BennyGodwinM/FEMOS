//! Where a solver is and how it is started.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::SolverDef;

/// Environment variable naming a `solvers` folder to look in.
pub const SOLVERS_ENV: &str = "FEMOS_SOLVERS";
/// Its name before the product was renamed; used when the new one is not set.
pub const OLD_SOLVERS_ENV: &str = "STRESSFIELD_SOLVERS";

/// The folder to use given both variables (the new one wins) and what to tell
/// the user when the old one is set.
pub fn choose_solvers_env(
    new: Option<OsString>,
    old: Option<OsString>,
) -> (Option<PathBuf>, Option<String>) {
    let set = |v: Option<OsString>| v.filter(|v| !v.is_empty()).map(PathBuf::from);
    match (set(new), set(old)) {
        (Some(new), Some(_)) => (
            Some(new),
            Some(format!(
                "{SOLVERS_ENV} and {OLD_SOLVERS_ENV} are both set: {SOLVERS_ENV} is used."
            )),
        ),
        (None, Some(old)) => (
            Some(old),
            Some(format!(
                "Solvers folder taken from {OLD_SOLVERS_ENV}, which is still honoured; its new name is {SOLVERS_ENV}."
            )),
        ),
        (new, None) => (new, None),
    }
}

/// [`choose_solvers_env`] for this process.
pub fn solvers_env() -> (Option<PathBuf>, Option<String>) {
    choose_solvers_env(
        std::env::var_os(SOLVERS_ENV),
        std::env::var_os(OLD_SOLVERS_ENV),
    )
}

/// The user's settings for one solver. The default finds a bundled executable.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SolverConfig {
    /// Solver key; empty takes it from the analysis.
    pub key: String,
    /// The executable to run. When set, nothing else is searched.
    pub executable: Option<PathBuf>,
    /// File names to look for; empty uses [`SolverDef::executable_names`].
    pub executable_names: Vec<String>,
    /// Folders looked in first (the folder itself and its `<key>` subfolder).
    pub search_dirs: Vec<PathBuf>,
    /// Also look in `FEMOS_SOLVERS` and in the `solvers` folder beside
    /// the running executable.
    pub search_standard: bool,
    /// Also look in `solvers` folders in every parent of the running
    /// executable and of the current folder. Off unless asked for: a program
    /// found that way is not one the user chose.
    pub search_parents: bool,
    /// Finally look on `PATH`. Off unless asked for.
    pub search_path: bool,
    /// Command line replacing [`SolverDef::arguments`]; `{job}` is the job name.
    pub arguments: Option<Vec<String>>,
    /// Added after the command line.
    pub extra_args: Vec<String>,
    /// Environment variables set for the run. Method choices are applied on top.
    pub env: BTreeMap<String, String>,
    /// The run is stopped after this long; `None` waits for ever.
    pub timeout_seconds: Option<f64>,
}

impl Default for SolverConfig {
    fn default() -> Self {
        SolverConfig {
            key: String::new(),
            executable: None,
            executable_names: Vec::new(),
            search_dirs: Vec::new(),
            search_standard: true,
            search_parents: false,
            search_path: false,
            arguments: None,
            extra_args: Vec::new(),
            env: BTreeMap::new(),
            timeout_seconds: None,
        }
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn program_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

fn standard_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    out.extend(solvers_env().0);
    out.extend(program_dir().map(|d| d.join("solvers")));
    out
}

fn parent_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for start in program_dir()
        .into_iter()
        .chain(std::env::current_dir().ok())
    {
        out.extend(start.ancestors().map(|a| a.join("solvers")));
    }
    out
}

/// `%VARIABLE%/rest` with the variable of the environment put in.
fn expand(name: &str) -> Option<PathBuf> {
    let (variable, rest) = name.strip_prefix('%')?.split_once("%/")?;
    Some(PathBuf::from(std::env::var_os(variable)?).join(rest))
}

/// The executable to run, as an absolute path, or a message saying where it
/// was looked for.
pub fn find_executable(def: &SolverDef, config: &SolverConfig) -> Result<PathBuf, String> {
    find_named(def.name, def.key, def.executable_names, config)
}

/// [`find_executable`] for a program without a [`SolverDef`].
pub fn find_named(
    name: &str,
    key: &str,
    executable_names: &[&str],
    config: &SolverConfig,
) -> Result<PathBuf, String> {
    if let Some(path) = &config.executable {
        let path = absolute(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "the configured {} executable {} does not exist",
                name,
                path.display()
            ))
        };
    }
    let names: Vec<&str> = if config.executable_names.is_empty() {
        executable_names.to_vec()
    } else {
        config.executable_names.iter().map(String::as_str).collect()
    };
    let mut dirs = config.search_dirs.clone();
    if config.search_standard {
        dirs.extend(standard_dirs());
    }
    if config.search_parents {
        dirs.extend(parent_dirs());
    }
    for dir in &dirs {
        for folder in [dir.clone(), dir.join(key)] {
            if let Some(found) = names.iter().map(|n| folder.join(n)).find(|p| p.is_file()) {
                return Ok(absolute(&found));
            }
        }
    }
    // A name that starts with %VARIABLE% is the default installation of a
    // program the user installs.
    if config.search_standard {
        if let Some(found) = names.iter().filter_map(|n| expand(n)).find(|p| p.is_file()) {
            return Ok(absolute(&found));
        }
    }
    if config.search_path {
        if let Some(path) = std::env::var_os("PATH") {
            for folder in std::env::split_paths(&path) {
                if let Some(found) = names.iter().map(|n| folder.join(n)).find(|p| p.is_file()) {
                    return Ok(absolute(&found));
                }
            }
        }
    }
    Err(format!(
        "no {} executable found (looked for {} in the folders configured for the search)",
        name,
        names.join(", ")
    ))
}
