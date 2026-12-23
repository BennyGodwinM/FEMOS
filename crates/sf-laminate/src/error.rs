use std::fmt;

use sf_model::types::Id;

/// Why a laminate calculation could not be done.
#[derive(Clone, PartialEq, Debug)]
pub enum LamError {
    /// An input is out of range (zero thickness, non-positive modulus, Ri >= Ro, ...).
    InvalidInput(String),
    /// A ply refers to a material that the lookup does not know.
    MissingMaterial(Id),
    /// A needed property (allowable, shear modulus, ...) was not given.
    MissingData(String),
    /// A matrix that must be inverted is singular.
    Singular(String),
    /// A layup option or material type this crate does not handle.
    Unsupported(String),
}

impl fmt::Display for LamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LamError::InvalidInput(s) => write!(f, "invalid input: {s}"),
            LamError::MissingMaterial(id) => write!(f, "material {id} not found"),
            LamError::MissingData(s) => write!(f, "missing data: {s}"),
            LamError::Singular(s) => write!(f, "singular matrix: {s}"),
            LamError::Unsupported(s) => write!(f, "not supported: {s}"),
        }
    }
}

impl std::error::Error for LamError {}

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T, LamError> {
    Err(LamError::InvalidInput(msg.into()))
}

pub(crate) fn require_positive(value: f64, name: &str) -> Result<(), LamError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        invalid(format!("{name} must be a positive number, got {value}"))
    }
}

pub(crate) fn require_finite(values: &[f64], name: &str) -> Result<(), LamError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        invalid(format!("{name} contains a non-finite number"))
    }
}
