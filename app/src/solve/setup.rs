//! What a run is made of, decided before anything is started: which program,
//! whether the user has allowed it, the deck, the checks and the job folder.

use crate::settings::Settings;
use sf_model::{Analysis, Model};
use sf_solve::{DeckText, Issue, JobSettings, Registry, SolverConfig, SolverDef, SOLVERS_ENV};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::Trusted;

/// A solver executable as it is on disk now.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub path: PathBuf,
    /// Where the search found it.
    pub how: How,
    pub size: u64,
    /// Seconds since 1970; 0 when the system does not say.
    pub modified: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    Configured,
    CommandLine,
    Environment,
    BesideProgram,
    Elsewhere,
}

impl How {
    pub fn text(self) -> &'static str {
        match self {
            How::Configured => "path set in Preferences",
            How::CommandLine => "--solvers folder",
            How::Environment => "STRESSFIELD_SOLVERS folder",
            How::BesideProgram => "solvers folder beside Stressfield",
            How::Elsewhere => "parent folder or PATH search",
        }
    }
    /// Named for this very run by whoever started it, so an unattended run may
    /// use it without a question.
    pub fn named_by_caller(self) -> bool {
        matches!(self, How::CommandLine | How::Environment)
    }
}

/// Splits extra arguments at spaces; double quotes keep a part together.
pub fn split_arguments(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut now = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !now.is_empty() {
                    out.push(std::mem::take(&mut now));
                    any = false;
                }
            }
            c => now.push(c),
        }
    }
    if any || !now.is_empty() {
        out.push(now);
    }
    out
}

fn environment_folder() -> Option<PathBuf> {
    std::env::var_os(SOLVERS_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn beside_program() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("solvers")))
}

/// How the solver `key` is found and started. Only the configured path, the
/// folders named on the command line or in the environment, and the `solvers`
/// folder beside the program are searched, unless the user asks for more.
pub fn solver_config(settings: &Settings, command_line: &[PathBuf], key: &str) -> SolverConfig {
    let entry = settings.solvers.iter().find(|e| e.key == key);
    let path = entry
        .map(|e| e.path.trim().trim_matches('"'))
        .filter(|p| !p.is_empty());
    let mut search_dirs = command_line.to_vec();
    search_dirs.extend(environment_folder());
    search_dirs.extend(beside_program());
    let elsewhere = settings.analysis.search_elsewhere;
    SolverConfig {
        key: key.to_string(),
        executable: path.map(PathBuf::from),
        search_dirs,
        // The named folders above are all the standard places.
        search_standard: false,
        search_parents: elsewhere,
        search_path: elsewhere,
        extra_args: entry
            .map(|e| split_arguments(&e.extra_args))
            .unwrap_or_default(),
        timeout_seconds: (settings.analysis.timeout_seconds > 0)
            .then(|| f64::from(settings.analysis.timeout_seconds)),
        ..SolverConfig::default()
    }
}

/// Size and modification time, which with the path identify a program.
pub fn stamp(path: &Path) -> Result<(u64, u64), String> {
    let m = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let modified = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Ok((m.len(), modified))
}

/// The executable that would be run now.
pub fn locate(
    settings: &Settings,
    command_line: &[PathBuf],
    def: &SolverDef,
) -> Result<Found, String> {
    let config = solver_config(settings, command_line, def.key);
    let path = sf_solve::find_executable(def, &config).map_err(|e| {
        if config.executable.is_some() {
            e
        } else {
            let mut places = String::from("the solvers folder beside Stressfield");
            if !command_line.is_empty() || environment_folder().is_some() {
                places.push_str(", the named solver folders");
            }
            if settings.analysis.search_elsewhere {
                places.push_str(", parent folders, PATH");
            }
            format!(
                "no {} executable found in {places}. Set its path in Preferences > Solvers.",
                def.name
            )
        }
    })?;
    let inside = |dir: &Path| std::path::absolute(dir).is_ok_and(|d| path.starts_with(d));
    let how = if config.executable.is_some() {
        How::Configured
    } else if command_line.iter().any(|d| inside(d)) {
        How::CommandLine
    } else if environment_folder().is_some_and(|d| inside(&d)) {
        How::Environment
    } else if beside_program().is_some_and(|d| inside(&d)) {
        How::BesideProgram
    } else {
        How::Elsewhere
    };
    let (size, modified) = stamp(&path)?;
    Ok(Found {
        path,
        how,
        size,
        modified,
    })
}

impl Trusted {
    pub fn of(found: &Found) -> Trusted {
        Trusted {
            path: found.path.display().to_string(),
            size: found.size,
            modified: found.modified,
        }
    }
}

