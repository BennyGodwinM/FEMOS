//! Reader for MYSTRAN's printed output (`.F06`) and a job-status check from its
//! console text.
//!
//! What ends up in [`sf_model::Results`]:
//! - one set per static subcase, per mode and per buckling factor;
//! - nodal vectors in the basic system (rotated with the model when the printed
//!   `COORD SYS` of a node is not 0), plus the derived total magnitudes;
//! - element vectors at the element centre. Corner / grid-point rows are not
//!   kept; the number dropped is returned as a warning;
//! - shell stresses: the first printed fibre (Z1) is "Bot", the second (Z2) is
//!   "Top". Von Mises and principal values are taken from the file; where a
//!   table does not print them (shear panels, `MAXS` output) von Mises is
//!   computed with [`plane_von_mises`] / [`solid_von_mises`];
//! - solid stresses are in the material coordinate system as MYSTRAN prints
//!   them, which is the basic system unless `PSOLID` names another one;
//! - safety margins of rods and bars are not kept.

mod output;
mod parse;
mod status;
mod tables;

use sf_model::{Model, Results};
use std::path::Path;

pub use parse::{eigenvalues, grid_point_weight, Eigenvalue, Weight};
pub use status::job_status;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The text holds neither a MYSTRAN banner nor any result table.
    NotF06,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "cannot read the F06 file: {e}"),
            Error::NotF06 => write!(f, "the file is not MYSTRAN F06 output"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::NotF06 => None,
        }
    }
}

/// Reads F06 text. `model` is needed only to rotate nodal results of nodes
/// that have their own output coordinate system. The strings are warnings.
pub fn read_f06(text: &str, model: Option<&Model>) -> Result<(Results, Vec<String>), Error> {
    parse::read(text, model)
}

/// [`read_f06`] on a file.
pub fn read_f06_file(
    path: impl AsRef<Path>,
    model: Option<&Model>,
) -> Result<(Results, Vec<String>), Error> {
    let bytes = std::fs::read(path).map_err(Error::Io)?;
    let text = String::from_utf8_lossy(&bytes);
    let (results, mut warnings) = read_f06(&text, model)?;
    if matches!(text, std::borrow::Cow::Owned(_)) {
        warnings.push(
            "the file holds bytes that are not UTF-8; they were replaced before reading"
                .to_string(),
        );
    }
    Ok((results, warnings))
}

/// Von Mises stress of a plane stress state.
pub fn plane_von_mises(sx: f64, sy: f64, txy: f64) -> f64 {
    (sx * sx - sx * sy + sy * sy + 3.0 * txy * txy).sqrt()
}

/// Von Mises stress from the six components (xx, yy, zz, xy, yz, zx).
pub fn solid_von_mises(s: [f64; 6]) -> f64 {
    let [x, y, z, xy, yz, zx] = s;
    (0.5 * ((x - y).powi(2) + (y - z).powi(2) + (z - x).powi(2))
        + 3.0 * (xy * xy + yz * yz + zx * zx))
        .sqrt()
}
