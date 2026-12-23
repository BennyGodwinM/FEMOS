//! Elmer through the whole chain. The executable is not part of the package, so
//! the run is skipped, visibly, when no `ElmerSolver.exe` is found; the job
//! folder and the pre-flight checks are tested without it.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use sf_model::*;
use sf_solve::*;

fn block() -> (Model, Analysis) {
    let (model, mut analysis) = fixture("solid_block", "solid_block");
    analysis.solver = "elmer".into();
    (model, analysis)
}

#[test]
fn an_absent_executable_says_how_to_get_it() {
    let (model, analysis) = block();
    let config = SolverConfig {
        executable: Some("no-such-ElmerSolver.exe".into()),
        ..SolverConfig::default()
    };
    let issues = preflight(&model, &analysis, &config);
    assert!(
        issues.iter().any(|i| i.message.contains("not installed")),
        "{issues:?}"
    );
}

#[test]
fn shells_are_refused_before_a_run() {
    let (model, mut analysis) = fixture("plate_cantilever", "plate_cantilever_static");
    analysis.solver = "elmer".into();
    let issues = preflight(&model, &analysis, &SolverConfig::default());
    let shells: Vec<_> = issues
        .iter()
        .filter(|i| i.message.contains("shells are not translated"))
        .collect();
    assert_eq!(shells.len(), 1, "one line per kind: {issues:?}");
}

#[test]
fn the_job_folder_holds_the_mesh_and_old_results_are_removed() {
    let (model, analysis) = block();
    let folder = scratch("elmer_prepare");
    let settings = JobSettings {
        folder: folder.clone(),
        name: Some("blk".into()),
        overwrite: true,
        ..JobSettings::default()
    };
    let registry = Registry::builtin();
    let mut job = Job::new(
        &registry,
        model.clone(),
        analysis.clone(),
        SolverConfig::default(),
        settings.clone(),
    )
    .unwrap();
    job.prepare().unwrap();
    let job_folder = job.folder().unwrap().to_path_buf();
    for name in [
        "blk.sif",
        "mesh/mesh.header",
        "mesh/mesh.nodes",
        "mesh/mesh.elements",
        "mesh/mesh.boundary",
    ] {
        assert!(job_folder.join(name).is_file(), "{name}");
    }
    let stale = job_folder.join("case_t0007.vtu");
    std::fs::write(&stale, "old").unwrap();
    let mut again = Job::new(
        &registry,
        model,
        analysis,
        SolverConfig::default(),
        settings,
    )
    .unwrap();
    again.prepare().unwrap();
    assert!(!stale.exists());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn solid_block_runs_on_elmer() {
    let Some(config) = config("elmer") else {
        return;
    };
    let (model, analysis) = block();
    let outcome = solve(&config, &model, &analysis, JobSettings::default());
    assert!(!outcome.results.sets.is_empty());
}

/// The installer must not be able to fetch Elmer before its hash is pinned, and
/// every optional solver has a manifest entry.
#[test]
fn the_manifest_does_not_offer_an_unhashed_download() {
    let text = std::fs::read_to_string(root().join("tools/package/third-party.toml")).unwrap();
    for solver in OPTIONAL_SOLVERS {
        let id = format!("id = \"{}\"", solver.manifest_id);
        let entry = text
            .split("[[program]]")
            .find(|block| block.lines().any(|l| l.trim() == id))
            .unwrap();
        assert!(entry.contains("group = \"optional\""), "{id}");
        let unhashed = entry.lines().any(|l| l.trim() == "sha256 = \"\"");
        if unhashed || !entry.contains("sha256") {
            assert!(!entry.contains("status = \"available\""), "{id}");
        }
    }
}
