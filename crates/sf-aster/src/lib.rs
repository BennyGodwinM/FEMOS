//! Code_Aster: the ASCII mesh (`.mail`), command file (`.comm`) and `.export`
//! writer, the job status and the reader of the `IMPR_RESU` text listing.
//!
//! **Written from the documentation, never run**: no Code_Aster executable was
//! available. Every command and keyword is listed with its document number in
//! `docs/SOLVERS.md`, "Code_Aster"; whatever could not be confirmed there is
//! marked "unverified without the executable" here and there.
//!
//! Code_Aster has no unit system: the numbers of the model are written as they
//! are and must be consistent.

mod results;
mod status;
mod write;

pub use results::{parse_listing, read_results, Block};
pub use status::{job_status, version};
pub use write::{
    refusals, write, Error, Refusal, Written, BEAM_CHOICES, COMM_FILE, HEXA20_CHOICES, MAIL_FILE,
    MESSAGE_FILE, RESULT_FILE, SHELL_CHOICES, UNSUPPORTED_ELEMENTS,
};
