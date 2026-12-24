//! The coverage table: every command of the menus and toolbars, with the script
//! functions that do the same or the reason there are none. The tests read the
//! command enums from the source, so a new command fails them until it has a
//! row here, and `docs/SCRIPTING.md` holds the table as generated from the rows.
//! `SF_SCRIPT_BLESS=1 cargo test -p femos coverage` rewrites it.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

/// What a command is in a script.
enum Is {
    /// These functions (`object.name`) do it.
    Api(&'static [&'static str]),
    /// Its variants have rows of their own.
    Each,
    /// Not scriptable, and why.
    Excluded(&'static str),
}
use Is::{Api, Each, Excluded};

const PICKER: &str = "opens a file chooser; the function takes the path instead";
const WINDOW: &str = "only opens, closes or moves within the window; there is nothing to script";
const HUMAN: &str = "asks the user a question a script must not answer";

const ROWS: &[(&str, Is)] = &[
    ("Command::New", Api(&["app.new_model", "model.clear"])),
    ("Command::Open", Api(&["io.load"])),
    ("Command::OpenPath", Api(&["io.load"])),
    ("Command::OpenExample", Api(&["app.open_example"])),
    ("Command::Save", Api(&["io.save"])),
    ("Command::SaveAs", Api(&["io.save"])),
    ("Command::SaveAsPath", Api(&["io.save"])),
    (
        "Command::ClearRecent",
        Excluded("the recent files list is the user's own history"),
    ),
    ("Command::Import", Api(&["io.import_deck"])),
    ("Command::ImportDeck", Api(&["io.import_deck"])),
    ("Command::ImportResults", Api(&["results.load"])),
    ("Command::LoadResults", Api(&["results.load"])),
    ("Command::Export", Api(&["io.export_deck"])),
    ("Command::Preferences", Api(&["prefs.get", "prefs.set"])),
    (
        "Command::Exit",
        Excluded("a script ends itself, never the program"),
    ),
    ("Command::RecoverWork", Excluded(HUMAN)),
    ("Command::OpenRecovery", Excluded(HUMAN)),
    (
        "Command::OpenLogFolder",
        Excluded("starts the file manager; a script starts no programs"),
    ),
    (
        "Command::CollectDiagnostics",
        Excluded("bundles logs for support; the user decides what leaves"),
    ),
    (
        "Command::CollectDiagnosticsTo",
        Excluded("bundles logs for support; the user decides what leaves"),
    ),
    (
        "Command::Undo",
        Excluded("a whole run is one undo step, so undo inside it has no meaning"),
    ),
    (
        "Command::Redo",
        Excluded("a whole run is one undo step, so redo inside it has no meaning"),
    ),
    ("Command::TogglePane", Api(&["layout.pane"])),
    ("Command::ResetLayout", Api(&["layout.reset"])),
    ("Command::SwitchTheme", Api(&["app.theme"])),
    ("Command::ToggleToolbar", Api(&["prefs.set"])),
    ("Command::ResetToolbars", Api(&["layout.reset"])),
    ("Command::SetVisible", Api(&["app.set_visible"])),
    ("Command::Create", Api(&["model.add", "model.put"])),
    (
        "Command::NewProperty",
        Api(&["model.add", "model.add_shell_property"]),
    ),
    ("Command::Edit", Api(&["model.get", "model.update"])),
    (
        "Command::EditSelected",
        Api(&["app.selection", "model.update"]),
    ),
    ("Command::CopySelected", Api(&["app.copy_selected"])),
    (
        "Command::DeleteSelected",
        Api(&["app.delete_selected", "model.remove"]),
    ),
    ("Command::DeleteKind", Api(&["model.remove", "model.ids"])),
    (
        "Command::ToggleVisibility",
        Api(&["app.toggle_visibility", "app.set_visible"]),
    ),
    ("Command::ShowAll", Api(&["app.show_all"])),
    ("Command::Activate", Api(&["app.activate"])),
    ("Command::ActivateSelected", Api(&["app.activate"])),
    ("Command::SelectKind", Api(&["app.select_all"])),
    ("Command::ClearSelection", Api(&["app.clear_selection"])),
    ("Command::List", Api(&["model.list"])),
    ("Command::NewView", Api(&["layout.new_view"])),
    ("Command::CloseView", Api(&["layout.close_view"])),
    (
        "Command::CopyTable",
        Excluded("writes the clipboard; use file.write_csv"),
    ),
    (
        "Command::CopyMessages",
        Excluded("writes the clipboard; a script has its own output"),
    ),
    (
        "Command::SaveMessages",
        Excluded("the message log is the session's; a script writes its own with file.write_text"),
    ),
    ("Command::ClearMessages", Api(&["app.command"])),
    ("Command::About", Excluded(WINDOW)),
    ("Command::Redraw", Api(&["app.command"])),
    ("Command::Autoscale", Api(&["app.fit"])),
    ("Command::RotateView", Api(&["app.view"])),
    ("Command::ViewSelect", Excluded(WINDOW)),
    (
        "Command::ViewOptions",
        Api(&["app.show", "app.style", "prefs.set"]),
    ),
    ("Command::Orient", Api(&["app.view"])),
    ("Command::RenderStyle", Api(&["app.style"])),
    ("Command::ToggleView", Api(&["app.show"])),
    ("Command::PickKind", Api(&["app.command"])),
    (
        "Command::UseTool",
        Excluded("a mouse tool: picking with the pointer is app.select"),
    ),
    (
        "Command::NewDraft",
        Api(&[
            "model.add_element",
            "model.add_force",
            "model.add_pressure",
            "model.add_heat_source",
            "model.add_heat_flux",
            "model.add_heat_generation",
            "model.add_convection",
            "model.add_convection_table",
            "model.add_radiation",
            "model.add_function",
            "model.add_spc",
        ]),
    ),
    ("Command::Post", Each),
    ("Command::Geometry", Each),
    ("Command::Gmsh", Each),
    ("Command::Mesh", Each),
    ("Command::Analysis", Each),
    ("Command::Script", Each),
    ("Command::Window", Each),
    (
        "Command::Planned",
        Excluded("a menu entry for something not built yet"),
    ),
    ("Command::Tool", Each),
    ("post::Action::OpenPane", Excluded(WINDOW)),
    (
        "post::Action::ToggleDeform",
        Api(&["post.toggle_deform", "app.deform"]),
    ),
    (
        "post::Action::ToggleContour",
        Api(&["post.toggle_contour", "app.contour"]),
    ),
    ("post::Action::ToggleMarkers", Api(&["post.toggle_markers"])),
    ("post::Action::ToggleAnimate", Api(&["post.toggle_animate"])),
    (
        "post::Action::ToggleCriteria",
        Api(&["post.toggle_criteria", "post.criteria"]),
    ),
    ("post::Action::ToggleVectors", Api(&["post.toggle_vectors"])),
    (
        "post::Action::ToggleFreebody",
        Api(&["post.toggle_freebody", "post.freebody"]),
    ),
    ("post::Action::StepFrame", Api(&["post.step_frame"])),
    (
        "post::Action::NextSet",
        Api(&["post.next_set", "app.output_set"]),
    ),
    (
        "post::Action::PreviousSet",
        Api(&["post.previous_set", "app.output_set"]),
    ),
    ("post::Action::ShowSet", Api(&["app.output_set"])),
    ("post::Action::ShowVector", Api(&["app.contour"])),
    ("post::Action::Summary", Api(&["post.summary"])),
    (
        "post::Action::CopyResults",
        Excluded("writes the clipboard; use app.save_data_table"),
    ),
    (
        "post::Action::SaveResultsCsv",
        Api(&["app.save_data_table"]),
    ),
    (
        "post::Action::SaveResultsCsvPath",
        Api(&["app.save_data_table"]),
    ),
    ("geometry::Action::Open", Excluded(WINDOW)),
    ("geometry::Action::Close", Excluded(WINDOW)),
    (
        "geometry::Action::Run",
        Api(&["geometry.point", "geometry.mesh_surface"]),
    ),
    (
        "geometry::Action::Problem",
        Excluded("shows why a form cannot run; a script gets the error"),
    ),
    ("geometry::Action::RestoreDefaults", Api(&["prefs.set"])),
    ("geometry::Action::ImportPick", Excluded(PICKER)),
    (
        "geometry::Action::ImportOpen",
        Api(&["geometry.import_file"]),
    ),
    (
        "geometry::Action::ImportRun",
        Api(&["geometry.import_file"]),
    ),
    ("geometry::Action::ImportCancel", Excluded(WINDOW)),
    ("gmsh::Action::ImportPick", Excluded(PICKER)),
    ("gmsh::Action::ImportFile", Api(&["cad.import_file"])),
    (
        "gmsh::Action::MeshCad",
        Api(&[
            "cad.mesh",
            "cad.size",
            "cad.fix",
            "cad.force",
            "cad.pressure",
        ]),
    ),
    ("gmsh::Action::DeleteCadMesh", Api(&["cad.delete_mesh"])),
    ("gmsh::Action::CloseCad", Api(&["cad.close"])),
    (
        "gmsh::Action::Cancel",
        Excluded("a script's mesher run ends before the next line; Stop ends the script"),
    ),
    (
        "gmsh::Action::Allow",
        Excluded("allowing a program to run is the user's decision (--trust for runs without one)"),
    ),
    ("meshing::Action::Open", Excluded(WINDOW)),
    ("meshing::Action::Run", Api(&["mesh.node", "mesh.element"])),
    (
        "meshing::Action::Preview",
        Excluded("draws a preview in the window"),
    ),
    ("meshing::Action::Check", Api(&["mesh.check"])),
    ("meshing::Action::Quality", Api(&["mesh.quality"])),
    (
        "meshing::Action::Problem",
        Excluded("shows why a form cannot run; a script gets the error"),
    ),
    (
        "meshing::Action::SelectFindings",
        Api(&["mesh.check", "app.select_add"]),
    ),
    (
        "meshing::Action::GroupFindings",
        Api(&["mesh.check", "model.add_group"]),
    ),
    ("meshing::Action::RestoreDefaults", Api(&["prefs.set"])),
    ("solve::Action::Manager", Excluded(WINDOW)),
    ("solve::Action::Chart", Api(&["chart.history", "chart.csv"])),
    ("solve::Action::New", Api(&["analysis.add"])),
    ("solve::Action::Analyze", Api(&["solve.run", "solve.start"])),
    ("script::Action::OpenPane", Excluded(WINDOW)),
    (
        "script::Action::Run",
        Excluded("a script does not start scripts"),
    ),
    (
        "script::Action::RunFile",
        Excluded("a script does not start scripts"),
    ),
    (
        "script::Action::RunChosen",
        Excluded("a script does not start scripts"),
    ),
    (
        "script::Action::Stop",
        Excluded("a script ends itself with exit()"),
    ),
    (
        "script::Action::ToggleRecord",
        Excluded("recording records the user, not scripts"),
    ),
    (
        "dock::Action::TileHorizontal",
        Api(&["layout.tile_horizontal"]),
    ),
    ("dock::Action::TileVertical", Api(&["layout.tile_vertical"])),
    ("dock::Action::Cascade", Api(&["layout.cascade"])),
    ("dock::Action::TabViews", Api(&["layout.tab_views"])),
    ("dock::Action::NextView", Api(&["layout.activate_view"])),
    (
        "dock::Action::NextPane",
        Excluded("moves the keyboard focus"),
    ),
    ("dock::Action::ActivateView", Api(&["layout.activate_view"])),
    ("dock::Action::SaveLayoutAs", Api(&["layout.save"])),
    ("dock::Action::SaveLayout", Api(&["layout.save"])),
    ("dock::Action::LoadLayout", Api(&["layout.load"])),
    ("dock::Action::DeleteLayout", Api(&["layout.delete"])),
    ("dock::Action::ExportLayout", Api(&["layout.export_file"])),
    ("dock::Action::ExportLayoutTo", Api(&["layout.export_file"])),
    ("dock::Action::ImportLayout", Api(&["layout.import_file"])),
    (
        "dock::Action::ImportLayoutFrom",
        Api(&["layout.import_file"]),
    ),
    ("dock::Action::Customize", Excluded(WINDOW)),
    ("tools::Action::Open", Each),
    ("tools::Action::Close", Excluded(WINDOW)),
    ("tools::Action::Help", Excluded(WINDOW)),
    ("tools::Dialog::AutoConnect", Api(&["connect.auto"])),
    (
        "tools::Dialog::ConnectionProperty",
        Api(&["connect.property"]),
    ),
    ("tools::Dialog::ConnectionRegion", Api(&["connect.region"])),
    ("tools::Dialog::Connector", Api(&["connect.connector"])),
    ("tools::Dialog::Fastener", Api(&["connect.fastener"])),
    ("tools::Dialog::Measure", Api(&["measure.distance"])),
    (
        "tools::Dialog::MassProperties",
        Api(&["measure.mass", "model.mass_summary"]),
    ),
    ("tools::Dialog::MoveTo", Api(&["mesh.move_to"])),
    ("tools::Dialog::RotateTo", Api(&["mesh.rotate_to"])),
    ("tools::Dialog::Project", Api(&["mesh.project"])),
    (
        "tools::Dialog::Color",
        Api(&["groups.color", "groups.clear_color"]),
    ),
    ("tools::Dialog::OutputVector", Api(&["post.output_vector"])),
    ("tools::Dialog::OutputSet", Api(&["post.output_set"])),
    (
        "tools::Dialog::Calculate",
        Api(&["post.calculate", "post.envelope", "post.combine"]),
    ),
    ("tools::Dialog::GroupOperations", Api(&["groups.operation"])),
    ("tools::Dialog::AutoGroup", Api(&["groups.auto"])),
    ("tools::Dialog::HexMesh", Api(&["mesh.hex"])),
    ("tools::Dialog::MidSurface", Api(&["mesh.mid_surface"])),
];

