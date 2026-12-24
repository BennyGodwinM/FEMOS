//! Command recording. Model changes are recorded as what changed, whichever
//! editor, tool or command made them (undo and redo included); display and
//! file commands are recorded as the script call that does the same.

use super::object::PROTECTED_PREFERENCES;
use super::ops;
use crate::checks::CheckDef;
use crate::commands::Command;
use crate::gfx::config::ViewItem;
use crate::gfx::geometry::{DeformScale, Range};
use crate::panes::data_table::TableState;
use crate::post::anim::Mode;
use crate::post::Action as Post;
use crate::state::AppState;
use crate::tools::{ops::Form, Dialog};
use crate::viewport::Viewport;
use serde::Serialize;
use serde_json::Value;
use sf_model::Model;
use sf_script::convert::{self, quote};
use std::path::Path;

pub struct Recorder {
    pub lines: Vec<String>,
    /// The model as far as the lines go.
    baseline: Model,
    /// The strength checks as far as the lines go.
    checks: Vec<CheckDef>,
    /// A line has been written for work still running: what it changes is
    /// already covered.
    absorb: bool,
    state: (u64, u64),
    /// A command that replaces the document is under way: its line depends on
    /// what arrives.
    replacing: Option<(Command, (u64, u64), Vec<String>)>,
}

impl Recorder {
    pub fn text(&self) -> String {
        let mut out = self.lines.join("\n");
        out.push('\n');
        out
    }
}

/// Changes whenever the model may have: the document's generation and revision.
fn key(s: &AppState) -> (u64, u64) {
    (s.solve.generation, s.doc.revision())
}

pub fn start(s: &mut AppState) {
    let m = &s.doc.model;
    let from = if *m == Model::default() {
        "an empty model".to_string()
    } else {
        format!(
            "the model recorded on ({} nodes, {} elements)",
            m.nodes.len(),
            m.elements.len()
        )
    };
    let lines = vec![
        format!("// femos-api: {}", sf_script::api_version_text()),
        format!("// Recorded in FEMOS. Replays onto {from}."),
        String::new(),
    ];
    s.script.recorder = Some(Recorder {
        lines,
        baseline: m.clone(),
        checks: s.doc.checks.clone(),
        absorb: false,
        state: key(s),
        replacing: None,
    });
    s.log.info("Recording a script.");
}

/// Ends the recording and leaves the text in the editor.
pub fn stop(s: &mut AppState) {
    flush(s);
    let Some(r) = s.script.recorder.take() else {
        return;
    };
    s.script.editor = r.text();
    s.script.saved = String::new();
    s.script.file = None;
    s.log.info(format!(
        "Recording ended: {} lines are in the Script pane.",
        r.lines.len()
    ));
}

/// Whether something that will change the model is still running.
fn busy(s: &AppState) -> bool {
    s.gmsh.job.is_some()
        || s.gmsh.ask.is_some()
        || s.geometry.import.as_ref().is_some_and(|d| d.running())
}

/// Writes down what has changed in the model since the last line.
pub fn flush(s: &mut AppState) {
    if s.job.is_some() || s.script.running() || !s.script.recording() {
        return;
    }
    let now = key(s);
    let waiting = busy(s);
    let Some(r) = &mut s.script.recorder else {
        return;
    };
    if r.absorb {
        if waiting {
            return;
        }
        r.absorb = false;
        r.baseline = s.doc.model.clone();
        r.state = now;
    }
    if let Some((cmd, was, arguments)) = r.replacing.take() {
        if now != was {
            match (&s.doc.source, &s.doc.path, &cmd) {
                (_, _, Command::New) => r.lines.push("app.new_model();".into()),
                (_, _, Command::OpenExample) => r.lines.push("app.open_example();".into()),
                (Some(deck), None, _) => r
                    .lines
                    .push(format!("io.import_deck({});", path_text(deck))),
                (_, Some(file), _) => r.lines.push(format!("io.load({});", path_text(file))),
                // Neither: write the whole difference below.
                _ => {
                    r.state = was;
                }
            }
            r.lines.extend(arguments);
            if s.doc.source.is_some()
                || s.doc.path.is_some()
                || matches!(cmd, Command::New | Command::OpenExample)
            {
                r.baseline = s.doc.model.clone();
                r.checks = s.doc.checks.clone();
                r.state = now;
            }
        }
    }
    if now != r.state {
        r.lines
            .extend(sf_script::record::changes(&r.baseline, &s.doc.model));
        r.baseline = s.doc.model.clone();
        r.state = now;
    }
    if r.checks != s.doc.checks {
        for old in &r.checks {
            if !s.doc.checks.iter().any(|c| c.id == old.id) {
                r.lines.push(format!("checks.remove({});", old.id));
            }
        }
        for def in &s.doc.checks {
            if !r.checks.contains(def) {
                let value = ops::check_literal(def);
                r.lines
                    .push(format!("checks.put({});", convert::literal(&value)));
            }
        }
        r.checks = s.doc.checks.clone();
    }
}

