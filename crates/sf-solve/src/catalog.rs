//! The analysis types FEMOS knows, what each solver runs of them, checks
//! on their data, and the progress of a running job.
//!
//! The evidence for every entry is the table "Analysis types: what each
//! bundled solver runs" in `docs/SOLVERS.md`.

use sf_model::validate::EntityKind;
use sf_model::{Analysis, AnalysisKind, DynamicMethod, Load, MaterialData, Model};

use crate::{AnalysisFamily, Availability, Issue, SolverDef};

/// The numbers a form starts with when the type of an analysis is changed. They
/// are only starting values: every one is shown and editable, and none is in any
/// particular unit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StartValues {
    pub modes: u32,
    pub buckling: u32,
    pub first_increment: f64,
    pub max_increments: u32,
    pub time_step: f64,
    pub heat_time_step: f64,
    pub time_steps: u32,
    pub f_start: f64,
    pub f_end: f64,
    pub points: u32,
    pub damping: f64,
}

pub const DEFAULT_ANALYSIS_STEPS: StartValues = StartValues {
    modes: 10,
    buckling: 5,
    first_increment: 0.1,
    max_increments: 100,
    time_step: 0.001,
    heat_time_step: 1.0,
    time_steps: 100,
    f_start: 0.0,
    f_end: 1000.0,
    points: 20,
    damping: 0.02,
};

/// One entry of the analysis type list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnalysisType {
    Static,
    Modes,
    PrestressedModes,
    Buckling,
    NonlinearStatic,
    SteadyHeat,
    TransientHeat,
    FrequencyModal,
    FrequencyDirect,
    TransientModal,
    TransientDirect,
    ResponseSpectrum,
    ComplexModes,
}

impl AnalysisType {
    pub const ALL: [AnalysisType; 13] = [
        AnalysisType::Static,
        AnalysisType::Modes,
        AnalysisType::PrestressedModes,
        AnalysisType::Buckling,
        AnalysisType::NonlinearStatic,
        AnalysisType::SteadyHeat,
        AnalysisType::TransientHeat,
        AnalysisType::FrequencyModal,
        AnalysisType::FrequencyDirect,
        AnalysisType::TransientModal,
        AnalysisType::TransientDirect,
        AnalysisType::ResponseSpectrum,
        AnalysisType::ComplexModes,
    ];

