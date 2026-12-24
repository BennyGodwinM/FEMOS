//! Repeated runs of the two cases that have failed now and then. Long; run with
//! `cargo test -p sf-solve --test stress -- --ignored --nocapture`.
//! `STRESS_RUNS` (default 20) and `STRESS_LIMIT` (seconds per run, default 600)
//! change it. Every run that fails, stalls or differs from the first keeps its
//! job folder; nothing is retried.

mod common;

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use common::*;
use sf_model::*;
use sf_solve::*;

fn number(name: &str, otherwise: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(otherwise)
}

/// The largest translation difference from the first run, relative to the
/// largest translation.
fn difference(first: &Results, now: &Results) -> f64 {
    let (mut largest, mut off) = (0.0_f64, 0.0_f64);
    for (a, b) in first.sets.iter().zip(&now.sets) {
        for name in [names::T1, names::T2, names::T3] {
            let (Some(a), Some(b)) = (a.vector(name), b.vector(name)) else {
                return f64::INFINITY;
            };
            if a.ids != b.ids {
                return f64::INFINITY;
            }
            for (x, y) in a.values.iter().zip(&b.values) {
                largest = largest.max(x.abs());
                off = off.max((x - y).abs());
            }
        }
    }
    off / largest.max(f64::MIN_POSITIVE)
}

fn repeat(key: &str, label: &str, model: Model, solution: SolutionOptions) {
    let Some(mut config) = config(key) else {
        return;
    };
    let runs = number("STRESS_RUNS", 20);
    config.timeout_seconds = Some(f64::from(number("STRESS_LIMIT", 600)));
    let folder = scratch("stress");
    let mut analysis = analysis(key, AnalysisKind::Static);
    analysis.solution = solution;
    let mut first: Option<Results> = None;
    let mut failures = Vec::new();
    let mut seconds = Vec::new();
    for run in 1..=runs {
        let settings = JobSettings {
            folder: folder.clone(),
            name: Some(format!("run{run}")),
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
        let started = Instant::now();
        let turn = common::lock::acquire();
        let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
        drop(turn);
        let took = started.elapsed().as_secs_f64();
        seconds.push(took);
        let off = first
            .as_ref()
            .map_or(0.0, |f| difference(f, &outcome.results));
        let bad = !outcome.status.ok || off > 1e-6;
        let kept = job.folder().map(|f| f.display().to_string());
        println!(
            "{label} run {run}: {took:.1} s, {:?}, ok {}, difference {off:.2e}",
            outcome.end, outcome.status.ok
        );
        if bad {
            failures.push(format!(
                "run {run}: {:?}, exit {:?}, difference {off:.2e}, {:?}, folder {kept:?}",
                outcome.end, outcome.exit_code, outcome.status.errors
            ));
        } else {
            if first.is_none() {
                first = Some(outcome.results);
            }
            if let Some(f) = job.folder() {
                let _ = std::fs::remove_dir_all(f);
            }
        }
    }
    seconds.sort_by(f64::total_cmp);
    println!(
        "{label}: {} of {runs} failed; run time {:.1} / {:.1} / {:.1} s (least / median / most)",
        failures.len(),
        seconds.first().copied().unwrap_or_default(),
        seconds.get(seconds.len() / 2).copied().unwrap_or_default(),
        seconds.last().copied().unwrap_or_default(),
    );
    assert!(failures.is_empty(), "{label}:\n{}", failures.join("\n"));
    let _ = std::fs::remove_dir(folder);
}

#[test]
#[ignore = "minutes to an hour"]
fn mystran_on_the_60_by_12_by_12_block() {
    repeat(
        "mystran",
        "MYSTRAN 60x12x12",
        block(60, 12, 12),
        SolutionOptions::default(),
    );
}

#[test]
#[ignore = "minutes to an hour"]
fn calculix_iterative_solver_with_threads() {
    for solver in ["iterative-scaling", "iterative-cholesky"] {
        let solution = SolutionOptions {
            equation_solver: Some(solver.into()),
            threads: Some(8),
            ..SolutionOptions::default()
        };
        repeat("calculix", solver, block(60, 12, 12), solution);
    }
}
