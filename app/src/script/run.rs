//! Running a script on its own thread and applying what it did as one undo step.

use super::app_api;
use super::host::{AppHost, Message, Options, Reply};
use crate::document::Document;
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;
use serde_json::Value;
use sf_script::{ErrorKind, Level, ScriptError};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How a run ended.
pub type Outcome = Result<(), ScriptError>;

/// A picture that has been asked of the window and not yet delivered.
struct Capture {
    path: PathBuf,
    whole: bool,
    /// The window's own document, put aside while the script's is drawn.
    own: Document,
    frames: u32,
    requested: bool,
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

pub struct Running {
    pub name: String,
    receive: mpsc::Receiver<Message>,
    reply: mpsc::Sender<Reply>,
    pub stop: Arc<AtomicBool>,
    /// The document's generation and revision when the script's copy was taken.
    state: (u64, u64),
    replaced: bool,
    capture: Option<Capture>,
}

/// A copy of everything a script can see or change.
fn shadow(doc: &Document) -> Box<Document> {
    let mut d = Document::new(doc.model.clone(), doc.undo_levels);
    d.results = doc.results.clone();
    d.checks = doc.checks.clone();
    d.path = doc.path.clone();
    d.source = doc.source.clone();
    d.selection.items = doc.selection.items.clone();
    d.selection.primary = doc.selection.primary;
    d.hidden = doc.hidden.clone();
    d.active = doc.active;
    Box::new(d)
}

fn say(s: &mut AppState, level: Level, text: String) {
    let most = s.settings.script.output_lines;
    s.script.console.push((level, text));
    if s.script.console.len() > most {
        let extra = s.script.console.len() - most;
        s.script.console.drain(..extra);
    }
}

fn begin(s: &mut AppState, source: String, file: Option<PathBuf>, args: BTreeMap<String, String>) {
    if s.script.running() || s.job.is_some() {
        s.log.warn("A script or a file read is already running.");
        return;
    }
    // A script can change a lot at once.
    s.checkpoint();
    let name = file.as_ref().and_then(|p| p.file_name()).map_or_else(
        || "editor".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    s.script.console.clear();
    s.script.error_line = None;
    let stop = Arc::new(AtomicBool::new(false));
    let options = sf_script::Options {
        name: name.clone(),
        args,
        limits: s.settings.script.limits.clone(),
        grants: super::grants(s, file.as_deref()),
        stop: stop.clone(),
    };
    let host_options = Options {
        backups: s.settings.safety.backups,
        export: s.settings.export.clone(),
        quadratic_shells: s.settings.analysis.quadratic_shells,
        output_lines: s.settings.script.output_lines,
    };
    let (send, receive) = mpsc::channel();
    let (reply, replies) = mpsc::channel();
    let doc = shadow(&s.doc);
    let (thread_send, thread_stop) = (send.clone(), stop.clone());
    let spawned = std::thread::Builder::new()
        .name("script".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let host = Rc::new(RefCell::new(AppHost::new(
                doc,
                host_options,
                thread_send,
                replies,
                thread_stop,
            )));
            let result = sf_script::run_value(&host, &source, &options);
            let (doc, replaced) = match host.try_borrow_mut() {
                Ok(mut h) => (std::mem::take(&mut h.doc), h.replaced),
                Err(_) => (Box::default(), false),
            };
            // The receiver is gone only if the window closed meanwhile.
            let _ = send.send(Message::Done {
                doc,
                replaced,
                result,
            });
        });
    match spawned {
        Ok(_) => {
            s.log.info(format!("Running script {name}."));
            s.script.running = Some(Running {
                name,
                receive,
                reply,
                stop,
                state: (s.solve.generation, s.doc.revision()),
                replaced: false,
                capture: None,
            });
        }
        Err(e) => s.log.error(format!("Cannot start the script: {e}")),
    }
}

/// Starts a script. In a window it runs on while frames are drawn; otherwise
/// (tests, picture runs) it has finished on return.
pub fn start(s: &mut AppState, source: String, file: Option<PathBuf>) {
    if s.background {
        begin(s, source, file, BTreeMap::new());
    } else {
        let _ = run_blocking(s, source, file, BTreeMap::new(), &mut |_, _| {});
    }
}

/// Runs a script to its end without a window.
pub fn run_blocking(
    s: &mut AppState,
    source: String,
    file: Option<PathBuf>,
    args: BTreeMap<String, String>,
    output: &mut dyn FnMut(Level, &str),
) -> Outcome {
    begin(s, source, file, args);
    loop {
        let Some(running) = &s.script.running else {
            return Err(ScriptError::new(
                ErrorKind::Internal,
                "the script could not be started",
            ));
        };
        let message = running.receive.recv_timeout(Duration::from_millis(100));
        match message {
            Ok(Message::Line(level, text)) => {
                output(level, &text);
                say(s, level, text);
            }
            Ok(Message::App { doc, name, args }) => {
                if name.starts_with("capture") {
                    refuse(
                        s,
                        doc,
                        "pictures need the window: run with --shot, or from the Script pane".into(),
                    );
                } else {
                    app_call(s, doc, &name, &args);
                }
            }
            Ok(Message::Done {
                doc,
                replaced,
                result,
            }) => return finish(s, *doc, replaced, result),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                crate::solve::scripted::end(s);
                s.script.running = None;
                return Err(ScriptError::new(
                    ErrorKind::Internal,
                    "the script thread ended unexpectedly",
                ));
            }
        }
    }
}

