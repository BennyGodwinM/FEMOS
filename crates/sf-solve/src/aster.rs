//! Code_Aster. The dialect is in `sf-aster`; this module says how the program is
//! run: `run_aster study.export` (U1.04.00), the export being the deck.
//! Code_Aster is an optional solver that the user installs (see
//! [`crate::OptionalSolver`]); nothing of it is bundled.
//!
//! **Written, not yet run**: no Code_Aster executable was available.

use std::path::PathBuf;

use sf_model::{Analysis, Dialect, JobStatus, Model, Results};

use crate::Maturity;
use crate::{
    find_executable, AnalysisFamily, Availability, DeckText, Error, Issue, JobSettings,
    MethodField, MethodOption, RunFiles, Solver, SolverConfig, SolverDef,
};

/// Why Code_Aster cannot run when no launcher is set or found.
pub const ASTER_NOT_INSTALLED: &str =
    "not installed: install Code_Aster from https://code-aster.org/ (the Windows installer puts \
     it in %LOCALAPPDATA%\\code_aster) or set its bin\\run_aster.bat in Preferences > Solvers";

/// Where the launcher is looked for, the last being the default installation.
pub(crate) const EXECUTABLE_NAMES: &[&str] = &[
    "run_aster.bat",
    "bin/run_aster.bat",
    "%LOCALAPPDATA%/code_aster/bin/run_aster.bat",
];

/// Why the solver is marked experimental.
const NEVER_RUN: &str = "the translator was written from code_aster's documentation (version 14 \
    manuals) and has not been run against the program";

/// The Code_Aster solver.
#[derive(Clone, Copy, Debug, Default)]
pub struct CodeAster;

use AnalysisFamily::{Buckling, Modes, Static, SteadyHeat};

const fn method(
    field: MethodField,
    value: &'static str,
    label: &'static str,
    description: &'static str,
    families: &'static [AnalysisFamily],
) -> MethodOption {
    MethodOption {
        field,
        value,
        label,
        description,
        families,
        availability: Availability::Available,
    }
}

const ALL: &[AnalysisFamily] = &[Static, Modes, Buckling, SteadyHeat];
const EIGEN: &[AnalysisFamily] = &[Modes, Buckling];

static DEF: SolverDef = SolverDef {
    key: "code_aster",
    name: "code_aster",
    maturity: Maturity::Experimental { reason: NEVER_RUN },
    // Only decides which passthrough text an export keeps; none suits it.
    dialect: Dialect::Nastran,
    analyses: ALL,
    unsupported_elements: sf_aster::UNSUPPORTED_ELEMENTS,
    executable_names: EXECUTABLE_NAMES,
    deck_extension: "export",
    arguments: &["{job}.export"],
    scratch_extensions: &[],
    scratch_files: &[],
    output_extensions: &["log"],
    methods: &[
        method(
            MethodField::EquationSolver,
            "MUMPS",
            "MUMPS",
            "SOLVEUR METHODE='MUMPS', the default.",
            ALL,
        ),
        method(
            MethodField::EquationSolver,
            "MULT_FRONT",
            "Multifrontal",
            "SOLVEUR METHODE='MULT_FRONT'.",
            ALL,
        ),
        method(
            MethodField::EquationSolver,
            "LDLT",
            "LDLT",
            "SOLVEUR METHODE='LDLT'.",
            ALL,
        ),
        method(
            MethodField::EquationSolver,
            "GCPC",
            "Conjugate gradient",
            "SOLVEUR METHODE='GCPC', iterative.",
            ALL,
        ),
        method(MethodField::Threads, "", "Processors", "P ncpus.", ALL),
        method(
            MethodField::EigenMethod,
            "SORENSEN",
            "Sorensen",
            "SOLVEUR_MODAL METHODE='SORENSEN', the default.",
            EIGEN,
        ),
        method(
            MethodField::EigenMethod,
            "TRI_DIAG",
            "Lanczos",
            "SOLVEUR_MODAL METHODE='TRI_DIAG'.",
            EIGEN,
        ),
        method(
            MethodField::EigenMethod,
            "JACOBI",
            "Jacobi",
            "SOLVEUR_MODAL METHODE='JACOBI'.",
            EIGEN,
        ),
        method(
            MethodField::EigenMethod,
            "QZ",
            "QZ",
            "SOLVEUR_MODAL METHODE='QZ', for small models.",
            EIGEN,
        ),
        method(
            MethodField::Mass,
            "lumped",
            "Lumped mass",
            "CALC_MATR_ELEM OPTION='MASS_MECA_DIAG'.",
            &[Modes],
        ),
    ],
};

