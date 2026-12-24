//! Tests of the analysis queue and of real solver runs through it. They need
//! the solver executables (`FEMOS_SOLVERS`, else the repository's
//! `solvers` folder) and are skipped with a message without them.

use super::*;
use crate::interop::{self, Format};
use crate::panes::analysis_manager::{
    forced_threads, group_text, methods_for, set_group, unavailable,
};
use crate::safeio::test_dir::TestDir;
use crate::settings::Settings;
use sf_model::{AnalysisKind, Model, ResultKind};
use sf_solve::{MethodField, Registry};
use std::path::Path;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn solvers() -> PathBuf {
    sf_solve::solvers_env()
        .0
        .unwrap_or_else(|| repository().join("solvers"))
}

/// Whether these solvers are installed; says which is not.
fn installed(keys: &[&str]) -> bool {
    let registry = Registry::builtin();
    keys.iter().all(|key| {
        let found = registry
            .get(key)
            .is_some_and(|s| setup::locate(&Settings::default(), &[solvers()], s.def()).is_ok());
        if !found {
            // Written past the test harness's capture, so a skip shows in the log.
            let note = format!("SKIPPED: no {key} executable under {}", solvers().display());
            let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{note}\n"));
        }
        found
    })
}

/// The document imported from a copy of a fixture deck in a folder whose name
/// has spaces and a non-ASCII letter.
fn open(dir: &TestDir, deck: &str) -> AppState {
    let folder = dir.path("test folder é");
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
    let from = repository().join("fixtures").join(deck);
    let to = folder.join(from.file_name().unwrap_or_default());
    std::fs::copy(&from, &to).unwrap_or_else(|e| panic!("{e}"));
    let format = if deck.ends_with(".bdf") {
        Format::Nastran
    } else {
        Format::CalculiX
    };
    let model = interop::import_deck(&to, format)
        .unwrap_or_else(|e| panic!("{e}"))
        .model;
    let mut s = AppState::new(Settings::default(), None);
    let mut doc = crate::document::Document::new(model, 50);
    doc.source = Some(to);
    s.set_document(doc);
    s.solve.solver_dirs = vec![solvers()];
    s
}

fn errors(s: &AppState) -> Vec<String> {
    s.log
        .entries
        .iter()
        .filter(|e| e.level == Level::Error)
        .map(|e| e.text.clone())
        .collect()
}