fn refuse(s: &mut AppState, doc: Box<Document>, why: String) {
    if let Some(r) = &s.script.running {
        let _ = r.reply.send((doc, Err(why)));
    }
}

/// Carries out an application function with the script's document in place.
fn app_call(s: &mut AppState, mut doc: Box<Document>, name: &str, args: &[Value]) {
    doc.prune_selection();
    doc.touch();
    std::mem::swap(&mut s.doc, &mut *doc);
    let mut replaced = false;
    let answer = app_api::call(s, name, args, &mut replaced);
    std::mem::swap(&mut s.doc, &mut *doc);
    if let Some(r) = &mut s.script.running {
        r.replaced |= replaced;
        // A command may have replaced the script's own document.
        r.state.0 = s.solve.generation;
        let _ = r.reply.send((doc, answer));
    }
}

/// Applies a successful run as one undo step; a failed one changes nothing.
fn finish(
    s: &mut AppState,
    doc: Document,
    replaced: bool,
    result: Result<Value, ScriptError>,
) -> Outcome {
    let Some(mut running) = s.script.running.take() else {
        return result.map(drop);
    };
    if let Some(c) = running.capture.take() {
        s.doc = c.own;
    }
    let name = running.name;
    // No solver outlives the run that started it.
    let cut = crate::solve::scripted::end(s);
    if cut > 0 {
        s.log.warn(format!(
            "{cut} solver job(s) the script did not wait for were cancelled."
        ));
    }
    s.script.returned = Value::Null;
    let result = result.map(|v| s.script.returned = v);
    let result = result.and_then(|()| {
        if (s.solve.generation, s.doc.revision()) == running.state {
            Ok(())
        } else {
            Err(ScriptError::new(
                ErrorKind::Internal,
                "the document changed while the script ran, so nothing was applied",
            ))
        }
    });
    match &result {
        Ok(()) => {
            commit(s, doc, replaced || running.replaced, &name);
            s.log.info(format!("Script {name} finished."));
        }
        Err(e) => {
            s.script.error_line = e.line;
            say(s, Level::Error, format!("{name}: {e}"));
            s.log
                .error(format!("Script {name} failed, the model is unchanged: {e}"));
        }
    }
    result
}

fn commit(s: &mut AppState, doc: Document, replaced: bool, name: &str) {
    let label = format!("Script {name}");
    let lost = s
        .doc
        .results
        .sets
        .iter()
        .any(|old| !doc.results.sets.contains(old));
    let results_changed = doc.results != s.doc.results;
    let Document {
        model,
        results,
        checks,
        selection,
        hidden,
        active,
        ..
    } = doc;
    if model != s.doc.model {
        // The undo step holds the model and the checks as they were.
        s.doc.edit(&label, None, |m| *m = model);
        s.doc.checks = checks;
    } else {
        s.doc.edit_checks(&label, None, |c| *c = checks);
    }
    s.doc.end_group();
    if results_changed {
        s.doc.results = results;
        s.doc.results_changed();
        if lost {
            s.log
                .warn("The script removed or replaced output sets; Undo does not bring them back.");
        }
    }
    s.doc.selection = selection;
    s.doc.hidden = hidden;
    s.doc.active = active;
    s.doc.prune_selection();
    if replaced {
        // Another model: Save must ask where, not write over the old file.
        s.doc.path = None;
        s.doc.source = None;
        s.editor = Default::default();
        s.table = Default::default();
        s.solve.generation += 1;
        s.strength.reset();
        s.tree.reset();
        s.views.iter_mut().for_each(|v| v.viewport.fit());
    }
}

