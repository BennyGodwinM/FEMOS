//! The object model through real scripts: building, recording and replaying,
//! and what is refused. Solver and Gmsh tests skip, saying so, without the
//! programs.

use super::run::Outcome;
use super::*;
use crate::commands::{self, Command};
use crate::geometry;
use crate::meshing;
use crate::safeio::test_dir::TestDir;
use crate::settings::Settings;
use sf_script::{ErrorKind, Level};
use std::collections::BTreeMap;

fn solvers() -> PathBuf {
    sf_solve::solvers_env().0.map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../solvers"),
        PathBuf::from,
    )
}

fn installed() -> bool {
    let found = solvers().join("mystran").is_dir() && solvers().join("gmsh").is_dir();
    if !found {
        use std::io::Write;
        let _ = writeln!(
            std::io::stderr(),
            "SKIPPED: no MYSTRAN and Gmsh under {}",
            solvers().display()
        );
    }
    found
}

fn empty(dir: &TestDir) -> AppState {
    let mut s = AppState::new(Settings::default(), None);
    s.settings.analysis.scratch_folder = dir.path("jobs").display().to_string();
    s.settings.script.folders = vec![dir.path("").display().to_string()];
    if let Ok(d) = std::path::absolute(solvers()) {
        s.solve.solver_dirs = vec![d];
    }
    s
}

fn go(s: &mut AppState, source: &str) -> (Outcome, Vec<String>) {
    let mut out = Vec::new();
    let mut take = |_: Level, text: &str| out.push(text.to_string());
    let r = run_blocking(s, source.to_string(), None, BTreeMap::new(), &mut take);
    (r, out)
}

fn ok(s: &mut AppState, source: &str) -> Vec<String> {
    let (r, out) = go(s, source);
    assert!(r.is_ok(), "{r:?}\n{out:?}\n{source}");
    out
}

fn refused(s: &mut AppState, source: &str, kind: ErrorKind, wanted: &str) {
    let before = s.doc.model.clone();
    let (r, out) = go(s, source);
    let e = r.expect_err(source);
    assert_eq!(e.kind, kind, "{source}: {e} {out:?}");
    assert!(e.message.contains(wanted), "{source}: {e}");
    assert_eq!(s.doc.model, before, "{source} changed the model");
}

