//! Panel strength calculations: orthotropic plate buckling, sandwich panel
//! failure modes and notched-laminate strength.
//!
//! The crate is unit-agnostic: no conversions are made anywhere, so give every
//! quantity in one consistent system (for example N, mm, MPa). Running loads
//! (`Nx`, `Ny`, `Nxy`) are force/length and plate stiffnesses `Dij` are
//! force·length. **`Nx` and `Ny` are positive in compression** everywhere in
//! this crate; face stresses are reported positive in tension.
//!
//! Laminate stiffnesses are plain numbers, so any lamination-theory code can
//! supply them. Every coefficient is an input; documented presets are offered
//! where the literature quotes several values. Theory, assumptions, sources and
//! verification are written up in `docs/theory/panels.md`.

mod linalg;
pub mod notched;
pub mod plate;
pub mod ritz;
pub mod sandwich;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Error returned for input that cannot be analysed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PanelError {
    /// A single input value is out of range.
    Input {
        name: String,
        value: f64,
        requirement: String,
    },
    /// The inputs are individually valid but cannot be solved together.
    Unsolvable(String),
}

impl fmt::Display for PanelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PanelError::Input {
                name,
                value,
                requirement,
            } => write!(
                f,
                "invalid input: {name} = {value}, it must be {requirement}"
            ),
            PanelError::Unsolvable(why) => write!(f, "cannot be solved: {why}"),
        }
    }
}

impl std::error::Error for PanelError {}

pub(crate) fn input(name: &str, value: f64, requirement: &str) -> PanelError {
    PanelError::Input {
        name: name.to_string(),
        value,
        requirement: requirement.to_string(),
    }
}

pub(crate) fn positive(name: &str, v: f64) -> Result<(), PanelError> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        Err(input(name, v, "finite and greater than zero"))
    }
}

pub(crate) fn non_negative(name: &str, v: f64) -> Result<(), PanelError> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        Err(input(name, v, "finite and not negative"))
    }
}

pub(crate) fn finite(name: &str, v: f64) -> Result<(), PanelError> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(input(name, v, "finite"))
    }
}

pub(crate) fn poisson(name: &str, v: f64) -> Result<(), PanelError> {
    if v.is_finite() && v > -1.0 && v <= 0.5 {
        Ok(())
    } else {
        Err(input(name, v, "above -1 and not above 0.5"))
    }
}
