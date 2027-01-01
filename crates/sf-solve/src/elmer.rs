//! Elmer FEM. The dialect is in `sf-elmer`; this module says how the program is
//! run. Elmer is an optional solver (see [`crate::OptionalSolver`]).
//!
//! Run against ElmerSolver 26.1 (the Windows build of 2026-01-20) on 2026-12-31:
//! `tests/elmer_benchmarks.rs` holds a closed form for each analysis offered.

use std::path::PathBuf;

use sf_model::{Analysis, Dialect, JobStatus, Model, Results};

use crate::Maturity;
use crate::{
    find_executable, AnalysisFamily, Availability, DeckText, Error, Issue, JobSettings,
    MethodField, MethodOption, RunFiles, Solver, SolverConfig, SolverDef,
};

/// Why Elmer cannot run when no executable is set or found.
pub const ELMER_NOT_INSTALLED: &str =
    "not installed: get the Elmer 26.1 Windows build from https://www.elmerfem.org/ (the \
     FEMOS installer does not fetch it yet) and set ElmerSolver.exe in Preferences > Solvers";

/// The Elmer solver.
#[derive(Clone, Copy, Debug, Default)]
pub struct Elmer;

use AnalysisFamily::{Modes, Static, SteadyHeat, TransientHeat};

static DEF: SolverDef = SolverDef {
    key: "elmer",
    name: "Elmer FEM",
    maturity: Maturity::Established,
    // Only decides which passthrough text an export keeps; none suits Elmer.
    dialect: Dialect::Nastran,
    analyses: &[Static, Modes, SteadyHeat, TransientHeat],
    unsupported_elements: sf_elmer::UNSUPPORTED_ELEMENTS,
    executable_names: &["ElmerSolver.exe", "bin/ElmerSolver.exe", "ElmerSolver"],
    deck_extension: "sif",
    arguments: &["{job}.sif"],
    scratch_extensions: &[],
    scratch_files: &[],
    output_extensions: &["log"],
    methods: &[MethodOption {
        field: MethodField::Mass,
        value: "lumped",
        label: "Lumped mass",
        description: "Lumped Mass Matrix = True.",
        families: &[Modes],
        availability: Availability::NeedsOtherBuild(
            "the eigen solver of Elmer 26.1 stops with \"Error with DNAUPD, info = -9999\" \
             when the mass matrix is lumped",
        ),
    }],
};

/// The VTU files of a run, in the order of their numbers. ElmerSolver may put
/// them in the job folder or in the mesh folder (26.1: the mesh folder).
fn vtu_files(files: &RunFiles) -> Vec<PathBuf> {
    let prefix = sf_elmer::OUTPUT_BASE;
    let mut out: Vec<PathBuf> = [files.folder.clone(), files.folder.join("mesh")]
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".vtu"))
        })
        .collect();
    out.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    out
}

impl Solver for Elmer {
    fn def(&self) -> &'static SolverDef {
        &DEF
    }

    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue> {
        let listed = |kind| DEF.unsupported_elements.iter().any(|u| u.0 == kind);
        let mut out: Vec<Issue> = sf_elmer::refusals(model, analysis)
            .into_iter()
            // Elements of unsupported kinds are already counted by the caller.
            .filter(|r| match r.entity {
                Some((sf_model::validate::EntityKind::Element, id)) => {
                    model.elements.get(&id).is_none_or(|e| !listed(e.kind))
                }
                _ => true,
            })
            .filter(|r| r.message != "there is no solid element to solve")
            .map(|r| {
                let issue = Issue::error(r.message);
                match r.entity {
                    Some((kind, id)) => issue.on(kind, id),
                    None => issue,
                }
            })
            .collect();
        if settings.solution.equation_solver.is_some() || settings.solution.threads.is_some() {
            out.push(Issue::warning(
                "the equation solver and thread choices are ignored for Elmer",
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
        let written = sf_elmer::write(model, &analysis).map_err(|e| Error::Deck(e.to_string()))?;
        Ok(DeckText {
            text: written.sif,
            files: written.files,
            warnings: written.warnings,
        })
    }

    fn environment(&self, _settings: &JobSettings) -> Vec<(String, String)> {
        Vec::new()
    }

    /// `ELMER_HOME` for an installation laid out as `<home>/bin/ElmerSolver`.
    /// Without it ElmerSolver 26.1 looks for its Lua files where it was built
    /// and prints "Caught LUA error" lines; the run still ends.
    fn forced_environment(
        &self,
        config: &SolverConfig,
        _settings: &JobSettings,
    ) -> Vec<(String, String)> {
        if config
            .env
            .keys()
            .any(|k| k.eq_ignore_ascii_case("ELMER_HOME"))
        {
            return Vec::new();
        }
        let Ok(program) = find_executable(&DEF, config) else {
            return Vec::new();
        };
        program
            .parent()
            .filter(|bin| {
                bin.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
            })
            .and_then(|bin| bin.parent())
            .map(|home| ("ELMER_HOME".to_string(), home.display().to_string()))
            .into_iter()
            .collect()
    }

    fn check_environment(&self, config: &SolverConfig, _settings: &JobSettings) -> Vec<Issue> {
        match find_executable(&DEF, config) {
            Ok(_) => Vec::new(),
            Err(_) => vec![Issue::error(format!("{}: {ELMER_NOT_INSTALLED}", DEF.name))],
        }
    }

    fn stale_outputs(&self, files: &RunFiles) -> Vec<PathBuf> {
        vtu_files(files)
    }

    fn status(&self, _files: &RunFiles, stdout: &str, _exit_code: Option<i32>) -> JobStatus {
        sf_elmer::job_status(stdout)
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
        let log = files.read("log").ok_or("the log is missing")?;
        let bytes = vtu_files(files)
            .iter()
            .map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())))
            .collect::<Result<Vec<_>, _>>()?;
        let steps: Vec<sf_elmer::Step<'_>> =
            bytes.iter().map(|b| sf_elmer::Step { file: b }).collect();
        sf_elmer::read_results(&steps, &log, model, analysis)
    }
}
