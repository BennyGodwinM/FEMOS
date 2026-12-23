//! The open document: model, results, file path, selection and undo history.

use crate::entity::{self, EntityRef};
use sf_model::{Model, Results};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Reads the model of a native `.sfm` file.
pub fn read_model(path: &Path) -> Result<Model, String> {
    use sf_model::io::IoError;
    sf_model::io::load(path).map_err(|e| match e {
        IoError::Format { found: None, .. } => format!(
            "{e}. This is not a Stressfield model file that this version can read (files saved by early development builds are not supported)"
        ),
        other => other.to_string(),
    })
}

/// Results are kept beside the model, in `<name>.sfm.results`.
pub fn results_path(model_path: &Path) -> PathBuf {
    let mut p = model_path.as_os_str().to_owned();
    p.push(".results");
    PathBuf::from(p)
}

/// Writes the model and its results. With no results, a results file left by an
/// earlier save is removed (only if it really is one).
pub fn write_document(model: &Model, results: &Results, path: &Path) -> Result<(), String> {
    sf_model::io::save(model, path).map_err(|e| e.to_string())?;
    let beside = results_path(path);
    if !results.sets.is_empty() {
        sf_model::io::save_results(results, &beside)
            .map_err(|e| format!("the model was saved but its results were not: {e}"))?;
    } else if beside.exists() && sf_model::io::load_results(&beside).is_ok() {
        std::fs::remove_file(&beside).map_err(|e| format!("cannot remove the old results file {}: {e}", beside.display()))?;
    }
    Ok(())
}

/// Reads the results saved beside a model. A missing file means no results. An
/// unreadable one is copied aside, so that a later save cannot destroy it.
pub fn read_results(model_path: &Path) -> (Results, Option<String>) {
    let beside = results_path(model_path);
    if !beside.exists() {
        return (Results::default(), None);
    }
    match sf_model::io::load_results(&beside) {
        Ok(r) => (r, None),
        Err(e) => {
            let mut bad = beside.as_os_str().to_owned();
            bad.push(".bad");
            let bad = PathBuf::from(bad);
            let kept = match std::fs::copy(&beside, &bad) {
                Ok(_) => format!("a copy was kept as {}", bad.display()),
                Err(c) => format!("it could not be copied aside ({c})"),
            };
            (Results::default(), Some(format!("Saved results were not loaded: {e}; {kept}")))
        }
    }
}

/// The sets and entities that new work goes into (FEMAP "activate").
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Active {
    pub property: Option<u32>,
    pub material: Option<u32>,
    pub load_set: Option<u32>,
    pub constraint_set: Option<u32>,
    pub group: Option<u32>,
    pub output_set: Option<u32>,
}

#[derive(Default, Debug)]
pub struct Selection {
    pub items: BTreeSet<EntityRef>,
    /// Last clicked item; the Entity Editor shows this one.
    pub primary: Option<EntityRef>,
}

impl Selection {
    pub fn contains(&self, r: EntityRef) -> bool {
        self.items.contains(&r)
    }
    pub fn set(&mut self, r: EntityRef) {
        self.items.clear();
        self.items.insert(r);
        self.primary = Some(r);
    }
    pub fn toggle(&mut self, r: EntityRef) {
        if self.items.remove(&r) {
            if self.primary == Some(r) {
                self.primary = self.items.iter().next().copied();
            }
        } else {
            self.items.insert(r);
            self.primary = Some(r);
        }
    }
    pub fn set_many(&mut self, items: impl IntoIterator<Item = EntityRef>) {
        self.items = items.into_iter().collect();
        self.primary = self.items.iter().next().copied();
    }
    pub fn clear(&mut self) {
        self.items.clear();
        self.primary = None;
    }
}

struct Snapshot {
    label: String,
    model: Model,
    revision: u64,
}

pub struct Document {
    pub model: Model,
    pub results: Results,
    pub path: Option<PathBuf>,
    /// The deck an imported, not yet saved, document came from.
    pub source: Option<PathBuf>,
    /// Results were added since the last save (they are outside undo).
    results_unsaved: bool,
    pub selection: Selection,
    /// Entities hidden from view. View state: not undone and not saved.
    pub hidden: BTreeSet<EntityRef>,
    pub active: Active,
    /// Number of undo steps kept.
    pub undo_levels: usize,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    group: Option<u64>,
    revision: u64,
    saved_revision: u64,
    last_revision: u64,
}

impl Default for Document {
    fn default() -> Self {
        Document::new(Model::default(), 50)
    }
}

impl Document {
    pub fn new(model: Model, undo_levels: usize) -> Self {
        let mut d = Document {
            model,
            results: Results::default(),
            path: None,
            source: None,
            results_unsaved: false,
            selection: Selection::default(),
            hidden: BTreeSet::new(),
            active: Active::default(),
            undo_levels,
            undo: Vec::new(),
            redo: Vec::new(),
            group: None,
            revision: 0,
            saved_revision: 0,
            last_revision: 0,
        };
        d.activate_defaults();
        d
    }