/// The files the study names that a run writes.
fn outputs(files: &RunFiles) -> Vec<PathBuf> {
    [sf_aster::MESSAGE_FILE, sf_aster::RESULT_FILE]
        .iter()
        .map(|n| files.folder.join(n))
        .filter(|p| p.is_file())
        .collect()
}

fn read(files: &RunFiles, name: &str) -> Option<String> {
    std::fs::read(files.folder.join(name))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

impl Solver for CodeAster {
    fn def(&self) -> &'static SolverDef {
        &DEF
    }

    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue> {
        let listed = |kind| DEF.unsupported_elements.iter().any(|u| u.0 == kind);
        let mut analysis = analysis.clone();
        analysis.solution = settings.solution.clone();
        sf_aster::refusals(model, &analysis)
            .into_iter()
            // Elements of unsupported kinds are already counted by the caller.
            .filter(|r| match r.entity {
                Some((sf_model::validate::EntityKind::Element, id)) => {
                    model.elements.get(&id).is_none_or(|e| !listed(e.kind))
                }
                _ => true,
            })
            .filter(|r| r.message != "there is no element to solve")
            .map(|r| {
                let issue = Issue::error(r.message);
                match r.entity {
                    Some((kind, id)) => issue.on(kind, id),
                    None => issue,
                }
            })
            .collect()
    }

    fn write_deck(
        &self,
        model: &Model,
        analysis: &Analysis,
        settings: &JobSettings,
    ) -> Result<DeckText, Error> {
        let mut analysis = analysis.clone();
        analysis.solution = settings.solution.clone();
        let written = sf_aster::write(model, &analysis).map_err(|e| Error::Deck(e.to_string()))?;
        Ok(DeckText {
            text: written.export,
            files: vec![
                (sf_aster::COMM_FILE.to_string(), written.comm),
                (sf_aster::MAIL_FILE.to_string(), written.mail),
            ],
            warnings: written.warnings,
        })
    }

    fn environment(&self, _settings: &JobSettings) -> Vec<(String, String)> {
        Vec::new()
    }

    fn check_environment(&self, config: &SolverConfig, _settings: &JobSettings) -> Vec<Issue> {
        match find_executable(&DEF, config) {
            Ok(_) => Vec::new(),
            Err(_) => vec![Issue::error(format!("{}: {ASTER_NOT_INSTALLED}", DEF.name))],
        }
    }

    fn stale_outputs(&self, files: &RunFiles) -> Vec<PathBuf> {
        outputs(files)
    }

    fn status(&self, files: &RunFiles, stdout: &str, exit_code: Option<i32>) -> JobStatus {
        let message = read(files, sf_aster::MESSAGE_FILE).unwrap_or_default();
        sf_aster::job_status(&format!("{message}\n{stdout}"), exit_code)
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
        let listing = read(files, sf_aster::RESULT_FILE).ok_or("the result listing is missing")?;
        sf_aster::read_results(&listing, model, analysis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default installation of the Windows installer is one of the places.
    #[test]
    fn the_default_installation_is_looked_at() {
        let home = std::env::temp_dir().join(format!("femos_aster_{}", std::process::id()));
        let bin = home.join("code_aster").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("run_aster.bat"), "").unwrap();
        let config = SolverConfig {
            executable_names: vec!["%FEMOS_ASTER_TEST%/code_aster/bin/run_aster.bat".to_string()],
            search_standard: true,
            search_parents: false,
            search_path: false,
            ..SolverConfig::default()
        };
        assert!(find_executable(&DEF, &config).is_err());
        std::env::set_var("FEMOS_ASTER_TEST", &home);
        let found = find_executable(&DEF, &config);
        std::env::remove_var("FEMOS_ASTER_TEST");
        std::fs::remove_dir_all(&home).unwrap();
        assert!(found.unwrap().ends_with("run_aster.bat"));
    }
}
