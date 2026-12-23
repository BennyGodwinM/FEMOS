//! Check definitions on disk: `<model>.checks` beside the model, versioned
//! JSON, written to a temporary file first and then renamed.

use super::CheckDef;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FORMAT: &str = "stressfield-checks";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    checks: Vec<CheckDef>,
}

/// The checks file of a model file: `wing.sfm` -> `wing.sfm.checks`.
pub fn path_for(model: &Path) -> PathBuf {
    let mut name = model.file_name().unwrap_or_default().to_os_string();
    name.push(".checks");
    model.with_file_name(name)
}

/// Writes the checks; with none, removes an earlier file.
pub fn save(path: &Path, checks: &[CheckDef]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if checks.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(e)),
            _ => Ok(()),
        };
    }
    let file = File { format: FORMAT.into(), version: VERSION, checks: checks.to_vec() };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".tmp");
    std::fs::write(&temp, text).map_err(fail)?;
    std::fs::rename(&temp, path).map_err(fail)
}

/// Reads a checks file. A model without one has no checks.
pub fn load(path: &Path) -> Result<Vec<CheckDef>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(text: &str) -> Result<Vec<CheckDef>, String> {
    let file: File = serde_json::from_str(text).map_err(|e| format!("not a checks file: {e}"))?;
    if file.format != FORMAT {
        return Err("not a checks file".into());
    }
    if file.version > VERSION {
        return Err(format!("written by a newer version of Stressfield (checks version {})", file.version));
    }
    Ok(file.checks)
}
