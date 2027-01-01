//! The job runner itself: cancel, time limit, fatal decks, paths with spaces,
//! missing executables, pre-flight findings.

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sf_model::*;
use sf_solve::*;

fn job(config: &SolverConfig, model: Model, analysis: Analysis, folder: PathBuf) -> Job {
    let settings = JobSettings {
        folder,
        ..JobSettings::default()
    };
    Job::new(
        &Registry::builtin(),
        model,
        analysis,
        config.clone(),
        settings,
    )
    .unwrap()
}

fn alive(pid: u32) -> bool {
    let out = if cfg!(windows) {
        std::process::Command::new("tasklist")
            .args(["/NH", "/FI", &format!("PID eq {pid}")])
            .output()
    } else {
        std::process::Command::new("ps")
            .args(["-p", &pid.to_string()])
            .output()
    };
    String::from_utf8_lossy(&out.unwrap().stdout).contains(&pid.to_string())
}

/// A job that takes far longer than the test waits.
fn long_job(config: &SolverConfig, folder: PathBuf) -> Job {
    job(
        config,
        block(120, 16, 16),
        analysis(&config.key, modes(60)),
        folder,
    )
}

#[test]
fn cancel_ends_the_process() {
    let _turn = common::lock::acquire();
    for key in ["mystran", "calculix"] {
        let Some(config) = config(key) else { continue };
        let folder = scratch("cancel");
        let mut job = long_job(&config, folder.clone());
        job.prepare().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, receive) = std::sync::mpsc::channel();
        // Run on another thread, as the program does.
        let flag = cancel.clone();
        let worker = std::thread::spawn(move || {
            job.run(
                &mut |event| {
                    if let JobEvent::Started { pid, .. } = event {
                        let _ = send.send(pid);
                    }
                },
                &flag,
            )
        });
        let pid = receive
            .recv_timeout(Duration::from_secs(600))
            .expect("the solver did not start");
        std::thread::sleep(Duration::from_millis(1500));
        assert!(alive(pid), "{key} ended before it could be cancelled");
        let asked = Instant::now();
        cancel.store(true, Ordering::SeqCst);
        let outcome = worker.join().unwrap();
        assert!(
            asked.elapsed() < Duration::from_secs(120),
            "{key} took {:?} to stop",
            asked.elapsed()
        );
        assert_eq!(outcome.end, JobEnd::Cancelled, "{key}");
        assert!(!outcome.status.ok && outcome.status.errors[0].contains("cancelled"));
        assert!(outcome.results.sets.is_empty());
        assert!(!alive(pid), "{key} process {pid} is still running");
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn time_limit_ends_the_process() {
    let _turn = common::lock::acquire();
    for key in ["mystran", "calculix"] {
        let Some(mut config) = config(key) else {
            continue;
        };
        config.timeout_seconds = Some(1.5);
        let folder = scratch("timeout");
        let mut pid = 0;
        let outcome = long_job(&config, folder.clone()).run(
            &mut |event| {
                if let JobEvent::Started { pid: p, .. } = event {
                    pid = p;
                }
            },
            &AtomicBool::new(false),
        );
        assert_eq!(outcome.end, JobEnd::TimedOut, "{key}: {:?}", outcome.status);
        assert!(!outcome.status.ok && outcome.status.errors[0].contains("time limit"));
        assert!(!alive(pid), "{key} process {pid} is still running");
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn a_fatal_deck_is_reported() {
    let _turn = common::lock::acquire();
    for key in ["mystran", "calculix"] {
        let Some(config) = config(key) else { continue };
        let mut model = block(4, 2, 2);
        // The property's material is gone: the solver must refuse the deck.
        model.materials.clear();
        let folder = scratch("fatal");
        let mut job = job(
            &config,
            model,
            analysis(key, AnalysisKind::Static),
            folder.clone(),
        );
        assert!(
            has_errors(&job.preflight()),
            "{key}: pre-flight should see it too"
        );
        let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
        assert_eq!(
            outcome.end,
            JobEnd::Completed,
            "{key}: {:?}",
            outcome.status
        );
        assert!(!outcome.status.ok, "{key}");
        assert!(!outcome.status.errors.is_empty(), "{key}");
        assert!(outcome.results.sets.is_empty());
        // Everything is kept after a failure.
        assert!(outcome.deck_path.is_file() && outcome.log_path.is_file());
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn folders_and_names_with_spaces() {
    let _turn = common::lock::acquire();
    for key in ["mystran", "calculix"] {
        let Some(config) = config(key) else { continue };
        let root = scratch("with space").join("a folder with spaces");
        let mut a = analysis(key, AnalysisKind::Static);
        a.title = "My first job (rev. 2)".into();
        let mut first = job(&config, block(4, 2, 2), a.clone(), root.clone());
        let outcome = first.run(&mut |_| {}, &AtomicBool::new(false));
        assert!(outcome.status.ok, "{key}: {:?}", outcome.status.errors);
        assert!(!outcome.results.sets.is_empty());
        let name = outcome.deck_path.file_stem().unwrap().to_str().unwrap();
        assert_eq!(name, "My_first_job_rev_2");
        assert!(outcome.files.iter().all(|f| f.starts_with(&root)));
        assert!(!outcome
            .files
            .iter()
            .any(|f| f.ends_with("spooles.out") || f.extension().is_some_and(|x| x == "12d")));

        // A second job gets its own folder; `overwrite` reuses the first.
        let mut second = job(&config, block(4, 2, 2), a.clone(), root.clone());
        second.prepare().unwrap();
        assert!(second.folder().unwrap().ends_with("My_first_job_rev_2_2"));
        let settings = JobSettings {
            folder: root.clone(),
            overwrite: true,
            keep_scratch: true,
            ..JobSettings::default()
        };
        let mut again = Job::new(
            &Registry::builtin(),
            block(4, 2, 2),
            a,
            config.clone(),
            settings,
        )
        .unwrap();
        let outcome = again.run(&mut |_| {}, &AtomicBool::new(false));
        assert!(outcome.status.ok, "{key}: {:?}", outcome.status.errors);
        assert!(again.folder().unwrap().ends_with("My_first_job_rev_2"));
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }
}

#[test]
fn output_is_streamed_and_logged() {
    let _turn = common::lock::acquire();
    let Some(config) = config("calculix") else {
        return;
    };
    let folder = scratch("stream");
    let mut lines = Vec::new();
    let outcome = job(
        &config,
        block(4, 2, 2),
        analysis("calculix", AnalysisKind::Static),
        folder.clone(),
    )
    .run(
        &mut |event| {
            if let JobEvent::Output { line, .. } = event {
                lines.push(line);
            }
        },
        &AtomicBool::new(false),
    );
    assert!(
        lines.iter().any(|l| l.contains("Job finished")),
        "{lines:?}"
    );
    let log = std::fs::read_to_string(&outcome.log_path).unwrap();
    assert_eq!(log.lines().count(), lines.len());
    assert_eq!(outcome.exit_code, Some(0));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_missing_executable_is_reported() {
    let model = block(2, 1, 1);
    for key in ["mystran", "calculix"] {
        for config in [
            SolverConfig {
                executable: Some("no/such/solver.exe".into()),
                ..SolverConfig::default()
            },
            SolverConfig {
                executable_names: vec!["no-such-solver".into()],
                ..SolverConfig::default()
            },
        ] {
            let a = analysis(key, AnalysisKind::Static);
            let issues = preflight(&model, &a, &config);
            assert!(
                issues
                    .iter()
                    .any(|i| i.severity == Severity::Error && i.message.contains("executable")),
                "{issues:?}"
            );
            let folder = scratch("missing");
            let outcome = job(&config, model.clone(), a, folder.clone())
                .run(&mut |_| {}, &AtomicBool::new(false));
            assert_eq!(outcome.end, JobEnd::NotStarted);
            assert!(!outcome.status.ok && outcome.status.errors[0].contains("executable"));
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

#[test]
fn preflight_blocks_what_cannot_run() {
    // Any existing file stands in for the executable.
    let here = SolverConfig {
        executable: Some(std::env::current_exe().unwrap()),
        ..SolverConfig::default()
    };
    let errors = |model: &Model, a: &Analysis| -> Vec<String> {
        preflight(model, a, &here)
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| i.to_string())
            .collect()
    };
    let mut model = block(2, 1, 1);
    assert_eq!(
        errors(&model, &analysis("mystran", AnalysisKind::Static)),
        Vec::<String>::new()
    );
    assert_eq!(
        errors(&model, &analysis("calculix", AnalysisKind::Static)),
        Vec::<String>::new()
    );

    let mut missing = analysis("mystran", AnalysisKind::Static);
    missing.subcases[0].load_set = Some(9);
    missing.subcases[0].constraint_set = Some(8);
    let found = errors(&model, &missing).join("; ");
    assert!(
        found.contains("load set 9") && found.contains("constraint set 8"),
        "{found}"
    );

    let heat = analysis("mystran", AnalysisKind::SteadyHeat);
    assert!(errors(&model, &heat).join(" ").contains("cannot run"));
    let buckling = analysis("mystran", AnalysisKind::Buckling { count: 1 });
    assert_eq!(errors(&model, &buckling), Vec::<String>::new());

    // A grounded spring and a CBEAM on MYSTRAN.
    let spring = ElementExtra::Spring {
        dof_a: 3,
        dof_b: 0,
        k: Some(10.0),
        ge: 0.0,
        s: 0.0,
    };
    model.elements.insert(
        100,
        Element {
            id: 100,
            kind: ElementKind::Spring,
            pid: 0,
            nodes: vec![1],
            extra: spring,
        },
    );
    model.elements.insert(
        101,
        Element {
            id: 101,
            kind: ElementKind::Beam,
            pid: 1,
            nodes: vec![1, 2],
            extra: ElementExtra::None,
        },
    );
    let found = errors(&model, &analysis("mystran", AnalysisKind::Static)).join("; ");
    assert!(
        found.contains("grounded spring") && found.contains("CBEAM"),
        "{found}"
    );

    assert!(errors(&model, &analysis("abaqus", AnalysisKind::Static))
        .join(" ")
        .contains("no solver"));
}

#[test]
fn job_names_are_safe() {
    assert_eq!(job_name("  wing box / rev.3 "), "wing_box_rev_3");
    assert_eq!(job_name("***"), "job");
    assert_eq!(job_name("con"), "con_job");
    assert!(job_name(&"x".repeat(200)).len() <= 60);
}

#[test]
fn a_new_solver_is_one_registration() {
    let mut registry = Registry::builtin();
    assert_eq!(
        registry.iter().map(|d| d.key).collect::<Vec<_>>(),
        [
            "mystran",
            "calculix",
            "nastran95",
            "elmer",
            "openradioss",
            "code_aster"
        ]
    );
    registry.register(Arc::new(Mystran));
    assert_eq!(registry.iter().count(), 6);
}

/// Plasticity in a transient analysis is a nonlinear solution: the solvers
/// that run the analysis as linear refuse it instead of leaving the curves out.
#[test]
fn plasticity_in_a_transient_is_refused_by_linear_solvers() {
    let registry = Registry::builtin();
    let mut a = Analysis {
        id: 1,
        kind: AnalysisKind::Transient {
            time_step: 1e-3,
            steps: 10,
            damping: 0.0,
        },
        ..Analysis::default()
    };
    a.settings.plasticity = true;
    let refused = |key: &str, a: &Analysis| {
        let solver = registry.get(key).unwrap();
        preflight_with(
            solver.as_ref(),
            &Model::default(),
            a,
            &SolverConfig::default(),
            &JobSettings::default(),
        )
        .iter()
        .any(|i| i.message.contains("plasticity in a transient analysis"))
    };
    for def in registry.iter() {
        assert_eq!(
            refused(def.key, &a),
            def.key != "openradioss",
            "{}",
            def.key
        );
    }
    // The switch means nothing outside a transient analysis.
    a.kind = AnalysisKind::Static;
    assert!(!refused("calculix", &a));
}
