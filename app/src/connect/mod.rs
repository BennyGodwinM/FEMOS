//! Connections as the solvers see them: see `sf_mesh::connect::realise`.

use sf_mesh::connect::{realise, Target};
use sf_model::Model;
use std::borrow::Cow;

fn target(solver: &str) -> Target {
    if solver.to_ascii_lowercase().contains("calculix") {
        Target::CalculiX
    } else {
        Target::Nastran
    }
}

/// The model to write a deck for `solver` from, and what the user should be
/// told about how its connections were written.
pub fn prepared<'a>(model: &'a Model, solver: &str) -> (Cow<'a, Model>, Vec<String>) {
    match realise(model, target(solver)) {
        Some((made, notes)) => (Cow::Owned(made), notes),
        None => (Cow::Borrowed(model), Vec::new()),
    }
}
