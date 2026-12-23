//! Fatigue and damage tolerance: load spectra and cycle counting, stress-life
//! and strain-life fatigue, notch factors, stress intensity factors, crack
//! growth and residual strength.
//!
//! The crate is unit-agnostic: no conversions are made anywhere. Stresses,
//! lengths and stress intensities (stress * sqrt(length)) must be one
//! consistent set. Empirical constants such as the Paris `C` or the NASGRO
//! `a0` carry units, so they must be given in that same set. Angles are in
//! degrees.
//!
//! No material data is built in. Results carry their intermediate values.
//! Theory, sources and verification are in `docs/theory/fatigue.md`.

pub mod growth;
pub mod notch;
pub mod numeric;
pub mod residual;
pub mod sif;
pub mod spectrum;
pub mod strain_life;
pub mod stress_life;
pub mod surface_crack;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Error returned for input that cannot be analysed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FatigueError {
    /// A single input value is out of range.
    Input {
        name: String,
        value: f64,
        requirement: String,
    },
    /// The inputs are individually valid but cannot be solved together.
    Unsolvable(String),
}

impl fmt::Display for FatigueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FatigueError::Input {
                name,
                value,
                requirement,
            } => write!(
                f,
                "invalid input: {name} = {value}, it must be {requirement}"
            ),
            FatigueError::Unsolvable(why) => write!(f, "cannot be solved: {why}"),
        }
    }
}

impl std::error::Error for FatigueError {}

/// Shorthand for the crate's results.
pub type Result<T> = std::result::Result<T, FatigueError>;

pub(crate) fn check(name: &str, v: f64, ok: bool, requirement: &str) -> Result<()> {
    if v.is_finite() && ok {
        Ok(())
    } else {
        Err(FatigueError::Input {
            name: name.to_string(),
            value: v,
            requirement: requirement.to_string(),
        })
    }
}

pub(crate) fn positive(name: &str, v: f64) -> Result<()> {
    check(name, v, v > 0.0, "finite and greater than zero")
}

pub(crate) fn non_negative(name: &str, v: f64) -> Result<()> {
    check(name, v, v >= 0.0, "finite and not negative")
}

pub(crate) fn finite(name: &str, v: f64) -> Result<()> {
    check(name, v, true, "finite")
}

pub(crate) fn unsolvable(why: impl Into<String>) -> FatigueError {
    FatigueError::Unsolvable(why.into())
}
