//! Solver registry and job runner of FEMOS.
//!
//! A job takes the neutral model and an [`sf_model::Analysis`], writes the deck
//! of the chosen solver into a folder of its own, runs the solver executable,
//! and reads the results back onto the model's own node and element numbers.
//!
//! ```no_run
//! use std::sync::atomic::AtomicBool;
//! use sf_solve::{Job, JobSettings, Registry, SolverConfig};
//! # fn run(model: sf_model::Model) -> Result<(), sf_solve::Error> {
//! let analysis = model.analyses[&1].clone();
//! let mut job = Job::new(&Registry::builtin(), model, analysis, SolverConfig::default(), JobSettings::default())?;
//! let outcome = job.run(&mut |_event| {}, &AtomicBool::new(false));
//! assert!(outcome.status.ok, "{:?}", outcome.status.errors);
//! # Ok(()) }
//! ```
//!
//! # Adding a solver
//!
//! One module with one type that implements [`Solver`] (its static [`SolverDef`]
//! plus deck writer, status test and result reader), registered with
//! [`Registry::register`] or listed in [`Registry::builtin`].
//!
//! Nothing here is global: a [`Job`] owns everything it needs and can be moved
//! to a background thread.

mod aster;
mod calculix;
mod catalog;
mod config;
mod elmer;
mod equilibrium;
mod error;
mod formulation;
mod job;
mod mystran;
mod nastran95;
mod optional;
mod options;
mod passes;
mod preflight;
mod process;
mod promote;
mod radioss;
mod registry;

pub use aster::{CodeAster, ASTER_NOT_INSTALLED};
pub use calculix::{CalculiX, ALLOW_SPOOLES_LABEL};
pub use catalog::{
    end_time, progress, AnalysisType, Progress, StartValues, DEFAULT_ANALYSIS_STEPS,
};
pub use config::{
    choose_solvers_env, find_executable, find_named, solvers_env, SolverConfig, OLD_SOLVERS_ENV,
    SOLVERS_ENV,
};
pub use elmer::{Elmer, ELMER_NOT_INSTALLED};
pub use equilibrium::{balance, Balance};
pub use error::Error;
pub use formulation::{
    apply_calculix, apply_mystran, chosen as chosen_formulation, element_type, formulation,
    formulations, key as formulation_key, Choice, Formulation,
};
pub use job::{
    deck_for, job_name, options_text, run_environment, version_in, Job, JobEnd, JobEvent,
    JobOutcome, JobSettings,
};
pub use mystran::Mystran;
pub use nastran95::{Nastran95, NASTRAN95_NOT_INSTALLED};
pub use optional::{
    optional_solver, optional_state, probe, OptionalSolver, OptionalState, OPTIONAL_SOLVERS,
};
pub use options::{MassFormulation, SolutionOptions};
pub use passes::{
    stefan_boltzmann_for, DEFAULT_FILM_PASSES, DEFAULT_FILM_TOLERANCE, STEFAN_BOLTZMANN_SI,
};
pub use preflight::{
    has_errors, preflight, preflight_with, CheckRules, Issue, CALCULIX_FEW_BUCKLING_MODES,
    CALCULIX_MIN_BUCKLING_MODES, MYSTRAN_SOLID_BUCKLING,
};
pub use process::Stream;
pub use promote::{Converted, QUADRATIC_SHELLS_DEFAULT};
pub use radioss::{Radioss, RADIOSS_NOT_INSTALLED};
pub use registry::{
    AnalysisFamily, Availability, DeckText, Maturity, MethodField, MethodOption, NextProgram,
    RaisedModes, Registry, RunFiles, Solver, SolverDef,
};
pub use sf_calculix::DEFAULT_RETAINED_MODES;
pub use sf_model::validate::Severity;
