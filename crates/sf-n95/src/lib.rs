//! NASA NASTRAN-95 (the 1995 COSMIC release) as a translator: a neutral model to
//! a fixed-column deck, and the printed listing back to results.
//!
//! Written from the NASTRAN-95 user's manual and demonstration files (see
//! `docs/SOLVERS.md`); no NASTRAN code is used. No executable was available when
//! this was written, so no deck from this crate has been run.

mod card;
mod listing;
mod status;
mod write;

pub use card::real_field;
pub use listing::{eigenvalues, read_listing, Eigenvalue};
pub use status::job_status;
pub use write::{
    eigen_methods, refusals, write_deck, Options, Refusal, Written, UNSUPPORTED_ELEMENTS,
};

/// What stops a deck being written or a listing being read.
#[derive(Debug)]
pub enum Error {
    /// The model or analysis cannot be written.
    Write(String),
    /// The text is not a NASTRAN-95 listing.
    NotListing,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Write(why) => f.write_str(why),
            Error::NotListing => f.write_str("not a NASTRAN-95 printed listing"),
        }
    }
}

impl std::error::Error for Error {}
