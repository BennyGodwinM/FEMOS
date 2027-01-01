//! Checks made before a solver is started.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use sf_model::validate::{validate, EntityKind, EntityRef, Severity};
use sf_model::{Analysis, AnalysisKind, Model};

use crate::{find_executable, AnalysisFamily, JobSettings, Registry, Solver, SolverConfig};

/// Name of the rule [`CheckRules::mystran_solid_buckling`].
pub const MYSTRAN_SOLID_BUCKLING: &str = "mystran-solid-buckling";
/// Name of the rule [`CheckRules::calculix_few_buckling_modes`].
pub const CALCULIX_FEW_BUCKLING_MODES: &str = "calculix-few-buckling-modes";
/// Default of [`CheckRules::calculix_min_buckling_modes`]. On the tip-loaded
/// solid block of `docs/BENCHMARKS.md` the lowest factor was right from 4
/// requested modes at the latest; 6 leaves a margin.
pub const CALCULIX_MIN_BUCKLING_MODES: u32 = 6;

/// Rules about known solver weaknesses, each of which can be switched off. The
/// evidence is in `docs/BENCHMARKS.md`, "Solid-block buckling".
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CheckRules {
    /// Warn about linear buckling of solid elements on MYSTRAN.
    pub mystran_solid_buckling: bool,
    /// Warn when CalculiX is asked for fewer buckling modes than the minimum
    /// and [`CheckRules::calculix_request_min_modes`] is off.
    pub calculix_few_buckling_modes: bool,
    /// The fewest buckling modes CalculiX should be asked for.
    pub calculix_min_buckling_modes: u32,
    /// Ask CalculiX for that many when the analysis asks for fewer, and keep
    /// only the lowest ones it asked for.
    pub calculix_request_min_modes: bool,
    /// Largest difference between applied load and reactions of a static run,
    /// in parts per million of the gross load, before it is flagged; 0 turns
    /// the check off.
    pub equilibrium_tolerance_ppm: u32,
}

impl Default for CheckRules {
    fn default() -> Self {
        CheckRules {
            mystran_solid_buckling: true,
            calculix_few_buckling_modes: true,
            calculix_min_buckling_modes: CALCULIX_MIN_BUCKLING_MODES,
            calculix_request_min_modes: true,
            equilibrium_tolerance_ppm: 1000,
        }
    }
}

/// One finding. Errors block a run, warnings do not.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Issue {
    pub severity: Severity,
    /// What it is about, when it is one entity.
    pub entity: Option<EntityRef>,
    pub message: String,
}

impl Issue {
    pub fn error(message: impl Into<String>) -> Issue {
        Issue {
            severity: Severity::Error,
            entity: None,
            message: message.into(),
        }
    }

    pub fn warning(message: impl Into<String>) -> Issue {
        Issue {
            severity: Severity::Warning,
            entity: None,
            message: message.into(),
        }
    }