fn path_text(p: &Path) -> String {
    let full = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    quote(&full.to_string_lossy().replace('\\', "/"))
}

fn replaces(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::New
            | Command::Open
            | Command::OpenPath(_)
            | Command::OpenExample
            | Command::Import
            | Command::ImportDeck(_)
            | Command::OpenRecovery(_)
    )
}

/// Called before a command runs.
pub fn before(s: &mut AppState, cmd: &Command) {
    if !s.script.recording() || s.script.running() {
        return;
    }
    flush(s);
    if replaces(cmd) {
        let was = key(s);
        if let Some(r) = &mut s.script.recorder {
            r.replacing.get_or_insert((cmd.clone(), was, Vec::new()));
        }
    }
}

/// Called after a command has run.
pub fn after(s: &mut AppState, cmd: &Command) {
    if !s.script.recording() || s.script.running() {
        return;
    }
    if let Some((lines, changes_model)) = operation(s, cmd) {
        performed(s, lines, changes_model);
        return;
    }
    let lines = lines_for(s, cmd);
    if !lines.is_empty() {
        flush(s);
        if let Some(r) = &mut s.script.recorder {
            r.lines.extend(lines);
        }
    }
}

/// Lines for an operation that made its own changes: they stand for the
/// difference, which is therefore not written out. `changes_model` says that
/// the operation must have changed something to be worth a line.
fn performed(s: &mut AppState, lines: Vec<String>, changes_model: bool) {
    let now = key(s);
    let waiting = busy(s);
    let Some(r) = &mut s.script.recorder else {
        return;
    };
    // Refused: nothing happened.
    if changes_model && !waiting && now == r.state {
        return;
    }
    r.lines.extend(lines);
    r.absorb = waiting;
    r.baseline = s.doc.model.clone();
    r.state = now;
}

fn call(function: &str, value: &serde_json::Value) -> String {
    if value.is_null() {
        format!("{function}();")
    } else {
        format!("{function}({});", convert::literal(value))
    }
}

