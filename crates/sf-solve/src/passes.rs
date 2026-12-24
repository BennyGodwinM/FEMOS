//! What a run needs beyond one solver start: the natural frequencies of a
//! damping table against frequency, the repeated solutions of a film
//! coefficient that depends on temperature, and the checks of both and of
//! radiation.

use std::collections::{BTreeMap, BTreeSet};

use sf_model::results::names;
use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, AnalysisKind, DampingForm, DynamicMethod, FunctionDomain, Id, Load, Model,
    OutputRequests, ResultKind, Results, Subcase,
};

use crate::Issue;

/// Most solutions of a temperature-dependent film coefficient, where the
/// analysis does not say.
pub const DEFAULT_FILM_PASSES: u32 = 30;
/// Relative change of the film coefficient at which the passes stop, where the
/// analysis does not say.
pub const DEFAULT_FILM_TOLERANCE: f64 = 1e-4;

/// The Stefan-Boltzmann constant, W/(m2 K4) (CODATA 2018).
pub const STEFAN_BOLTZMANN_SI: f64 = 5.670_374_419e-8;

/// Mass unit (kg), time unit (s) and whether the system is a US one, read from
/// a units label such as `N, mm, t, s`. `None` when the label does not say.
fn mass_and_time(units: &str) -> Option<(f64, f64, bool)> {
    let words: Vec<String> = units
        .split(|c: char| !(c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let find = |table: &[(&str, f64)]| {
        table
            .iter()
            .find(|(name, _)| words.iter().any(|w| w == name))
            .map(|&(_, v)| v)
    };
    let us = words
        .iter()
        .any(|w| ["lbf", "lbm", "slug", "slinch", "in", "ft", "inch"].contains(&w.as_str()));
    if words.iter().any(|w| w == "si") {
        return Some((1.0, 1.0, false));
    }
    let time = find(&[("ms", 1e-3), ("s", 1.0), ("sec", 1.0)])?;
    let mass = find(&[
        ("kg", 1.0),
        ("t", 1000.0),
        ("tonne", 1000.0),
        ("g", 1e-3),
        ("lbm", 0.453_592_37),
        ("slug", 14.593_902_94),
        ("slinch", 175.126_835),
    ]);
    let mass = match mass {
        Some(m) => m,
        None => {
            let force = find(&[("kn", 1000.0), ("n", 1.0), ("lbf", 4.448_221_615)])?;
            let length = find(&[
                ("mm", 1e-3),
                ("m", 1.0),
                ("in", 0.0254),
                ("inch", 0.0254),
                ("ft", 0.3048),
            ])?;
            force * time * time / length
        }
    };
    Some((mass, time, us))
}

/// The size in kelvin of the degree of a temperature scale with this absolute
/// zero; `None` for a zero that is none of the four scales'.
fn degrees(absolute_zero: f64, us: bool) -> Option<&'static [f64]> {
    let near = |v: f64| (absolute_zero - v).abs() < 0.5;
    if near(-273.15) {
        Some(&[1.0])
    } else if near(-459.67) {
        Some(&[5.0 / 9.0])
    } else if near(0.0) {
        Some(if us { &[5.0 / 9.0, 1.0] } else { &[1.0] })
    } else {
        None
    }
}

/// The Stefan-Boltzmann constant in the units a label names, on the temperature
/// scale with this absolute zero.
pub fn stefan_boltzmann_for(units: &str, absolute_zero: f64) -> Option<f64> {
    let (mass, time, us) = mass_and_time(units)?;
    let k = *degrees(absolute_zero, us)?.first()?;
    Some(STEFAN_BOLTZMANN_SI * time.powi(3) * k.powi(4) / mass)
}

fn used_loads<'a>(model: &'a Model, analysis: &Analysis) -> Vec<&'a Load> {
    let mut sets = BTreeSet::new();
    for s in &analysis.subcases {
        if let Some(id) = s.load_set {
            sets.insert(id);
            if let Some(c) = model.load_combinations.get(&id) {
                sets.extend(c.terms.iter().map(|t| t.1));
            }
        }
    }
    sets.iter()
        .filter_map(|id| model.load_sets.get(id))
        .flat_map(|s| &s.loads)
        .collect()
}

fn is_heat(kind: &AnalysisKind) -> bool {
    matches!(
        kind,
        AnalysisKind::SteadyHeat | AnalysisKind::TransientHeat { .. }
    )
}