/// Features reached from panes and editors rather than from a command.
const FEATURES: &[(&str, &[&str])] = &[
    (
        "Materials, including plasticity and thermal data",
        &["model.add", "model.update"],
    ),
    (
        "Time and frequency functions",
        &["model.set_section", "model.get"],
    ),
    (
        "Every load and constraint type",
        &[
            "model.add",
            "model.update",
            "geometry.load",
            "geometry.constraint",
        ],
    ),
    (
        "Analyses of every type, solution and element formulation options",
        &[
            "analysis.add",
            "analysis.update",
            "analysis.set_type",
            "analysis.formulations",
        ],
    ),
    ("Pre-flight check", &["analysis.preflight", "analysis.deck"]),
    (
        "Job status, log, provenance and equilibrium",
        &[
            "solve.status",
            "solve.log",
            "solve.provenance",
            "solve.equilibrium",
        ],
    ),
    (
        "Steps, complex results and output sets",
        &["results.sets", "results.values", "post.shown"],
    ),
    ("Charts", &["chart.history", "chart.vectors", "chart.axes"]),
    (
        "Output calculation and envelopes",
        &["post.formula", "post.envelope", "post.combine"],
    ),
    ("Corner and averaging options", &["post.shown"]),
    (
        "Strength checks and report",
        &[
            "checks.add",
            "checks.run",
            "checks.explain",
            "checks.report",
        ],
    ),
    (
        "Strength calculators",
        &[
            "calc.run",
            "laminate.check_laminate",
            "joints.volkersen",
            "metallic.cozzone",
            "fatigue.rainflow",
            "panels.buckling",
        ],
    ),
    (
        "Connections and fasteners",
        &[
            "connect.auto",
            "connect.fastener",
            "connect.list",
            "connect.delete",
        ],
    ),
    (
        "Group rules",
        &[
            "groups.add_rule",
            "groups.remove_rule",
            "groups.apply_rules",
        ],
    ),
    (
        "Choice of mesher and its options",
        &["geometry.mesher", "prefs.set"],
    ),
    ("Pictures", &["app.capture", "app.capture_window"]),
];

