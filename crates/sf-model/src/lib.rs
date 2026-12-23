//! Stressfield's neutral finite element model and results.
//!
//! `types` and `results` are the contract every other crate builds on.
//! Model logic (coordinate transforms, element topology, validation, mass
//! summary) lives in further modules of this crate.

pub mod assembly;
pub mod coords;
pub mod edit;
mod geometry;
pub mod io;
pub mod mass;
pub mod material;
pub mod results;
pub mod topology;
pub mod types;
pub mod validate;

mod finite;
mod vec3;

#[cfg(test)]
mod testutil;

pub use results::*;
/// Geometry types held in [`Model::geometry`].
pub use sf_geom;
pub use types::*;
