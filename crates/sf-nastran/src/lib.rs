//! Nastran bulk data (BDF / DAT) reader and writer for Stressfield.
//!
//! ```
//! let deck = "BEGIN BULK\nGRID,1,,0.,0.,0.\nENDDATA\n";
//! let imported = sf_nastran::read_bdf(deck)?;
//! let text = sf_nastran::write_bdf(&imported.model, None, &sf_nastran::Options::default())?;
//! assert!(text.contains("GRID"));
//! # Ok::<(), sf_nastran::Error>(())
//! ```
//!
//! Anything the reader does not understand is kept in `Model::passthrough`
//! and reported in [`Imported::warnings`].
//!
//! Decks are treated as untrusted: `INCLUDE` stays inside the deck's folder and
//! the entries a deck can generate are capped (see [`ReadOptions`]). Text kept
//! from another solver's deck is not written, and is named in the warnings.
//!
//! Writing a model that was read and reading it again gives the same model:
//! same entities, ids and text, numbers within 1e-6 relative.

mod bulk;
mod control;
mod deck;
mod include;
mod num;
mod sections;
mod write;

use std::fmt;
use std::path::{Path, PathBuf};

use sf_model::{Analysis, Model};

pub use include::{IncludePolicy, ReadOptions};
pub use sections::section_properties;

/// Result of reading a deck.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub model: Model,
    pub warnings: Vec<String>,
}

/// Result of writing a deck, with what the chosen flavour could not express.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub text: String,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// A deck error. `line` is 1-based in `file` (`None` for in-memory text).
    Parse {
        file: Option<PathBuf>,
        line: usize,
        card: String,
        message: String,
    },
    /// A file could not be read.
    Io { path: PathBuf, message: String },
    /// The model cannot be written.
    Write(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Parse {
                file,
                line,
                card,
                message,
            } => {
                if let Some(file) = file {
                    write!(f, "{}: ", file.display())?;
                }
                write!(f, "line {line}: {card}: {message}")
            }
            Error::Io { path, message } => write!(f, "cannot read {}: {message}", path.display()),
            Error::Write(message) => write!(f, "cannot write deck: {message}"),
        }
    }
}

impl std::error::Error for Error {}

/// Bulk data field format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldFormat {
    /// 8-character fields.
    #[default]
    Small,
    /// 16-character fields (`*` cards).
    Large,
    /// Comma separated, 8 characters per entry.
    Free,
}

/// Which solver's dialect to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flavor {
    #[default]
    Mystran,
    /// NASA NASTRAN-95 (COSMIC).
    Nastran95,
    Msc,
}

/// Every formatting choice of the writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub field: FieldFormat,
    pub flavor: Flavor,
    /// In `Small` and `Free`, write a card in large field when one of its
    /// values would not survive 8 characters to 1e-6 relative.
    pub auto_large: bool,
    /// Text placed in parentheses after each output request, for example
    /// "PRINT,PUNCH,PLOT". Empty writes `NAME = ALL`.
    pub output_options: String,
    /// Write `$` comments carrying titles, units and groups.
    pub comments: bool,
    /// NASTRAN-95 `TIME` executive statement, in minutes.
    pub nastran95_time: u32,
    /// MYSTRAN only: `IN` (integration order) on the PSOLID of 8-node hexa and
    /// 6-node penta elements, which MYSTRAN refuses to run without. `None`
    /// leaves the field blank.
    pub mystran_solid_in: Option<u32>,
    /// MYSTRAN only: `ISOP` on the same PSOLIDs ("FULL", "REDUCED"). `None`
    /// leaves what the property holds, by default blank (reduced).
    pub mystran_solid_isop: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            field: FieldFormat::Small,
            flavor: Flavor::Mystran,
            auto_large: true,
            output_options: String::new(),
            comments: true,
            nastran95_time: 60,
            mystran_solid_in: Some(2),
            mystran_solid_isop: None,
        }
    }
}

/// Reads a deck held in memory. `INCLUDE` statements are kept, not followed.
pub fn read_bdf(text: &str) -> Result<Imported, Error> {
    read_bdf_with(text, &ReadOptions::default())
}

/// As [`read_bdf`], with other limits.
pub fn read_bdf_with(text: &str, opts: &ReadOptions) -> Result<Imported, Error> {
    bulk::import(deck::from_text(text), opts)
}

/// Reads a deck from disk, following `INCLUDE` relative to the including file.
/// Only files in the deck's folder tree are opened; see [`ReadOptions`].
pub fn read_bdf_file(path: impl AsRef<Path>) -> Result<Imported, Error> {
    read_bdf_file_with(path, &ReadOptions::default())
}

/// As [`read_bdf_file`], with other limits and include rules.
pub fn read_bdf_file_with(path: impl AsRef<Path>, opts: &ReadOptions) -> Result<Imported, Error> {
    let sources = deck::Sources::load(path.as_ref(), opts)?;
    bulk::import(sources.lines(), opts)
}

/// Writes a deck. With `analysis = None` only bulk data is written.
pub fn write_bdf(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
) -> Result<String, Error> {
    write::write(model, analysis, opts).map(|w| w.text)
}

/// As [`write_bdf`], also returning what could not be expressed faithfully.
pub fn write_bdf_with_warnings(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
) -> Result<Written, Error> {
    write::write(model, analysis, opts)
}

/// As [`write_bdf_with_warnings`], choosing the eigenvalue extraction method of
/// a buckling analysis (`"MGIV"`, `"INV"`, ...), which [`sf_model::AnalysisKind::Buckling`]
/// has no field for. A method other than Lanczos is written as an `EIGR` entry;
/// `None` writes the default `EIGRL`. NASTRAN-95 decks ignore it. For modes the
/// method is part of the analysis itself.
pub fn write_bdf_solution(
    model: &Model,
    analysis: Option<&Analysis>,
    opts: &Options,
    buckling_method: Option<&str>,
) -> Result<Written, Error> {
    write::write_solution(model, analysis, opts, buckling_method)
}

/// Collects warnings, merging repeats into one line with a count.
#[derive(Default)]
pub(crate) struct Warnings {
    list: Vec<(String, usize)>,
    index: std::collections::HashMap<String, usize>,
}

impl Warnings {
    pub(crate) fn add(&mut self, message: impl Into<String>) {
        let message = message.into();
        match self.index.get(&message) {
            Some(&i) => {
                if let Some(entry) = self.list.get_mut(i) {
                    entry.1 += 1;
                }
            }
            None => {
                self.index.insert(message.clone(), self.list.len());
                self.list.push((message, 1));
            }
        }
    }

    pub(crate) fn finish(self) -> Vec<String> {
        self.list
            .into_iter()
            .map(|(m, n)| {
                if n == 1 {
                    m
                } else {
                    format!("{m} ({n} times)")
                }
            })
            .collect()
    }
}
