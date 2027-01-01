//! OpenRadioss and its community fork OpenCourant. The dialect is in
//! `sf-radioss`; this module says how the programs are run: the Starter, then
//! the Engine, then the solver's own `anim_to_vtk` once for each animation
//! state. It is an optional solver (see [`crate::OptionalSolver`]).
//!
//! Run against OpenCourant (the Windows build of 2026-10-11) on 2026-12-31:
//! `tests/radioss_benchmarks.rs` holds the closed forms.

use std::path::{Path, PathBuf};

use sf_model::{Analysis, Dialect, JobStatus, Model, Results};

use crate::registry::NextProgram;
use crate::Maturity;
use crate::{
    find_executable, AnalysisFamily, Availability, DeckText, Error, Issue, JobSettings,
    MethodField, MethodOption, RunFiles, Solver, SolverConfig, SolverDef,
};

/// Why OpenRadioss cannot run when no Starter is set or found.
/// Key of this solver in the registry.
pub(crate) const KEY: &str = "openradioss";

pub const RADIOSS_NOT_INSTALLED: &str = "not installed: unpack the OpenCourant release \
     (https://github.com/OpenCourant/OpenCourant/releases) or an OpenRadioss release and set \
     its exec\\starter_win64.exe in Preferences > Solvers";

/// Where the Starter is looked for.
pub(crate) const EXECUTABLE_NAMES: &[&str] = &[
    "starter_win64.exe",
    "exec/starter_win64.exe",
    "OpenCourant/exec/starter_win64.exe",
    "OpenRadioss/exec/starter_win64.exe",
    "exec/starter_linux64_gf",
];

/// The OpenRadioss / OpenCourant solver.
#[derive(Clone, Copy, Debug, Default)]
pub struct Radioss;

static DEF: SolverDef = SolverDef {
    key: KEY,
    name: "OpenRadioss / OpenCourant",
    maturity: Maturity::Established,
    // Only decides which passthrough text an export keeps; none suits it.
    dialect: Dialect::Nastran,
    analyses: &[AnalysisFamily::Transient],
    unsupported_elements: sf_radioss::UNSUPPORTED_ELEMENTS,
    executable_names: EXECUTABLE_NAMES,
    deck_extension: "rad",
    arguments: &["-i", sf_radioss::STARTER_FILE, "-np", "1"],
    scratch_extensions: &[],
    scratch_files: &[],
    output_extensions: &["log"],
    methods: &[MethodOption {
        field: MethodField::Threads,
        value: "",
        label: "Threads",
        description: "OMP_NUM_THREADS of the Starter and the Engine.",
        families: &[AnalysisFamily::Transient],
        availability: Availability::Available,
    }],
};

/// A file beside the Starter whose name has `what` where the Starter's has
/// "starter" (`engine_win64.exe`, `anim_to_vtk_win64.exe`).
fn sibling(starter: &Path, what: &str) -> Result<PathBuf, String> {
    let name = starter
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    let Some(at) = lower.find("starter") else {
        return Err(format!(
            "{}: the file name does not contain \"starter\", so the Engine beside it cannot be \
             named",
            starter.display()
        ));
    };
    let other = format!("{}{what}{}", &name[..at], &name[at + "starter".len()..]);
    let path = starter.with_file_name(other);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!("{} is missing beside the Starter", path.display()))
    }
}

/// The number of an animation file `<root>A<digits>`.
fn state_number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix(sf_radioss::ROOT)?.strip_prefix('A')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The animation files of a run, in the order of their numbers.
fn states(files: &RunFiles) -> Vec<PathBuf> {
    let mut found: Vec<(u32, PathBuf)> = std::fs::read_dir(&files.folder)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let path = e.ok()?.path();
            let number = state_number(path.file_name()?.to_str()?)?;
            Some((number, path))
        })
        .collect();
    found.sort();
    found.into_iter().map(|f| f.1).collect()
}

fn vtk_of(state: &Path) -> PathBuf {
    let mut name = state.file_name().unwrap_or_default().to_os_string();
    name.push(".vtk");
    state.with_file_name(name)
}

