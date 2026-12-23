//! What a solver is, and the list of the ones the program knows.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sf_model::{Analysis, AnalysisKind, Dialect, ElementKind, JobStatus, Model, Results};

use crate::{CalculiX, Converted, Error, Issue, JobSettings, Mystran, SolverConfig};

/// An [`AnalysisKind`] without its numbers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnalysisFamily {
    Static,
    Modes,
    Buckling,
    NonlinearStatic,
    SteadyHeat,
    FrequencyResponse,
    Transient,
}

impl AnalysisFamily {
    pub fn of(kind: &AnalysisKind) -> AnalysisFamily {
        match kind {
            AnalysisKind::Static => AnalysisFamily::Static,
            AnalysisKind::Modes { .. } => AnalysisFamily::Modes,
            AnalysisKind::Buckling { .. } => AnalysisFamily::Buckling,
            AnalysisKind::NonlinearStatic { .. } => AnalysisFamily::NonlinearStatic,
            AnalysisKind::SteadyHeat => AnalysisFamily::SteadyHeat,
            AnalysisKind::FrequencyResponse { .. } => AnalysisFamily::FrequencyResponse,
            AnalysisKind::Transient { .. } => AnalysisFamily::Transient,
        }
    }
}

/// Which field of [`crate::SolutionOptions`] a method option sets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MethodField {
    /// `equation_solver = value`.
    EquationSolver,
    /// `threads`; `value` is empty.
    Threads,
    /// `eigen_method = value`.
    EigenMethod,
    /// `mass`; `value` is `"lumped"` or `"coupled"`.
    Mass,
    /// `extra`; `value` is `NAME=VALUE`.
    Extra,
}

/// Whether the usual build of the solver can do it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Availability {
    Available,
    /// The solver has it, the bundled executable does not; the reason.
    NeedsOtherBuild(&'static str),
    /// The solver has no such thing; the reason.
    NotOffered(&'static str),
}

/// One solution-method choice, for the Analysis Manager to show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MethodOption {
    pub field: MethodField,
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Analyses the choice affects.
    pub families: &'static [AnalysisFamily],
    pub availability: Availability,
}

/// The fixed facts about a solver.
#[derive(Debug)]
pub struct SolverDef {
    /// The key used in [`Analysis::solver`] and [`crate::SolverConfig::key`].
    pub key: &'static str,
    pub name: &'static str,
    pub dialect: Dialect,
    pub analyses: &'static [AnalysisFamily],
    /// Element kinds the solver cannot run, with the reason.
    pub unsupported_elements: &'static [(ElementKind, &'static str)],
    /// File names looked for when no executable is configured, in order.
    pub executable_names: &'static [&'static str],
    pub deck_extension: &'static str,
    /// Command line, `{job}` standing for the job name. Replaceable by
    /// [`crate::SolverConfig::arguments`].
    pub arguments: &'static [&'static str],
    /// Extensions (without the dot) of working files that are not results.
    pub scratch_extensions: &'static [&'static str],
    /// Working files with a fixed name.
    pub scratch_files: &'static [&'static str],
    /// Extensions of the files a run writes, removed before a folder is reused.
    pub output_extensions: &'static [&'static str],
    pub methods: &'static [MethodOption],
}

/// A deck ready to be written to disk.
#[derive(Clone, Debug, Default)]
pub struct DeckText {
    pub text: String,
    /// What the dialect could not express, and method choices not applied.
    pub warnings: Vec<String>,
}

/// Where a run left its files.
#[derive(Clone, Debug)]
pub struct RunFiles {
    pub folder: PathBuf,
    pub job: String,
}

impl RunFiles {
    /// `<folder>/<job>.<extension>`.
    pub fn file(&self, extension: &str) -> PathBuf {
        self.folder.join(format!("{}.{extension}", self.job))
    }

    pub(crate) fn read(&self, extension: &str) -> Option<String> {
        read_lossy(&self.file(extension))
    }
}

fn read_lossy(path: &Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// A solver. Adding one means one module with one implementation of this.
pub trait Solver: Send + Sync {
    fn def(&self) -> &'static SolverDef;

    /// Problems specific to this solver: features of the model, of the analysis
    /// or of the method choices that it cannot run. The kinds listed in
    /// [`SolverDef`] are checked by the caller.
    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue>;

    fn write_deck(
        &self,
        model: &Model,
        analysis: &Analysis,
        settings: &JobSettings,
    ) -> Result<DeckText, Error>;

    /// Environment variables set unless the user's configuration says otherwise.
    fn default_environment(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Environment variables the method choices need.
    fn environment(&self, settings: &JobSettings) -> Vec<(String, String)>;

    /// Variables that are set whatever the configuration and the choices say.
    fn forced_environment(
        &self,
        _config: &SolverConfig,
        _settings: &JobSettings,
    ) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Problems with the environment the run would be given.
    fn check_environment(&self, _config: &SolverConfig, _settings: &JobSettings) -> Vec<Issue> {
        Vec::new()
    }

    /// The copy of the model that is solved in place of it, if the choices ask
    /// for one. [`Solver::write_deck`] and [`Solver::read_results`] are then
    /// given that copy. See [`crate::deck_for`].
    fn convert(&self, _model: &Model, _settings: &JobSettings) -> Result<Option<Converted>, Error> {
        Ok(None)
    }

    /// The solver's own verdict, from its console text and files.
    fn status(&self, files: &RunFiles, stdout: &str, exit_code: Option<i32>) -> JobStatus;

    /// Results on the model's ids, in the basic system, with reader warnings.
    fn read_results(
        &self,
        files: &RunFiles,
        model: &Model,
    ) -> Result<(Results, Vec<String>), String>;
}

/// The solvers on offer.
#[derive(Clone, Default)]
pub struct Registry {
    solvers: Vec<Arc<dyn Solver>>,
}

impl Registry {
    /// MYSTRAN and CalculiX.
    pub fn builtin() -> Registry {
        Registry {
            solvers: vec![Arc::new(Mystran), Arc::new(CalculiX)],
        }
    }

    /// Adds a solver, replacing one with the same key.
    pub fn register(&mut self, solver: Arc<dyn Solver>) {
        self.solvers.retain(|s| s.def().key != solver.def().key);
        self.solvers.push(solver);
    }

    pub fn get(&self, key: &str) -> Option<Arc<dyn Solver>> {
        self.solvers.iter().find(|s| s.def().key == key).cloned()
    }

    pub fn iter(&self) -> impl Iterator<Item = &SolverDef> {
        self.solvers.iter().map(|s| s.def())
    }
}