/// The variants of `pub enum <name>` in a source file.
fn variants(file: &str, name: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
    let head = format!("pub enum {name} {{");
    let body = text
        .split_once(&head)
        .unwrap_or_else(|| panic!("no {head} in {file}"))
        .1;
    body.lines()
        .take_while(|l| !l.starts_with('}'))
        .filter_map(|l| l.strip_prefix("    "))
        .filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase()))
        .map(|l| {
            l.chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect()
        })
        .collect()
}

fn functions() -> BTreeSet<String> {
    sf_script::documented()
        .iter()
        .map(|d| {
            if d.object.is_empty() {
                d.name().to_string()
            } else {
                format!("{}.{}", d.object, d.name())
            }
        })
        .collect()
}

#[test]
fn coverage_of_every_command() {
    let enums = [
        ("commands.rs", "Command", "Command"),
        ("post/mod.rs", "Action", "post::Action"),
        ("geometry/mod.rs", "Action", "geometry::Action"),
        ("gmsh/mod.rs", "Action", "gmsh::Action"),
        ("meshing/mod.rs", "Action", "meshing::Action"),
        ("solve/mod.rs", "Action", "solve::Action"),
        ("script/mod.rs", "Action", "script::Action"),
        ("dock/mod.rs", "Action", "dock::Action"),
        ("tools/mod.rs", "Action", "tools::Action"),
        ("tools/mod.rs", "Dialog", "tools::Dialog"),
    ];
    let mut wanted = BTreeSet::new();
    for (file, name, shown) in enums {
        let found = variants(file, name);
        assert!(!found.is_empty(), "{shown}");
        wanted.extend(found.into_iter().map(|v| format!("{shown}::{v}")));
    }
    let rows: BTreeSet<String> = ROWS.iter().map(|r| r.0.to_string()).collect();
    assert_eq!(rows.len(), ROWS.len(), "a row is listed twice");
    let missing: Vec<&String> = wanted.difference(&rows).collect();
    assert!(
        missing.is_empty(),
        "commands without a script mapping or a reason: {missing:?}"
    );
    let stale: Vec<&String> = rows.difference(&wanted).collect();
    assert!(
        stale.is_empty(),
        "rows for commands that are gone: {stale:?}"
    );

    let known = functions();
    let named = ROWS
        .iter()
        .filter_map(|r| match r.1 {
            Api(f) => Some(f),
            _ => None,
        })
        .chain(FEATURES.iter().map(|f| f.1));
    for list in named {
        assert!(!list.is_empty());
        for f in list {
            assert!(
                known.contains(*f),
                "the coverage table names {f}, which does not exist"
            );
        }
    }
}

