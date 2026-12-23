//! Readers for CalculiX 2.x result files: `.frd` (ASCII), `.dat`, and the
//! console verdict ([`job_status`]).
//!
//! # Results on the original model
//!
//! CalculiX turns beams, shells and trusses into solid elements. Which route
//! brings the results back depends on what is available:
//!
//! 1. **2D output** (`*NODE FILE, OUTPUT=2D`): the `.frd` already uses the deck's
//!    nodes. Nothing is mapped.
//! 2. **Expansion log** (`<job>.12d`, the normal case): the position of a node
//!    in the logged topology gives its original node and, for shells, whether it
//!    is on the +normal (Top), -normal (Bot) or mid face. Exact; needs no model.
//! 3. **Model only**: CalculiX keeps element numbers, so each node of an
//!    expanded element belongs to the nearest node of the model element with
//!    that number.
//! 4. **`.dat`** ([`read_job`]): displacements and reactions of `*NODE PRINT`
//!    are on deck numbers in every case. They replace the `.frd` values for the
//!    printed nodes and supply nodes the `.frd` lacks (rigid body and coupling
//!    reference nodes, mass-only nodes).
//!
//! With neither log nor model, the `.frd` numbers are passed through unchanged.
//!
//! Over the expanded nodes of one original node, displacements and other fields
//! are **averaged** and nodal forces are **summed**. A node shared with a solid
//! element keeps its own record (forces still add up).
//!
//! # What `OUTPUT=2D` loses
//!
//! Stresses and strains are averaged through the thickness or over the section,
//! so bending stress cancels: shells get only `Plate Mid ...` vectors (no Top or
//! Bot) and beams only `Beam Section Average ...`.
//!
//! # Names
//!
//! Translations, constraint forces, temperature and solid stresses use
//! [`sf_model::results::names`]. CalculiX tensors are in the global system, so
//! shell components are `Plate Top Global XX Stress` and so on; `Plate Top
//! VonMises/MajorPrn/MinorPrn Stress` are the plane-stress values in the shell's
//! tangent plane. Beams and trusses get `Beam Section Extreme ...`: the largest
//! von Mises and major principal and the smallest minor principal over the
//! section nodes. Strain shear components are tensor strains and say so.
//!
//! `FORC` holds every external nodal force, applied loads included. Only when
//! the model lists constraints are they delivered as constraint forces, zeroed
//! on unconstrained directions; otherwise they are called `... Nodal Force`.
//! CalculiX reactions leave out distributed load on the constrained nodes.
//!
//! A deck with `*EL FILE, SECTION FORCES` stores beam forces in the `STRESS`
//! block and the `.frd` does not say so. [`read_job`] looks for the request in
//! `<job>.inp` and names them `Beam Section ... Force/Moment`; [`read_frd`]
//! cannot tell.

mod build;
mod dat;
mod expand;
mod frd;
mod job;
mod shell;
mod status;
mod tensor;

pub use dat::{
    read_dat, BucklingFactor, Dat, Eigenfrequency, NodeTable, Stamp, StressRow, StressTable,
    TotalForce,
};
pub use status::job_status;

use sf_model::{Model, ResultSet, Results};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How many line numbers a warning about skipped content lists.
const LINES_LISTED: usize = 10;

/// Turns bare carriage returns (classic Mac line endings) into line feeds.
fn normalize(text: &str) -> Cow<'_, str> {
    let lone = text
        .as_bytes()
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n'));
    if lone {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Content left out while reading, gathered into one warning per reason.
#[derive(Default)]
struct Skips(BTreeMap<&'static str, (usize, Vec<usize>)>);

impl Skips {
    /// `line` starts at 0.
    fn add(&mut self, what: &'static str, line: usize) {
        let entry = self.0.entry(what).or_default();
        entry.0 += 1;
        if entry.1.len() < LINES_LISTED {
            entry.1.push(line + 1);
        }
    }

    fn report(self, warnings: &mut Vec<String>) {
        for (what, (count, lines)) in self.0 {
            let more = if count > lines.len() { ", ..." } else { "" };
            let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
            warnings.push(format!(
                "{what}: {count} skipped (line {}{more})",
                lines.join(", ")
            ));
        }
    }
}

/// Last line of defence: values that overflowed while being averaged or
/// combined are left out, with a warning.
fn drop_non_finite(sets: &mut [ResultSet], warnings: &mut Vec<String>) {
    for set in sets {
        let mut dropped = 0usize;
        for vector in &mut set.vectors {
            if vector.values.iter().all(|v| v.is_finite()) {
                continue;
            }
            let (ids, values): (Vec<_>, Vec<_>) = vector
                .ids
                .iter()
                .copied()
                .zip(vector.values.iter().copied())
                .filter(|(_, v)| v.is_finite())
                .unzip();
            dropped += vector.values.len() - values.len();
            (vector.ids, vector.values) = (ids, values);
        }
        if dropped > 0 {
            warnings.push(format!(
                "{}: {dropped} derived values overflowed and were left out",
                set.title
            ));
        }
    }
}

/// What the reader may use besides the `.frd` text.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context<'a> {
    pub model: Option<&'a Model>,
    /// Contents of the `.12d` file.
    pub expansion_log: Option<&'a str>,
}

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// `line` starts at 1.
    Parse { line: usize, message: String },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Error::Parse { line, message } => write!(f, "line {line}: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            Error::Parse { .. } => None,
        }
    }
}

/// Reads `.frd` text. Returns the results and warnings.
pub fn read_frd(text: &str, ctx: &Context) -> Result<(Results, Vec<String>), Error> {
    let mut warnings = Vec::new();
    let forces = build::Forces::new(ctx.model);
    let read = job::convert(text, ctx, &forces, false, &mut warnings)?;
    let mut sets: Vec<ResultSet> = read.sets.into_iter().map(|b| b.set).collect();
    drop_non_finite(&mut sets, &mut warnings);
    Ok((Results { sets }, warnings))
}

/// Reads `<dir>/<job_name>.frd` with the `.12d`, `.dat` and `.inp` beside it
/// (each optional, but `.frd` or `.dat` must exist) and merges them.
pub fn read_job(
    dir: impl AsRef<Path>,
    job_name: &str,
    model: Option<&Model>,
) -> Result<(Results, Vec<String>), Error> {
    job::read_job(dir.as_ref(), job_name, model)
}
