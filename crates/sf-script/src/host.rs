//! What a script acts on. The application implements [`Host`] over its open
//! document; [`MemoryHost`] serves tests and use without a window.

use serde_json::Value;
use sf_model::{Model, Results};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    /// `print`.
    Output,
    Info,
    Warning,
    Error,
}

pub trait Host: 'static {
    fn model(&self) -> &Model;
    fn model_mut(&mut self) -> &mut Model;
    fn results(&self) -> &Results;
    fn results_mut(&mut self) -> &mut Results;
    fn message(&mut self, level: Level, text: &str);

    /// Writes a whole file or nothing. `path` has passed the sandbox.
    fn write_file(&mut self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        atomic_write(path, bytes)
    }

    /// Saves the model, and its results beside it, in the native format.
    fn save_model(&mut self, path: &Path) -> Result<(), String> {
        sf_model::io::save(self.model(), path).map_err(|e| e.to_string())?;
        if !self.results().sets.is_empty() {
            sf_model::io::save_results(self.results(), &results_beside(path))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Replaces model and results with those of a native file.
    fn load_model(&mut self, path: &Path) -> Result<(), String> {
        let model = sf_model::io::load(path).map_err(|e| e.to_string())?;
        let beside = results_beside(path);
        let results = if beside.exists() {
            sf_model::io::load_results(&beside).map_err(|e| e.to_string())?
        } else {
            Results::default()
        };
        *self.model_mut() = model;
        *self.results_mut() = results;
        self.replaced();
        Ok(())
    }

    /// The model was replaced by another one, not edited.
    fn replaced(&mut self) {}

    fn nastran_options(&self) -> sf_nastran::Options {
        sf_nastran::Options::default()
    }

    fn calculix_options(&self) -> sf_calculix::Options {
        sf_calculix::Options::default()
    }

    /// The preference for shell elements an analysis leaves open, when the
    /// application has one.
    fn quadratic_shells(&self) -> Option<bool> {
        None
    }

    /// A function of the application (`app.*`). Arguments and result are plain data.
    fn app(&mut self, name: &str, _args: &[Value]) -> Result<Value, String> {
        Err(format!("app.{name} needs the FEMOS application"))
    }
}

pub(crate) fn results_beside(model: &Path) -> PathBuf {
    let mut p = model.as_os_str().to_owned();
    p.push(".results");
    PathBuf::from(p)
}

/// Temporary file in the same folder, flushed, renamed over the target.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let why = |e: std::io::Error| format!("{}: {e}", path.display());
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(format!("{}: the file is read-only", path.display()));
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(name);
    let written = std::fs::File::create(&temp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        // Best effort: the failure itself is what is reported.
        let _ = std::fs::remove_file(&temp);
    }
    written.map_err(why)
}

/// A host that is nothing but the data.
#[derive(Default, Debug)]
pub struct MemoryHost {
    pub model: Model,
    pub results: Results,
    pub messages: Vec<(Level, String)>,
}

impl MemoryHost {
    pub fn text(&self) -> String {
        self.messages
            .iter()
            .map(|m| m.1.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Host for MemoryHost {
    fn model(&self) -> &Model {
        &self.model
    }
    fn model_mut(&mut self) -> &mut Model {
        &mut self.model
    }
    fn results(&self) -> &Results {
        &self.results
    }
    fn results_mut(&mut self) -> &mut Results {
        &mut self.results
    }
    fn message(&mut self, level: Level, text: &str) {
        self.messages.push((level, text.to_string()));
    }
}