#[test]
fn coverage_of_every_operation() {
    use super::ops::{geometry_template, mesh_template, GEOMETRY_OPS, MESH_OPS};
    let settings = crate::settings::Settings::default();
    let docs = sf_script::documented();
    for (file, table, object) in [
        ("meshing/ops.rs", &MESH_OPS[..], "mesh"),
        ("geometry/mod.rs", &GEOMETRY_OPS[..], "geometry"),
    ] {
        for v in variants(file, "Op") {
            let (function, _) = table
                .iter()
                .find(|t| t.1 == v)
                .unwrap_or_else(|| panic!("{object} operation {v} has no script function"));
            let template = match object {
                "mesh" => mesh_template(&settings.meshing, function),
                _ => geometry_template(&settings, function),
            }
            .unwrap_or_else(|| panic!("{object}.{function} has no starting values"));
            // The starting values build the operation, and the reference names each key.
            let built = match object {
                "mesh" => super::ops::mesh(&settings.meshing, function, None).map(|_| ()),
                _ => super::ops::geometry(&settings, function, None).map(|_| ()),
            };
            assert_eq!(built, Ok(()), "{object}.{function}");
            let abouts: String = docs
                .iter()
                .filter(|d| d.object == object && d.name() == *function)
                .map(|d| d.about)
                .collect();
            assert!(!abouts.is_empty(), "{object}.{function} is not registered");
            for key in template.as_object().into_iter().flat_map(|o| o.keys()) {
                let element_extras = ["orient", "dofs", "mass", "stiffness", "spring_dof"];
                let sweep = ["tolerance", "keep", "same_output_cs", "max_new", "rules"];
                assert!(
                    abouts.contains(key.as_str())
                        || element_extras.contains(&key.as_str())
                        || (*function == "merge" && sweep.contains(&key.as_str())),
                    "{object}.{function}: the reference does not name the key '{key}'"
                );
            }
        }
    }
}

