//! Deleting with dependency handling.

use crate::{invalid, Report, Result};
use sf_model::{edit, Id, Model};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DeleteOptions {
    /// Also delete what depends on the deleted entities, instead of refusing.
    pub cascade: bool,
    /// Delete the nodes of deleted elements that nothing else then uses.
    pub orphan_nodes: bool,
}

/// Deletes elements, then nodes. Without `cascade` nothing is deleted if
/// anything still uses one of them; the message names the users.
pub fn delete(
    model: &mut Model,
    nodes: &[Id],
    elements: &[Id],
    opts: DeleteOptions,
) -> Result<Report> {
    let gone: BTreeSet<Id> = elements
        .iter()
        .copied()
        .filter(|e| model.elements.contains_key(e))
        .collect();
    let listed: Vec<Id> = nodes
        .iter()
        .copied()
        .filter(|n| model.nodes.contains_key(n))
        .collect();
    if gone.is_empty() && listed.is_empty() {
        return invalid("nothing to delete");
    }
    let mut work = model.clone();
    let candidates: BTreeSet<Id> = gone
        .iter()
        .filter_map(|e| work.elements.get(e))
        .flat_map(|e| e.nodes.iter().copied())
        .collect();
    let ids: Vec<Id> = gone.iter().copied().collect();
    let mut report = Report::default();
    if let Err(e) = edit::delete_elements(&mut work, &ids, opts.cascade) {
        return invalid(format!(
            "the elements are {e}; delete with dependents to remove those too"
        ));
    }
    if let Err(e) = edit::delete_nodes(&mut work, &listed, opts.cascade) {
        return invalid(format!(
            "the nodes are {e}; delete with dependents to remove those too"
        ));
    }
    if opts.orphan_nodes {
        let unused: BTreeSet<Id> = crate::check::unreferenced(&work)
            .nodes
            .into_iter()
            .collect();
        let orphans: Vec<Id> = candidates
            .into_iter()
            .filter(|n| unused.contains(n))
            .collect();
        if edit::delete_nodes(&mut work, &orphans, false).is_err() {
            report.warn("Some nodes left over are still referred to and were kept.");
        }
    }
    report.deleted_elements = model
        .elements
        .keys()
        .copied()
        .filter(|e| !work.elements.contains_key(e))
        .collect();
    report.deleted_nodes = model
        .nodes
        .keys()
        .copied()
        .filter(|n| !work.nodes.contains_key(n))
        .collect();
    let unused = crate::check::unreferenced(&work);
    if !unused.nodes.is_empty() {
        report.warn(format!(
            "{} node(s) are now used by nothing.",
            unused.nodes.len()
        ));
    }
    *model = work;
    Ok(report)
}
