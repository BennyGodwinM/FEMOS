//! Every solution method the registry offers is run and compared with the
//! solver's default; the ones it calls unavailable are shown to be so.

mod common;

use std::sync::atomic::AtomicBool;

use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

fn settings(option: &MethodOption) -> JobSettings {
    let mut s = cross_settings();
    let solution = &mut s.solution;
    let value = option.value.to_string();
    match option.field {
        MethodField::EquationSolver => solution.equation_solver = Some(value),
        MethodField::Threads => solution.threads = Some(4),
        MethodField::EigenMethod => solution.eigen_method = Some(value),
        MethodField::Mass => solution.mass = Some(MassFormulation::Coupled),
        MethodField::Extra => {
            if let Some((name, value)) = option.value.split_once('=') {
                solution.extra.insert(name.into(), value.into());
            }
        }
    }
    s
}

/// A conduction problem: one end of the block held hot, the other cold.
fn heat() -> (Model, Analysis) {
    let mut m = block(12, 3, 3);
    if let Some(material) = m.materials.get_mut(&1) {
        material.thermal = Some(Thermal {
            conductivity: 50.0,
            specific_heat: 4.6e8,
        });
    }
    let across = 16;
    let hot = (1..=across)
        .map(|n| Load::NodalTemperature {
            node: 12 * across + n,
            temperature: 100.0,
        })
        .collect();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads: hot,
        },
    );
    (m, analysis("calculix", AnalysisKind::SteadyHeat))
}

fn problem(key: &str, family: AnalysisFamily) -> (Model, Analysis) {
    match family {
        AnalysisFamily::Static => (block(12, 3, 3), analysis(key, AnalysisKind::Static)),
        // Solid elements only, so every free degree of freedom has mass (GIV).
        AnalysisFamily::Modes => (block(10, 2, 2), analysis(key, modes(4))),
        AnalysisFamily::Buckling => fixture("plate_cantilever", "plate_cantilever_buckling"),
        AnalysisFamily::NonlinearStatic => {
            let kind = AnalysisKind::NonlinearStatic {
                large_displacement: true,
                initial_increment: 1.0,
                max_increments: 20,
            };
            (block(12, 3, 3), analysis(key, kind))
        }
        AnalysisFamily::SteadyHeat => heat(),
        AnalysisFamily::TransientHeat => {
            let (m, _) = heat();
            let kind = AnalysisKind::TransientHeat {
                time_step: 10.0,
                steps: 5,
            };
            (m, analysis(key, kind))
        }
        AnalysisFamily::FrequencyResponse => {
            let kind = AnalysisKind::FrequencyResponse {
                f_start: 10.0,
                f_end: 1000.0,
                steps: 3,
                damping: 0.02,
            };
            (block(10, 2, 2), analysis(key, kind))
        }
        AnalysisFamily::Transient => {
            let kind = AnalysisKind::Transient {
                time_step: 1e-5,
                steps: 10,
                damping: 0.02,
            };
            (block(10, 2, 2), analysis(key, kind))
        }
    }
}

/// The numbers a run is judged by.
fn numbers(results: &Results, family: AnalysisFamily) -> Vec<f64> {
    let last = results.sets.last().unwrap();
    let vector = |name: &str| {
        last.vector(name)
            .unwrap_or_else(|| {
                panic!(
                    "{family:?} {name}: {:?} {:?}",
                    results.sets.iter().map(|s| &s.title).collect::<Vec<_>>(),
                    last.vectors.iter().map(|v| &v.name).collect::<Vec<_>>()
                )
            })
            .values
            .clone()
    };
    match family {
        AnalysisFamily::Modes => results
            .sets
            .iter()
            .filter_map(|s| match s.kind {
                ResultKind::Mode { frequency_hz, .. } => Some(frequency_hz),
                _ => None,
            })
            .collect(),
        AnalysisFamily::Buckling => vec![buckling_factor(results, 1)],
        AnalysisFamily::SteadyHeat | AnalysisFamily::TransientHeat => vector(names::TEMPERATURE),
        _ => [names::T1, names::T2, names::T3]
            .iter()
            .flat_map(|n| vector(n))
            .collect(),
    }
}

fn compare(label: &str, a: &[f64], b: &[f64], tolerance: f64) {
    let scale = a.iter().fold(0.0f64, |s, v| s.max(v.abs()));
    assert!(scale > 0.0, "{label}: the default gave nothing");
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x - y).abs() <= tolerance * scale,
            "{label}: {x} against {y}"
        );
    }
}

