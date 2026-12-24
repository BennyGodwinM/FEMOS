//! The host a script sees inside the application. The script works on its own
//! copy of the document, on its own thread; the window's document changes only
//! when the run succeeds.

use crate::checks::{self, Progress};
use crate::document::{self, Document};
use crate::entity::{self, EntityRef, Kind};
use serde_json::{json, Value};
use sf_model::{Model, Results};
use sf_script::{Host, Level};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

pub type Reply = (Box<Document>, Result<Value, String>);

/// What the script thread tells the application.
pub enum Message {
    Line(Level, String),
    /// A function the application has to carry out, with the script's document.
    App {
        doc: Box<Document>,
        name: String,
        args: Vec<Value>,
    },
    Done {
        doc: Box<Document>,
        replaced: bool,
        result: Result<Value, sf_script::ScriptError>,
    },
}

/// What the script thread needs from the settings.
#[derive(Clone)]
pub struct Options {
    pub backups: u32,
    pub export: crate::interop::ExportSettings,
    pub quadratic_shells: bool,
    pub output_lines: usize,
}

pub struct AppHost {
    pub doc: Box<Document>,
    pub replaced: bool,
    options: Options,
    send: mpsc::Sender<Message>,
    replies: mpsc::Receiver<Reply>,
    stop: Arc<AtomicBool>,
    lines: usize,
}

impl AppHost {
    pub fn new(
        doc: Box<Document>,
        options: Options,
        send: mpsc::Sender<Message>,
        replies: mpsc::Receiver<Reply>,
        stop: Arc<AtomicBool>,
    ) -> AppHost {
        AppHost {
            doc,
            replaced: false,
            options,
            send,
            replies,
            stop,
            lines: 0,
        }
    }

    /// Lends the document to the application and waits for it back.
    fn ask(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        let doc = std::mem::take(&mut self.doc);
        let message = Message::App {
            doc,
            name: name.into(),
            args: args.to_vec(),
        };
        if self.send.send(message).is_err() {
            return Err("the application is no longer listening".into());
        }
        loop {
            match self.replies.recv_timeout(Duration::from_millis(50)) {
                Ok((doc, answer)) => {
                    self.doc = doc;
                    if answer.is_ok() && name == "prefs.set" {
                        self.refresh_options(args);
                    }
                    return answer;
                }
                Err(mpsc::RecvTimeoutError::Timeout) if !self.stop.load(Ordering::Relaxed) => {}
                Err(_) => return Err("stopped".into()),
            }
        }
    }

    /// The settings this thread works from follow a script that changes them,
    /// so that a deck written afterwards is written the new way.
    fn refresh_options(&mut self, args: &[Value]) {
        let key = args.first().and_then(Value::as_str).unwrap_or_default();
        let get = |host: &mut Self, key: &str| host.ask("prefs.get", &[json!(key)]).ok();
        if key == "export" || key.starts_with("export.") {
            let value = get(self, "export");
            if let Some(export) = value.and_then(|v| serde_json::from_value(v).ok()) {
                self.options.export = export;
            }
        } else if key == "analysis.quadratic_shells" {
            if let Some(on) = get(self, key).and_then(|v| v.as_bool()) {
                self.options.quadratic_shells = on;
            }
        }
    }

    fn entity(&self, args: &[Value]) -> Result<EntityRef, String> {
        let kind = args.first().and_then(Value::as_str).unwrap_or_default();
        let id = args
            .get(1)
            .and_then(Value::as_u64)
            .and_then(|i| u32::try_from(i).ok())
            .ok_or("an id is needed")?;
        let kind = Kind::from_key(kind).ok_or_else(|| {
            format!(
                "there is no kind '{kind}'; kinds are {}",
                Kind::ALL.map(Kind::key).join(", ")
            )
        })?;
        let r = EntityRef::new(kind, id);
        if entity::exists(&self.doc, r) {
            Ok(r)
        } else {
            Err(format!("{} does not exist", r.name()))
        }
    }

    fn run_checks(&mut self) -> Value {
        let progress = Progress::default();
        let defs = self.doc.checks.clone();
        let mut out = Vec::new();
        for def in defs {
            match checks::run(&def, &self.doc.model, &self.doc.results, &progress) {
                Ok(result) => {
                    let critical = result.critical();
                    out.push(json!({
                        "id": def.id,
                        "name": def.name,
                        "margin": critical.map(|c| c.eval.margin),
                        "entity": critical.map(|c| c.id),
                        "error": null,
                    }));
                    checks::apply(&mut self.doc.results, &result);
                    self.doc.results_changed();
                }
                Err(e) => out.push(json!({"id": def.id, "name": def.name, "margin": null, "entity": null, "error": e})),
            }
        }
        Value::Array(out)
    }
}