    pub fn label(self) -> &'static str {
        use AnalysisType::*;
        match self {
            Static => "Linear static",
            Modes => "Normal modes",
            PrestressedModes => "Prestressed modes",
            Buckling => "Linear buckling",
            NonlinearStatic => "Nonlinear static",
            SteadyHeat => "Heat transfer, steady",
            TransientHeat => "Heat transfer, transient",
            FrequencyModal => "Frequency response, modal",
            FrequencyDirect => "Frequency response, direct",
            TransientModal => "Transient response, modal",
            TransientDirect => "Transient response, direct",
            ResponseSpectrum => "Response spectrum",
            ComplexModes => "Complex modes",
        }
    }

    /// The type of an analysis.
    pub fn of(analysis: &Analysis) -> AnalysisType {
        use AnalysisType as T;
        let direct = analysis.settings.method == DynamicMethod::Direct;
        match analysis.kind {
            AnalysisKind::Static => T::Static,
            AnalysisKind::Modes { .. } if analysis.settings.prestressed => T::PrestressedModes,
            AnalysisKind::Modes { .. } => T::Modes,
            AnalysisKind::Buckling { .. } => T::Buckling,
            AnalysisKind::NonlinearStatic { .. } => T::NonlinearStatic,
            AnalysisKind::SteadyHeat => T::SteadyHeat,
            AnalysisKind::TransientHeat { .. } => T::TransientHeat,
            AnalysisKind::FrequencyResponse { .. } if direct => T::FrequencyDirect,
            AnalysisKind::FrequencyResponse { .. } => T::FrequencyModal,
            AnalysisKind::Transient { .. } if direct => T::TransientDirect,
            AnalysisKind::Transient { .. } => T::TransientModal,
        }
    }

    /// Makes `analysis` of this type, keeping what carries over. `false` for a
    /// type FEMOS does not write.
    pub fn apply(self, analysis: &mut Analysis) -> bool {
        use AnalysisType as T;
        if self == AnalysisType::of(analysis) {
            return true;
        }
        let steps = DEFAULT_ANALYSIS_STEPS;
        let kind = match (self, &analysis.kind) {
            (T::Static, _) => AnalysisKind::Static,
            (T::Modes | T::PrestressedModes, k @ AnalysisKind::Modes { .. }) => k.clone(),
            (T::Modes | T::PrestressedModes, _) => AnalysisKind::Modes {
                count: steps.modes,
                f_min: None,
                f_max: None,
                method: String::new(),
            },
            (T::Buckling, _) => AnalysisKind::Buckling {
                count: steps.buckling,
            },
            (T::NonlinearStatic, _) => AnalysisKind::NonlinearStatic {
                large_displacement: true,
                initial_increment: steps.first_increment,
                max_increments: steps.max_increments,
            },
            (T::SteadyHeat, _) => AnalysisKind::SteadyHeat,
            (T::TransientHeat, _) => AnalysisKind::TransientHeat {
                time_step: steps.heat_time_step,
                steps: steps.time_steps,
            },
            (T::FrequencyModal | T::FrequencyDirect, AnalysisKind::FrequencyResponse { .. })
            | (T::TransientModal | T::TransientDirect, AnalysisKind::Transient { .. }) => {
                analysis.kind.clone()
            }
            (T::FrequencyModal | T::FrequencyDirect, _) => AnalysisKind::FrequencyResponse {
                f_start: steps.f_start,
                f_end: steps.f_end,
                steps: steps.points,
                damping: steps.damping,
            },
            (T::TransientModal | T::TransientDirect, _) => AnalysisKind::Transient {
                time_step: steps.time_step,
                steps: steps.time_steps,
                damping: steps.damping,
            },
            (T::ResponseSpectrum | T::ComplexModes, _) => return false,
        };
        analysis.kind = kind;
        analysis.settings.prestressed = self == T::PrestressedModes;
        analysis.settings.method = if matches!(self, T::TransientDirect | T::FrequencyDirect) {
            DynamicMethod::Direct
        } else {
            DynamicMethod::Modal
        };
        true
    }

    fn family(self) -> Option<AnalysisFamily> {
        use AnalysisType as T;
        Some(match self {
            T::Static => AnalysisFamily::Static,
            T::Modes | T::PrestressedModes => AnalysisFamily::Modes,
            T::Buckling => AnalysisFamily::Buckling,
            T::NonlinearStatic => AnalysisFamily::NonlinearStatic,
            T::SteadyHeat => AnalysisFamily::SteadyHeat,
            T::TransientHeat => AnalysisFamily::TransientHeat,
            T::FrequencyModal | T::FrequencyDirect => AnalysisFamily::FrequencyResponse,
            T::TransientModal | T::TransientDirect => AnalysisFamily::Transient,
            T::ResponseSpectrum | T::ComplexModes => return None,
        })
    }

    /// Whether `solver` runs this type, with the reason when it does not.
    pub fn availability(self, solver: &SolverDef) -> Availability {
        use AnalysisType as T;
        let no = Availability::NotOffered;
        match (solver.key, self) {
            ("mystran", T::Static | T::Modes | T::Buckling) => Availability::Available,
            ("mystran", T::PrestressedModes) => no(
                "MYSTRAN 19 accepts STATSUB and ignores it: the frequencies do not change with the preload",
            ),
            ("mystran", _) => no("MYSTRAN 19.0.0 accepts only SOL 101, 103, 105 and 31"),
            ("nastran95", T::PrestressedModes) => no(
                "the NASTRAN-95 translator does not write normal modes with differential stiffness (rigid format 13)",
            ),
            ("nastran95", T::NonlinearStatic) => no(
                "the NASTRAN-95 translator writes linear statics only; its nonlinear heat transfer is offered as steady heat",
            ),
            (
                "nastran95",
                T::FrequencyDirect
                | T::FrequencyModal
                | T::TransientDirect
                | T::TransientModal
                | T::SteadyHeat
                | T::TransientHeat,
            ) => Availability::Available,
            ("calculix", T::FrequencyDirect) => no(
                "CalculiX 2.24 has modal steady state dynamics only (DIRECT is not recognised)",
            ),
            ("calculix", T::ResponseSpectrum) => {
                no("*RESPONSE SPECTRUM is not a keyword of the bundled CalculiX 2.24")
            }
            ("calculix", T::ComplexModes) => no(
                "CalculiX runs *COMPLEX FREQUENCY, but FEMOS does not write or read it yet",
            ),
            _ => match self.family() {
                // Prestress, direct and modal variants are only known for the
                // two solvers above.
                Some(f)
                    if solver.analyses.contains(&f)
                        && !matches!(
                            self,
                            T::PrestressedModes | T::TransientDirect | T::FrequencyDirect
                        ) =>
                {
                    Availability::Available
                }
                Some(_) if solver.key == "calculix" => Availability::Available,
                _ => no("this solver's translator does not offer it"),
            },
        }
    }
}