fn every_offered_option(key: &str) {
    let Some(config) = config(key) else { return };
    let solver = Registry::builtin().get(key).unwrap();
    let def = solver.def();
    for &family in def.analyses {
        let (model, analysis) = problem(key, family);
        let base = numbers(
            &solve(&config, &model, &analysis, cross_settings()).results,
            family,
        );
        for option in def
            .methods
            .iter()
            .filter(|o| o.availability == Availability::Available && o.families.contains(&family))
        {
            let outcome = solve(&config, &model, &analysis, settings(option));
            let found = numbers(&outcome.results, family);
            let label = format!("{key} {family:?} {}", option.label);
            // Inverse power finds one root; dense buckling methods differ slightly.
            let expected = if option.value == "INV" { 1 } else { base.len() };
            assert_eq!(found.len(), expected, "{label}");
            let tolerance = if family == AnalysisFamily::Buckling {
                5e-3
            } else {
                1e-3
            };
            compare(&label, &base, &found, tolerance);
        }
    }
}

#[test]
fn every_mystran_option_agrees_with_the_default() {
    every_offered_option("mystran");
}

#[test]
fn every_calculix_option_agrees_with_the_default() {
    every_offered_option("calculix");
}

/// The choice reaches the solver: it says what it used.
#[test]
fn calculix_reports_the_chosen_method() {
    let Some(config) = config("calculix") else {
        return;
    };
    let log = |solver: Option<&str>, threads: Option<u32>| {
        let folder = scratch("log");
        let mut s = JobSettings {
            folder: folder.clone(),
            ..cross_settings()
        };
        s.solution.equation_solver = solver.map(str::to_string);
        s.solution.threads = threads;
        let mut job = Job::new(
            &Registry::builtin(),
            block(6, 2, 2),
            analysis("calculix", AnalysisKind::Static),
            config.clone(),
            s,
        )
        .unwrap();
        let turn = common::lock::acquire();
        let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
        drop(turn);
        let text = std::fs::read_to_string(&outcome.log_path).unwrap();
        let _ = std::fs::remove_dir_all(folder);
        (outcome.status, text)
    };
    let (status, text) = log(Some("iterative-cholesky"), None);
    assert!(
        status.ok && text.contains("using the iterative solver"),
        "{text}"
    );
    let (status, text) = log(Some("spooles"), Some(3));
    assert!(
        status.ok && text.contains("Using up to 3 cpu(s) for the stress calculation"),
        "{text}"
    );
    // The factorisation is held on one thread: see docs/SOLVERS.md.
    assert!(text.contains("Using up to 1 cpu(s) for spooles"), "{text}");
    for (value, library) in [("pardiso", "PARDISO"), ("pastix", "PASTIX")] {
        let (status, _) = log(Some(value), None);
        assert!(!status.ok, "{value} now runs: offer it in the registry");
        assert!(
            status
                .errors
                .join(" ")
                .contains(&format!("{library} library is not linked")),
            "{:?}",
            status.errors
        );
    }
}

#[test]
fn mystran_deck_carries_the_choices_and_user_params_win() {
    let solver = Registry::builtin().get("mystran").unwrap();
    let mut s = JobSettings::default();
    s.solution.equation_solver = Some("banded".into());
    let kind = AnalysisKind::Buckling { count: 2 };
    let mut a = analysis("mystran", kind);
    let model = block(2, 1, 1);
    s.solution.eigen_method = Some("mgiv".into());
    let deck = solver.write_deck(&model, &a, &s).unwrap().text;
    assert!(deck.contains("PARAM   SOLLIB  BANDED"), "{deck}");
    assert!(deck.contains("EIGR    ") && deck.contains("MGIV"), "{deck}");

    a.params.insert("SOLLIB".into(), "SPARSE".into());
    let written = solver.write_deck(&model, &a, &s).unwrap();
    assert!(
        written.text.contains("SPARSE") && !written.text.contains("BANDED"),
        "{}",
        written.text
    );
    assert!(
        written.warnings.iter().any(|w| w.contains("SOLLIB")),
        "{:?}",
        written.warnings
    );

    // Nothing chosen: nothing added.
    let plain = solver
        .write_deck(
            &model,
            &analysis("mystran", AnalysisKind::Static),
            &JobSettings::default(),
        )
        .unwrap()
        .text;
    assert!(!plain.contains("SOLLIB"), "{plain}");
}

