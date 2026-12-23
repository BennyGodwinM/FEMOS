use std::fmt;
use std::path::PathBuf;

/// Why a job could not be set up.
#[derive(Debug)]
pub enum Error {
    /// No solver is registered under this key.
    UnknownSolver(String),
    /// The deck cannot be written.
    Deck(String),
    /// A file or folder operation failed.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnknownSolver(key) => write!(f, "no solver is registered as \"{key}\""),
            Error::Deck(message) => write!(f, "cannot write the deck: {message}"),
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