/// Checks of the data an analysis type needs, whatever the solver.
pub(crate) fn check_data(model: &Model, analysis: &Analysis, out: &mut Vec<Issue>) {
    let about = |i: Issue| i.on(EntityKind::Analysis, analysis.id);
    let mut bad = |message: &str| out.push(about(Issue::error(message.to_string())));
    let positive = |v: f64| v.is_finite() && v > 0.0;
    let (mut density, mut conduction, mut capacity) = (false, false, false);
    match analysis.kind {
        AnalysisKind::Modes { .. } => density = true,
        AnalysisKind::Transient {
            time_step,
            steps,
            damping,
        } => {
            density = true;
            if !positive(time_step) || steps == 0 {
                bad("the time step and the number of steps must be positive");
            }
            if damping.is_nan() || damping < 0.0 {
                bad("the damping ratio cannot be negative");
            }
        }
        AnalysisKind::TransientHeat { time_step, steps } => {
            (conduction, capacity, density) = (true, true, true);
            if !positive(time_step) || steps == 0 {
                bad("the time step and the number of steps must be positive");
            }
        }
        AnalysisKind::SteadyHeat => conduction = true,
        AnalysisKind::FrequencyResponse {
            f_start,
            f_end,
            steps,
            damping,
        } => {
            density = true;
            if !(f_start >= 0.0 && f_end > f_start && f_end.is_finite()) || steps < 2 {
                bad("the frequency range must rise from 0 or above, with at least 2 points");
            }
            if damping.is_nan() || damping < 0.0 {
                bad("the damping ratio cannot be negative");
            }
        }
        _ => {}
    }
    let s = &analysis.settings;
    if [s.step_time, s.min_increment, s.max_increment]
        .into_iter()
        .flatten()
        .any(|v| !positive(v))
    {
        bad("the step period and the increment bounds must be positive");
    }
    if s.structural_damping
        .is_some_and(|g| !(g.is_finite() && g >= 0.0))
    {
        bad("the structural damping coefficient G must be 0 or more");
    }
    for d in &s.damping_table {
        if d.first_mode == 0 || d.last_mode < d.first_mode || d.ratio.is_nan() || d.ratio < 0.0 {
            bad("each damping row needs a range of modes from 1 and a ratio of 0 or more");
        }
    }
    if matches!(analysis.kind, AnalysisKind::NonlinearStatic { .. }) {
        for m in model.materials.values() {
            let table = &m.plastic;
            if table.is_empty() {
                continue;
            }
            let rising = table.windows(2).all(|w| w[1][1] > w[0][1]);
            let valid = table.iter().all(|p| positive(p[0]) && p[1].is_finite())
                && table.first().is_some_and(|p| p[1] == 0.0)
                && rising;
            if !valid {
                out.push(
                    Issue::error("the plasticity table must start at zero plastic strain, with rising strains and positive stresses")
                        .on(EntityKind::Material, m.id),
                );
            }
        }
    }
    crate::passes::check(model, analysis, out);
    let used = |pid: u32| model.elements.values().any(|e| e.pid == pid);
    for m in model.materials.values() {
        let referenced = model
            .properties
            .values()
            .any(|p| used(p.id) && p.data.material_ids().contains(&m.id));
        if !referenced {
            continue;
        }
        let thermal = m.thermal.as_ref();
        if conduction && !thermal.is_some_and(|t| positive(t.conductivity)) {
            out.push(
                Issue::error("heat transfer needs the thermal conductivity of the material")
                    .on(EntityKind::Material, m.id),
            );
        }
        if capacity && !thermal.is_some_and(|t| positive(t.specific_heat)) {
            out.push(
                Issue::error("transient heat transfer needs the specific heat of the material")
                    .on(EntityKind::Material, m.id),
            );
        }
        let rho = match m.data {
            MaterialData::Isotropic { rho, .. }
            | MaterialData::Orthotropic2d { rho, .. }
            | MaterialData::Anisotropic2d { rho, .. }
            | MaterialData::Orthotropic3d { rho, .. } => rho,
        };
        if density && !positive(rho) {
            out.push(
                Issue::warning("this analysis needs mass: the material has no density")
                    .on(EntityKind::Material, m.id),
            );
        }
    }
    if matches!(
        analysis.kind,
        AnalysisKind::SteadyHeat | AnalysisKind::TransientHeat { .. }
    ) {
        out.push(about(Issue::warning(
            "heat analyses use the numbers as given: conductivity, specific heat, density, film coefficient, flux and time must share one consistent unit system (with N, mm, t, s: mW/(mm K), mm2/(s2 K), t/mm3, mW/(mm2 K), mW/mm2)",
        )));
        let driven = analysis.subcases.iter().any(|sub| {
            let held = sub
                .constraint_set
                .and_then(|c| model.constraint_sets.get(&c))
                .is_some_and(|c| c.spcs.iter().any(|s| s.dofs.has(1)));
            let loaded = [sub.load_set, sub.temperature_set]
                .into_iter()
                .flatten()
                .flat_map(|id| set_ids(model, id))
                .filter_map(|id| model.load_sets.get(&id))
                .flat_map(|s| &s.loads)
                .any(|l| {
                    matches!(
                        l,
                        Load::NodalTemperature { .. }
                            | Load::Convection { .. }
                            | Load::HeatFlux { .. }
                            | Load::HeatSource { .. }
                    )
                });
            held || loaded
        });
        if !driven {
            out.push(about(Issue::warning(
                "no temperature, heat load or convection is applied",
            )));
        }
    }
}