#[test]
fn preflight_checks_the_choices() {
    let here = SolverConfig {
        executable: Some(std::env::current_exe().unwrap()),
        ..SolverConfig::default()
    };
    let issues = |key: &str, edit: fn(&mut SolutionOptions), kind: AnalysisKind| {
        let mut s = JobSettings::default();
        edit(&mut s.solution);
        let job = Job::new(
            &Registry::builtin(),
            block(2, 1, 1),
            analysis(key, kind),
            here.clone(),
            s,
        )
        .unwrap();
        job.preflight()
    };
    let bad = |s: &mut SolutionOptions| s.equation_solver = Some("wavefront".into());
    assert!(has_errors(&issues("mystran", bad, AnalysisKind::Static)));
    assert!(has_errors(&issues("calculix", bad, AnalysisKind::Static)));
    let pardiso = |s: &mut SolutionOptions| s.equation_solver = Some("pardiso".into());
    let found = issues("calculix", pardiso, AnalysisKind::Static);
    assert!(
        !has_errors(&found)
            && found
                .iter()
                .any(|i| i.message.contains("another CalculiX build")),
        "{found:?}"
    );
    let iterative = |s: &mut SolutionOptions| s.equation_solver = Some("iterative-scaling".into());
    let found = issues("calculix", iterative, modes(2));
    assert!(
        !has_errors(&found) && found.iter().any(|i| i.message.contains("default solver")),
        "{found:?}"
    );
    let threads = |s: &mut SolutionOptions| s.threads = Some(8);
    assert!(issues("mystran", threads, AnalysisKind::Static)
        .iter()
        .any(|i| i.message.contains("single-threaded")));
}

/// Run times on a refined block, for docs/SOLVERS.md:
/// `cargo test -p sf-solve --test solution -- --ignored --nocapture`.
/// `SF_TIMING=nx,n` sets the mesh, `SF_TIMING_SOLVER` one solver key.
#[test]
#[ignore = "takes many minutes"]
fn timings() {
    let size = std::env::var("SF_TIMING").unwrap_or_else(|_| "100,16".into());
    let (nx, n) = size
        .split_once(',')
        .map(|(a, b)| (a.parse::<u32>().unwrap(), b.parse::<u32>().unwrap()))
        .unwrap();
    let only = std::env::var("SF_TIMING_SOLVER").ok();
    println!("mesh {nx}x{n}x{n}, {} nodes", (nx + 1) * (n + 1) * (n + 1));
    for key in ["calculix", "mystran"] {
        if only.as_deref().is_some_and(|o| o != key) {
            continue;
        }
        let Some(mut config) = config(key) else {
            continue;
        };
        config.timeout_seconds = Some(common::lock::timeout_seconds());
        let solver = Registry::builtin().get(key).unwrap();
        for (family, kind) in [
            (AnalysisFamily::Static, AnalysisKind::Static),
            (AnalysisFamily::Modes, modes(6)),
        ] {
            let mut choices: Vec<(String, JobSettings)> =
                vec![("default".into(), cross_settings())];
            for o in solver.def().methods {
                // The dense eigen methods are for small models only.
                let dense = matches!(o.value, "GIV" | "MGIV" | "LANCZOS" | "spooles");
                if o.availability != Availability::Available
                    || !o.families.contains(&family)
                    || dense
                {
                    continue;
                }
                if o.field == MethodField::Threads {
                    for t in [2, 4, 8, 16] {
                        let mut s = cross_settings();
                        s.solution.threads = Some(t);
                        choices.push((format!("{t} threads"), s));
                    }
                } else {
                    choices.push((o.label.into(), settings(o)));
                }
            }
            let mut base: Vec<f64> = Vec::new();
            for (label, mut s) in choices {
                let folder = scratch("timing");
                s.folder = folder.clone();
                let mut job = Job::new(
                    &Registry::builtin(),
                    block(nx, n, n),
                    analysis(key, kind.clone()),
                    config.clone(),
                    s,
                )
                .unwrap();
                let turn = common::lock::acquire();
                let o = job.run(&mut |_| {}, &AtomicBool::new(false));
                drop(turn);
                let seconds = o.duration.as_secs_f64();
                if !o.status.ok {
                    println!(
                        "| {key} | {family:?} | {label} | {seconds:.1} | FAILED {:?} {:?} |",
                        o.end, o.status.errors
                    );
                    continue;
                }
                let found = numbers(&o.results, family);
                if base.is_empty() {
                    base.clone_from(&found);
                }
                let scale = base.iter().fold(0.0f64, |s, v| s.max(v.abs()));
                let worst = base
                    .iter()
                    .zip(&found)
                    .fold(0.0f64, |w, (a, b)| w.max((a - b).abs() / scale));
                println!("| {key} | {family:?} | {label} | {seconds:.1} | {worst:.1e} |");
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }
}