/// A modelling operation as the script call that does the same.
fn operation(s: &AppState, cmd: &Command) -> Option<(Vec<String>, bool)> {
    use crate::{geometry, gmsh, meshing};
    match cmd {
        Command::Mesh(meshing::Action::Run(op)) => {
            let (function, mut value) = ops::call_of(&ops::MESH_OPS, op.as_ref())?;
            // Unit operations and "all elements" read better without a map.
            if value
                .as_object()
                .is_some_and(|o| o.values().all(|v| v.is_null()))
            {
                value = serde_json::Value::Null;
            }
            Some((vec![call(&format!("mesh.{function}"), &value)], true))
        }
        Command::Mesh(meshing::Action::Check(kind)) => Some((
            vec![format!(
                "mesh.check(#{{kind: {}}});",
                quote(ops::check_kind_key(*kind))
            )],
            false,
        )),
        Command::Mesh(meshing::Action::Quality { elements, metric }) => {
            let value = serde_json::json!({"elements": elements, "metric": metric});
            Some((vec![call("mesh.quality", &value)], false))
        }
        Command::Geometry(geometry::Action::Run(op)) => {
            let (function, value) = ops::call_of(&ops::GEOMETRY_OPS, op.as_ref())?;
            let mut lines = Vec::new();
            if matches!(function, "mesh_surface" | "mesh_solid") {
                let mesher = if gmsh::in_use(s) { "gmsh" } else { "built-in" };
                lines.push(format!("geometry.mesher({});", quote(mesher)));
            }
            lines.push(call(&format!("geometry.{function}"), &value));
            Some((lines, true))
        }
        Command::Geometry(geometry::Action::ImportRun) => {
            let path = s.geometry.import.as_ref().map(|d| d.path.clone())?;
            Some((
                vec![format!("geometry.import_file({});", path_text(&path))],
                false,
            ))
        }
        Command::Gmsh(gmsh::Action::ImportFile(path)) => Some((
            vec![format!("cad.import_file({});", path_text(path))],
            false,
        )),
        Command::Gmsh(gmsh::Action::MeshCad) => Some((cad_mesh_lines(s), true)),
        Command::Gmsh(gmsh::Action::DeleteCadMesh) => {
            Some((vec!["cad.delete_mesh();".into()], true))
        }
        Command::Gmsh(gmsh::Action::CloseCad) => Some((vec!["cad.close();".into()], false)),
        _ => None,
    }
}

/// The sizes, loads and settings of the open CAD shape, then the meshing.
fn cad_mesh_lines(s: &AppState) -> Vec<String> {
    use crate::gmsh::cad::What;
    let mut out = Vec::new();
    if let Some(c) = &s.gmsh.cad {
        for ((dim, tag), size) in &c.sizes {
            out.push(format!(
                "cad.size({dim}, {tag}, {});",
                convert::float(*size)
            ));
        }
        for a in &c.attached {
            let (dim, tag) = a.on;
            out.push(match a.what {
                What::Fixed(dofs) => {
                    let digits: String = (0..6)
                        .filter(|i| dofs & (1 << i) != 0)
                        .map(|i| char::from(b'1' + i))
                        .collect();
                    format!("cad.fix({dim}, [{tag}], {});", quote(&digits))
                }
                What::Force(f) => format!(
                    "cad.force({dim}, [{tag}], [{}, {}, {}]);",
                    convert::float(f[0]),
                    convert::float(f[1]),
                    convert::float(f[2])
                ),
                What::Pressure(p) => {
                    format!("cad.pressure({dim}, [{tag}], {});", convert::float(p))
                }
            });
        }
    }
    let g = &s.settings.gmsh;
    let value = serde_json::json!({
        "solid": g.cad_solid, "quads": g.cad_quads, "parabolic": g.cad_parabolic,
        "size": g.cad_size, "property": g.cad_property,
    });
    out.push(call("cad.mesh", &value));
    out
}

/// The `object.function` a tool dialog's Apply is.
pub fn dialog_function(dialog: Dialog) -> &'static str {
    match dialog {
        Dialog::AutoConnect => "connect.auto",
        Dialog::Connector => "connect.connector",
        Dialog::Fastener => "connect.fastener",
        Dialog::ConnectionProperty => "connect.property",
        Dialog::ConnectionRegion => "connect.region",
        Dialog::Measure => "measure.distance",
        Dialog::MassProperties => "measure.mass",
        Dialog::MoveTo => "mesh.move_to",
        Dialog::RotateTo => "mesh.rotate_to",
        Dialog::Project => "mesh.project",
        Dialog::Color => "groups.color",
        Dialog::OutputVector => "post.output_vector",
        Dialog::OutputSet => "post.output_set",
        Dialog::Calculate => "post.calculate",
        Dialog::GroupOperations => "groups.operation",
        Dialog::AutoGroup => "groups.auto",
        Dialog::HexMesh => "mesh.hex",
        Dialog::MidSurface => "mesh.mid_surface",
    }
}

