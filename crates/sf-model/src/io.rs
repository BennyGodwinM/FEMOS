//! Native files: JSON with a format name and version.
//!
//! A model file is `{"format": "femos-model", "version": 1, "model": {...}}`
//! and a results file is `{"format": "femos-results", "version": 1,
//! "results": {...}}`. JSON cannot hold infinities or NaN, so saving refuses
//! non-finite numbers instead of writing a file that would not read back.

use crate::finite::all_finite;
use crate::results::Results;
use crate::types::Model;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

const MODEL_FORMAT: &str = "femos-model";
const RESULTS_FORMAT: &str = "femos-results";
/// The names written before the product was renamed; still read.
const OLD_MODEL_FORMAT: &str = "stressfield-model";
const OLD_RESULTS_FORMAT: &str = "stressfield-results";
const VERSION: u64 = 1;

/// Why a native file could not be written or read.
#[derive(Debug)]
pub enum IoError {
    /// The file system refused.
    File {
        /// File involved.
        path: PathBuf,
        /// Operating system error.
        source: std::io::Error,
    },
    /// The text is not valid JSON, or its content does not fit the data model.
    Json {
        /// File involved.
        path: PathBuf,
        /// Parser error, with line and column.
        source: serde_json::Error,
    },
    /// Valid JSON but not the expected kind of file.
    Format {
        /// File involved.
        path: PathBuf,
        /// The format name the caller asked for.
        expected: &'static str,
        /// The format name in the file, if it has one.
        found: Option<String>,
    },
    /// The file has no version number, or a newer one than this program reads.
    Version {
        /// File involved.
        path: PathBuf,
        /// Version in the file, if it has one.
        found: Option<u64>,
        /// Newest version this program reads.
        supported: u64,
    },
    /// The data holds an infinite or NaN number and was not saved.
    NotFinite {
        /// File that was to be written.
        path: PathBuf,
    },
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IoError::File { path, source } => write!(f, "{}: {source}", path.display()),
            IoError::Json { path, source } => write!(f, "{}: not a readable file: {source}", path.display()),
            IoError::Format { path, expected, found: Some(found) } => {
                write!(f, "{}: format is \"{found}\", expected \"{expected}\"", path.display())
            }
            IoError::Format { path, expected, found: None } => {
                write!(f, "{}: no \"format\" entry, expected \"{expected}\"", path.display())
            }
            IoError::Version { path, found: Some(found), supported } => write!(
                f,
                "{}: file version {found} is newer than version {supported}, the newest this program reads",
                path.display()
            ),
            IoError::Version { path, found: None, .. } => write!(f, "{}: no \"version\" entry", path.display()),
            IoError::NotFinite { path } => {
                write!(f, "{}: not saved, the data holds an infinite or NaN number", path.display())
            }
        }
    }
}

impl std::error::Error for IoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            IoError::File { source, .. } => Some(source),
            IoError::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Serialize)]
struct ModelFile<'a> {
    format: &'static str,
    version: u64,
    model: &'a Model,
}

#[derive(Serialize)]
struct ResultsFile<'a> {
    format: &'static str,
    version: u64,
    results: &'a Results,
}

#[derive(Deserialize)]
struct Header {
    format: Option<String>,
    version: Option<u64>,
}

#[derive(Deserialize)]
struct ModelBody {
    model: Model,
}

#[derive(Deserialize)]
struct ResultsBody {
    results: Results,
}

/// Writes `model` to `path`. The file is written beside the target and then
/// renamed over it, so a failed save leaves an existing file untouched.
pub fn save(model: &Model, path: &std::path::Path) -> Result<(), IoError> {
    write(
        &ModelFile {
            format: MODEL_FORMAT,
            version: VERSION,
            model,
        },
        path,
    )
}

/// Reads a model written by [`save`], of this or an older version.
pub fn load(path: &std::path::Path) -> Result<Model, IoError> {
    read::<ModelBody>(path, MODEL_FORMAT, OLD_MODEL_FORMAT).map(|b| b.model)
}

/// Writes `results` to `path`, in the same way as [`save`].
pub fn save_results(results: &Results, path: &Path) -> Result<(), IoError> {
    write(
        &ResultsFile {
            format: RESULTS_FORMAT,
            version: VERSION,
            results,
        },
        path,
    )
}

/// Reads results written by [`save_results`].
pub fn load_results(path: &Path) -> Result<Results, IoError> {
    read::<ResultsBody>(path, RESULTS_FORMAT, OLD_RESULTS_FORMAT).map(|b| b.results)
}

fn write<T: Serialize>(value: &T, path: &Path) -> Result<(), IoError> {
    if !all_finite(value) {
        return Err(IoError::NotFinite {
            path: path.to_path_buf(),
        });
    }
    let file_error = |source| IoError::File {
        path: path.to_path_buf(),
        source,
    };
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    let written = (|| {
        let mut out = BufWriter::new(fs::File::create(&temp).map_err(file_error)?);
        serde_json::to_writer(&mut out, value).map_err(|source| IoError::Json {
            path: path.to_path_buf(),
            source,
        })?;
        out.flush().map_err(file_error)?;
        out.get_ref().sync_all().map_err(file_error)?;
        drop(out);
        fs::rename(&temp, path).map_err(file_error)
    })();
    if written.is_err() {
        // Best effort: the save already failed and that error is what matters.
        let _ = fs::remove_file(&temp);
    }
    written
}

