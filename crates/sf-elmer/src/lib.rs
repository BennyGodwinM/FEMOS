//! Stressfield's Elmer translator: the mesh folder and the solver input file
//! (`.sif`) on the way out, VTU results and the console log on the way back.
//!
//! **Written from the documentation, never run**: no ElmerSolver executable was
//! available. Every keyword is listed with its source in `docs/SOLVERS.md`,
//! "Elmer"; whatever could not be confirmed there is marked
//! "unverified without the executable" here and there.

mod results;
mod status;
pub mod vtu;
mod write;

pub use results::{read_results, Step};
pub use status::{eigenvalues, job_status, version};
pub use write::{refusals, write, Error, Refusal, Written, OUTPUT_BASE, UNSUPPORTED_ELEMENTS};
