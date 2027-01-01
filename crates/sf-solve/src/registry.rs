//! What a solver is, and the list of the ones the program knows.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sf_model::{
    Analysis, AnalysisKind, Dialect, ElementKind, Id, JobStatus, Model, ResultKind, Results,
};

use crate::{
    CalculiX, CodeAster, Converted, Elmer, Error, Issue, JobSettings, Mystran, Nastran95,
    OptionalSolver, Radioss, SolverConfig, OPTIONAL_SOLVERS,
};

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
    TransientHeat,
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
            AnalysisKind::TransientHeat { .. } => AnalysisFamily::TransientHeat,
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

/// How far a solver's results may be relied on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Maturity {
    Established,
    /// Shown wherever the solver is offered or named, with the reason.
    Experimental {
        reason: &'static str,
    },
}

impl Maturity {
    /// The word shown beside the solver's name; `None` when nothing is.
    pub fn badge(self) -> Option<&'static str> {
        match self {
            Maturity::Established => None,
            Maturity::Experimental { .. } => Some("experimental"),
        }
    }

    pub fn reason(self) -> Option<&'static str> {
        match self {
            Maturity::Established => None,
            Maturity::Experimental { reason } => Some(reason),
        }
    }
}

/// The fixed facts about a solver.
#[derive(Debug)]
pub struct SolverDef {
    /// The key used in [`Analysis::solver`] and [`crate::SolverConfig::key`].
    pub key: &'static str,
    pub name: &'static str,
    pub maturity: Maturity,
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
    /// Further files of the deck (a mesh folder), by path relative to it, with
    /// `/` between the parts.
    pub files: Vec<(String, String)>,
    /// What the dialect could not express, and method choices not applied.
    pub warnings: Vec<String>,
}

impl DeckText {
    /// Writes [`DeckText::files`] under `folder`.
    pub fn write_files(&self, folder: &Path) -> std::io::Result<()> {
        for (name, text) in &self.files {
            let path = folder.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, text)?;
        }
        Ok(())
    }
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

    /// Whether the deck asks for more eigenvalues than the analysis does.
    fn raised_modes(&self, _analysis: &Analysis, _settings: &JobSettings) -> Option<RaisedModes> {
        None
    }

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
    /// Puts into the job folder what the program cannot reach where it is, and
    /// points environment at the copy. Called just before the program starts.
    fn localise(
        &self,
        _files: &RunFiles,
        _environment: &mut std::collections::BTreeMap<String, String>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn check_environment(&self, _config: &SolverConfig, _settings: &JobSettings) -> Vec<Issue> {
        Vec::new()
    }

    /// The program to run once `done` programs of this run have ended with exit
    /// code 0 (the solver's own is the first), or `None` when the run is over.
    /// It runs in the job folder with the environment of the first.
    fn next_program(
        &self,
        _files: &RunFiles,
        _config: &SolverConfig,
        _done: usize,
    ) -> Result<Option<NextProgram>, String> {
        Ok(None)
    }

    /// The copy of the model that is solved in place of it, if the choices ask
    /// for one. [`Solver::write_deck`] and [`Solver::read_results`] are then
    /// given that copy. See [`crate::deck_for`].
    fn convert(&self, _model: &Model, _settings: &JobSettings) -> Result<Option<Converted>, Error> {
        Ok(None)
    }

    /// Result files of an earlier run whose names [`SolverDef::output_extensions`]
    /// cannot describe; removed before a job folder is reused.
    fn stale_outputs(&self, _files: &RunFiles) -> Vec<PathBuf> {
        Vec::new()
    }

    /// The solver's own verdict, from its console text and files.
    fn status(&self, files: &RunFiles, stdout: &str, exit_code: Option<i32>) -> JobStatus;

    /// Results on the model's ids, in the basic system, with reader warnings.
    fn read_results(
        &self,
        files: &RunFiles,
        model: &Model,
    ) -> Result<(Results, Vec<String>), String>;

    /// [`Solver::read_results`] for a reader that also needs to know what was
    /// solved; the runner calls this one.
    fn read_results_for(
        &self,
        files: &RunFiles,
        model: &Model,
        _analysis: &Analysis,
    ) -> Result<(Results, Vec<String>), String> {
        self.read_results(files, model)
    }
}

/// A program of a run that takes more than one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NextProgram {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    /// The file that takes what the program prints, in place of the log.
    pub output: Option<PathBuf>,
}

/// More eigenvalues were asked of the solver than the analysis asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RaisedModes {
    /// What the analysis asks for; only these are kept.
    pub asked: u32,
    /// What the deck asks the solver for.
    pub requested: u32,
}

impl RaisedModes {
    /// Removes all but the `asked` buckling factors of smallest magnitude of
    /// each subcase.
    pub fn keep_asked(&self, results: &mut Results) {
        let mut by_subcase: std::collections::BTreeMap<Id, Vec<(f64, u32)>> = Default::default();
        for set in &results.sets {
            if let ResultKind::Buckling { index, factor } = set.kind {
                by_subcase
                    .entry(set.subcase)
                    .or_default()
                    .push((factor.abs(), index));
            }
        }
        for found in by_subcase.values_mut() {
            found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            found.truncate(self.asked as usize);
        }
        results.sets.retain(|set| match set.kind {
            ResultKind::Buckling { index, .. } => by_subcase
                .get(&set.subcase)
                .is_some_and(|kept| kept.iter().any(|k| k.1 == index)),
            _ => true,
        });
    }
}

impl std::fmt::Display for RaisedModes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} buckling modes requested for the {} asked, only the lowest kept",
            self.requested, self.asked
        )
    }
}

#[derive(Clone, Default)]
pub struct Registry {
    solvers: Vec<Arc<dyn Solver>>,
}

impl Registry {
    /// MYSTRAN, CalculiX, NASA NASTRAN-95, and the optional Elmer, OpenRadioss
    /// and code_aster.
    pub fn builtin() -> Registry {
        Registry {
            solvers: vec![
                Arc::new(Mystran),
                Arc::new(CalculiX),
                Arc::new(Nastran95),
                Arc::new(Elmer),
                Arc::new(Radioss),
                Arc::new(CodeAster),
            ],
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

    /// The solvers that are not part of the package, with or without a
    /// translator.
    pub fn optional(&self) -> &'static [OptionalSolver] {
        OPTIONAL_SOLVERS
    }

    pub fn iter(&self) -> impl Iterator<Item = &SolverDef> {
        self.solvers.iter().map(|s| s.def())
    }
}