impl Host for AppHost {
    fn model(&self) -> &Model {
        &self.doc.model
    }
    fn model_mut(&mut self) -> &mut Model {
        &mut self.doc.model
    }
    fn results(&self) -> &Results {
        &self.doc.results
    }
    fn results_mut(&mut self) -> &mut Results {
        &mut self.doc.results
    }

    fn message(&mut self, level: Level, text: &str) {
        self.lines += 1;
        let most = self.options.output_lines;
        if self.lines <= most {
            let _ = self.send.send(Message::Line(level, text.to_string()));
        } else if self.lines == most + 1 {
            let note = format!("Only the first {most} lines of output are kept (Script settings).");
            let _ = self.send.send(Message::Line(Level::Warning, note));
        }
    }

    fn write_file(&mut self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        crate::safeio::write_atomic(path, bytes)
    }

    fn save_model(&mut self, path: &Path) -> Result<(), String> {
        document::write_document(
            &self.doc.model,
            &self.doc.results,
            &self.doc.checks,
            path,
            self.options.backups,
        )
    }

    fn load_model(&mut self, path: &Path) -> Result<(), String> {
        let model = document::read_model(path)?;
        let (results, warning) = document::read_results(path);
        let (list, checks_warning) = document::read_checks(path);
        self.doc.model = model;
        self.doc.results = results;
        self.replaced();
        self.doc.checks = list;
        for w in [warning, checks_warning].into_iter().flatten() {
            self.message(Level::Warning, &w);
        }
        Ok(())
    }

    fn replaced(&mut self) {
        self.replaced = true;
        self.doc.checks.clear();
        self.doc.selection.clear();
        self.doc.hidden.clear();
        self.doc.activate_defaults();
    }

    fn nastran_options(&self) -> sf_nastran::Options {
        self.options.export.nastran.options()
    }

    fn calculix_options(&self) -> sf_calculix::Options {
        self.options.export.calculix.options()
    }

    fn quadratic_shells(&self) -> Option<bool> {
        Some(self.options.quadratic_shells)
    }

    fn app(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        match name {
            "commands" => Ok(Value::Array(
                super::app_api::command_names()
                    .into_iter()
                    .map(Value::String)
                    .collect(),
            )),

            "selection" => Ok(Value::Array(
                self.doc
                    .selection
                    .items
                    .iter()
                    .map(|r| json!({"kind": r.kind.key(), "id": r.id, "sub": r.sub}))
                    .collect(),
            )),
            "select" => {
                let r = self.entity(args)?;
                self.doc.selection.set(r);
                Ok(Value::Null)
            }
            "select_add" => {
                let r = self.entity(args)?;
                self.doc.selection.items.insert(r);
                self.doc.selection.primary = Some(r);
                Ok(Value::Null)
            }
            "clear_selection" => {
                self.doc.selection.clear();
                Ok(Value::Null)
            }
            "activate" => {
                let r = self.entity(args)?;
                let a = &mut self.doc.active;
                let slot = match r.kind {
                    Kind::Material => &mut a.material,
                    Kind::Property => &mut a.property,
                    Kind::LoadSet => &mut a.load_set,
                    Kind::ConstraintSet => &mut a.constraint_set,
                    Kind::Group => &mut a.group,
                    Kind::OutputSet => &mut a.output_set,
                    _ => return Err(format!("a {} cannot be made active", r.kind.label())),
                };
                *slot = Some(r.id);
                Ok(Value::Null)
            }
            "set_visible" => {
                let r = self.entity(args)?;
                if args.get(2).and_then(Value::as_bool).unwrap_or(true) {
                    self.doc.hidden.remove(&r);
                } else {
                    self.doc.hidden.insert(r);
                }
                Ok(Value::Null)
            }
            "load_checks" => {
                let path = args.first().and_then(Value::as_str).unwrap_or_default();
                self.doc.checks = checks::store::load(Path::new(path))?;
                Ok(Value::Null)
            }
            "run_checks" => Ok(self.run_checks()),
            _ => self.ask(name, args),
        }
    }
}
