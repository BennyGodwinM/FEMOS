//! The solution-method choices of one analysis.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How element mass is formed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MassFormulation {
    Lumped,
    Coupled,
}

/// Solution-method choices. Every field is optional and `None` means "leave it
/// to the solver"; with everything unset the deck and the process are the same
/// as without this struct.
///
/// Which values a solver offers is listed in [`crate::SolverDef::methods`].
/// This type will move into `sf_model::Analysis`.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SolutionOptions {
    /// A [`crate::MethodOption::value`] of field
    /// [`crate::MethodField::EquationSolver`], such as `"banded"` or
    /// `"iterative-scaling"`.
    pub equation_solver: Option<String>,
    /// Processor threads. 0 is treated as unset.
    pub threads: Option<u32>,
    /// Eigenvalue extraction method for modes and buckling (`"LANCZOS"`,
    /// `"MGIV"`, ...). Wins over the method named in
    /// [`sf_model::AnalysisKind::Modes`].
    pub eigen_method: Option<String>,
    /// Mass formulation, where the solver has a choice.
    pub mass: Option<MassFormulation>,
    /// Solver-specific settings, written as given. MYSTRAN: `PARAM` name and
    /// value. CalculiX: environment variable name and value. A `PARAM` set on
    /// the analysis itself wins over the same name here.
    pub extra: BTreeMap<String, String>,
}
