//! Classical metallic strength and stability calculations.
//!
//! The crate is unit-agnostic: no conversions are made anywhere, so give every
//! quantity in one consistent system (for example N, mm, MPa). Compressive
//! buckling stresses and loads are given and returned as positive numbers.
//!
//! Every factor, exponent and empirical constant is an input; the `Default`
//! values and named presets are documented where they are declared. Results
//! carry their intermediate values so that a report can show the working. The
//! equations, assumptions, validity ranges and sources are written up in
//! `docs/theory/metallic.md`.

pub mod bending;
pub mod column;
pub mod crippling;
pub mod material;
mod numeric;
pub mod plate;
pub mod shell;
pub mod strength;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Error returned for input that cannot be analysed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MetallicError {
    /// A single input value is out of range.
    Input {
        name: String,
        value: f64,
        requirement: String,
    },
    /// The inputs are individually valid but cannot be solved together.
    Unsolvable(String),
}

impl fmt::Display for MetallicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetallicError::Input {
                name,
                value,
                requirement,
            } => write!(
                f,
                "invalid input: {name} = {value}, it must be {requirement}"
            ),
            MetallicError::Unsolvable(why) => write!(f, "cannot be solved: {why}"),
        }
    }
}

impl std::error::Error for MetallicError {}

pub(crate) fn check(
    name: &str,
    value: f64,
    ok: bool,
    requirement: &str,
) -> Result<(), MetallicError> {
    if value.is_finite() && ok {
        Ok(())
    } else {
        Err(MetallicError::Input {
            name: name.to_string(),
            value,
            requirement: requirement.to_string(),
        })
    }
}

pub(crate) fn positive(name: &str, v: f64) -> Result<(), MetallicError> {
    check(name, v, v > 0.0, "finite and greater than zero")
}

pub(crate) fn non_negative(name: &str, v: f64) -> Result<(), MetallicError> {
    check(name, v, v >= 0.0, "finite and not negative")
}

pub(crate) fn finite(name: &str, v: f64) -> Result<(), MetallicError> {
    check(name, v, true, "finite")
}

pub(crate) fn poisson(name: &str, v: f64) -> Result<(), MetallicError> {
    check(
        name,
        v,
        v > -1.0 && v <= 0.5,
        "greater than -1 and not above 0.5",
    )
}