    /// Activates the first of each kind of set, so trays are not empty on open.
    pub fn activate_defaults(&mut self) {
        let m = &self.model;
        self.active = Active {
            property: m.properties.keys().next().copied(),
            material: m.materials.keys().next().copied(),
            load_set: m.load_sets.keys().next().copied(),
            constraint_set: m.constraint_sets.keys().next().copied(),
            group: None,
            output_set: (!self.results.sets.is_empty()).then_some(1),
        };
    }

    pub fn dirty(&self) -> bool {
        self.revision != self.saved_revision || self.results_unsaved
    }

    /// Appends output sets read from a solver and activates the first new one.
    pub fn add_results(&mut self, mut results: Results) {
        if results.sets.is_empty() {
            return;
        }
        let first = self.results.sets.len();
        self.results.sets.append(&mut results.sets);
        self.active.output_set = u32::try_from(first + 1).ok();
        self.results_unsaved = true;
    }

    pub fn file_name(&self) -> String {
        match self.path.as_ref().or(self.source.as_ref()) {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()),
            None => "Untitled".into(),
        }
    }

    pub fn mark_saved(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.source = None;
        self.results_unsaved = false;
        self.saved_revision = self.revision;
        self.group = None;
    }

    /// Applies a change to the model as one undo step. Consecutive edits with
    /// the same `group` key (a drag, or typing in one field) merge into one step.
    /// Returns false when nothing changed.
    pub fn edit(&mut self, label: &str, group: Option<u64>, change: impl FnOnce(&mut Model)) -> bool {
        let merge = group.is_some() && group == self.group && !self.undo.is_empty();
        let before = self.model.clone();
        change(&mut self.model);
        if self.model == before {
            return false;
        }
        if !merge {
            self.undo.push(Snapshot { label: label.to_string(), model: before, revision: self.revision });
            let extra = self.undo.len().saturating_sub(self.undo_levels);
            self.undo.drain(..extra);
        }
        self.redo.clear();
        self.group = group;
        self.last_revision += 1;
        self.revision = self.last_revision;
        true
    }

    /// Ends the current merge group.
    pub fn end_group(&mut self) {
        self.group = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns the label of the step undone.
    pub fn undo(&mut self) -> Option<String> {
        let mut s = self.undo.pop()?;
        std::mem::swap(&mut s.model, &mut self.model);
        std::mem::swap(&mut s.revision, &mut self.revision);
        let label = s.label.clone();
        self.redo.push(s);
        self.after_history();
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let mut s = self.redo.pop()?;
        std::mem::swap(&mut s.model, &mut self.model);
        std::mem::swap(&mut s.revision, &mut self.revision);
        let label = s.label.clone();
        self.undo.push(s);
        self.after_history();
        Some(label)
    }

    fn after_history(&mut self) {
        self.group = None;
        self.prune_selection();
    }

    /// Drops selected, hidden and active references to things that no longer exist.
    pub fn prune_selection(&mut self) {
        let gone: Vec<EntityRef> = self.selection.items.iter().copied().filter(|r| !entity::exists(self, *r)).collect();
        for r in gone {
            self.selection.items.remove(&r);
        }
        if self.selection.primary.is_some_and(|r| !entity::exists(self, r)) {
            self.selection.primary = self.selection.items.iter().next().copied();
        }
        let m = &self.model;
        let a = &mut self.active;
        a.property = a.property.filter(|i| m.properties.contains_key(i));
        a.material = a.material.filter(|i| m.materials.contains_key(i));
        a.load_set = a.load_set.filter(|i| m.load_sets.contains_key(i));
        a.constraint_set = a.constraint_set.filter(|i| m.constraint_sets.contains_key(i));
        a.group = a.group.filter(|i| m.groups.contains_key(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::Node;

    fn add(d: &mut Document, id: u32, group: Option<u64>) {
        d.edit("add", group, |m| {
            m.nodes.insert(id, Node { id, ..Node::default() });
        });
    }

    #[test]
    fn undo_and_redo_of_an_edit() {
        let mut d = Document::default();
        assert!(!d.dirty());
        add(&mut d, 1, None);
        assert!(d.dirty() && d.can_undo());
        assert_eq!(d.undo().as_deref(), Some("add"));
        assert!(d.model.nodes.is_empty() && !d.dirty() && d.can_redo());
        d.redo();
        assert!(d.model.nodes.contains_key(&1) && d.dirty());
    }

    #[test]
    fn grouped_edits_are_one_step_and_levels_are_honoured() {
        let mut d = Document::new(Model::default(), 2);
        add(&mut d, 1, Some(7));
        add(&mut d, 2, Some(7));
        d.undo();
        assert!(d.model.nodes.is_empty());
        for i in 1..=5 {
            add(&mut d, i, None);
        }
        assert!(d.undo().is_some() && d.undo().is_some() && d.undo().is_none());
        assert_eq!(d.model.nodes.len(), 3);
    }

    #[test]
    fn an_edit_that_changes_nothing_is_not_recorded() {
        let mut d = Document::default();
        assert!(!d.edit("noop", None, |_| {}));
        assert!(!d.can_undo() && !d.dirty());
    }
}