/// The load sets behind a load set or combination id.
fn set_ids(model: &Model, id: u32) -> Vec<u32> {
    match model.load_combinations.get(&id) {
        Some(c) if !model.load_sets.contains_key(&id) => c.terms.iter().map(|t| t.1).collect(),
        _ => vec![id],
    }
}

/// Where a running job has got to, read from a line of its console output.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    Increment(u32),
    /// Total time (or load parameter) reached.
    Time(f64),
}

/// CalculiX prints `increment N attempt M` and `actual total time=T`.
pub fn progress(line: &str) -> Option<Progress> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("increment ") {
        let mut words = rest.split_whitespace();
        let n = words.next()?.parse().ok()?;
        return (words.next() == Some("attempt")).then_some(Progress::Increment(n));
    }
    let time = line.strip_prefix("actual total time=")?;
    time.trim()
        .parse()
        .ok()
        .filter(|t: &f64| t.is_finite())
        .map(Progress::Time)
}

/// The time (or load parameter) at which the analysis ends, where it has one.
pub fn end_time(analysis: &Analysis) -> Option<f64> {
    let steps = analysis.subcases.len().max(1) as f64;
    match analysis.kind {
        AnalysisKind::NonlinearStatic { .. } => {
            Some(analysis.settings.step_time.unwrap_or(1.0) * steps)
        }
        AnalysisKind::Transient {
            time_step,
            steps: n,
            ..
        }
        | AnalysisKind::TransientHeat {
            time_step,
            steps: n,
            ..
        } => Some(time_step * f64::from(n) * steps),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;

    #[test]
    fn every_type_is_offered_or_refused_with_a_reason() {
        let registry = Registry::builtin();
        for key in ["mystran", "calculix"] {
            let def = registry.get(key).unwrap().def();
            for t in AnalysisType::ALL {
                match t.availability(def) {
                    Availability::Available => {
                        let mut a = Analysis::default();
                        assert!(t.apply(&mut a), "{key} {t:?}");
                        assert_eq!(AnalysisType::of(&a), t, "{key}");
                        assert!(def.analyses.contains(&AnalysisFamily::of(&a.kind)));
                    }
                    Availability::NeedsOtherBuild(why) | Availability::NotOffered(why) => {
                        assert!(!why.is_empty(), "{key} {t:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn progress_is_read_from_calculix_output() {
        assert_eq!(
            progress(" increment 7 attempt 1 "),
            Some(Progress::Increment(7))
        );
        assert_eq!(
            progress(" actual total time=2.500000e-01"),
            Some(Progress::Time(0.25))
        );
        assert_eq!(progress("increment size= 1.0"), None);
        assert_eq!(progress("actual total time=nan"), None);
    }
}
