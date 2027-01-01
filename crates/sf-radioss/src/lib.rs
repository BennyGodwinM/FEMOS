//! FEMOS's translator for OpenRadioss and its community fork OpenCourant: the
//! Starter and Engine input files on the way out, the animation files (turned
//! into VTK by the solver's own `anim_to_vtk`) and the console text on the way
//! back. It runs FEMOS's direct transient analysis by explicit integration.
//!
//! The cards of `/CLOAD`, `/PLOAD`, `/GRAV` and `/DAMP` follow the format
//! descriptions that ship with the solver (`hm_cfg_files/config/CFG`); the
//! others were written from the Radioss input format as remembered and kept
//! as the Starter of OpenCourant (build of 2026-10-11) accepts them.
//! `docs/SOLVERS.md`, "OpenRadioss / OpenCourant", lists what was run.

mod results;
mod status;
pub mod vtk;
mod write;

pub use results::read_results;
pub use status::job_status;
pub use write::{
    refusals, write, Error, Refusal, Written, ENGINE_FILE, ROOT, STARTER_FILE, UNSUPPORTED_ELEMENTS,
};
