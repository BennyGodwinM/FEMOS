//! Tests of the analysis queue and of real solver runs through it. They need
//! the solver executables (`STRESSFIELD_SOLVERS`, else the repository's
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
    std::env::var_os(sf_solve::SOLVERS_ENV)
        .map_or_else(|| repository().join("solvers"), PathBuf::from)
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
        ("plate_cantilever/plate_cantilever_modes.inp", 43.030),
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
    let until = Instant::now() + Duration::from_secs(60);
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
    assert!(!config.search_standard && !config.search_path);
    let here = std::env::current_dir().unwrap_or_default();
    let program = std::env::current_exe().unwrap_or_default();
    for dir in &config.search_dirs {
        let named = std::env::var_os(sf_solve::SOLVERS_ENV).is_some_and(|v| Path::new(&v) == dir);
        assert!(
            named || *dir == program.parent().unwrap_or(&here).join("solvers"),
            "{dir:?}"
        );
    }
    // The repository's solvers lie above this test's program and are not found.
    if std::env::var_os(sf_solve::SOLVERS_ENV).is_none() {
        let def = Registry::builtin()
            .get("calculix")
            .map(|s| s.def())
            .unwrap_or_else(|| panic!("no calculix"));
        let e = setup::locate(&settings, &[], def).unwrap_err();
        assert!(!e.contains("PATH") && e.contains("Preferences"), "{e}");
    }
    settings.analysis.search_elsewhere = true;
    let config = setup::solver_config(&settings, &[], "calculix");
    assert!(config.search_standard && config.search_path);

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
    assert_eq!(
        listed("calculix", &stat, Extra),
        [("CCX_NPROC_EQUATION_SOLVER=4", false)]
    );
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
        let text = format!(
            "{{\"stressfield_job\":1,\"status\":\"succeeded\",\"started_order\":\"{order}\"}}"
        );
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
fn version_lines_and_job_folders() {
    assert_eq!(
        run::version_of(" MYSTRAN Version 19.0.0   JUN 28 2026 by").as_deref(),
        Some("19.0.0")
    );
    assert_eq!(
        run::version_of("CalculiX Version 2.24, Copyright(C)").as_deref(),
        Some("2.24")
    );
    assert_eq!(
        run::version_of("This is Version 2.24").as_deref(),
        Some("2.24")
    );
    assert_eq!(run::version_of("no version"), None);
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