fn read<T: DeserializeOwned>(path: &Path, expected: &'static str, old: &str) -> Result<T, IoError> {
    let text = fs::read_to_string(path).map_err(|source| IoError::File {
        path: path.to_path_buf(),
        source,
    })?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let json_error = |source| IoError::Json {
        path: path.to_path_buf(),
        source,
    };
    let header: Header = serde_json::from_str(text).map_err(json_error)?;
    if !matches!(header.format.as_deref(), Some(f) if f == expected || f == old) {
        return Err(IoError::Format {
            path: path.to_path_buf(),
            expected,
            found: header.format,
        });
    }
    match header.version {
        Some(v) if v <= VERSION => serde_json::from_str(text).map_err(json_error),
        found => Err(IoError::Version {
            path: path.to_path_buf(),
            found,
            supported: VERSION,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{every_variant_model, every_variant_results, TempDir};

    #[test]
    fn model_round_trip_of_every_variant() {
        let dir = TempDir::new("model");
        let path = dir.path("m.json");
        let model = every_variant_model();
        save(&model, &path).unwrap();
        assert_eq!(load(&path).unwrap(), model);
        // Saving over an existing file works and leaves no temporary behind.
        save(&model, &path).unwrap();
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(r#"{"format":"femos-model","version":1,"model":{"#));
    }

    #[test]
    fn floats_read_back_exactly() {
        let dir = TempDir::new("floats");
        let path = dir.path("m.json");
        let mut model = Model::default();
        for i in 1..2000u32 {
            let x = f64::from(i);
            let xyz = [x.sqrt() * 1e-7, x.ln() * 1e22, 1.0 / (x + 0.1)];
            model.nodes.insert(
                i,
                crate::types::Node {
                    id: i,
                    xyz,
                    ..Default::default()
                },
            );
        }
        save(&model, &path).unwrap();
        assert_eq!(load(&path).unwrap(), model);
    }

    #[test]
    fn results_round_trip() {
        let dir = TempDir::new("results");
        let path = dir.path("r.json");
        let results = every_variant_results();
        save_results(&results, &path).unwrap();
        assert_eq!(load_results(&path).unwrap(), results);
        assert!(matches!(load(&path), Err(IoError::Format { .. })));
    }

    #[test]
    fn bad_files_give_clear_errors() {
        let dir = TempDir::new("bad");
        let path = dir.path("x.json");
        assert!(matches!(load(&path), Err(IoError::File { .. })));
        let check = |text: &str| {
            fs::write(&path, text).unwrap();
            load(&path)
        };
        assert!(matches!(check("not json"), Err(IoError::Json { .. })));
        let e = check(r#"{"format":"other","version":1,"model":{}}"#).unwrap_err();
        assert!(e.to_string().contains("\"other\""), "{e}");
        assert!(matches!(
            check(r#"{"model":{}}"#),
            Err(IoError::Format { found: None, .. })
        ));
        let e = check(r#"{"format":"femos-model","version":2,"model":{}}"#).unwrap_err();
        assert!(e.to_string().contains("newer"), "{e}");
        assert!(matches!(
            check(r#"{"format":"femos-model","model":{}}"#),
            Err(IoError::Version { .. })
        ));
        assert!(matches!(
            check(r#"{"format":"femos-model","version":1}"#),
            Err(IoError::Json { .. })
        ));
        assert_eq!(
            check(r#"{"format":"femos-model","version":0,"model":{}}"#).unwrap(),
            Model::default()
        );
    }

    #[test]
    fn files_written_under_the_old_name_still_read() {
        let dir = TempDir::new("oldname");
        let path = dir.path("m.sfm");
        save(&every_variant_model(), &path).unwrap();
        let new = fs::read_to_string(&path).unwrap();
        assert!(new.starts_with(r#"{"format":"femos-model""#));
        let old = new.replacen("femos-model", "stressfield-model", 1);
        fs::write(&path, old).unwrap();
        assert_eq!(load(&path).unwrap(), every_variant_model());

        save_results(&every_variant_results(), &path).unwrap();
        let new = fs::read_to_string(&path).unwrap();
        let old = new.replacen("femos-results", "stressfield-results", 1);
        assert_ne!(old, new);
        fs::write(&path, old).unwrap();
        assert_eq!(load_results(&path).unwrap(), every_variant_results());
    }

    #[test]
    fn non_finite_numbers_are_refused_and_the_old_file_kept() {
        let dir = TempDir::new("nan");
        let path = dir.path("m.json");
        save(&Model::default(), &path).unwrap();
        for bad in [f64::NAN, f64::INFINITY] {
            let mut model = every_variant_model();
            model
                .load_combinations
                .values_mut()
                .for_each(|c| c.scale = bad);
            assert!(matches!(
                save(&model, &path),
                Err(IoError::NotFinite { .. })
            ));
        }
        assert_eq!(load(&path).unwrap(), Model::default());
    }
}
