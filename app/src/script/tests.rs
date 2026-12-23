use super::run::Outcome;
use super::*;
use crate::commands::{self, Command};
use crate::document::Document;
use crate::safeio::test_dir::TestDir;
use sf_script::{ErrorKind, Level};
use std::collections::BTreeMap;

fn state() -> AppState {
    let mut s = AppState::new(crate::settings::Settings::default(), None);
    commands::dispatch(&mut s, Command::OpenExample);
    s
}

fn run_with(
    s: &mut AppState,
    source: &str,
    file: Option<PathBuf>,
    args: &[(&str, &str)],
) -> (Outcome, Vec<String>) {
    let args: BTreeMap<String, String> = args
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let mut out = Vec::new();
    let mut take = |_: Level, text: &str| out.push(text.to_string());
    let r = run_blocking(s, source.to_string(), file, args, &mut take);
    (r, out)
}

fn run(s: &mut AppState, source: &str) -> (Outcome, Vec<String>) {
    run_with(s, source, None, &[])
}

/// The script must succeed.
fn ok(s: &mut AppState, source: &str) -> Vec<String> {
    let (r, out) = run(s, source);
    assert!(r.is_ok(), "{r:?}\n{out:?}");
    out
}

#[test]
fn a_run_is_one_undo_step() {
    let mut s = state();
    let before = s.doc.model.clone();
    let steps = s.doc.can_undo();
    ok(&mut s, "for i in 0..20 { model.add_node(i.to_float(), 500.0, 0.0); } model.set_title(\"changed\");");
    assert_eq!(s.doc.model.nodes.len(), before.nodes.len() + 20);
    commands::dispatch(&mut s, Command::Undo);
    assert_eq!(s.doc.model, before);
    assert_eq!(s.doc.can_undo(), steps);
    commands::dispatch(&mut s, Command::Redo);
    assert_eq!(s.doc.model.title, "changed");
}

#[test]
fn a_failed_run_changes_nothing() {
    let mut s = state();
    let (model, results) = (s.doc.model.clone(), s.doc.results.clone());
    let revision = s.doc.revision();
    let (r, _) = run(&mut s, "model.add_node(1.0, 2.0, 3.0);\nresults.clear();\nmodel.set_title(\"x\");\nmodel.get(\"node\", 99999);");
    let error = r.err().map(|e| (e.kind, e.line));
    assert_eq!(error, Some((ErrorKind::Script, Some(4))));
    assert_eq!(s.doc.model, model);
    assert_eq!(s.doc.results, results);
    assert_eq!(s.doc.revision(), revision);
    assert_eq!(s.script.error_line, Some(4));
    assert!(!s.script.running());
}

#[test]
fn a_runaway_script_is_stopped() {
    let mut s = state();
    let model = s.doc.model.clone();
    s.settings.script.limits.max_operations = 100_000;
    let (r, _) = run(&mut s, "model.add_node(1.0, 1.0, 1.0);\nloop {}");
    assert_eq!(r.err().map(|e| e.kind), Some(ErrorKind::Limit));
    assert_eq!(s.doc.model, model);
}

#[test]
fn the_app_functions_reach_the_window() {
    let mut s = state();
    let out = ok(
        &mut s,
        "app.view(\"top\"); app.style(\"wire\"); app.show(\"loads\", false); app.fit();\n\
         app.select(\"node\", 3); app.select_add(\"element\", 1); print(app.selection().len());\n\
         app.output_set(1); app.contour(1, \"T3 Translation\"); app.deform(25.0);\n\
         app.command(\"select_all_node\"); print(app.selection().len() > 2);\n\
         print(app.commands().contains(\"autoscale\"));",
    );
    assert_eq!(out, ["2", "true", "true"]);
    assert!(!s.settings.graphics.view.show_loads);
    assert!(s
        .viewport_mut()
        .is_some_and(|v| v.display.contour && v.display.deform));
    assert_eq!(s.doc.selection.items.len(), s.doc.model.nodes.len());
}

#[test]
fn unknown_and_unavailable_things_are_refused() {
    let mut s = state();
    for (source, wanted) in [
        ("app.command(\"exit\");", "there is no command 'exit'"),
        ("app.command(\"preferences\");", "there is no command"),
        ("app.run_analysis(9);", "Analysis 9 does not exist"),
        ("app.capture(\"x.png\");", "pictures need the window"),
        ("app.output_set(9);", "there is no output set 9"),
    ] {
        let (r, _) = run(&mut s, source);
        let message = r.err().map(|e| e.message).unwrap_or_default();
        assert!(message.contains(wanted), "{source}: {message}");
    }
}

