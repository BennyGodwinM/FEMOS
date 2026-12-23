//! Command recording. Model changes are recorded as what changed, whichever
//! editor, tool or command made them (undo and redo included); display and
//! file commands are recorded as the script call that does the same.

use super::app_api;
use crate::commands::Command;
use crate::gfx::config::ViewItem;
use crate::post::Action as Post;
use crate::state::AppState;
use sf_model::Model;
use sf_script::convert::quote;
use std::path::PathBuf;

pub struct Recorder {
    pub lines: Vec<String>,
    /// The model as far as the lines go.
    baseline: Model,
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
        format!("// stressfield-api: {}", sf_script::api_version_text()),
        format!("// Recorded in Stressfield. Replays onto {from}."),
        String::new(),
    ];
    s.script.recorder = Some(Recorder {
        lines,
        baseline: m.clone(),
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

/// Writes down what has changed in the model since the last line.
pub fn flush(s: &mut AppState) {
    if s.job.is_some() || s.script.running() {
        return;
    }
    let now = key(s);
    let Some(r) = &mut s.script.recorder else {
        return;
    };
    if let Some((cmd, was, arguments)) = r.replacing.take() {
        if now != was {
            match (&s.doc.source, &s.doc.path, &cmd) {
                (_, _, Command::New) => r.lines.push("app.command(\"new\");".into()),
                (_, _, Command::OpenExample) => {
                    r.lines.push("app.command(\"open_example\");".into())
                }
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
}

fn path_text(p: &PathBuf) -> String {
    let full = std::path::absolute(p).unwrap_or_else(|_| p.clone());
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
    let lines = lines_for(s, cmd);
    if !lines.is_empty() {
        flush(s);
        if let Some(r) = &mut s.script.recorder {
            r.lines.extend(lines);
        }
    }
}

/// The script for a command that does not edit the model.
fn lines_for(s: &mut AppState, cmd: &Command) -> Vec<String> {
    use Command as C;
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
    let one = |line: String| vec![line];
    match cmd {
        C::Save => s
            .doc
            .path
            .as_ref()
            .filter(|_| !s.doc.dirty())
            .map(|p| one(format!("io.save({});", path_text(p))))
            .unwrap_or_default(),
        C::SaveAsPath(_) => s
            .doc
            .path
            .as_ref()
            .filter(|_| !s.doc.dirty())
            .map(|p| one(format!("io.save({});", path_text(p))))
            .unwrap_or_default(),
        C::LoadResults(p) => one(format!("results.load({});", path_text(p))),
        C::Orient(v) => one(format!("app.view({});", quote(v.key()))),
        C::RenderStyle(m) => one(format!("app.style({});", quote(m.key()))),
        C::ToggleView(i) => shown(*i),
        C::Autoscale => one("app.fit();".into()),
        C::SetVisible(items, _) => visible(&mut items.iter().copied()),
        C::ToggleVisibility => visible(&mut s.doc.selection.items.iter().copied()),
        C::Activate(r) => one(format!("app.activate({}, {});", quote(r.kind.key()), r.id)),
        C::ActivateSelected => s
            .doc
            .selection
            .primary
            .map(|r| one(format!("app.activate({}, {});", quote(r.kind.key()), r.id)))
            .unwrap_or_default(),
        C::Post(Post::ShowSet(n)) => one(format!("app.output_set({n});")),
        C::Post(Post::ShowVector(name)) => {
            let set = crate::panes::postprocessing::current_set(s).map(|x| x.0);
            set.map(|n| one(format!("app.contour({n}, {});", quote(name))))
                .unwrap_or_default()
        }
        C::SelectKind(_)
        | C::ClearSelection
        | C::ShowAll
        | C::NewView
        | C::CloseView
        | C::Post(_) => app_api::name_of(cmd)
            .map(|n| one(format!("app.command({});", quote(&n))))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}
