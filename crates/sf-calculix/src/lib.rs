//! CalculiX (Abaqus style) `.inp` decks to and from FEMOS's neutral model.
//!
//! - [`read_inp`] / [`read_inp_file`] read a deck. Anything not understood is
//!   kept in `Model::passthrough` and reported in the warnings.
//! - [`write_inp`] writes a deck. Anything the dialect cannot express is
//!   reported in [`Written::warnings`].
//!
//! Set names starting with `SF_` are helpers written by [`write_inp`]; the
//! reader does not turn them into groups.
//!
//! Result readers (FRD, DAT) will live in a `results` module.
//!
//! Decks are treated as untrusted: `*INCLUDE` stays inside the deck's folder
//! and the entries a deck can generate are capped (see [`ReadOptions`]). Text
//! kept from another solver's deck is not written, and is named in the
//! warnings.
//!
//! Writing a model that was read and reading it again gives the same entities,
//! ids and numbers (within 1e-6 relative), except that each property's element
//! set `P<pid>` comes back as a group and as the property's title, and that
//! with beams an element force request beside a stress request is dropped. A
//! second round trip changes nothing.

mod deck;
mod include;
mod order;
mod reader;
mod section;
mod writer;

use sf_model::Model;
use std::fmt;

pub use include::{IncludePolicy, ReadOptions};
pub use reader::{read_inp, read_inp_file, read_inp_file_with, read_inp_with};
pub use writer::{
    modal_damping_block, write_inp, write_inp_solver, DAMPING_MARK, DEFAULT_RETAINED_MODES,
};

/// The corner nodes of the face a load acts on: the named face of a solid, or
/// every node of a shell.
pub fn face_nodes(
    element: &sf_model::Element,
    face: Option<(sf_model::Id, sf_model::Id)>,
) -> Option<Vec<sf_model::Id>> {
    use sf_model::ElementKind::*;
    if matches!(element.kind, Tria3 | Quad4 | Tria6 | Quad8) {
        return Some(element.nodes.clone());
    }
    let at = order::face_from_pair(element.kind, &element.nodes, face?)?;
    order::solid_faces(element.kind)
        .get(at)?
        .iter()
        .map(|&i| element.nodes.get(i).copied())
        .collect()
}

/// A model read from a deck, with everything the user should be told about.
#[derive(Clone, Debug, Default)]
pub struct Imported {
    pub model: Model,
    pub warnings: Vec<String>,
}

/// Deck text produced by [`write_inp`].
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub text: String,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum Error {
    /// A deck line could not be read. `line` is 1-based within `file`
    /// (`None`: the text or main file handed to the reader).
    Parse {
        file: Option<String>,
        line: usize,
        keyword: String,
        message: String,
    },
    Io {
        path: String,
        message: String,
    },
    /// The dialect cannot express this (for example an analysis kind).
    Unsupported(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Parse {
                file,
                line,
                keyword,
                message,
            } => {
                if let Some(file) = file {
                    write!(f, "{file}: ")?;
                }
                write!(f, "line {line}, *{keyword}: {message}")
            }
            Error::Io { path, message } => write!(f, "{path}: {message}"),
            Error::Unsupported(what) => write!(f, "CalculiX cannot express {what}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quad4Type {
    #[default]
    S4,
    S4R,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quad8Type {
    S8,
    #[default]
    S8R,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hexa8Type {
    C3D8,
    C3D8R,
    /// Incompatible modes: the default, since full integration locks in bending.
    #[default]
    C3D8I,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hexa20Type {
    C3D20,
    #[default]
    C3D20R,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tetra10Type {
    #[default]
    C3D10,
    C3D10T,
}

/// Element type for `Bar` and `Beam`. The B32 types get generated mid nodes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BarType {
    #[default]
    B31,
    B31R,
    B32,
    B32R,
}

/// How a `Rigid` element is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RigidStyle {
    /// `*RIGID BODY`; elements that do not tie all six dofs use `*KINEMATIC`.
    #[default]
    RigidBody,
    /// `*COUPLING` with `*KINEMATIC`.
    Kinematic,
}

/// Every formatting choice of the writer.
#[derive(Clone, Debug)]
pub struct Options {
    pub quad4: Quad4Type,
    pub quad8: Quad8Type,
    pub hexa8: Hexa8Type,
    pub hexa20: Hexa20Type,
    pub tetra10: Tetra10Type,
    pub bar: BarType,
    pub rigid: RigidStyle,
    /// Significant digits for real numbers; `None` writes the shortest text
    /// that reads back exactly (limited to CalculiX's 20 character fields).
    pub precision: Option<usize>,
    /// Write model groups as `*NSET` / `*ELSET`.
    pub write_groups: bool,
    /// Also request `*NODE PRINT` / `*EL PRINT` so a DAT file is produced.
    pub print_dat: bool,
    /// Natural frequencies of the retained modes in cycles per time unit, in
    /// mode order, for damping tabulated against frequency. Empty: the deck
    /// gets the line [`DAMPING_MARK`] where the ratios belong.
    pub mode_frequencies: Vec<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            quad4: Quad4Type::default(),
            quad8: Quad8Type::default(),
            hexa8: Hexa8Type::default(),
            hexa20: Hexa20Type::default(),
            tetra10: Tetra10Type::default(),
            bar: BarType::default(),
            rigid: RigidStyle::default(),
            precision: None,
            write_groups: true,
            print_dat: false,
            mode_frequencies: Vec::new(),
        }
    }
}