/// Whether the user has already allowed this very program. Windows paths are
/// compared without regard to case.
pub fn is_trusted(list: &[Trusted], found: &Found) -> bool {
    let now = Trusted::of(found);
    list.iter().any(|t| {
        t.size == now.size
            && t.modified == now.modified
            && t.path.to_lowercase() == now.path.to_lowercase()
    })
}

/// Remembers the user's yes, replacing what was known about that path.
pub fn trust(list: &mut Vec<Trusted>, found: &Found) {
    let now = Trusted::of(found);
    list.retain(|t| t.path.to_lowercase() != now.path.to_lowercase());
    list.push(now);
}

/// The job settings of an analysis, without folder and name.
pub fn job_settings(settings: &Settings, analysis: &Analysis) -> JobSettings {
    let mut calculix = settings.export.calculix.options();
    // Reference and mass-only nodes get their results from the DAT file.
    calculix.print_dat = true;
    let mut solution = analysis.solution.clone();
    solution
        .quadratic_shells
        .get_or_insert(settings.analysis.quadratic_shells);
    JobSettings {
        keep_scratch: settings.analysis.keep_solver_files,
        solution,
        nastran: settings.export.nastran.options(),
        calculix,
        checks: settings.analysis.checks,
        ..JobSettings::default()
    }
}

/// The deck exactly as a job would write it.
pub fn deck(
    registry: &Registry,
    model: &Model,
    analysis: &Analysis,
    settings: &Settings,
) -> Result<DeckText, String> {
    let solver = registry
        .get(&analysis.solver)
        .ok_or_else(|| format!("no solver is registered as \"{}\"", analysis.solver))?;
    let job = job_settings(settings, analysis);
    let (model, notes) = crate::connect::prepared(model, &analysis.solver);
    sf_solve::deck_for(solver.as_ref(), &model, analysis, &job)
        .map(|(mut deck, _)| {
            deck.warnings.extend(notes);
            deck
        })
        .map_err(|e| e.to_string())
}

/// Every pre-flight finding, errors first.
pub fn check(
    registry: &Registry,
    model: &Model,
    analysis: &Analysis,
    settings: &Settings,
    command_line: &[PathBuf],
) -> Vec<Issue> {
    let Some(solver) = registry.get(&analysis.solver) else {
        return vec![Issue::error(format!(
            "no solver is registered as \"{}\"; choose one for this analysis",
            analysis.solver
        ))];
    };
    let def = solver.def();
    let config = solver_config(settings, command_line, def.key);
    let mut out = sf_solve::preflight_with(
        solver.as_ref(),
        model,
        analysis,
        &config,
        &job_settings(settings, analysis),
    );
    // The library's "not found" text does not know where this program looks.
    if let Err(theirs) = sf_solve::find_executable(def, &config) {
        out.retain(|i| i.message != theirs);
        if let Err(ours) = locate(settings, command_line, def) {
            out.push(Issue::error(ours));
        }
    }
    out.sort_by_key(|i| i.severity != sf_solve::Severity::Error);
    out
}

/// The environment variables a run sets, as the runner sets them.
pub fn environment(
    registry: &Registry,
    config: &SolverConfig,
    job: &JobSettings,
) -> BTreeMap<String, String> {
    match registry.get(&config.key) {
        Some(solver) => sf_solve::run_environment(solver.as_ref(), config, job),
        None => config.env.clone(),
    }
}

/// The name of a model file without extension.
fn stem(model_file: Option<&Path>) -> String {
    model_file.and_then(Path::file_stem).map_or_else(
        || "untitled".to_string(),
        |s| s.to_string_lossy().into_owned(),
    )
}

/// Where the job folders of a model are made: `<model>.jobs` beside it, or in
/// the scratch folder of the settings. A run with a data folder of its own
/// (picture mode, `--settings`) keeps them in there instead of beside the model.
pub fn jobs_root(scratch: &str, model_file: Option<&Path>) -> PathBuf {
    let name = format!("{}.jobs", stem(model_file));
    let beside = model_file
        .and_then(Path::parent)
        .filter(|p| !p.as_os_str().is_empty());
    let scratch = scratch.trim().trim_matches('"');
    if let Some(data) = crate::safeio::data_folder() {
        // `join` leaves an absolute scratch folder as it is.
        return match scratch {
            "" => data.join("jobs").join(name),
            _ => data.join(scratch).join(name),
        };
    }
    if !scratch.is_empty() {
        let folder = PathBuf::from(scratch);
        let folder = match beside {
            Some(b) if folder.is_relative() => b.join(folder),
            _ => folder,
        };
        return folder.join(name);
    }
    match (beside, model_file) {
        (Some(b), _) => b.join(name),
        // A bare file name: the current folder.
        (None, Some(_)) => PathBuf::from(name),
        (None, None) => crate::safeio::local_folder()
            .unwrap_or_else(std::env::temp_dir)
            .join("jobs")
            .join(name),
    }
}