/// A tool dialog was applied: the selection it may have read, then the call.
pub fn tool(s: &mut AppState, dialog: Dialog, form: &Form, selected: &[crate::entity::EntityRef]) {
    if !s.script.recording() || s.script.running() {
        return;
    }
    let mut lines = Vec::new();
    let picked: Vec<String> = selected
        .iter()
        .filter(|r| r.sub == 0)
        .map(|r| format!("app.select_add({}, {});", quote(r.kind.key()), r.id))
        .collect();
    if !picked.is_empty() {
        lines.push("app.clear_selection();".into());
        lines.extend(picked);
    }
    lines.push(format!(
        "{}({});",
        dialog_function(dialog),
        convert::literal(&ops::form_changes(form))
    ));
    performed(s, lines, false);
}

/// An analysis was started from the window.
pub fn analyzed(s: &mut AppState, id: sf_model::Id) {
    push(s, format!("solve.run({id});"));
}

/// Strength checks were run from the window.
pub fn checked(s: &mut AppState, ids: &[u32]) {
    for id in ids {
        push(s, format!("checks.run({id});"));
    }
}

/// Adds a line for something the window did, after what has changed so far.
fn push(s: &mut AppState, line: String) {
    if !s.script.recording() || s.script.running() {
        return;
    }
    flush(s);
    if let Some(r) = &mut s.script.recorder {
        r.lines.push(line);
    }
}

/// What `post.display` sets, in the order it is applied.
pub const DISPLAY_KEYS: [&str; 11] = [
    "output_set",
    "vector",
    "contour",
    "deform",
    "deform_vector",
    "deform_scale",
    "range",
    "criteria",
    "vectors",
    "animation",
    "playing",
];

/// What `app.data_table` sets, in the order it is applied.
pub const TABLE_KEYS: [&str; 7] = [
    "results",
    "kind",
    "sort",
    "elements",
    "all",
    "vectors",
    "results_sort",
];

/// Writes a line that sets something. The line before it is replaced when it
/// set the same thing, so that a drag or typing leaves one line.
fn set_line(s: &mut AppState, start: &str, line: String) {
    if !s.script.recording() || s.script.running() {
        return;
    }
    flush(s);
    if let Some(r) = &mut s.script.recorder {
        match r.lines.last_mut() {
            Some(last) if last.starts_with(start) => *last = line,
            _ => r.lines.push(line),
        }
    }
}

/// A number held in single precision reads back with float noise once widened:
/// write the shortest text of the single instead.
fn tidy(v: &Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let wide = n.as_f64().unwrap_or_default();
            let narrow = wide as f32;
            let short = (f64::from(narrow) == wide)
                .then(|| narrow.to_string().parse::<f64>().ok())
                .flatten();
            serde_json::json!(short.unwrap_or(wide))
        }
        Value::Array(a) => Value::Array(a.iter().map(tidy).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), tidy(v))).collect()),
        other => other.clone(),
    }
}

/// The preferences that differ below `key`, as `(dotted name, new value)`.
/// Maps and structures are taken apart only while they keep the same names.
fn differences(key: &str, old: &Value, new: &Value, out: &mut Vec<(String, Value)>) {
    if old == new {
        return;
    }
    let under = |a: &str, b: &str| b.is_empty() || a == b || a.starts_with(&format!("{b}."));
    let holds_protected = PROTECTED_PREFERENCES.iter().any(|p| under(p, key));
    if let (Value::Object(a), Value::Object(b)) = (old, new) {
        let same_names = a.len() == b.len()
            && b.keys()
                .all(|k| a.contains_key(k) && !k.contains(['.', '/']));
        if same_names || holds_protected {
            for (name, value) in b {
                let inner = if key.is_empty() {
                    name.clone()
                } else {
                    format!("{key}.{name}")
                };
                differences(&inner, a.get(name).unwrap_or(&Value::Null), value, out);
            }
            return;
        }
    }
    out.push((key.to_string(), new.clone()));
}