fn table() -> String {
    let mut out = String::from("| Command | In a script |\n|---|---|\n");
    for (command, is) in ROWS {
        let _ = match is {
            Api(f) => writeln!(out, "| `{command}` | {} |", quoted(f)),
            Each => writeln!(out, "| `{command}` | see its actions below |"),
            Excluded(why) => writeln!(out, "| `{command}` | excluded: {why} |"),
        };
    }
    out.push_str("\n| Feature of a pane or editor | In a script |\n|---|---|\n");
    for (feature, f) in FEATURES {
        let _ = writeln!(out, "| {feature} | {} |", quoted(f));
    }
    out
}

fn quoted(f: &[&str]) -> String {
    f.iter()
        .map(|x| format!("`{x}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn coverage_table_in_the_documentation() {
    const BEGIN: &str = "<!-- coverage:begin -->\n";
    const END: &str = "<!-- coverage:end -->";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/SCRIPTING.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{e}"))
        .replace("\r\n", "\n");
    let (head, rest) = text.split_once(BEGIN).expect("the coverage markers");
    let (kept, tail) = rest.split_once(END).expect("the coverage markers");
    let now = table();
    if std::env::var_os("SF_SCRIPT_BLESS").is_some() {
        std::fs::write(&path, format!("{head}{BEGIN}{now}{END}{tail}"))
            .unwrap_or_else(|e| panic!("{e}"));
    } else {
        assert!(
            kept == now,
            "the coverage table of docs/SCRIPTING.md is out of date: run `cargo test -p femos coverage` with SF_SCRIPT_BLESS=1"
        );
    }
}
