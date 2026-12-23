//! Meshing and CAD import through [Gmsh](https://gmsh.info), run as a separate
//! program. Nothing of Gmsh is linked or copied: the crate writes `.geo`
//! scripts, runs `gmsh.exe` in a job folder of its own and reads the MSH files
//! it writes. See `docs/GEOMETRY.md`.

#![allow(clippy::neg_cmp_op_on_partial_ord)] // `!(a > b)` also refuses NaN.

mod cad;
mod convert;
mod faces;
mod find;
mod geo;
mod mesh;
mod msh;
mod options;
mod run;

use std::fmt;

pub use cad::{
    apply_cad, cad_mesh_script, import_script, is_cad_file, remove_mesh, run_cad_import,
    run_cad_mesh, shape_from_msh, CadCurve, CadEntity, CadMade, CadMesh, CadShape, CadSurface,
    CadVolume, CAD_EXTENSIONS,
};
pub use convert::{convert, type_name, Converted};
pub use faces::{constrain_group, group_faces, load_group, FaceLoad, GroupFace};
pub use find::{find, FindConfig, Found, How, SOLVERS_ENV};
pub use geo::{write_geo, Geo, GeoJob};
pub use mesh::{apply, mesh_model, prepare, run_prepared, Prepared, Report};
pub use msh::{read_msh, Entity, Msh, MshElement};
pub use options::{
    Algorithm2d, Algorithm3d, HealOptions, Options, Recombination, ALGORITHMS_2D, ALGORITHMS_3D,
    RECOMBINATIONS,
};
pub use run::{run_gmsh, version, Line, RunRequest, RunResult, RunSettings};

/// Why something could not be done.
#[derive(Debug)]
pub enum Error {
    /// The request or the geometry cannot be used.
    Invalid(String),
    /// Gmsh is not there or could not be started.
    NotFound(String),
    Io(String),
    /// A mesh file that cannot be read, with the line at fault (from 1).
    Parse {
        line: usize,
        message: String,
    },
    /// Gmsh ran and reported failure.
    Failed {
        code: Option<i32>,
        errors: Vec<String>,
    },
    Cancelled,
    TimedOut,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid(s) | Error::NotFound(s) | Error::Io(s) => f.write_str(s),
            Error::Parse { line, message } => write!(f, "mesh file, line {line}: {message}"),
            Error::Failed { code, errors } => {
                write!(f, "Gmsh failed")?;
                if let Some(code) = code {
                    write!(f, " (exit code {code})")?;
                }
                for e in errors.iter().take(5) {
                    write!(f, "; {e}")?;
                }
                Ok(())
            }
            Error::Cancelled => f.write_str("meshing was cancelled"),
            Error::TimedOut => f.write_str("Gmsh ran past its time limit and was stopped"),
        }
    }
}

impl std::error::Error for Error {}

impl From<sf_geom::GeomError> for Error {
    fn from(e: sf_geom::GeomError) -> Self {
        Error::Invalid(e.to_string())
    }
}

pub(crate) fn invalid<T>(text: impl Into<String>) -> Result<T, Error> {
    Err(Error::Invalid(text.into()))
}
