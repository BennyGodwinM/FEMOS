//! Check definitions on disk: `<model>.checks` beside the model, versioned
//! JSON. [`crate::document::write_document`] writes it with the model, through
//! the same atomic replace and backups.

use super::CheckDef;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FORMAT: &str = "femos-checks";
/// Written before the product was renamed; still read.
const OLD_FORMAT: &str = "stressfield-checks";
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

/// The text of a checks file.
pub fn text(checks: &[CheckDef]) -> Result<String, String> {
    let file = File {
        format: FORMAT.into(),
        version: VERSION,
        checks: checks.to_vec(),
    };
    serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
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
    if file.format != FORMAT && file.format != OLD_FORMAT {
        return Err("not a checks file".into());
    }
    if file.version > VERSION {
        return Err(format!(
            "written by a newer version of FEMOS (checks version {})",
            file.version
        ));
    }
    Ok(file.checks)
}