/// Everything a run leaves under the root name, its two input files apart.
fn outputs(files: &RunFiles) -> Vec<PathBuf> {
    std::fs::read_dir(&files.folder)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    let rest = n.strip_prefix(sf_radioss::ROOT).unwrap_or_default();
                    (rest.starts_with(['A', 'T', '_']) && !n.ends_with(".rad"))
                        || n == sf_radioss::STARTER_FILE
                })
        })
        .collect()
}

impl Solver for Radioss {
    fn def(&self) -> &'static SolverDef {
        &DEF
    }

    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue> {
        let listed = |kind| DEF.unsupported_elements.iter().any(|u| u.0 == kind);
        let mut out: Vec<Issue> = sf_radioss::refusals(model, analysis)
            .into_iter()
            // Elements of unsupported kinds are already counted by the caller.
            .filter(|r| match r.entity {
                Some((sf_model::validate::EntityKind::Element, id)) => {
                    model.elements.get(&id).is_none_or(|e| !listed(e.kind))
                }
                _ => true,
            })
            .filter(|r| r.message != "there is no solid or shell element to solve")
            .map(|r| {
                let issue = Issue::error(r.message);
                match r.entity {
                    Some((kind, id)) => issue.on(kind, id),
                    None => issue,
                }
            })
            .collect();
        if settings.solution.equation_solver.is_some() {
            out.push(Issue::warning(
                "the equation solver choice is ignored: an explicit solution solves no equations",
            ));
        }
        out
    }

    fn write_deck(
        &self,
        model: &Model,
        analysis: &Analysis,
        settings: &JobSettings,
    ) -> Result<DeckText, Error> {
        let mut analysis = analysis.clone();
        analysis.solution = settings.solution.clone();
        let written =
            sf_radioss::write(model, &analysis).map_err(|e| Error::Deck(e.to_string()))?;
        Ok(DeckText {
            text: written.starter,
            files: vec![(sf_radioss::ENGINE_FILE.to_string(), written.engine)],
            warnings: written.warnings,
        })
    }

    fn environment(&self, settings: &JobSettings) -> Vec<(String, String)> {
        let threads = settings.solution.threads.unwrap_or(1).max(1);
        vec![
            ("OMP_NUM_THREADS".to_string(), threads.to_string()),
            ("KMP_STACKSIZE".to_string(), "400m".to_string()),
        ]
    }

    /// The variables the programs find their files by, for an installation
    /// laid out as `<home>/exec/starter...`.
    fn forced_environment(
        &self,
        config: &SolverConfig,
        _settings: &JobSettings,
    ) -> Vec<(String, String)> {
        let Ok(program) = find_executable(&DEF, config) else {
            return Vec::new();
        };
        let Some(home) = program.parent().and_then(Path::parent) else {
            return Vec::new();
        };
        let set = |name: &str| config.env.keys().any(|k| k.eq_ignore_ascii_case(name));
        let text = |p: PathBuf| p.display().to_string();
        let mut out = Vec::new();
        for (name, value) in [
            ("OPENRADIOSS_PATH", home.to_path_buf()),
            ("OPENCOURANT_PATH", home.to_path_buf()),
            ("RAD_CFG_PATH", home.join("hm_cfg_files")),
            (
                "RAD_H3D_PATH",
                home.join("extlib").join("h3d").join("lib").join("win64"),
            ),
        ] {
            if !set(name) {
                out.push((name.to_string(), text(value)));
            }
        }
        if !set("PATH") {
            let libraries = [
                home.join("extlib").join("hm_reader").join("win64"),
                home.join("extlib")
                    .join("intelOneAPI_runtime")
                    .join("win64"),
            ];
            let mut all: Vec<PathBuf> = libraries.into_iter().filter(|p| p.is_dir()).collect();
            if !all.is_empty() {
                all.extend(
                    std::env::var_os("PATH")
                        .iter()
                        .flat_map(std::env::split_paths),
                );
                if let Ok(joined) = std::env::join_paths(all) {
                    out.push(("PATH".to_string(), joined.to_string_lossy().into_owned()));
                }
            }
        }
        out
    }

    /// The Starter takes its input only under the name `<root>_0000.rad`: the
    /// deck, as it stands in the job folder, is copied to it.
    fn localise(
        &self,
        files: &RunFiles,
        _environment: &mut std::collections::BTreeMap<String, String>,
    ) -> Result<(), String> {
        let deck = files.file(DEF.deck_extension);
        let starter = files.folder.join(sf_radioss::STARTER_FILE);
        let engine = files.folder.join(sf_radioss::ENGINE_FILE);
        if deck == engine {
            return Err(format!(
                "the job cannot be named {}: that is the name of the Engine file",
                files.job
            ));
        }
        if deck != starter {
            std::fs::copy(&deck, &starter)
                .map_err(|e| format!("{} to {}: {e}", deck.display(), starter.display()))?;
        }
        Ok(())
    }

    fn check_environment(&self, config: &SolverConfig, _settings: &JobSettings) -> Vec<Issue> {
        let found = find_executable(&DEF, config).and_then(|starter| {
            sibling(&starter, "engine")?;
            sibling(&starter, "anim_to_vtk")
        });
        match found {
            Ok(_) => Vec::new(),
            Err(e) if find_executable(&DEF, config).is_ok() => {
                vec![Issue::error(format!("{}: {e}", DEF.name))]
            }
            Err(_) => vec![Issue::error(format!(
                "{}: {RADIOSS_NOT_INSTALLED}",
                DEF.name
            ))],
        }
    }

    fn next_program(
        &self,
        files: &RunFiles,
        config: &SolverConfig,
        done: usize,
    ) -> Result<Option<NextProgram>, String> {
        let starter = find_executable(&DEF, config)?;
        if done == 1 {
            // Without a restart file the Starter refused the model: its
            // messages are the verdict.
            let restart = format!("{}_0000_0001.rst", sf_radioss::ROOT);
            if !files.folder.join(restart).is_file() {
                return Ok(None);
            }
            return Ok(Some(NextProgram {
                program: sibling(&starter, "engine")?,
                arguments: vec!["-i".to_string(), sf_radioss::ENGINE_FILE.to_string()],
                output: None,
            }));
        }
        let Some(state) = states(files).into_iter().nth(done.saturating_sub(2)) else {
            return Ok(None);
        };
        let name = state
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        Ok(Some(NextProgram {
            program: sibling(&starter, "anim_to_vtk")?,
            arguments: vec![name],
            output: Some(vtk_of(&state)),
        }))
    }

    fn stale_outputs(&self, files: &RunFiles) -> Vec<PathBuf> {
        outputs(files)
    }

    fn status(&self, _files: &RunFiles, stdout: &str, exit_code: Option<i32>) -> JobStatus {
        sf_radioss::job_status(stdout, exit_code, 2)
    }

    fn read_results(
        &self,
        files: &RunFiles,
        model: &Model,
    ) -> Result<(Results, Vec<String>), String> {
        self.read_results_for(files, model, &Analysis::default())
    }

    fn read_results_for(
        &self,
        files: &RunFiles,
        model: &Model,
        analysis: &Analysis,
    ) -> Result<(Results, Vec<String>), String> {
        let texts = states(files)
            .iter()
            .map(|state| {
                let path = vtk_of(state);
                std::fs::read(&path)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .map_err(|e| format!("{}: {e}", path.display()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let states: Vec<&str> = texts.iter().map(String::as_str).collect();
        sf_radioss::read_results(&states, model, analysis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_files_are_told_from_the_others() {
        assert_eq!(state_number("femosA001"), Some(1));
        assert_eq!(state_number("femosA1000"), Some(1000));
        for other in [
            "femosA001.vtk",
            "femosT01",
            "femosA",
            "femos_0001.rad",
            "A001",
        ] {
            assert_eq!(state_number(other), None, "{other}");
        }
        assert_eq!(
            vtk_of(Path::new("x/femosA002")),
            Path::new("x/femosA002.vtk")
        );
    }

    #[test]
    fn the_engine_is_named_after_the_starter() {
        let dir = std::env::temp_dir().join(format!("femos_radioss_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let starter = dir.join("starter_win64.exe");
        std::fs::write(dir.join("engine_win64.exe"), "").unwrap();
        let engine = sibling(&starter, "engine");
        let converter = sibling(&starter, "anim_to_vtk");
        let unnamed = sibling(&dir.join("solver.exe"), "engine");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(engine.unwrap().ends_with("engine_win64.exe"));
        assert!(converter.unwrap_err().contains("anim_to_vtk_win64.exe"));
        assert!(unnamed.is_err());
    }
}