pub fn stop(s: &mut AppState) {
    if let Some(r) = &s.script.running {
        r.stop.store(true, Ordering::Relaxed);
    }
}

/// Once per frame: takes the script's output and requests, and shows the box
/// that keeps the document still while it runs.
pub fn poll(s: &mut AppState, ctx: &egui::Context) {
    if !s.script.running() {
        return;
    }
    // Bounded, so that a chatty script cannot stall the window.
    for _ in 0..2000 {
        let Some(running) = &mut s.script.running else {
            break;
        };
        if running.capture.is_some() {
            step_capture(s, ctx);
            break;
        }
        match running.receive.try_recv() {
            Ok(Message::Line(level, text)) => say(s, level, text),
            Ok(Message::App { doc, name, args }) => {
                if name.starts_with("capture") {
                    let path =
                        PathBuf::from(args.first().and_then(Value::as_str).unwrap_or_default());
                    start_capture(s, doc, path, name == "capture_window");
                } else {
                    app_call(s, doc, &name, &args);
                }
            }
            Ok(Message::Done {
                doc,
                replaced,
                result,
            }) => {
                let _ = finish(s, *doc, replaced, result);
            }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                crate::solve::scripted::end(s);
                s.script.running = None;
                s.log
                    .error("The script thread ended unexpectedly; the model is unchanged.");
            }
        }
    }
    ctx.request_repaint_after(Duration::from_millis(30));
    let Some(running) = &s.script.running else {
        return;
    };
    // Not while a picture is being taken: it would be in it.
    if running.capture.is_some() {
        return;
    }
    let mut stopped = false;
    crate::theme::modal(ctx, egui::Id::unique("script-running")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.strong(format!("Running {}", running.name));
        });
        ui.add_space(space::XS);
        let from = s.script.console.len().saturating_sub(6);
        for (_, line) in s.script.console.iter().skip(from) {
            ui.add(egui::Label::new(egui::RichText::new(line).monospace()).truncate());
        }
        ui.add_space(space::S);
        stopped = ui.button("Stop").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
    });
    if stopped {
        stop(s);
    }
}

fn start_capture(s: &mut AppState, mut doc: Box<Document>, path: PathBuf, whole: bool) {
    doc.prune_selection();
    doc.touch();
    let own = std::mem::replace(&mut s.doc, *doc);
    if let Some(r) = &mut s.script.running {
        r.capture = Some(Capture {
            path,
            whole,
            own,
            frames: 0,
            requested: false,
            image: Arc::default(),
        });
    }
}

/// Lets the window draw the script's document, asks for the picture, writes it
/// and gives the document back.
fn step_capture(s: &mut AppState, ctx: &egui::Context) {
    ctx.request_repaint();
    let view_rect = s.script.view_rect;
    let Some(running) = &mut s.script.running else {
        return;
    };
    let Some(c) = &mut running.capture else {
        return;
    };
    c.frames += 1;
    if !c.requested && c.frames >= 4 {
        c.requested = true;
        let slot = c.image.clone();
        let wake = ctx.clone();
        ctx.request_screenshot(move |image| {
            if let Ok(mut x) = slot.lock() {
                *x = Some(image);
            }
            wake.request_repaint();
        });
    }
    let image = c.image.lock().ok().and_then(|mut i| i.take());
    let answer = match image {
        Some(image) => {
            let picture = match view_rect.filter(|_| !c.whole) {
                Some(rect) => Arc::new(image.region(&rect, Some(ctx.pixels_per_point()))),
                None => image,
            };
            crate::shot::write_png(&c.path, &picture).map(|()| Value::Null)
        }
        None if c.frames > 600 || running.stop.load(Ordering::Relaxed) => {
            Err("the window did not deliver a picture".into())
        }
        None => return,
    };
    if let Some(c) = running.capture.take() {
        let shown = std::mem::replace(&mut s.doc, c.own);
        let _ = running.reply.send((Box::new(shown), answer));
    }
}