#[test]
fn a_new_model_from_a_script_can_be_undone_and_is_not_saved_over_the_old_file() {
    let mut s = state();
    let dir = TestDir::new("script-new");
    let file = dir.path("kept.sfm");
    commands::dispatch(&mut s, Command::SaveAsPath(file.clone()));
    let before = s.doc.model.clone();
    ok(
        &mut s,
        "app.command(\"new\"); model.add_node(0.0, 0.0, 0.0);",
    );
    assert_eq!(s.doc.model.nodes.len(), 1);
    assert_eq!(s.doc.path, None);
    commands::dispatch(&mut s, Command::Undo);
    assert_eq!(s.doc.model, before);
}

#[test]
fn files_outside_the_granted_folders_are_refused() {
    let mut s = state();
    let dir = TestDir::new("script-sandbox");
    let script = dir.path("s.rhai");
    let (r, _) = run_with(
        &mut s,
        "file.write_text(\"in.txt\", \"ok\");",
        Some(script.clone()),
        &[],
    );
    assert!(r.is_ok(), "{r:?}");
    assert!(dir.path("in.txt").is_file());
    for path in ["../out.txt", "C:/Windows/out.txt", "//server/share/out.txt"] {
        let (r, _) = run_with(
            &mut s,
            &format!("file.write_text(\"{path}\", \"no\");"),
            Some(script.clone()),
            &[],
        );
        let message = r.err().map(|e| e.message).unwrap_or_default();
        assert!(message.contains("refused"), "{path}: {message}");
    }
    // Granted folders are the user's choice.
    s.settings.script.grant_script_folder = false;
    let (r, _) = run_with(
        &mut s,
        "file.write_text(\"again.txt\", \"no\");",
        Some(script),
        &[],
    );
    assert!(r.is_err());
}

#[test]
fn recording_replays_to_the_same_model() {
    let mut s = state();
    let start = s.doc.model.clone();
    commands::dispatch(&mut s, Command::Script(Action::ToggleRecord));
    // Edits through the document, as the editors and tools make them.
    s.doc.edit("add", None, |m| {
        let id = m.nodes.keys().next_back().copied().unwrap_or(0) + 1;
        m.nodes.insert(
            id,
            sf_model::Node {
                id,
                cs: 0,
                xyz: [1.0, 2.0, 3.0],
                out_cs: 0,
                permanent_spc: Default::default(),
            },
        );
        m.title = "recorded".into();
    });
    s.doc.end_group();
    commands::dispatch(&mut s, Command::Create(crate::entity::Kind::Group));
    commands::dispatch(&mut s, Command::Orient(crate::gfx::config::View::Top));
    let first = crate::entity::EntityRef::new(crate::entity::Kind::Element, 1);
    s.doc.selection.set(first);
    commands::dispatch(&mut s, Command::DeleteSelected);
    commands::dispatch(&mut s, Command::Undo);
    commands::dispatch(&mut s, Command::CopySelected);
    commands::dispatch(&mut s, Command::DeleteKind(crate::entity::Kind::Element));
    commands::dispatch(&mut s, Command::Script(Action::ToggleRecord));
    let end = s.doc.model.clone();
    let text = s.script.editor.clone();
    assert!(!s.script.recording() && text.starts_with("// stressfield-api:"));
    assert!(text.contains("app.view(\"top\");"), "{text}");
    assert_ne!(end, start);

    let mut again = state();
    ok(&mut again, &text);
    assert_eq!(again.doc.model, end, "{text}");
}

#[test]
fn recording_a_new_model_replays_from_scratch() {
    let mut s = state();
    commands::dispatch(&mut s, Command::Script(Action::ToggleRecord));
    commands::run(&mut s, Command::New);
    commands::dispatch(&mut s, Command::Create(crate::entity::Kind::Group));
    commands::dispatch(&mut s, Command::Script(Action::ToggleRecord));
    let text = s.script.editor.clone();
    assert!(text.contains("app.new_model();"), "{text}");
    let mut again = state();
    ok(&mut again, &text);
    assert_eq!(again.doc.model, s.doc.model, "{text}");
}

#[test]
fn every_command_name_is_unique() {
    let names = app_api::command_names();
    let set: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(set.len(), names.len());
}

#[test]
fn settings_are_kept_and_made_sane() {
    let mut c = ScriptSettings {
        editor_font_size: f32::NAN,
        output_lines: 1,
        ..Default::default()
    };
    c.sanitise();
    assert_eq!((c.editor_font_size, c.output_lines), (12.0, 100));
    let text = serde_json::to_string(&c).unwrap_or_default();
    assert_eq!(serde_json::from_str::<ScriptSettings>(&text).ok(), Some(c));
}

#[test]
fn show_specs() {
    let v = crate::shot::parse_show(
        "pane:script,script:load:C:/a/b.rhai,script:run,script:record,script:width:500",
    );
    assert_eq!(v.map(|v| v.len()), Ok(5));
    assert!(crate::shot::parse_show("script:nothing").is_err());
}

