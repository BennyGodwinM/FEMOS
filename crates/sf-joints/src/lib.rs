//! Joint strength calculations: fastener flexibility, fastener and hole checks,
//! bolt-group load distribution and adhesive bonded joints.
//!
//! The crate is unit-agnostic: no conversions are made anywhere, so give every
//! quantity in one consistent system (for example N, mm, MPa). "Per unit width"
//! loads are force/length.
//!
//! Every factor, exponent and empirical constant is an input; the `Default`
//! values are documented where they are declared. Results carry their
//! intermediate values so that a report can show the working. The theory,
//! assumptions and sources are written up in `docs/theory/joints.md`.

pub mod boltgroup;
pub mod bonded;
pub mod fastener;
pub mod flexibility;
pub mod hole;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Error returned for input that cannot be analysed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JointError {
    /// A single input value is out of range.
    Input {
        name: String,
        value: f64,
        requirement: String,
    },
    /// The inputs are individually valid but cannot be solved together.
    Unsolvable(String),
}

impl fmt::Display for JointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JointError::Input {
                name,
                value,
                requirement,
            } => write!(
                f,
                "invalid input: {name} = {value}, it must be {requirement}"
            ),
            JointError::Unsolvable(why) => write!(f, "cannot be solved: {why}"),
        }
    }
}

impl std::error::Error for JointError {}

fn input(name: &str, value: f64, requirement: &str) -> JointError {
    JointError::Input {
        name: name.to_string(),
        value,
        requirement: requirement.to_string(),
    }
}

pub(crate) fn positive(name: &str, v: f64) -> Result<(), JointError> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        Err(input(name, v, "finite and greater than zero"))
    }
}

pub(crate) fn non_negative(name: &str, v: f64) -> Result<(), JointError> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        Err(input(name, v, "finite and not negative"))
    }
}

pub(crate) fn finite(name: &str, v: f64) -> Result<(), JointError> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(input(name, v, "finite"))
    }
}

pub(crate) fn poisson(name: &str, v: f64) -> Result<(), JointError> {
    if v.is_finite() && v > -1.0 && v < 0.5 + 1e-12 {
        Ok(())
    } else {
        Err(input(name, v, "between -1 and 0.5"))
    }
}

/// Load factors applied to applied loads before comparing with allowables.
///
/// Default: both 1.0, so nothing is factored unless the user asks for it.
/// Typical aircraft values are a factor of safety of 1.5 (ultimate) and a
/// fitting factor of 1.15.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Factors {
    pub safety: f64,
    pub fitting: f64,
}

impl Default for Factors {
    fn default() -> Self {
        Factors {
            safety: 1.0,
            fitting: 1.0,
        }
    }
}

impl Factors {
    /// The combined multiplier `safety * fitting`.
    pub fn total(&self) -> Result<f64, JointError> {
        positive("factor of safety", self.safety)?;
        positive("fitting factor", self.fitting)?;
        Ok(self.safety * self.fitting)
    }
}

/// Margin of safety `allowable / factored - 1`; `None` when nothing is applied.
pub(crate) fn margin(allowable: f64, factored: f64) -> Option<f64> {
    (factored > 0.0).then(|| allowable / factored - 1.0)
}

/// Strength ratio `s` of the interaction equation `(s r1)^m + (s r2)^n = 1`,
/// where `r1`, `r2` are (non-negative) load ratios and `m`, `n` the exponents.
///
/// Solved by bisection, which is exact to machine precision for equal and
/// unequal exponents alike. Returns `None` when both ratios are zero.
pub fn strength_ratio(r1: f64, r2: f64, m: f64, n: f64) -> Result<Option<f64>, JointError> {
    non_negative("first load ratio", r1)?;
    non_negative("second load ratio", r2)?;
    positive("first interaction exponent", m)?;
    positive("second interaction exponent", n)?;
    if r1 == 0.0 && r2 == 0.0 {
        return Ok(None);
    }
    // At s = 1/max(r) one term alone is 1, so the root is not above it.
    let mut lo = 0.0;
    let mut hi = 1.0 / r1.max(r2);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if (mid * r1).powf(m) + (mid * r2).powf(n) > 1.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(Some(0.5 * (lo + hi)))
}