/// Errors and warnings about damping tables, film functions and radiation.
pub(crate) fn check(model: &Model, analysis: &Analysis, out: &mut Vec<Issue>) {
    let about = |i: Issue| i.on(EntityKind::Analysis, analysis.id);
    check_damping(model, analysis, out);
    if !analysis.settings.frequencies.is_empty()
        && matches!(analysis.kind, AnalysisKind::FrequencyResponse { .. })
    {
        out.push(about(Issue::warning(
            "the analysis lists its frequencies; CalculiX does not take a list and places its points between the natural frequencies of the range instead",
        )));
    }
    if !is_heat(&analysis.kind) {
        return;
    }
    let s = &analysis.settings;
    let loads = used_loads(model, analysis);
    let mut radiates = false;
    let mut films = BTreeSet::new();
    for load in loads {
        match *load {
            Load::Radiation {
                element,
                emissivity,
                ambient,
                ..
            } => {
                radiates = true;
                if !(emissivity > 0.0 && emissivity <= 1.0) {
                    out.push(
                        Issue::error("an emissivity lies above 0 and at most 1")
                            .on(EntityKind::Element, element),
                    );
                }
                if s.absolute_zero.is_some_and(|zero| ambient < zero) {
                    out.push(
                        Issue::error("the ambient temperature of radiation is below absolute zero")
                            .on(EntityKind::Element, element),
                    );
                }
            }
            Load::Convection {
                function: Some(f), ..
            } => {
                films.insert(f);
            }
            _ => {}
        }
    }
    if radiates {
        match (s.stefan_boltzmann, s.absolute_zero) {
            (Some(sigma), Some(zero)) => match mass_and_time(&model.units) {
                None => out.push(about(Issue::warning(format!(
                    "the Stefan-Boltzmann constant cannot be checked: the model's units label (\"{}\") names no mass and time unit (for example \"N, mm, t, s\")",
                    model.units
                )))),
                Some((mass, time, us)) => match degrees(zero, us) {
                    None => out.push(about(Issue::error(format!(
                        "absolute zero {zero} is that of no scale FEMOS knows (0, -273.15, -459.67)"
                    )))),
                    Some(sizes) => {
                        let expected: Vec<f64> = sizes
                            .iter()
                            .map(|k| STEFAN_BOLTZMANN_SI * time.powi(3) * k.powi(4) / mass)
                            .collect();
                        if !expected.iter().any(|e| (sigma / e - 1.0).abs() < 5e-3) {
                            out.push(about(Issue::error(format!(
                                "the Stefan-Boltzmann constant {sigma:e} does not match the units \"{}\": expected {:.6e}",
                                model.units,
                                expected.first().copied().unwrap_or(0.0)
                            ))));
                        }
                    }
                },
            },
            _ => out.push(about(Issue::error(
                "radiation needs the Stefan-Boltzmann constant and absolute zero in the model's units (analysis settings)",
            ))),
        }
    }
    for id in films {
        let good = model.functions.get(&id).is_some_and(|f| {
            f.domain == FunctionDomain::Temperature
                && !f.points.is_empty()
                && f.points.iter().all(|p| p[1].is_finite() && p[1] >= 0.0)
        });
        if !good {
            out.push(about(Issue::error(format!(
                "function {id} of a film coefficient must be a function of temperature with factors of 0 or more"
            ))));
        }
        if matches!(analysis.kind, AnalysisKind::TransientHeat { .. }) {
            out.push(about(Issue::error(
                "a film coefficient that depends on temperature is solved for steady heat only: CalculiX's *FILM takes no table against temperature, and FEMOS can repeat only a steady solution",
            )));
        } else if analysis.subcases.len() > 1 {
            out.push(about(Issue::error(
                "a film coefficient that depends on temperature takes one subcase per analysis",
            )));
        }
    }
    if s.film_passes == Some(0) || s.film_tolerance.is_some_and(|t| t.is_nan() || t <= 0.0) {
        out.push(about(Issue::error(
            "the film passes and their tolerance must be positive",
        )));
    }
}

fn check_damping(model: &Model, analysis: &Analysis, out: &mut Vec<Issue>) {
    let about = |i: Issue| i.on(EntityKind::Analysis, analysis.id);
    let Some(table) = analysis.settings.frequency_damping else {
        return;
    };
    if !matches!(
        analysis.kind,
        AnalysisKind::FrequencyResponse { .. } | AnalysisKind::Transient { .. }
    ) {
        return;
    }
    if analysis.settings.method == DynamicMethod::Direct {
        out.push(about(Issue::error(
            "damping against frequency is modal damping: a direct solution takes Rayleigh damping only",
        )));
    }
    let good = model.functions.get(&table.function).is_some_and(|f| {
        f.domain == FunctionDomain::Frequency
            && !f.points.is_empty()
            && f.points.iter().all(|p| {
                p[1].is_finite()
                    && match table.form {
                        DampingForm::Q => p[1] > 0.0,
                        _ => p[1] >= 0.0,
                    }
            })
    });
    if !good {
        out.push(about(Issue::error(format!(
            "damping: function {} must be a function of frequency with values of 0 or more (above 0 for Q)",
            table.function
        ))));
    }
    let held: BTreeSet<Option<Id>> = analysis.subcases.iter().map(|s| s.constraint_set).collect();
    if held.len() > 1 {
        out.push(about(Issue::error(
            "damping against frequency takes one constraint set per analysis: the frequencies depend on it",
        )));
    }
    if analysis.settings.rayleigh.is_some() {
        out.push(about(Issue::warning(
            "Rayleigh damping is given, so the damping table is not used",
        )));
    }
}