/// Settings the window changed, below the dotted name `key` (empty for all of
/// them), as `prefs.set` calls.
pub fn preferences<T: Serialize>(s: &mut AppState, key: &str, old: &T, new: &T) {
    if !s.script.recording() || s.script.running() {
        return;
    }
    let (Ok(old), Ok(new)) = (serde_json::to_value(old), serde_json::to_value(new)) else {
        s.log
            .warn("Recording: a preference could not be written down.");
        return;
    };
    let mut changed = Vec::new();
    differences(key, &old, &new, &mut changed);
    for (name, value) in changed {
        let under = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}."));
        let protected = PROTECTED_PREFERENCES
            .iter()
            .any(|p| under(&name, p) || under(p, &name));
        if protected {
            let note = format!("// Not recorded: {name} is a preference scripts may not change.");
            set_line(s, &note, note.clone());
        } else {
            let start = format!("prefs.set({}, ", quote(&name));
            let line = format!("{start}{});", convert::literal(&tidy(&value)));
            set_line(s, &start, line);
        }
    }
}

/// What a view shows of the results, as `post.display` names it.
pub fn display_of(v: &Viewport) -> Value {
    let d = &v.display;
    let scale = match d.deform_scale {
        DeformScale::Auto => Value::Null,
        DeformScale::Factor(f) => tidy(&serde_json::json!(f64::from(f))),
    };
    let range = match d.range {
        Range::Auto => Value::Null,
        Range::Manual(low, high) => serde_json::json!([low, high]),
    };
    let animation = match v.player.mode {
        Mode::Off => "off",
        Mode::Single => "single",
        Mode::Sets => "sets",
    };
    serde_json::json!({
        "output_set": d.output_set, "vector": d.vector, "contour": d.contour,
        "deform": d.deform, "deform_vector": d.deform_vector, "deform_scale": scale,
        "range": range, "criteria": d.criteria, "vectors": d.vectors,
        "animation": animation, "playing": v.player.active() && v.player.playing,
    })
}

/// What the Data Table lists, as `app.data_table` names it.
pub fn table_of(t: &TableState) -> Value {
    let r = &t.results;
    serde_json::json!({
        "results": r.on, "kind": t.kind.map(|k| k.key()), "sort": t.sort,
        "elements": r.elements, "all": r.all, "vectors": r.chosen, "results_sort": r.sort,
    })
}

/// One `function(#{name: value});` line for every name that changed.
pub fn options(s: &mut AppState, function: &str, keys: &[&str], old: &Value, new: &Value) {
    for &key in keys {
        if old[key] != new[key] {
            let start = format!("{function}(#{{{key}: ");
            let line = format!("{start}{}}});", convert::literal(&new[key]));
            set_line(s, &start, line);
        }
    }
}

/// An entity picked in the Data Table.
pub fn picked(s: &mut AppState, r: crate::entity::EntityRef) {
    let start = format!("app.select({}, ", quote(r.kind.key()));
    let line = format!("{start}{});", r.id);
    set_line(s, &start, line);
}

/// The deck was written from the export dialog.
pub fn exported(s: &mut AppState, file: &Path, analysis: Option<sf_model::Id>) {
    let line = match analysis {
        Some(id) => format!("io.export_deck({}, {id});", path_text(file)),
        None => format!("io.export_deck({});", path_text(file)),
    };
    push(s, line);
}

/// The Data Table's listing was saved.
pub fn table_saved(s: &mut AppState, file: &Path) {
    push(s, format!("app.save_data_table({});", path_text(file)));
}

