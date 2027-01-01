//! Elmer against closed forms, one for each analysis and each kind of load the
//! translator writes. Every case is exact for the mesh (uniform states, or the
//! discrete chain of a bar held to axial motion), so a difference is the
//! translator's and not the mesh's. Recorded in `docs/BENCHMARKS.md`, "Elmer".
//! Skipped, visibly, without an `ElmerSolver.exe`. Units: N, mm, t, s, degrees
//! Celsius, mW. Run with `-- --nocapture` to see every value.

#![allow(clippy::unwrap_used)]

mod common;

use std::f64::consts::PI;
use std::sync::atomic::AtomicBool;

use common::bar::*;
use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

fn job(kind: AnalysisKind) -> Analysis {
    let load_set = (!matches!(kind, AnalysisKind::Modes { .. })).then_some(1);
    Analysis {
        id: 1,
        title: "bench".into(),
        solver: "elmer".into(),
        kind,
        subcases: vec![Subcase {
            id: 1,
            load_set,
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    }
}

fn run(config: &SolverConfig, model: &Model, analysis: &Analysis) -> JobOutcome {
    let folder = scratch("elmer_bench");
    let settings = JobSettings {
        folder: folder.clone(),
        solution: analysis.solution.clone(),
        ..JobSettings::default()
    };
    let mut job = Job::new(
        &Registry::builtin(),
        model.clone(),
        analysis.clone(),
        config.clone(),
        settings,
    )
    .unwrap();
    let issues = job.preflight();
    assert!(!has_errors(&issues), "{issues:?}");
    let turn = lock::acquire();
    let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
    drop(turn);
    assert!(
        outcome.status.ok,
        "{:?} (folder {}; {})",
        outcome.status.errors,
        folder.display(),
        lock::limit_note()
    );
    let _ = std::fs::remove_dir_all(folder);
    outcome
}

fn check(name: &str, value: f64, reference: f64, limit: f64) {
    let error = percent(value, reference);
    let line = format!("BENCH elmer {name}: {value:.9e} against {reference:.9e}, {error:+.5}%");
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
    assert!(error.abs() <= limit, "{line} (limit {limit}%)");
}

/// Uniform tension: u = F L / (E A), contraction nu sigma s / E, stress F / A,
/// the same by forces on nodes and by a (negative) pressure on the end face.
#[test]
fn bar_in_tension_by_nodal_forces_and_by_pressure() {
    let Some(config) = config("elmer") else {
        return;
    };
    let (n, nu, force) = (4, 0.3, 1000.0);
    let sigma = force / (SIDE * SIDE);
    for way in ["nodal forces", "pressure"] {
        let mut m = bar(n, nu);
        hold_root_free_to_contract(&mut m);
        if way == "pressure" {
            load(
                &mut m,
                Load::Pressure {
                    element: n,
                    pressure: -sigma,
                    face: tip_face(n),
                    direction: None,
                },
            );
        } else {
            for node in tip(n) {
                load(
                    &mut m,
                    Load::Force {
                        node,
                        cs: 0,
                        vector: [force / 4.0, 0.0, 0.0],
                    },
                );
            }
        }
        let outcome = run(&config, &m, &job(AnalysisKind::Static));
        let set = &outcome.results.sets[0];
        check(
            &format!("tension by {way}, tip displacement"),
            mean(set, names::T1, &tip(n)),
            sigma * LENGTH / E,
            1e-6,
        );
        // Node 3 of each station is at (s, s): both lateral components.
        for (name, component) in [("y", names::T2), ("z", names::T3)] {
            check(
                &format!("tension by {way}, contraction along {name}"),
                mean(set, component, &[4 * n + 3]),
                -nu * sigma * SIDE / E,
                1e-6,
            );
        }
        check(
            &format!("tension by {way}, axial stress at mid length"),
            mean(set, &names::solid(names::X_NORMAL_STRESS), &tip(n / 2)),
            sigma,
            1e-6,
        );
        check(
            &format!("tension by {way}, von Mises stress at mid length"),
            mean(set, &names::solid(names::VON_MISES_STRESS), &tip(n / 2)),
            sigma,
            1e-6,
        );
    }
}

fn nodes_at_x(m: &Model, x: f64) -> Vec<Id> {
    m.nodes
        .values()
        .filter(|n| (n.xyz[0] - x).abs() < 1e-9)
        .map(|n| n.id)
        .collect()
}

/// The patch test in every element kind the translator writes: uniform tension
/// by a pressure on the end, and uniform conduction by a flux into it. Both are
/// in the space of every element, so each kind must give them to round-off; a
/// wrong node order of an element or of a face element would not.
#[test]
fn every_element_kind_gives_uniform_tension_and_conduction() {
    use ElementKind::*;
    let Some(config) = config("elmer") else {
        return;
    };
    let (n, nu, sigma, flux, t0) = (2, 0.3, 10.0, 9.0, 100.0);
    for kind in [Tetra4, Tetra10, Penta6, Penta15, Hexa8, Hexa20] {
        let name = kind.name();
        let (mut m, end) = bar_of(kind, n, nu);
        let (root, tip_nodes) = (nodes_at_x(&m, 0.0), nodes_at_x(&m, LENGTH));
        let all: Vec<Id> = m.nodes.keys().copied().collect();
        for &node in &root {
            hold(&mut m, node, &[1], 0.0);
        }
        hold(&mut m, 1, &[2, 3], 0.0);
        hold(&mut m, 2, &[3], 0.0);
        for &(element, pair) in &end {
            load(
                &mut m,
                Load::Pressure {
                    element,
                    pressure: -sigma,
                    face: Some(pair),
                    direction: None,
                },
            );
        }
        let outcome = run(&config, &m, &job(AnalysisKind::Static));
        let set = &outcome.results.sets[0];
        check(
            &format!("{name}, tension, end displacement"),
            mean(set, names::T1, &tip_nodes),
            sigma * LENGTH / E,
            1e-6,
        );
        check(
            &format!("{name}, tension, contraction"),
            mean(set, names::T2, &[4 * n + 3]),
            -nu * sigma * SIDE / E,
            1e-6,
        );
        check(
            &format!("{name}, tension, axial stress over all nodes"),
            mean(set, &names::solid(names::X_NORMAL_STRESS), &all),
            sigma,
            1e-6,
        );

        let (mut m, end) = bar_of(kind, n, nu);
        for &node in &root {
            hold(&mut m, node, &[1], t0);
        }
        for &(element, pair) in &end {
            load(
                &mut m,
                Load::HeatFlux {
                    element,
                    face: Some(pair),
                    flux,
                    bottom: false,
                },
            );
        }
        let outcome = run(&config, &m, &job(AnalysisKind::SteadyHeat));
        check(
            &format!("{name}, conduction, end temperature"),
            mean(&outcome.results.sets[0], names::TEMPERATURE, &tip_nodes),
            t0 + flux * LENGTH / K,
            1e-6,
        );
    }
}

/// A bar under its own weight along its axis, Poisson's ratio zero:
/// u(L) = rho a L^2 / (2 E), exact at the nodes of linear elements.
#[test]
fn bar_under_its_own_weight() {
    let Some(config) = config("elmer") else {
        return;
    };
    let (n, accel) = (4, 9810.0e3);
    let mut m = bar(n, 0.0);
    hold_root_free_to_contract(&mut m);
    load(
        &mut m,
        Load::Gravity {
            cs: 0,
            accel: [accel, 0.0, 0.0],
        },
    );
    let outcome = run(&config, &m, &job(AnalysisKind::Static));
    check(
        "own weight, tip displacement",
        mean(&outcome.results.sets[0], names::T1, &tip(n)),
        RHO * accel * LENGTH * LENGTH / (2.0 * E),
        1e-6,
    );
}

/// Axial modes of a fixed-free bar held to axial motion, Poisson's ratio zero.
/// With kappa = (2 j - 1) pi / (2 L), h the element length and c^2 = E / rho,
/// the chain of linear elements has
/// omega^2 = 6 c^2 (1 - cos kappa h) / (h^2 (2 + cos kappa h)) with the
/// consistent mass; the lumped one would give (2 c / h) sin(kappa h / 2), 0.3%,
/// 2.9% and 7.7% lower in these three modes, so the two cannot be mistaken. Elmer 26.1
/// cannot lump in an eigen analysis: asking for it must say so and still give
/// the consistent answer.
#[test]
fn axial_modes_and_a_lumped_mass_that_is_refused_aloud() {
    let Some(config) = config("elmer") else {
        return;
    };
    let n = 8;
    let mut m = bar(n, 0.0);
    for i in 0..=n {
        for node in tip(i) {
            hold(&mut m, node, if i == 0 { &[1, 2, 3] } else { &[2, 3] }, 0.0);
        }
    }
    let h = LENGTH / f64::from(n);
    let c = (E / RHO).sqrt();
    for lumped in [false, true] {
        let mut a = job(modes(3));
        a.solution.mass = lumped.then_some(MassFormulation::Lumped);
        let outcome = run(&config, &m, &a);
        let said = outcome.deck_warnings.iter().any(|w| w.contains("DNAUPD"));
        assert_eq!(said, lumped, "{:?}", outcome.deck_warnings);
        for j in 1..=3 {
            let kappa = f64::from(2 * j - 1) * PI / (2.0 * LENGTH);
            let omega =
                c / h * (6.0 * (1.0 - (kappa * h).cos()) / (2.0 + (kappa * h).cos())).sqrt();
            check(
                &format!(
                    "axial mode {j}, consistent mass{} (Hz)",
                    if lumped { ", lumped asked for" } else { "" }
                ),
                frequency(&outcome.results, j as usize),
                omega / (2.0 * PI),
                1e-4,
            );
        }
    }
}

/// Steady conduction along the bar from a held temperature: a flux q gives
/// T(L) = T0 + q L / k; a film h to Ta gives
/// T(L) = (k T0 / L + h Ta) / (k / L + h); a power P on the end nodes gives
/// T(L) = T0 + P L / (k A).
#[test]
fn steady_conduction_with_flux_film_and_point_sources() {
    let Some(config) = config("elmer") else {
        return;
    };
    let (n, t0) = (4, 100.0);
    let start = || {
        let mut m = bar(n, 0.3);
        for node in tip(0) {
            hold(&mut m, node, &[1], t0);
        }
        m
    };
    let end = |m: &Model| {
        let outcome = run(&config, m, &job(AnalysisKind::SteadyHeat));
        mean(
            outcome.results.sets.last().unwrap(),
            names::TEMPERATURE,
            &tip(n),
        )
    };

    let flux = 9.0;
    let mut m = start();
    load(
        &mut m,
        Load::HeatFlux {
            element: n,
            face: tip_face(n),
            flux,
            bottom: false,
        },
    );
    check(
        "conduction, flux into the end",
        end(&m),
        t0 + flux * LENGTH / K,
        1e-6,
    );

    let (film, ambient) = (0.5, 20.0);
    let mut m = start();
    load(
        &mut m,
        Load::Convection {
            element: n,
            face: tip_face(n),
            coefficient: film,
            ambient,
            function: None,
            bottom: false,
        },
    );
    check(
        "conduction, film on the end",
        end(&m),
        (K * t0 / LENGTH + film * ambient) / (K / LENGTH + film),
        1e-6,
    );

    let power = 600.0;
    let mut m = start();
    for node in tip(n) {
        load(
            &mut m,
            Load::HeatSource {
                node,
                power: power / 4.0,
            },
        );
    }
    check(
        "conduction, power on the end nodes",
        end(&m),
        t0 + power * LENGTH / (K * SIDE * SIDE),
        1e-6,
    );
}

/// A bar that starts at Ti and loses heat through a film on one end, the film
/// so weak (Biot number 0.001) that the bar stays at one temperature:
/// T(t) = Ta + (Ti - Ta) exp(-h t / (rho c L)). The closed form is of the
/// lumped body, so the limit holds the Biot number and the time stepping.
#[test]
fn transient_cooling_of_a_bar_through_a_weak_film() {
    let Some(config) = config("elmer") else {
        return;
    };
    let (n, initial, ambient) = (4, 100.0, 20.0);
    let film = 0.001 * K / LENGTH;
    let tau = RHO * C * LENGTH / film;
    let (steps, time_step) = (100u32, tau / 50.0);
    let mut m = bar(n, 0.3);
    load(
        &mut m,
        Load::Convection {
            element: n,
            face: tip_face(n),
            coefficient: film,
            ambient,
            function: None,
            bottom: false,
        },
    );
    let mut a = job(AnalysisKind::TransientHeat { time_step, steps });
    a.settings.initial_temperature = Some(initial);
    let outcome = run(&config, &m, &a);
    let sets = &outcome.results.sets;
    assert_eq!(sets.len(), steps as usize, "one set per time step");
    let all: Vec<Id> = m.nodes.keys().copied().collect();
    for step in [50usize, 100] {
        let set = &sets[step - 1];
        let time = step as f64 * time_step;
        assert!(
            matches!(set.kind, ResultKind::Step { time: t } if (t - time).abs() <= 1e-9 * time),
            "{:?}",
            set.kind
        );
        check(
            &format!(
                "cooling through a film, mean temperature at t = {} tau",
                step / 50
            ),
            mean(set, names::TEMPERATURE, &all) - ambient,
            (initial - ambient) * (-time / tau).exp(),
            0.2,
        );
    }
}