/// Whether the deck of this analysis waits for the natural frequencies.
pub(crate) fn needs_frequencies(analysis: &Analysis) -> bool {
    analysis.settings.frequency_damping.is_some()
        && analysis.settings.rayleigh.is_none()
        && analysis.settings.method == DynamicMethod::Modal
        && matches!(
            analysis.kind,
            AnalysisKind::FrequencyResponse { .. } | AnalysisKind::Transient { .. }
        )
}

/// The modes analysis whose frequencies the damping table is read at.
pub(crate) fn modes_of(analysis: &Analysis) -> Analysis {
    let subcase = analysis.subcases.first().map(|s| Subcase {
        id: 1,
        constraint_set: s.constraint_set,
        mpc_set: s.mpc_set,
        ..Subcase::default()
    });
    Analysis {
        id: analysis.id,
        title: "modes".into(),
        solver: analysis.solver.clone(),
        kind: AnalysisKind::Modes {
            count: analysis
                .settings
                .modes
                .unwrap_or(sf_calculix::DEFAULT_RETAINED_MODES)
                .max(1),
            f_min: None,
            f_max: None,
            method: String::new(),
        },
        subcases: subcase.into_iter().collect(),
        outputs: OutputRequests {
            stress: false,
            element_forces: false,
            constraint_forces: false,
            ..OutputRequests::default()
        },
        solution: analysis.solution.clone(),
        ..Analysis::default()
    }
}

/// The frequencies of a modes run, in mode order.
pub(crate) fn frequencies(results: &Results) -> Vec<f64> {
    let mut found: BTreeMap<u32, f64> = BTreeMap::new();
    for set in &results.sets {
        if let ResultKind::Mode {
            index,
            frequency_hz,
            ..
        } = set.kind
        {
            found.insert(index, frequency_hz);
        }
    }
    found.into_values().collect()
}

/// A film load whose coefficient follows the temperature, and the coefficient
/// it is solved with at present.
pub(crate) struct Film {
    set: Id,
    at: usize,
    function: Id,
    base: f64,
    element: Id,
    face: Option<(Id, Id)>,
    /// Factor on `base` in the present pass.
    scale: f64,
}

/// The film loads of a steady heat analysis that depend on temperature.
pub(crate) fn films(model: &Model, analysis: &Analysis) -> Vec<Film> {
    if analysis.kind != AnalysisKind::SteadyHeat {
        return Vec::new();
    }
    let mut out = Vec::new();
    for set in model.load_sets.values() {
        for (at, load) in set.loads.iter().enumerate() {
            if let Load::Convection {
                element,
                face,
                coefficient,
                ambient,
                function: Some(function),
                ..
            } = *load
            {
                let scale = model
                    .functions
                    .get(&function)
                    .and_then(|f| f.value(ambient))
                    .unwrap_or(1.0);
                out.push(Film {
                    set: set.id,
                    at,
                    function,
                    base: coefficient,
                    element,
                    face,
                    scale,
                });
            }
        }
    }
    out
}

/// The model with every temperature-dependent coefficient fixed at its present
/// value.
pub(crate) fn frozen(model: &Model, films: &[Film]) -> Model {
    let mut out = model.clone();
    for f in films {
        if let Some(Load::Convection {
            coefficient,
            function,
            ..
        }) = out
            .load_sets
            .get_mut(&f.set)
            .and_then(|s| s.loads.get_mut(f.at))
        {
            *coefficient = f.base * f.scale;
            *function = None;
        }
    }
    out
}

/// Takes the coefficients of the next pass from the temperatures of the last,
/// moving `relax` of the way there, and returns the largest relative change
/// the temperatures ask for.
pub(crate) fn update(
    model: &Model,
    films: &mut [Film],
    results: &Results,
    relax: f64,
) -> Result<f64, String> {
    let temperatures = results
        .sets
        .last()
        .and_then(|s| s.vector(names::TEMPERATURE))
        .ok_or("the run has no temperatures to take the film coefficient at")?;
    let mut worst: f64 = 0.0;
    for f in films {
        let nodes = model
            .elements
            .get(&f.element)
            .and_then(|e| sf_calculix::face_nodes(e, f.face))
            .unwrap_or_default();
        let values: Vec<f64> = nodes.iter().filter_map(|&n| temperatures.get(n)).collect();
        if values.is_empty() {
            return Err(format!(
                "no temperature on the face of element {} to take the film coefficient at",
                f.element
            ));
        }
        let surface = values.iter().sum::<f64>() / values.len() as f64;
        let wanted = model
            .functions
            .get(&f.function)
            .and_then(|g| g.value(surface))
            .ok_or_else(|| format!("function {} has no points", f.function))?;
        let size = f.scale.abs().max(wanted.abs());
        if size > 0.0 {
            worst = worst.max((wanted - f.scale).abs() / size);
        }
        f.scale += relax * (wanted - f.scale);
    }
    Ok(worst)
}
