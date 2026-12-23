//! Stressfield's neutral finite element model and results.
//!
//! `types` and `results` are the contract every other crate builds on.
//! Model logic (coordinate transforms, element topology, validation, mass
//! summary) lives in further modules of this crate.

pub mod results;
pub mod types;

pub use results::*;
pub use types::*;