#[test]
fn the_template_runs() {
    let mut s = AppState::new(crate::settings::Settings::default(), None);
    s.doc = Document::new(Default::default(), 10);
    let out = ok(&mut s, &template());
    assert_eq!(out, ["The model has 0 nodes."]);
}

/// The shipped examples, each run in a copy of its folder.
mod examples {
    use super::*;

    fn folder() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("examples")
            .join("scripts")
    }

    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap_or_else(|e| panic!("{e}"));
        for entry in std::fs::read_dir(from)
            .unwrap_or_else(|e| panic!("{e}"))
            .filter_map(Result::ok)
        {
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                if entry.file_name() != "output" {
                    copy(&entry.path(), &target);
                }
            } else {
                std::fs::copy(entry.path(), target).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }

    fn example(name: &str) -> (TestDir, Vec<String>) {
        let dir = TestDir::new(&format!("example-{name}"));
        let here = dir.path("scripts");
        copy(&folder(), &here);
        let script = here.join(format!("{name}.rhai"));
        let source = read_script(&script).unwrap_or_else(|e| panic!("{e}"));
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        let (r, out) = run_with(&mut s, &source, Some(script), &[]);
        assert!(r.is_ok(), "{name}: {r:?}\n{out:?}");
        (dir, out)
    }

    #[test]
    fn build_a_plate() {
        let (dir, out) = example("build_plate");
        assert!(
            dir.path("scripts")
                .join("output")
                .join("plate.sfm")
                .is_file(),
            "{out:?}"
        );
    }

    #[test]
    fn report_maximum_displacement() {
        let (_dir, out) = example("max_displacement");
        assert!(
            out.iter()
                .any(|l| l.contains("node 22") && l.contains("4.67")),
            "{out:?}"
        );
    }

    #[test]
    fn batch_margins() {
        let (dir, out) = example("batch_margins");
        assert!(
            dir.path("scripts")
                .join("output")
                .join("margins.csv")
                .is_file(),
            "{out:?}"
        );
    }

    #[test]
    fn panel_study() {
        let (dir, out) = example("panel_study");
        let csv =
            std::fs::read_to_string(dir.path("scripts").join("output").join("panel_study.csv"))
                .unwrap_or_default();
        assert!(csv.lines().count() > 3, "{out:?}");
    }

    /// As `example`, with the solvers and Gmsh; `None`, saying so, without them.
    fn solved(name: &str) -> Option<(TestDir, Vec<String>)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let solvers = std::env::var_os(sf_solve::SOLVERS_ENV)
            .map_or_else(|| root.join("solvers"), PathBuf::from);
        let solvers = std::path::absolute(solvers).unwrap_or_else(|e| panic!("{e}"));
        if ["mystran", "calculix", "gmsh"]
            .iter()
            .any(|k| !solvers.join(k).is_dir())
        {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED: example {name} needs the programs under {}",
                solvers.display()
            );
            return None;
        }
        let dir = TestDir::new(&format!("example-{name}"));
        let here = dir.path("scripts");
        copy(&folder(), &here);
        let script = here.join(format!("{name}.rhai"));
        let source = read_script(&script).unwrap_or_else(|e| panic!("{e}"));
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        s.settings.analysis.scratch_folder = dir.path("jobs").display().to_string();
        s.solve.solver_dirs = vec![solvers];
        let (r, out) = run_with(&mut s, &source, Some(script), &[]);
        assert!(r.is_ok(), "{name}: {r:?}\n{out:?}");
        Some((dir, out))
    }

    fn output(dir: &TestDir, name: &str) -> String {
        std::fs::read_to_string(dir.path("scripts").join("output").join(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn plate_hole_study() {
        if let Some((dir, _)) = solved("plate_hole_study") {
            let csv = output(&dir, "plate_hole.csv");
            assert_eq!(csv.lines().count(), 4, "{csv}");
        }
    }

    #[test]
    fn solver_comparison() {
        if let Some((dir, _)) = solved("solver_comparison") {
            assert_eq!(output(&dir, "comparison.csv").lines().count(), 4);
        }
    }

    #[test]
    fn strength_report() {
        if let Some((dir, _)) = solved("strength_report") {
            let html = output(&dir, "strength.html");
            assert!(html.contains("<html") && html.contains("2024-T3"), "{html}");
        }
    }

    #[test]
    fn composite_layup_sweep() {
        let (dir, out) = example("composite_layup_sweep");
        assert_eq!(
            output(&dir, "layup_sweep.csv").lines().count(),
            8,
            "{out:?}"
        );
    }

    #[test]
    fn regression() {
        if let Some((_dir, out)) = solved("regression") {
            assert!(out.iter().any(|l| l.contains("All 6 numbers")), "{out:?}");
        }
    }

    #[test]
    fn every_example_is_tested() {
        let found = std::fs::read_dir(folder()).map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|x| x == EXTENSION))
                .count()
        });
        assert_eq!(found.ok(), Some(9));
    }
}