#[test]
fn every_object_builds_its_part_of_a_model() {
    let dir = TestDir::new("objects");
    let mut s = empty(&dir);
    s.settings.gmsh.engine = crate::gmsh::Engine::BuiltIn;
    let out = ok(
        &mut s,
        &r#"
        let al = model.add_isotropic("Al", 72000, 0.33, 2.8e-9);
        let skin = model.add_shell_property("Skin", al, 2.0);
        geometry.mesher("built-in");
        geometry.rectangle(#{width: 100.0, height: 50.0});
        let made = geometry.mesh_surface(#{surfaces: [1], options: #{size: 25.0, pid: skin}});
        print(made.elements.len() > 0);
        let copy = mesh.copy(#{sel: #{elements: made.elements}, t: #{Translate: #{vector: [0.0, 0.0, 10.0]}}});
        print(copy.elements.len() == made.elements.len());
        print(mesh.check(#{kind: "free_edges"}).lines.len() > 0);
        let a = analysis.add("modes", #{title: "m"});
        analysis.update(a, #{settings: #{modes: 4, plasticity: true}});
        print(analysis.get(a).settings.plasticity);
        print(analysis.get(a).type);
        analysis.set_type(a, "static");
        print(analysis.get(a).type);
        let b = analysis.copy(a);
        analysis.delete(b);
        print(analysis.list().len());
        print(analysis.types().len());
        let g = model.add("group", #{title: "Skin", nodes: [], elements: []});
        groups.add_rule(g, #{Property: skin});
        print(model.get("group", g).elements.len() > 0);
        let c = checks.add(#{kind: "isotropic", name: "Skin", selection: #{group: g}});
        print(checks.list().len());
        checks.save("@kept.checks");
        checks.remove(c);
        checks.load("@kept.checks");
        layout.save("mine");
        print(layout.list().contains("mine"));
        layout.export_file("mine", "@mine.layout");
        layout.delete("mine");
        layout.import_file("@mine.layout");
        prefs.set("analysis.parallel_jobs", 2);
        print(prefs.get("analysis.parallel_jobs"));
        print(measure.mass(#{elements: made.elements}).len() > 0);
        "#
        .replace("@", &dir.path("").display().to_string().replace('\\', "/")),
    );
    assert_eq!(
        out,
        [
            "true", "true", "true", "true", "modes", "static", "1", "13", "true", "1", "true", "2",
            "true"
        ]
    );
    assert_eq!(s.settings.analysis.parallel_jobs, 2);
    // One undo step for all of it.
    commands::dispatch(&mut s, Command::Undo);
    assert!(s.doc.model.elements.is_empty() && s.doc.checks.is_empty());
}

#[test]
fn mistakes_are_refused_without_changing_anything() {
    let dir = TestDir::new("object-mistakes");
    let mut s = empty(&dir);
    for (source, wanted) in [
        ("mesh.node(#{xzy: [0,0,0]});", "no key 'xzy'"),
        ("geometry.line(#{a: 1, b: 2});", "point 1 does not exist"),
        ("analysis.add(\"statics\");", "no analysis type"),
        ("solve.run(4);", "solver:"),
        ("checks.run(9);", "there is no check 9"),
        ("calc.run(\"beam\", #{});", "no calculator"),
        (
            "metallic.axial_bending(#{ra: 0.1, rc: 0.2});",
            "no input 'rc'",
        ),
        ("mesh.quadratic(); cad.mesh(#{});", "no CAD shape"),
    ] {
        let (r, _) = go(&mut s, source);
        let message = r.err().map(|e| e.message).unwrap_or_default();
        assert!(message.contains(wanted), "{source}: {message}");
        assert!(s.doc.model.nodes.is_empty());
    }
}

#[test]
fn the_sandbox_refuses_protected_preferences_and_outside_paths() {
    let dir = TestDir::new("object-refusals");
    let mut s = empty(&dir);
    for key in [
        "analysis.trusted",
        "analysis.approved",
        "analysis",
        "script.folders",
        "gmsh.executable",
        "gmsh.options.extra_lines",
        "solvers",
        "safety",
    ] {
        refused(
            &mut s,
            &format!("prefs.set(\"{key}\", \"x\");"),
            ErrorKind::Sandbox,
            "refused:",
        );
    }
    for source in [
        "checks.report(\"../out.html\");",
        "post.save_csv(1, \"C:/Windows/x.csv\");",
        "cad.import_file(\"//server/share/x.step\");",
        "geometry.import_file(\"C:/Windows/x.step\");",
        "layout.import_file(\"../x.layout\");",
        "chart.csv(\"time\", \"v\", 1, \"C:/Windows/x.csv\");",
    ] {
        refused(&mut s, source, ErrorKind::Sandbox, "refused:");
    }
}

/// A program the search finds but nobody has named or allowed.
fn unnamed_solver(dir: &TestDir) -> (AppState, PathBuf) {
    let mut s = empty(dir);
    s.solve.solver_dirs.clear();
    let program = dir.path("mystran.exe");
    std::fs::write(&program, b"not a real program").unwrap_or_else(|e| panic!("{e}"));
    s.settings.solvers.iter_mut().for_each(|e| {
        if e.key == "mystran" {
            e.path = program.display().to_string();
        }
    });
    ok(
        &mut s,
        r#"
        let al = model.add_isotropic("Al", 72000, 0.33, 2.8e-9);
        model.add("property", #{title: "rod", data: #{Rod: #{mid: al, area: 1.0, j: 0.0, c: 0.0, nsm: 0.0}}});
        "#,
    );
    (s, program)
}

const TWO_NODE: &str = r#"
    let a = model.add_node(0.0, 0.0, 0.0);
    let b = model.add_node(10.0, 0.0, 0.0);
    model.add_element("Rod", 1, [a, b]);
    let fix = model.add_constraint_set("c");
    model.add_spc(fix, a, "123456");
    model.add_spc(fix, b, "23456");
    let load = model.add_load_set("l");
    model.add_force(load, b, [1.0, 0.0, 0.0]);
    model.add_static_analysis("s", "mystran", load, fix);
"#;

#[test]
fn a_program_nobody_allowed_is_not_run() {
    let dir = TestDir::new("unallowed");
    let (mut s, program) = unnamed_solver(&dir);
    s.solve.unattended = true;
    ok(&mut s, TWO_NODE);
    refused(&mut s, "solve.run(1);", ErrorKind::Sandbox, "--trust");
    refused(&mut s, "solve.start(1);", ErrorKind::Sandbox, "--trust");
    assert_eq!(s.solve.active(), 0);
    // Approved by contents, the refusal goes; the file is not a program.
    let hash = crate::solve::approve::sha256_file(&program).unwrap_or_default();
    s.settings.analysis.approved = vec![crate::solve::approve::Approved {
        path: program.display().to_string(),
        sha256: hash,
    }];
    refused(&mut s, "solve.run(1);", ErrorKind::Solver, "solver:");
}

/// A plate with a hole-free gmsh mesh, a tip load and a static analysis.
const BUILD: &str = r#"
    model.set_units("N, mm, t, s");
    let al = model.add_isotropic("Al", 72000, 0.33, 2.8e-9);
    let skin = model.add_shell_property("Skin", al, 2.0);
    let fix = model.add_constraint_set("root");
    let pull = model.add_load_set("tip");
    geometry.mesher("gmsh");
    geometry.rectangle(#{width: 100.0, height: 50.0});
    geometry.mesh_surface(#{surfaces: [1], options: #{size: 10.0, pid: skin}});
    geometry.constraint(#{set: fix, on: "Curve", ids: [4], dofs: "123456"});
    geometry.load(#{set: pull, on: "Curve", ids: [2], kind: #{ForceTotal: [0.0, 0.0, -10.0]}});
"#;

#[test]
fn the_solver_waiting_limit_is_separate_from_the_script_time() {
    if !installed() {
        return;
    }
    let dir = TestDir::new("solver-limit");
    let mut s = empty(&dir);
    ok(&mut s, BUILD);
    ok(&mut s, "analysis.add(\"static\", #{solver: \"mystran\"});");
    // A script limit shorter than the solve does not cut the wait.
    s.settings.script.limits.max_seconds = 300;
    ok(&mut s, "solve.run(1);");
    s.settings.script.limits.max_solver_seconds = 0;
    let out = ok(
        &mut s,
        "let j = solve.start(1); print(solve.wait(j).state); print(solve.log(j).len() > 0);",
    );
    assert_eq!(out, ["done", "true"]);
    refused(
        &mut s,
        "let j = solve.start(1); solve.wait(j, 0.000001);",
        ErrorKind::Solver,
        "did not finish",
    );
    // A job left behind is cancelled with the script.
    ok(&mut s, "solve.start(1);");
    assert_eq!(s.solve.active(), 0);
}

#[test]
fn a_recorded_session_replays_to_the_same_model_and_results() {
    if !installed() {
        return;
    }
    let dir = TestDir::new("record-all");
    let mut s = empty(&dir);
    commands::dispatch(&mut s, Command::Script(Action::ToggleRecord));
    // The editors make materials and properties.
    ok_edit(&mut s);
    let geo = |s: &mut AppState, name: &str, o: serde_json::Value| {
        let op =
            super::ops::geometry(&s.settings, name, Some(&o)).unwrap_or_else(|e| panic!("{e}"));
        commands::dispatch(s, Command::Geometry(geometry::Action::Run(Box::new(op))));
    };
    s.settings.gmsh.engine = crate::gmsh::Engine::Gmsh;
    geo(
        &mut s,
        "rectangle",
        serde_json::json!({"width": 100.0, "height": 50.0}),
    );
    geo(
        &mut s,
        "mesh_surface",
        serde_json::json!({"surfaces": [1], "options": {"size": 10.0, "pid": 1}}),
    );
    geo(
        &mut s,
        "constraint",
        serde_json::json!({"set": 1, "on": "Curve", "ids": [4], "dofs": "123456"}),
    );
    geo(
        &mut s,
        "load",
        serde_json::json!({"set": 1, "on": "Curve", "ids": [2], "kind": {"ForceTotal": [0.0, 0.0, -10.0]}}),
    );
    // A mesh tool, and a connection made by its dialog.
    let op = super::ops::mesh(
        &s.settings.meshing,
        "node",
        Some(&serde_json::json!({"xyz": [95.0, 25.0, 0.5]})),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    commands::dispatch(&mut s, Command::Mesh(meshing::Action::Run(Box::new(op))));
    let free = s.doc.model.nodes.keys().next_back().copied().unwrap_or(0);
    crate::tools::open(&mut s, crate::tools::Dialog::Connector);
    s.tools.form.nodes = free.to_string();
    s.tools.form.elements =
        crate::meshing::select::format(&s.doc.model.elements.keys().copied().collect::<Vec<_>>());
    s.tools.form.tolerance = 1.0;
    crate::tools::apply(&mut s);
    assert_eq!(
        s.doc.model.connections.len(),
        1,
        "{:?} {:?}",
        s.tools.report,
        s.doc.model.nodes.get(&free)
    );
    let a = crate::solve::new_analysis(&mut s);
    crate::script::record::flush(&mut s);
    assert!(crate::solve::analyze(&mut s, a));
    for _ in 0..45_000 {
        for j in &mut s.solve.jobs {
            if j.state == crate::solve::State::AskWarnings {
                j.state = crate::solve::State::Queued;
            }
        }
        for j in &mut s.solve.jobs {
            if j.state == crate::solve::State::AskProgram {
                let id = j.id;
                crate::solve::allow_program(&mut s, id);
                break;
            }
        }
        crate::solve::poll(&mut s);
        if s.solve.active() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(s.doc.results.sets.len(), 1, "{}", log_text(&s));
    let def = crate::checks::CheckDef::new(1, crate::checks::CheckType::Isotropic);
    let mut def = def;
    def.values.insert("yield".into(), "300".into());
    def.values.insert("ultimate".into(), "450".into());
    def.values.insert("fs_yield".into(), "1.0".into());
    def.values.insert("fs_ultimate".into(), "1.5".into());
    def.values.insert("fitting".into(), "1.0".into());
    def.values.insert("casting".into(), "1.0".into());
    s.doc
        .edit_checks("Add strength check", None, |c| c.push(def));
    crate::script::record::flush(&mut s);
    crate::panes::strength::run(&mut s, &[1]);
    for _ in 0..90_000 {
        crate::panes::strength::poll(&mut s, &eframe::egui::Context::default());
        if !s.strength.running() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    commands::dispatch(&mut s, Command::Script(Action::ToggleRecord));
    let text = s.script.editor.clone();
    for wanted in [
        "geometry.mesher(\"gmsh\");",
        "geometry.rectangle(",
        "geometry.mesh_surface(",
        "geometry.load(",
        "mesh.node(",
        "connect.connector(",
        "solve.run(1);",
        "checks.put(",
        "checks.run(1);",
    ] {
        assert!(
            text.contains(wanted),
            "{wanted} is not in\n{text}\n{}",
            log_text(&s)
        );
    }
    assert!(!text.contains("app.command("), "{text}");

    let mut again = empty(&dir);
    ok(&mut again, &text);
    assert_eq!(again.doc.model, s.doc.model, "{text}");
    assert_eq!(again.doc.checks, s.doc.checks);
    let largest = |s: &AppState| {
        s.doc
            .results
            .sets
            .iter()
            .filter_map(|r| r.vector(sf_model::names::T_TOTAL))
            .flat_map(|v| v.values.iter().copied())
            .fold(0.0f64, f64::max)
    };
    let (a, b) = (largest(&s), largest(&again));
    assert!(a > 0.0 && (a - b).abs() <= 1e-9 * a, "{a} {b}\n{text}");
}

fn log_text(s: &AppState) -> String {
    s.log
        .entries
        .iter()
        .map(|e| e.line())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the material, property and set editors do: edits of the document.
fn ok_edit(s: &mut AppState) {
    let mut built = sf_model::Model::default();
    let mut helper = AppState::new(Settings::default(), None);
    ok(
        &mut helper,
        r#"
        model.set_units("N, mm, t, s");
        let al = model.add_isotropic("Al", 72000, 0.33, 2.8e-9);
        model.add_shell_property("Skin", al, 2.0);
        model.add_constraint_set("root");
        model.add_load_set("tip");
        "#,
    );
    std::mem::swap(&mut built, &mut helper.doc.model);
    s.doc.edit("Editors", None, |m| *m = built);
    s.doc.end_group();
    crate::script::record::flush(s);
}

#[test]
fn a_gmsh_nobody_allowed_is_not_run() {
    let dir = TestDir::new("unallowed-gmsh");
    let mut s = empty(&dir);
    s.solve.solver_dirs.clear();
    s.solve.unattended = true;
    let program = dir.path("gmsh.exe");
    std::fs::write(&program, b"not a real program").unwrap_or_else(|e| panic!("{e}"));
    s.settings.gmsh.executable = program.display().to_string();
    ok(
        &mut s,
        "geometry.mesher(\"gmsh\"); geometry.rectangle(#{width: 1.0, height: 1.0});",
    );
    refused(
        &mut s,
        "geometry.mesh_surface(#{surfaces: [1]});",
        ErrorKind::Sandbox,
        "--trust",
    );
}

#[test]
fn headless_exit_codes_tell_the_failures_apart() {
    let dir = TestDir::new("exit-codes");
    let how = || cli::How {
        json: true,
        unread: false,
    };
    let code = |source: &str, unread: bool| {
        let script = dir.path("s.rhai");
        std::fs::write(&script, source).unwrap_or_else(|e| panic!("{e}"));
        let mut s = empty(&dir);
        s.solve.solver_dirs.clear();
        s.settings.script.limits.max_operations = 100_000;
        cli::run(&mut s, &script, &[], cli::How { unread, ..how() })
    };
    assert_eq!(code("print(1);", false), cli::EXIT_OK);
    assert_eq!(code("throw \"no\";", false), cli::EXIT_SCRIPT);
    assert_eq!(code("let x = (;", false), cli::EXIT_SCRIPT);
    assert_eq!(
        code("prefs.set(\"analysis.trusted\", 1);", false),
        cli::EXIT_REFUSED
    );
    assert_eq!(code("solve.run(9);", false), cli::EXIT_SOLVER);
    assert_eq!(code("loop {}", false), cli::EXIT_LIMIT);
    assert_eq!(code("print(1);", true), cli::EXIT_SCRIPT);
}

/// What is chosen in the PostProcessing pane, the Data Table, the export dialog
/// and Preferences is recorded, and replays to the same state and files.
#[test]
fn choices_made_in_the_panes_and_dialogs_replay() {
    use crate::settings::Pane;
    use crate::testing::{Harness, Role};
    // The model and results both sides start from.
    let results = |s: &mut AppState| {
        let r = crate::demo::sample_results(&s.doc.model);
        s.doc.add_results(r);
        for id in [1, 2, 3] {
            let node = crate::entity::EntityRef::new(crate::entity::Kind::Node, id);
            s.doc.selection.items.insert(node);
        }
    };
    let deck = crate::testing::fixture("plate_cantilever/plate_cantilever_static.bdf");
    let mut h = Harness::sized(&[&deck], [1600.0, 2400.0], 1.0);
    results(h.state_mut());
    let dir = TestDir::new("record-panes");
    let [deck_a, deck_b, listing] = ["a.bdf", "b.bdf", "listing.csv"].map(|n| dir.path(n));
    commands::dispatch(h.state_mut(), Command::Script(Action::ToggleRecord));
    h.state_mut().settings.layout.activate(Pane::PostProcessing);
    h.settle();
    for name in ["Deformed shape", "Reverse colours", "Query on click"] {
        h.click_text(name);
    }
    let percent = h
        .find(|n| n.role == Role::SpinButton && n.name == "Percent")
        .pop();
    let at = h.centre(&percent.expect("the Percent field"));
    h.click_at(at);
    h.chord(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::A);
    h.type_text("7.5");
    h.key(eframe::egui::Key::Enter);
    h.state_mut().settings.layout.activate(Pane::DataTable);
    h.settle();
    for name in ["Results", "All"] {
        h.click_text(name);
    }
    crate::filedialog::answers::push(listing.clone());
    h.click_text("Save as CSV");
    h.menu(&["File", "Preferences..."]);
    h.click_text("Appearance");
    let scale = h
        .find(|n| n.role == Role::SpinButton && n.name == "UI scale")
        .pop();
    let at = h.centre(&scale.expect("the UI scale field"));
    h.click_at(at);
    h.chord(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::A);
    h.type_text("125 %");
    h.key(eframe::egui::Key::Enter);
    h.click_text("OK");
    commands::dispatch(
        h.state_mut(),
        Command::Export(crate::interop::Format::Nastran),
    );
    h.settle();
    h.click_text("Free (commas)");
    crate::filedialog::answers::push(deck_a.clone());
    h.click_text("Export...");
    commands::dispatch(h.state_mut(), Command::Script(Action::ToggleRecord));
    let recorded = h.state().script.editor.clone();
    for wanted in [
        "post.display(#{deform: true});",
        "prefs.set(\"graphics.view.contour_reversed\", true);",
        "prefs.set(\"post.query_on_click\", ",
        "prefs.set(\"graphics.view.deform_fraction\", 0.075);",
        "app.data_table(#{results: true});",
        "app.data_table(#{all: true});",
        "app.save_data_table(",
        "prefs.set(\"ui_scale\", 1.25);",
        "prefs.set(\"export.nastran.field\", ",
        "io.export_deck(",
    ] {
        assert!(recorded.contains(wanted), "{wanted} is not in\n{recorded}");
    }

    let mut again = empty(&dir);
    let model = h.state().doc.model.clone();
    again.set_document(crate::document::Document::new(model, 5));
    results(&mut again);
    // The replay writes its own copy of the deck.
    let text = recorded.replace("a.bdf", "b.bdf");
    again.settings.script.folders = vec![dir.path("").display().to_string()];
    let first = std::fs::read(&listing).expect("the listing was saved");
    std::fs::remove_file(&listing).expect("remove the listing");
    ok(&mut again, &text);
    let (a, b) = (&h.state().settings, &again.settings);
    assert_eq!(b.graphics.view, a.graphics.view, "{text}");
    assert_eq!(b.post, a.post, "{text}");
    assert_eq!(b.export, a.export, "{text}");
    assert_eq!(b.ui_scale, a.ui_scale, "{text}");
    let shown = |s: &AppState| {
        let v = s.views.get(s.active_view).map(|v| &v.viewport);
        v.map(crate::script::record::display_of)
    };
    assert_eq!(shown(&again), shown(h.state()), "{text}");
    assert_eq!(
        crate::script::record::table_of(&again.table),
        crate::script::record::table_of(&h.state().table),
        "{text}"
    );
    assert_eq!(std::fs::read(&listing).ok(), Some(first), "{text}");
    assert_eq!(
        std::fs::read(&deck_b).expect("the replayed deck"),
        std::fs::read(&deck_a).expect("the exported deck"),
        "{text}"
    );
}