/// The script for a command that does not edit the model.
fn lines_for(s: &mut AppState, cmd: &Command) -> Vec<String> {
    use crate::dock::Action as W;
    use Command as C;
    // The freebody is of the elements selected: select them again first.
    if *cmd == C::Post(Post::ToggleFreebody) {
        let on = s
            .viewport_mut()
            .is_some_and(|v| v.display.freebody.is_some());
        let mut lines = Vec::new();
        if on {
            lines.push("app.clear_selection();".to_string());
            lines.extend(
                s.doc
                    .selection
                    .items
                    .iter()
                    .filter(|r| r.sub == 0)
                    .map(|r| format!("app.select_add({}, {});", quote(r.kind.key()), r.id)),
            );
        }
        lines.push("post.toggle_freebody();".to_string());
        return lines;
    }
    let view = &s.settings.graphics.view;
    let visible = |items: &mut dyn Iterator<Item = crate::entity::EntityRef>| {
        items
            .filter(|r| r.sub == 0)
            .map(|r| {
                format!(
                    "app.set_visible({}, {}, {});",
                    quote(r.kind.key()),
                    r.id,
                    !s.doc.hidden.contains(&r)
                )
            })
            .collect::<Vec<_>>()
    };
    let shown = |i: ViewItem| vec![format!("app.show({}, {});", quote(i.key()), i.is_on(view))];
    let one = |line: &str| vec![line.to_string()];
    match cmd {
        C::Save | C::SaveAsPath(_) => s
            .doc
            .path
            .as_ref()
            .filter(|_| !s.doc.dirty())
            .map(|p| vec![format!("io.save({});", path_text(p))])
            .unwrap_or_default(),
        C::LoadResults(p) => vec![format!("results.load({});", path_text(p))],
        C::Orient(v) => vec![format!("app.view({});", quote(v.key()))],
        C::RenderStyle(m) => vec![format!("app.style({});", quote(m.key()))],
        C::ToggleView(i) => shown(*i),
        C::Autoscale => one("app.fit();"),
        C::SetVisible(items, _) => visible(&mut items.iter().copied()),
        C::ToggleVisibility => visible(&mut s.doc.selection.items.iter().copied()),
        C::Activate(r) => vec![format!("app.activate({}, {});", quote(r.kind.key()), r.id)],
        C::ActivateSelected => s
            .doc
            .selection
            .primary
            .map(|r| vec![format!("app.activate({}, {});", quote(r.kind.key()), r.id)])
            .unwrap_or_default(),
        C::Post(Post::ShowSet(n)) => vec![format!("app.output_set({n});")],
        C::Post(Post::ShowVector(name)) => {
            let set = crate::panes::postprocessing::current_set(s).map(|x| x.0);
            set.map(|n| vec![format!("app.contour({n}, {});", quote(name))])
                .unwrap_or_default()
        }
        C::Post(Post::ToggleDeform) => one("post.toggle_deform();"),
        C::Post(Post::ToggleContour) => one("post.toggle_contour();"),
        C::Post(Post::ToggleMarkers) => one("post.toggle_markers();"),
        C::Post(Post::ToggleAnimate) => one("post.toggle_animate();"),
        C::Post(Post::ToggleCriteria) => one("post.toggle_criteria();"),
        C::Post(Post::ToggleVectors) => one("post.toggle_vectors();"),
        C::Post(Post::StepFrame(n)) => vec![format!("post.step_frame({n});")],
        C::Post(Post::NextSet) => one("post.next_set();"),
        C::Post(Post::PreviousSet) => one("post.previous_set();"),
        C::Post(Post::Summary) => one("post.summary();"),
        C::SelectKind(k) => vec![format!("app.select_all({});", quote(k.key()))],
        C::ClearSelection => one("app.clear_selection();"),
        C::ShowAll => one("app.show_all();"),
        C::NewView => one("layout.new_view();"),
        C::CloseView => one("layout.close_view();"),
        C::ResetLayout => one("layout.reset();"),
        C::SwitchTheme => {
            let theme = match s.theme() {
                crate::theme::ThemeChoice::Dark => "dark",
                crate::theme::ThemeChoice::Light => "light",
            };
            vec![format!("app.theme({});", quote(theme))]
        }
        C::TogglePane(p) => vec![format!(
            "layout.pane({}, {});",
            quote(p.key()),
            s.settings.layout.shows(*p)
        )],
        C::Window(action) => match action {
            W::TileHorizontal => one("layout.tile_horizontal();"),
            W::TileVertical => one("layout.tile_vertical();"),
            W::Cascade => one("layout.cascade();"),
            W::TabViews => one("layout.tab_views();"),
            W::ActivateView(n) => vec![format!("layout.activate_view({n});")],
            W::SaveLayout(n) => vec![format!("layout.save({});", quote(n))],
            W::LoadLayout(n) => vec![format!("layout.load({});", quote(n))],
            W::DeleteLayout(n) => vec![format!("layout.delete({});", quote(n))],
            W::ExportLayoutTo(_) => Vec::new(),
            W::ImportLayoutFrom(p) => vec![format!("layout.import_file({});", path_text(p))],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}
