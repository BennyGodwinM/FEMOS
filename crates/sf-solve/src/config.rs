//! Where a solver is and how it is started.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::SolverDef;

/// Environment variable naming a `solvers` folder to look in.
pub const SOLVERS_ENV: &str = "STRESSFIELD_SOLVERS";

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
    /// Also look in `STRESSFIELD_SOLVERS` and in `solvers` folders beside the
    /// program and above the current folder.
    pub search_standard: bool,
    /// Finally look on `PATH`.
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
            search_path: true,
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

fn standard_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::var_os(SOLVERS_ENV).filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(dir));
    }
    let program = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    for start in program.into_iter().chain(std::env::current_dir().ok()) {
        out.extend(start.ancestors().map(|a| a.join("solvers")));
    }
    out
}

/// The executable to run, as an absolute path, or a message saying where it
/// was looked for.
pub fn find_executable(def: &SolverDef, config: &SolverConfig) -> Result<PathBuf, String> {
    if let Some(path) = &config.executable {
        let path = absolute(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "the configured {} executable {} does not exist",
                def.name,
                path.display()
            ))
        };
    }
    let names: Vec<&str> = if config.executable_names.is_empty() {
        def.executable_names.to_vec()
    } else {
        config.executable_names.iter().map(String::as_str).collect()
    };
    let mut dirs = config.search_dirs.clone();
    if config.search_standard {
        dirs.extend(standard_dirs());
    }
    for dir in &dirs {
        for folder in [dir.clone(), dir.join(def.key)] {
            if let Some(found) = names.iter().map(|n| folder.join(n)).find(|p| p.is_file()) {
                return Ok(absolute(&found));
            }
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
        "no {} executable found (looked for {} in the configured folders, `solvers` folders and PATH)",
        def.name,
        names.join(", ")
    ))
}
