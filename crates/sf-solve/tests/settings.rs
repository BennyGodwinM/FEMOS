//! What a run is given: the search for the executable and the environment.

mod common;

use common::*;
use sf_model::*;
use sf_solve::*;

#[test]
fn by_default_only_named_places_are_searched() {
    let config = SolverConfig::default();
    assert!(config.search_standard && !config.search_parents && !config.search_path);
    if !cfg!(windows) {
        return;
    }
    let registry = Registry::builtin();
    let Some(solver) = registry.get("calculix") else {
        panic!("no calculix");
    };
    // `cmd.exe` is on PATH and nowhere else that is searched.
    let mut config = SolverConfig {
        executable_names: vec!["cmd.exe".into()],
        ..SolverConfig::default()
    };
    assert!(find_executable(solver.def(), &config).is_err());
    config.search_path = true;
    assert!(find_executable(solver.def(), &config).is_ok());
}

/// The threads of the factorisation a run would be given, and whether
/// pre-flight refuses it.
fn threads(config: &SolverConfig, solution: SolutionOptions) -> (Vec<String>, bool) {
    let registry = Registry::builtin();
    let Some(solver) = registry.get("calculix") else {
        panic!("no calculix");
    };
    let settings = JobSettings {
        solution,
        ..JobSettings::default()
    };
    let env = run_environment(solver.as_ref(), config, &settings);
    let values = env
        .into_iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("CCX_NPROC_EQUATION_SOLVER"))
        .map(|(_, v)| v)
        .collect();
    let model = block(1, 1, 1);
    let analysis = analysis("calculix", AnalysisKind::Static);
    let refused = preflight_with(solver.as_ref(), &model, &analysis, config, &settings)
        .iter()
        .any(|i| i.severity == Severity::Error && i.message.contains("SPOOLES"));
    (values, refused)
}

#[test]
fn the_forced_thread_count_wins_unless_the_named_option_is_set() {
    let plain = SolverConfig::default();
    let extra = |name: &str, value: &str, allow: bool| SolutionOptions {
        extra: [(name.to_string(), value.to_string())].into(),
        allow_multithreaded_spooles: allow,
        ..SolutionOptions::default()
    };
    let one = vec!["1".to_string()];
    let four = vec!["4".to_string()];
    assert_eq!(
        threads(&plain, SolutionOptions::default()),
        (one.clone(), false)
    );
    for name in ["CCX_NPROC_EQUATION_SOLVER", "ccx_nproc_equation_solver"] {
        assert_eq!(
            threads(&plain, extra(name, "4", false)),
            (one.clone(), true)
        );
        assert_eq!(
            threads(&plain, extra(name, "4", true)),
            (four.clone(), false)
        );
        let configured = SolverConfig {
            env: [(name.to_string(), "4".to_string())].into(),
            ..SolverConfig::default()
        };
        assert_eq!(
            threads(&configured, SolutionOptions::default()),
            (one.clone(), true)
        );
    }
    // Allowed without a count of its own: the thread count chosen.
    let allowed = SolutionOptions {
        threads: Some(4),
        allow_multithreaded_spooles: true,
        ..SolutionOptions::default()
    };
    assert_eq!(threads(&plain, allowed), (four, false));
}