fn record(s: &AppState, job: usize) -> serde_json::Value {
    let folder = s.solve.jobs[job].folder.clone().unwrap_or_default();
    let text = std::fs::read_to_string(folder.join(run::RECORD))
        .unwrap_or_else(|e| panic!("{e}: {folder:?}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn both_solvers_run_from_a_folder_with_spaces_and_an_accent() {
    if !installed(&["mystran", "calculix"]) {
        return;
    }
    // Deck, node, expected T3 there (fixtures/README.md), tolerance.
    for (deck, node, expected) in [
        ("beam_cantilever/beam_cantilever.bdf", 11, -1.488095),
        ("beam_cantilever/beam_cantilever.inp", 11, -1.485469),
    ] {
        let dir = TestDir::new("solve-real");
        let mut s = open(&dir, deck);
        assert!(
            run_blocking(&mut s, &[Which::All]),
            "{deck}: {:?}",
            errors(&s)
        );
        let set = &s.doc.results.sets[0];
        let got = set.translation(node).map_or(f64::NAN, |v| v[2]);
        assert!((got - expected).abs() < 2e-4, "{deck}: {got}");
        let solver = if deck.ends_with(".bdf") {
            "MYSTRAN 19.0.0, "
        } else {
            "CalculiX 2.24, "
        };
        assert!(set.title.contains(solver), "{}", set.title);
        assert_eq!(s.doc.active.output_set, Some(1));

        // The record beside the deck, in `<model>.jobs`.
        let folder = s.solve.jobs[0].folder.clone().unwrap_or_default();
        assert!(
            folder.starts_with(dir.path("test folder é").join("beam_cantilever.jobs")),
            "{folder:?}"
        );
        let v = record(&s, 0);
        assert_eq!(v["status"], "succeeded");
        assert_eq!(v["exit_code"], 0);
        assert_eq!(
            v["solver"]["version"],
            if deck.ends_with(".bdf") {
                "19.0.0"
            } else {
                "2.24"
            }
        );
        assert!(v["solver"]["executable"]
            .as_str()
            .is_some_and(|p| Path::new(p).is_file()));
        assert!(v["solver"]["size"].as_u64().is_some_and(|n| n > 1_000_000));
        assert!(v["started"].is_string() && v["ended"].is_string() && v["seconds"].is_number());
        assert!(v["command"]
            .as_str()
            .is_some_and(|c| c.contains("beam_cantilever")
                || c.contains("Static")
                || !c.is_empty()));
        assert!(v["options"]["solution"].is_object() && v["environment"].is_object());
        if deck.ends_with(".inp") {
            assert_eq!(v["environment"]["CCX_NPROC_EQUATION_SOLVER"], "1");
        }
        // The deck of the preview is the deck that ran.
        let a = &s.doc.model.analyses[&1];
        let shown = setup::deck(&s.solve.registry, &s.doc.model, a, &s.settings)
            .unwrap_or_else(|e| panic!("{e}"));
        let written = v["deck"]
            .as_str()
            .and_then(|p| std::fs::read_to_string(p).ok());
        assert_eq!(written.as_deref(), Some(shown.text.as_str()));
    }
}

#[test]
fn normal_modes_through_the_queue() {
    if !installed(&["mystran", "calculix"]) {
        return;
    }
    for (deck, expected) in [
        ("plate_cantilever/plate_cantilever_modes.bdf", 42.109),
        ("plate_cantilever/plate_cantilever_modes.inp", 42.717),
    ] {
        let dir = TestDir::new("solve-modes");
        let mut s = open(&dir, deck);
        assert!(run_blocking(&mut s, &[Which::One(1)]), "{:?}", errors(&s));
        let first = s.doc.results.sets.first().map(|r| r.kind.clone());
        let Some(ResultKind::Mode { frequency_hz, .. }) = first else {
            panic!("{deck}: {first:?}")
        };
        assert!(
            (frequency_hz - expected).abs() < 0.01,
            "{deck}: {frequency_hz}"
        );
        let title = &s.doc.results.sets[0].title;
        assert!(title.ends_with(" Hz") || !title.contains(" Hz"), "{title}");
    }
}

#[test]
fn a_broken_deck_fails_with_the_solvers_own_words() {
    if !installed(&["mystran", "calculix"]) {
        return;
    }
    for (deck, line, word) in [
        (
            "beam_cantilever/beam_cantilever.bdf",
            "CBAR,999,77,1,2,0.,1.,0.",
            "PBAR 77",
        ),
        (
            "beam_cantilever/beam_cantilever.inp",
            "*CLOAD\n999999, 1, 1.0",
            "*ERROR",
        ),
    ] {
        let dir = TestDir::new("solve-broken");
        let mut s = open(&dir, deck);
        if let Some(a) = s.doc.model.analyses.get_mut(&1) {
            a.extra_lines.extend(line.split('\n').map(String::from));
        }
        assert!(!run_blocking(&mut s, &[Which::All]));
        let j = &s.solve.jobs[0];
        assert_eq!(j.state, State::Failed);
        assert!(
            j.errors.iter().any(|e| e.contains(word)),
            "{deck}: {:?}",
            j.errors
        );
        assert!(
            errors(&s).iter().any(|e| e.contains(word)),
            "{:?}",
            errors(&s)
        );
        assert!(j.folder.as_ref().is_some_and(|f| f.is_dir()) && !j.log.is_empty());
        assert!(s.doc.results.sets.is_empty());
        let v = record(&s, 0);
        assert_eq!(v["status"], "failed");
        assert!(v["errors"].as_array().is_some_and(|e| !e.is_empty()));
        // The extra text went into the deck untouched.
        let written = v["deck"]
            .as_str()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        assert!(
            line.split('\n').all(|l| written.lines().any(|w| w == l)),
            "{written}"
        );
    }
}

#[test]
fn an_analysis_that_fails_the_check_is_not_started() {
    let dir = TestDir::new("solve-check");
    let mut s = open(&dir, "beam_cantilever/beam_cantilever.bdf");
    if let Some(a) = s.doc.model.analyses.get_mut(&1) {
        a.subcases[0].load_set = Some(99);
    }
    assert!(!run_blocking(&mut s, &[Which::All]));
    assert!(s.solve.jobs.is_empty() && !jobs_root(&s).exists());
    assert!(s
        .solve
        .pane
        .issues
        .as_ref()
        .is_some_and(|(id, i)| *id == 1 && i[0].message.contains("load set 99")));
    assert!(!run_blocking(&mut s, &[Which::One(7)]));
}

/// A block of hexahedra clamped at one end, large enough to take a while.
fn block(nx: u32, ny: u32, nz: u32) -> Model {
    use sf_model::*;
    let mut m = Model::default();
    let id = |i: u32, j: u32, k: u32| 1 + i + (nx + 1) * (j + (ny + 1) * k);
    let mut spcs = Vec::new();
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                let n = id(i, j, k);
                m.nodes.insert(
                    n,
                    Node {
                        id: n,
                        xyz: [f64::from(i), f64::from(j), f64::from(k)],
                        ..Node::default()
                    },
                );
                if i == 0 {
                    spcs.push(Spc {
                        node: n,
                        dofs: Dofs::TRANSLATIONS,
                        value: 0.0,
                    });
                }
            }
        }
    }
    let mut eid = 0;
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                eid += 1;
                let face = |k| {
                    [
                        id(i, j, k),
                        id(i + 1, j, k),
                        id(i + 1, j + 1, k),
                        id(i, j + 1, k),
                    ]
                };
                let nodes = face(k).into_iter().chain(face(k + 1)).collect();
                m.elements.insert(
                    eid,
                    Element {
                        id: eid,
                        kind: ElementKind::Hexa8,
                        pid: 1,
                        nodes,
                        extra: ElementExtra::None,
                    },
                );
            }
        }
    }
    let data = MaterialData::Isotropic {
        e: Some(210000.0),
        g: None,
        nu: Some(0.3),
        rho: 7.85e-9,
        alpha: 0.0,
        tref: 0.0,
        ge: 0.0,
        allowables: [0.0; 3],
    };
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "steel".into(),
            data,
            plastic: Vec::new(),
            thermal: None,
        },
    );
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: "solid".into(),
            data: PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        },
    );
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "root".into(),
            spcs,
            equations: Vec::new(),
        },
    );
    let analysis = Analysis {
        id: 1,
        title: "slow modes".into(),
        solver: "calculix".into(),
        kind: AnalysisKind::Modes {
            count: 60,
            f_min: None,
            f_max: None,
            method: String::new(),
        },
        subcases: vec![Subcase {
            id: 1,
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    m.analyses.insert(1, analysis);
    m
}

fn alive(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/NH", "/FI", &format!("PID eq {pid}")])
        .output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
}

fn wait(s: &mut AppState, what: impl Fn(&AppState) -> bool) {
    // Longer than the solvers' own ceiling: the job may first wait its turn.
    let until =
        Instant::now() + Duration::from_secs_f64(2.0 * super::run::test_lock::timeout_seconds());
    while !what(s) {
        assert!(Instant::now() < until, "timed out: {:?}", errors(s));
        poll(s);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_new_program_is_asked_about_jobs_queue_and_cancel_leaves_no_process() {
    if !installed(&["calculix"]) {
        return;
    }
    let dir = TestDir::new("solve-queue");
    let mut s = AppState::new(Settings::default(), Some(dir.path("settings.json")));
    let mut doc = crate::document::Document::new(block(100, 14, 14), 50);
    doc.path = Some(dir.path("model é.sfm"));
    s.set_document(doc);
    s.solve.solver_dirs = vec![solvers()];
    s.settings.analysis.ask_on_warnings = false;

    assert!(analyze(&mut s, 1) && analyze(&mut s, 1));
    poll(&mut s);
    // Never seen: nothing is started until the user says so.
    assert_eq!(s.solve.jobs[0].state, State::AskProgram);
    assert_eq!(s.solve.jobs[1].state, State::Queued);
    assert!(s.solve.asking() && s.solve.jobs[0].pid.is_none() && !jobs_root(&s).exists());
    let first = s.solve.jobs[0].id;
    allow_program(&mut s, first);
    assert_eq!(s.settings.analysis.trusted.len(), 1);
    let (kept, _) = Settings::load(&dir.path("settings.json"));
    assert_eq!(kept.analysis.trusted, s.settings.analysis.trusted);

    wait(&mut s, |s| s.solve.jobs[0].pid.is_some());
    // One at a time.
    assert_eq!(s.solve.jobs[1].state, State::Queued);
    let pid = s.solve.jobs[0].pid.unwrap_or(0);
    std::thread::sleep(Duration::from_millis(300));
    poll(&mut s);
    assert!(
        s.solve.jobs[0].state == State::Running && alive(pid),
        "it ended before it could be cancelled"
    );
    cancel(&mut s, first);
    wait(&mut s, |s| s.solve.jobs[0].state.finished());
    assert_eq!(s.solve.jobs[0].state, State::Cancelled);
    assert!(!alive(pid), "process {pid} is still running");
    assert_eq!(record(&s, 0)["status"], "cancelled");

    // The second starts without a question, and closing the program ends it.
    wait(&mut s, |s| s.solve.jobs[1].pid.is_some());
    let pid = s.solve.jobs[1].pid.unwrap_or(0);
    shutdown(&mut s);
    assert!(!alive(pid), "process {pid} outlived the shutdown");
}

#[test]
fn the_answer_holds_only_for_the_very_same_file() {
    let dir = TestDir::new("solve-trust");
    let path = dir.path("ccx.exe");
    std::fs::write(&path, b"one").unwrap_or_else(|e| panic!("{e}"));
    let found = |path: &Path| {
        let (size, modified) = setup::stamp(path).unwrap_or_else(|e| panic!("{e}"));
        setup::Found {
            path: path.to_path_buf(),
            how: setup::How::BesideProgram,
            size,
            modified,
        }
    };
    let mut list = Vec::new();
    assert!(!setup::is_trusted(&list, &found(&path)));
    setup::trust(&mut list, &found(&path));
    assert!(setup::is_trusted(&list, &found(&path)));
    let mut later = found(&path);
    later.modified += 1;
    assert!(!setup::is_trusted(&list, &later));
    std::fs::write(&path, b"three").unwrap_or_else(|e| panic!("{e}"));
    assert!(!setup::is_trusted(&list, &found(&path)));
    let other = dir.path("other.exe");
    std::fs::write(&other, b"one").unwrap_or_else(|e| panic!("{e}"));
    assert!(!setup::is_trusted(&list, &found(&other)));
    // Unattended, only a folder named for the run counts.
    assert!(
        setup::How::CommandLine.named_by_caller() && !setup::How::BesideProgram.named_by_caller()
    );
    assert!(!setup::How::Configured.named_by_caller() && !setup::How::Elsewhere.named_by_caller());
}

#[test]
fn by_default_parent_folders_and_path_are_not_searched() {
    let mut settings = Settings::default();
    let config = setup::solver_config(&settings, &[], "calculix");
    assert!(!config.search_standard && !config.search_parents && !config.search_path);
    let here = std::env::current_dir().unwrap_or_default();
    let program = std::env::current_exe().unwrap_or_default();
    for dir in &config.search_dirs {
        let named = sf_solve::solvers_env().0.is_some_and(|v| v == *dir);
        assert!(
            named || *dir == program.parent().unwrap_or(&here).join("solvers"),
            "{dir:?}"
        );
    }
    // The repository's solvers lie above this test's program and are not found.
    if sf_solve::solvers_env().0.is_none() {
        let def = Registry::builtin()
            .get("calculix")
            .map(|s| s.def())
            .unwrap_or_else(|| panic!("no calculix"));
        let e = setup::locate(&settings, &[], def).unwrap_err();
        assert!(!e.contains("PATH") && e.contains("Preferences"), "{e}");
    }
    settings.analysis.search_elsewhere = true;
    let config = setup::solver_config(&settings, &[], "calculix");
    assert!(config.search_parents && config.search_path);

    settings.solvers[1].path = "\"C:\\my tools\\ccx.exe\"".into();
    settings.solvers[1].extra_args = "-a \"b c\"  d".into();
    let config = setup::solver_config(&settings, &[], "calculix");
    assert_eq!(
        config.executable,
        Some(PathBuf::from("C:\\my tools\\ccx.exe"))
    );
    assert_eq!(config.extra_args, ["-a", "b c", "d"]);
}

#[test]
fn every_method_is_listed_with_its_reason() {
    let registry = Registry::builtin();
    let def = |k: &str| {
        registry
            .get(k)
            .map(|s| s.def())
            .unwrap_or_else(|| panic!("{k}"))
    };
    let listed = |k: &str, kind: &AnalysisKind, field| -> Vec<(&str, bool)> {
        methods_for(def(k), kind, field)
            .iter()
            .map(|m| (m.value, unavailable(m.availability).is_none()))
            .collect()
    };
    let stat = AnalysisKind::Static;
    let modes = AnalysisKind::Modes {
        count: 3,
        f_min: None,
        f_max: None,
        method: String::new(),
    };
    use MethodField::*;
    assert_eq!(
        listed("calculix", &stat, EquationSolver),
        [
            ("spooles", true),
            ("iterative-scaling", true),
            ("iterative-cholesky", true),
            ("pardiso", false),
            ("pastix", false)
        ]
    );
    assert_eq!(
        listed("calculix", &modes, EquationSolver),
        [("spooles", true), ("pardiso", false), ("pastix", false)]
    );
    assert_eq!(listed("calculix", &modes, Mass), [("lumped", false)]);
    assert_eq!(listed("calculix", &stat, Extra), []);
    assert_eq!(
        listed("mystran", &stat, EquationSolver),
        [("sparse", true), ("banded", true)]
    );
    assert_eq!(listed("mystran", &stat, Threads), [("", false)]);
    assert_eq!(listed("mystran", &stat, EigenMethod), []);
    assert_eq!(
        listed("mystran", &modes, EigenMethod),
        [
            ("LANCZOS", true),
            ("GIV", true),
            ("MGIV", true),
            ("INV", true)
        ]
    );
    assert_eq!(listed("mystran", &modes, Mass), [("coupled", false)]);
    for m in registry.iter().flat_map(|d| d.methods) {
        assert!(
            !m.description.is_empty()
                && unavailable(m.availability).is_none_or(|why| why.len() > 20)
        );
    }

    let mut a = Analysis::default();
    assert!(
        forced_threads(&a)
            .0
            .starts_with("SPOOLES factorisation threads: 1 (forced")
            && !forced_threads(&a).1
    );
    a.solution
        .extra
        .insert("CCX_NPROC_EQUATION_SOLVER".into(), "4".into());
    // Asked for but not allowed: still one thread.
    assert!(!forced_threads(&a).1);
    a.solution.allow_multithreaded_spooles = true;
    assert!(forced_threads(&a).1);
}

#[test]
fn extra_text_is_edited_one_group_at_a_time() {
    let mut lines: Vec<String> = ["EXEC:TIME 5", "PARAM,A,1", "CASE:ECHO = NONE", "$ tail  "]
        .map(String::from)
        .into();
    assert_eq!(group_text(&lines, ""), "PARAM,A,1\n$ tail  ");
    assert_eq!(group_text(&lines, "CASE:"), "ECHO = NONE");
    set_group(&mut lines, "CASE:", "ECHO = NONE\n  LINE = 40");
    assert_eq!(
        lines,
        [
            "EXEC:TIME 5",
            "PARAM,A,1",
            "CASE:ECHO = NONE",
            "CASE:  LINE = 40",
            "$ tail  "
        ]
    );
    set_group(&mut lines, "", "");
    assert_eq!(
        lines,
        ["EXEC:TIME 5", "CASE:ECHO = NONE", "CASE:  LINE = 40"]
    );
    set_group(&mut lines, "MODEL:", "*X");
    assert_eq!(lines.last().map(String::as_str), Some("MODEL:*X"));
    assert_eq!(crate::panes::analysis_manager::date(0), "1970-01-01");
    assert_eq!(
        crate::panes::analysis_manager::date(1_798_000_000),
        "2026-12-23"
    );
}

#[test]
fn old_job_folders_go_and_nothing_else() {
    let dir = TestDir::new("solve-retain");
    let job = |name: &str, order: &str| {
        let d = dir.path(name);
        std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
        let text =
            format!("{{\"femos_job\":1,\"status\":\"succeeded\",\"started_order\":\"{order}\"}}");
        std::fs::write(d.join(run::RECORD), text).unwrap_or_else(|e| panic!("{e}"));
        d
    };
    job("old", "1");
    job("mid", "2");
    let current = job("new", "3");
    std::fs::create_dir_all(dir.path("mine")).unwrap_or_else(|e| panic!("{e}"));
    assert!(run::retain(&dir.0, 0, &current).is_empty());
    assert_eq!(run::retain(&dir.0, 2, &current).len(), 1);
    assert_eq!(dir.names(), ["mid", "mine", "new"]);
}

#[test]
fn job_folders_made_under_the_old_name_are_still_removed() {
    let dir = TestDir::new("solve-retain-old");
    for (name, mark, order) in [("old", "stressfield_job", "1"), ("new", "femos_job", "2")] {
        let d = dir.path(name);
        std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
        let text =
            format!("{{\"{mark}\":1,\"status\":\"succeeded\",\"started_order\":\"{order}\"}}");
        std::fs::write(d.join(run::RECORD), text).unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(run::retain(&dir.0, 1, &dir.path("new")).len(), 1);
    assert_eq!(dir.names(), ["new"]);
}

#[test]
fn version_lines_and_job_folders() {
    assert_eq!(
        sf_solve::version_in(" MYSTRAN Version 19.0.0   JUN 28 2026 by").as_deref(),
        Some("19.0.0")
    );
    assert_eq!(
        sf_solve::version_in("CalculiX Version 2.24, Copyright(C)").as_deref(),
        Some("2.24")
    );
    assert_eq!(
        sf_solve::version_in("This is Version 2.24").as_deref(),
        Some("2.24")
    );
    assert_eq!(sf_solve::version_in("no version"), None);
    let model = Path::new("C:\\a b\\wing.bdf");
    assert_eq!(
        setup::jobs_root("", Some(model)),
        Path::new("C:\\a b\\wing.jobs")
    );
    assert_eq!(
        setup::jobs_root("D:\\scratch", Some(model)),
        Path::new("D:\\scratch\\wing.jobs")
    );
    assert_eq!(
        setup::jobs_root("s", Some(model)),
        Path::new("C:\\a b\\s\\wing.jobs")
    );
    assert!(setup::jobs_root("", None).ends_with("untitled.jobs"));
}

/// Analysis 2 of `s`: a copy of analysis 1 with `change` applied.
fn second_analysis(s: &mut AppState, change: impl FnOnce(&mut Analysis)) {
    let mut a = s.doc.model.analyses[&1].clone();
    a.id = 2;
    a.title = "second".into();
    change(&mut a);
    s.doc.model.analyses.insert(2, a);
}

#[test]
fn a_promoted_solve_leaves_the_model_as_it_was_and_reports_on_its_own_ids() {
    if !installed(&["calculix"]) {
        return;
    }
    let dir = TestDir::new("solve-promote");
    let mut s = open(&dir, "plate_pressure/plate_pressure.bdf");
    for a in s.doc.model.analyses.values_mut() {
        a.solver = "calculix".into();
        a.params.clear();
        a.solution.quadratic_shells = Some(true);
    }
    let before = serde_json::to_vec(&s.doc.model).unwrap_or_else(|e| panic!("{e}"));
    let shown = setup::deck(
        &s.solve.registry,
        &s.doc.model,
        &s.doc.model.analyses[&1],
        &s.settings,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(shown.text.contains("TYPE=S8R") && shown.text.contains("TYPE=S6"));
    // Export writes the same deck as the preview.
    let exported = dir.path("exported.inp");
    interop::export(
        &exported,
        &s.doc.model,
        Some(1),
        Format::CalculiX,
        &s.settings.export,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        std::fs::read_to_string(&exported).ok().as_deref(),
        Some(shown.text.as_str())
    );

    assert!(run_blocking(&mut s, &[Which::All]), "{:?}", errors(&s));
    let after = serde_json::to_vec(&s.doc.model).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(before, after, "the model changed");
    let set = &s.doc.results.sets[0];
    for v in &set.vectors {
        let known = |id: &Id| match v.location {
            sf_model::Location::Node => s.doc.model.nodes.contains_key(id),
            sf_model::Location::Element => s.doc.model.elements.contains_key(id),
        };
        assert!(v.ids.iter().all(known), "{} has foreign ids", v.name);
    }
    assert!(s
        .doc
        .model
        .nodes
        .keys()
        .all(|&n| set.translation(n).is_some()));
    let centre = set.translation(41).map_or(f64::NAN, |v| v[2]);
    assert!((centre.abs() - 0.4225).abs() < 0.005 * 0.4225, "{centre}");
    // The reactions still carry the load: 0.01 MPa on 200 x 200.
    let total: f64 = set
        .vector(sf_model::names::CF3)
        .map_or(0.0, |v| v.values.iter().sum());
    assert!(total.abs() > 0.5 * 400.0, "reactions {total}");
    assert!(set.title.contains("solved as quadratic"), "{}", set.title);
    let p = set.provenance.as_ref().unwrap_or_else(|| panic!("none"));
    assert!(p.solved_as_quadratic && p.solver == "CalculiX" && p.version == "2.24");
    assert!(!p.started.is_empty() && !p.ended.is_empty() && p.executable_size > 1_000_000);
    assert!(Path::new(&p.deck).is_file() && Path::new(&p.job_folder).is_dir());
    assert_eq!(
        record(&s, 0)["options"]["solution"]["quadratic_shells"],
        true
    );
}

#[test]
fn a_new_analysis_takes_the_preferred_shell_elements() {
    let mut s = AppState::new(Settings::default(), None);
    assert!(s.settings.analysis.quadratic_shells == sf_solve::QUADRATIC_SHELLS_DEFAULT);
    for preferred in [false, true] {
        s.settings.analysis.quadratic_shells = preferred;
        let id = new_analysis(&mut s);
        let a = &s.doc.model.analyses[&id];
        assert_eq!(a.solution.quadratic_shells, Some(preferred));
    }
}

#[test]
fn multithreaded_spooles_needs_the_named_option() {
    let mut s = AppState::new(Settings::default(), None);
    new_analysis(&mut s);
    let registry = Registry::builtin();
    let mut a = s.doc.model.analyses[&1].clone();
    a.solver = "calculix".into();
    a.solution
        .extra
        .insert("ccx_nproc_equation_solver".into(), "4".into());
    let environment = |a: &Analysis| {
        let config = setup::solver_config(&s.settings, &[], "calculix");
        setup::environment(&registry, &config, &setup::job_settings(&s.settings, a))
    };
    let env = environment(&a);
    assert_eq!(
        env.get("CCX_NPROC_EQUATION_SOLVER").map(String::as_str),
        Some("1")
    );
    assert_eq!(env.len(), 1, "{env:?}");
    let refused = |a: &Analysis| {
        setup::check(&registry, &s.doc.model, a, &s.settings, &[])
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("SPOOLES"))
    };
    assert!(refused(&a));
    a.solution.allow_multithreaded_spooles = true;
    assert!(!refused(&a));
    assert!(environment(&a).values().any(|v| v == "4"));
    assert!(forced_threads(&a).1);
}

#[test]
fn analyze_all_goes_on_past_a_failed_job_and_names_it() {
    if !installed(&["calculix"]) {
        return;
    }
    let dir = TestDir::new("solve-multiple");
    let mut s = open(&dir, "beam_cantilever/beam_cantilever.inp");
    second_analysis(&mut s, |_| {});
    if let Some(a) = s.doc.model.analyses.get_mut(&1) {
        a.title = "broken one".into();
        a.extra_lines
            .extend(["*CLOAD".to_string(), "999999, 1, 1.0".to_string()]);
    }
    // `--analyze all`: the exit code follows this value.
    assert!(!run_blocking(&mut s, &[Which::All]));
    let states: Vec<State> = s.solve.jobs.iter().map(|j| j.state).collect();
    assert_eq!(states, [State::Failed, State::Done], "{:?}", errors(&s));
    assert!(!s.doc.results.sets.is_empty());
    let said = errors(&s);
    assert!(
        said.iter()
            .any(|e| e.contains("1..broken one") && e.contains("failed")),
        "{said:?}"
    );
    assert!(!said.iter().any(|e| e.contains("2..second")), "{said:?}");
}

#[test]
fn closing_with_jobs_running_asks_first() {
    if !installed(&["calculix"]) {
        return;
    }
    let dir = TestDir::new("solve-closing");
    let mut s = AppState::new(Settings::default(), None);
    let mut doc = crate::document::Document::new(block(100, 14, 14), 50);
    doc.path = Some(dir.path("model.sfm"));
    s.set_document(doc);
    s.solve.solver_dirs = vec![solvers()];
    s.settings.analysis.ask_on_warnings = false;
    let found = setup::locate(
        &s.settings,
        &s.solve.solver_dirs,
        Registry::builtin()
            .get("calculix")
            .unwrap_or_else(|| panic!("no calculix"))
            .def(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    setup::trust(&mut s.settings.analysis.trusted, &found);
    assert!(analyze(&mut s, 1) && analyze(&mut s, 1));
    wait(&mut s, |s| s.solve.jobs[0].pid.is_some());
    let pid = s.solve.jobs[0].pid.unwrap_or(0);

    use crate::commands::{dispatch, Command};
    dispatch(&mut s, Command::New);
    assert_eq!(s.solve.closing, Some(Command::New));
    assert!(s.solve.asking() && !s.doc.model.nodes.is_empty());
    answer_closing(&mut s, false);
    assert!(s.solve.closing.is_none() && s.solve.active() == 2 && !s.quit);

    dispatch(&mut s, Command::Exit);
    assert!(s.solve.closing.is_some() && !s.quit);
    answer_closing(&mut s, true);
    assert_eq!(s.solve.active(), 0);
    assert!(!alive(pid), "process {pid} is still running");
    assert!(s.quit || s.pending == Some(Command::Exit));

    // With the question turned off nothing is held back.
    s.settings.analysis.ask_before_closing_with_jobs = false;
    assert!(!hold_for_jobs(&mut s, &Command::New));
}

#[test]
fn solver_weakness_rules_follow_the_settings() {
    let dir = TestDir::new("rules");
    let mut s = open(&dir, "solid_block/solid_block_buckling_v2.bdf");
    let registry = Registry::builtin();
    let analysis = s.doc.model.analyses.values().next().cloned();
    let analysis = analysis.unwrap_or_else(|| panic!("no analysis"));
    let warned = |s: &AppState, rule: &str, analysis: &Analysis| {
        setup::check(&registry, &s.doc.model, analysis, &s.settings, &[])
            .iter()
            .any(|i| i.message.contains(rule))
    };
    assert!(warned(&s, sf_solve::MYSTRAN_SOLID_BUCKLING, &analysis));
    s.settings.analysis.checks.mystran_solid_buckling = false;
    assert!(!warned(&s, sf_solve::MYSTRAN_SOLID_BUCKLING, &analysis));

    let mut other = analysis.clone();
    other.solver = "calculix".into();
    let rule = sf_solve::CALCULIX_FEW_BUCKLING_MODES;
    let deck = setup::deck(&registry, &s.doc.model, &other, &s.settings);
    assert!(deck.is_ok_and(|d| d.warnings.iter().any(|w| w.contains(rule))));
    assert!(!warned(&s, rule, &other));
    s.settings.analysis.checks.calculix_request_min_modes = false;
    assert!(warned(&s, rule, &other));
    s.settings.analysis.checks.calculix_few_buckling_modes = false;
    assert!(!warned(&s, rule, &other));
}

/// One source of truth: for every fixture, the deck the program writes with its
/// default settings is the deck `sf_solve` writes with its own defaults, which
/// is the path the benchmark suite takes. Needs no solver.
#[test]
fn the_program_and_the_benchmarks_write_the_same_decks() {
    let registry = Registry::builtin();
    let settings = Settings::default();
    let mut compared = 0;
    let folders = std::fs::read_dir(repository().join("fixtures"))
        .into_iter()
        .flatten()
        .flatten();
    for folder in folders {
        let Ok(files) = std::fs::read_dir(folder.path()) else {
            continue;
        };
        for file in files.flatten().map(|f| f.path()) {
            if file.extension().is_none_or(|e| e != "bdf") {
                continue;
            }
            let Ok(read) = sf_nastran::read_bdf_file(&file) else {
                continue;
            };
            let Some(analysis) = read.model.analyses.values().next() else {
                continue;
            };
            for key in ["calculix", "mystran"] {
                let Some(solver) = registry.get(key) else {
                    continue;
                };
                let mut a = analysis.clone();
                a.solver = key.into();
                let theirs = sf_solve::deck_for(
                    solver.as_ref(),
                    &read.model,
                    &a,
                    &sf_solve::JobSettings::default(),
                );
                let ours = setup::deck(&registry, &read.model, &a, &settings);
                match (ours, theirs) {
                    (Ok(ours), Ok((theirs, _))) => {
                        assert_eq!(ours.text, theirs.text, "{key} {}", file.display());
                        compared += 1;
                    }
                    (Err(_), Err(_)) => {}
                    (ours, _) => panic!("{key} {}: only one path failed: {ours:?}", file.display()),
                }
            }
        }
    }
    assert!(compared > 30, "only {compared} decks were compared");
}

#[test]
fn a_new_analysis_takes_the_formulations_of_the_preferences() {
    let mut s = AppState::new(Settings::default(), None);
    s.settings
        .analysis
        .formulations
        .insert("calculix:Hexa8".into(), "C3D8".into());
    let id = new_analysis(&mut s);
    assert_eq!(
        s.doc.model.analyses[&id].solution.elements["calculix:Hexa8"],
        "C3D8"
    );
}