    pub fn on(mut self, kind: EntityKind, id: u32) -> Issue {
        self.entity = Some(EntityRef::new(kind, id));
        self
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.entity {
            Some(e) => write!(f, "{e}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// Whether any finding blocks the run.
pub fn has_errors(issues: &[Issue]) -> bool {
    issues.iter().any(|i| i.severity == Severity::Error)
}

/// Checks `model` and `analysis` against the built-in solver the analysis (or
/// `config.key`) names, with default job settings. [`crate::Job::preflight`]
/// also checks the job's method choices.
pub fn preflight(model: &Model, analysis: &Analysis, config: &SolverConfig) -> Vec<Issue> {
    let key = if config.key.is_empty() {
        &analysis.solver
    } else {
        &config.key
    };
    match Registry::builtin().get(key) {
        Some(solver) => {
            let settings = JobSettings {
                solution: analysis.solution.clone(),
                ..JobSettings::default()
            };
            preflight_with(solver.as_ref(), model, analysis, config, &settings)
        }
        None => vec![Issue::error(format!(
            "no solver is registered as \"{key}\""
        ))],
    }
}

/// [`preflight`] for any solver and the settings of a particular job.
pub fn preflight_with(
    solver: &dyn Solver,
    model: &Model,
    analysis: &Analysis,
    config: &SolverConfig,
    settings: &JobSettings,
) -> Vec<Issue> {
    let def = solver.def();
    let mut out: Vec<Issue> = validate(model)
        .into_iter()
        .map(|i| Issue {
            severity: i.severity,
            entity: Some(i.entity),
            message: i.message,
        })
        .collect();
    if !analysis.solver.is_empty() && analysis.solver != def.key {
        out.push(Issue::warning(format!(
            "the analysis names solver \"{}\", it is run with {}",
            analysis.solver, def.name
        )));
    }
    if analysis.settings.plasticity
        && matches!(analysis.kind, sf_model::AnalysisKind::Transient { .. })
        && def.key != crate::radioss::KEY
    {
        out.push(
            Issue::error(format!(
                "plasticity in a transient analysis is solved by OpenRadioss only: {} runs it \
                 as a linear analysis. Switch plasticity off in the analysis, or pick that solver",
                def.name
            ))
            .on(EntityKind::Analysis, analysis.id),
        );
    }
    let family = AnalysisFamily::of(&analysis.kind);
    if !def.analyses.contains(&family) {
        out.push(
            Issue::error(format!("{} cannot run a {family:?} analysis", def.name))
                .on(EntityKind::Analysis, analysis.id),
        );
    }
    for &(kind, reason) in def.unsupported_elements {
        let mut ids = model
            .elements
            .values()
            .filter(|e| e.kind == kind)
            .map(|e| e.id);
        if let Some(first) = ids.next() {
            let count = ids.count() + 1;
            out.push(
                Issue::error(format!("{count} {} element(s): {reason}", kind.name()))
                    .on(EntityKind::Element, first),
            );
        }
    }
    check_subcases(model, analysis, &mut out);
    crate::catalog::check_data(model, analysis, &mut out);
    out.extend(solver.check(model, analysis, settings));
    out.extend(solver.check_environment(config, settings));
    if let Err(message) = find_executable(def, config) {
        out.push(Issue::error(message));
    }
    out
}

fn check_subcases(model: &Model, analysis: &Analysis, out: &mut Vec<Issue>) {
    let about = |i: Issue| i.on(EntityKind::Analysis, analysis.id);
    if analysis.subcases.is_empty() {
        out.push(about(Issue::error("the analysis has no subcase")));
    }
    let load_exists =
        |id| model.load_sets.contains_key(&id) || model.load_combinations.contains_key(&id);
    let mut ids = BTreeSet::new();
    for s in &analysis.subcases {
        let n = s.id;
        if !ids.insert(n) || n == 0 {
            out.push(about(Issue::error(format!(
                "subcase id {n} is zero or used twice"
            ))));
        }
        for (what, id) in [
            ("load set", s.load_set),
            ("temperature set", s.temperature_set),
        ] {
            if let Some(id) = id.filter(|&id| !load_exists(id)) {
                out.push(about(Issue::error(format!(
                    "subcase {n}: {what} {id} does not exist"
                ))));
            }
        }
        for (what, id) in [("constraint set", s.constraint_set), ("MPC set", s.mpc_set)] {
            if let Some(id) = id.filter(|id| !model.constraint_sets.contains_key(id)) {
                out.push(about(Issue::error(format!(
                    "subcase {n}: {what} {id} does not exist"
                ))));
            }
        }
        let unloaded = s.load_set.is_none() && s.temperature_set.is_none();
        match analysis.kind {
            AnalysisKind::Static | AnalysisKind::NonlinearStatic { .. } if unloaded => {
                let enforced = s
                    .constraint_set
                    .and_then(|c| model.constraint_sets.get(&c))
                    .is_some_and(|c| c.spcs.iter().any(|s| s.value != 0.0));
                if !enforced {
                    out.push(about(Issue::warning(format!(
                        "subcase {n}: no load is applied"
                    ))));
                }
            }
            AnalysisKind::Buckling { .. } if unloaded => {
                out.push(about(Issue::error(format!(
                    "subcase {n}: buckling needs a load set"
                ))));
            }
            _ => {}
        }
    }
}
