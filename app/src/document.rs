//! The open document: model, results, file path, selection and undo history.

use crate::checks::{store, CheckDef};
use crate::entity::{self, EntityRef};
use crate::safeio;
use sf_model::{Model, Results};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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

/// Writes the model, its results and its strength check definitions, keeping
/// `backups` previous versions. All go to temporary files first, so a failure
/// before the final renames leaves the old files as they were. With no results
/// or no checks, a file left by an earlier save is removed (only if it really
/// is one).
pub fn write_document(
    model: &Model,
    results: &Results,
    checks: &[CheckDef],
    path: &Path,
    backups: u32,
) -> Result<(), String> {
    safeio::check_writable(path)?;
    let beside = results_path(path);
    let checks_file = store::path_for(path);
    let staged = safeio::temp_beside(path);
    let staged_results = safeio::temp_beside(&beside);
    let staged_checks = safeio::temp_beside(&checks_file);
    let written = (|| {
        let real_name = |e: sf_model::io::IoError| {
            e.to_string()
                .replace(&*staged.to_string_lossy(), &path.to_string_lossy())
        };
        sf_model::io::save(model, &staged).map_err(real_name)?;
        if !results.sets.is_empty() {
            safeio::check_writable(&beside)?;
            sf_model::io::save_results(results, &staged_results)
                .map_err(|e| format!("cannot write the results: {e}"))?;
        }
        if !checks.is_empty() {
            safeio::check_writable(&checks_file)?;
            safeio::write_atomic(&staged_checks, store::text(checks)?.as_bytes())
                .map_err(|e| format!("cannot write the strength checks: {e}"))?;
        }
        safeio::rotate_backups(path, &[".results", ".checks"], backups).map_err(|e| {
            format!("the previous version could not be backed up, so nothing was saved: {e}")
        })?;
        safeio::commit(&staged, path)?;
        if !results.sets.is_empty() {
            safeio::commit(&staged_results, &beside)
                .map_err(|e| format!("the model was saved but its results were not: {e}"))?;
        } else if beside.exists() && sf_model::io::load_results(&beside).is_ok() {
            std::fs::remove_file(&beside).map_err(|e| {
                format!(
                    "cannot remove the old results file {}: {e}",
                    beside.display()
                )
            })?;
        }
        if !checks.is_empty() {
            safeio::commit(&staged_checks, &checks_file).map_err(|e| {
                format!("the model was saved but its strength checks were not: {e}")
            })?;
        } else if store::load(&checks_file).is_ok_and(|_| checks_file.exists()) {
            std::fs::remove_file(&checks_file).map_err(|e| {
                format!(
                    "cannot remove the old checks file {}: {e}",
                    checks_file.display()
                )
            })?;
        }
        Ok(())
    })();
    if written.is_err() {
        // Best effort: the failure above is what matters.
        let _ = std::fs::remove_file(&staged);
        let _ = std::fs::remove_file(&staged_results);
        let _ = std::fs::remove_file(&staged_checks);
    }
    written
}

/// An unreadable file beside a model is copied aside, so that a later save
/// cannot destroy it. Says what became of it.
fn keep_bad(file: &Path) -> String {
    let bad = safeio::with_suffix(file, ".bad");
    match safeio::copy_atomic(file, &bad) {
        Ok(_) => format!("a copy was kept as {}", bad.display()),
        Err(c) => format!("it could not be copied aside ({c})"),
    }
}

/// Reads the strength checks saved beside a model, as [`read_results`].
pub fn read_checks(model_path: &Path) -> (Vec<CheckDef>, Option<String>) {
    let file = store::path_for(model_path);
    match store::load(&file) {
        Ok(list) => (list, None),
        Err(e) => {
            let kept = keep_bad(&file);
            (
                Vec::new(),
                Some(format!("Strength checks were not loaded: {e}; {kept}")),
            )
        }
    }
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
            let kept = keep_bad(&beside);
            (
                Results::default(),
                Some(format!("Saved results were not loaded: {e}; {kept}")),
            )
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
    checks: Vec<crate::checks::CheckDef>,
    /// Set for the steps that change output sets.
    results: Option<Results>,
    revision: u64,
}

/// Unique across all documents, so a replaced document never repeats a value.
fn next_change() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct Document {
    pub model: Model,
    pub results: Results,
    /// Strength check definitions; saved beside the model and covered by undo.
    pub checks: Vec<crate::checks::CheckDef>,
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
    /// Goes up with every change to the model or results, undo and redo included.
    change: u64,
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
            checks: Vec::new(),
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
            change: next_change(),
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

    /// Whether closing this document would lose something. An imported deck has
    /// no file of its own yet, so with `ask_imported` it counts even unedited.
    pub fn needs_saving(&self, ask_imported: bool) -> bool {
        self.dirty() || (ask_imported && self.path.is_none() && self.source.is_some())
    }

    /// A number that goes up whenever the model or results change. It never
    /// goes back, unlike the undo position that [`Document::dirty`] uses.
    #[allow(clippy::misnamed_getters)] // `change` is meant: unlike `revision` it never goes back
    pub fn revision(&self) -> u64 {
        self.change
    }

    /// To be called after changing `model` or `results` other than through
    /// `edit`, `undo`, `redo` or `add_results`.
    pub fn touch(&mut self) {
        self.change = next_change();
    }

    /// Marks a document brought back from a recovery copy: unsaved and without
    /// a file of its own, so that Save asks where to put it.
    pub fn recovered(&mut self, original: Option<PathBuf>) {
        self.path = None;
        self.source = original;
        self.results_unsaved = true;
        self.touch();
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
        self.touch();
    }

    pub fn file_name(&self) -> String {
        match self.path.as_ref().or(self.source.as_ref()) {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string()),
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
    pub fn edit(
        &mut self,
        label: &str,
        group: Option<u64>,
        change: impl FnOnce(&mut Model),
    ) -> bool {
        let merge = group.is_some() && group == self.group && !self.undo.is_empty();
        let before = self.model.clone();
        change(&mut self.model);
        // Rule groups follow the model, and connections drop what was deleted.
        sf_model::assembly::apply_group_rules(&mut self.model);
        sf_mesh::connect::prune(&mut self.model);
        if self.model == before {
            return false;
        }
        if !merge {
            let checks = self.checks.clone();
            self.undo.push(Snapshot {
                label: label.to_string(),
                model: before,
                checks,
                results: None,
                revision: self.revision,
            });
            let extra = self.undo.len().saturating_sub(self.undo_levels);
            self.undo.drain(..extra);
        }
        self.redo.clear();
        self.group = group;
        self.last_revision += 1;
        self.revision = self.last_revision;
        self.touch();
        true
    }

    /// As [`Document::edit`], for the strength check definitions.
    pub fn edit_checks(
        &mut self,
        label: &str,
        group: Option<u64>,
        change: impl FnOnce(&mut Vec<crate::checks::CheckDef>),
    ) -> bool {
        let merge = group.is_some() && group == self.group && !self.undo.is_empty();
        let before = self.checks.clone();
        change(&mut self.checks);
        if self.checks == before {
            return false;
        }
        if !merge {
            let model = self.model.clone();
            self.undo.push(Snapshot {
                label: label.to_string(),
                results: None,
                model,
                checks: before,
                revision: self.revision,
            });
            let extra = self.undo.len().saturating_sub(self.undo_levels);
            self.undo.drain(..extra);
        }
        self.redo.clear();
        self.group = group;
        self.last_revision += 1;
        self.revision = self.last_revision;
        self.touch();
        true
    }

    /// Results were changed in place (derived sets); they need saving.
    pub fn results_changed(&mut self) {
        self.results_unsaved = true;
        self.touch();
    }

    /// As [`Document::edit`], for the output sets (renaming, deleting and
    /// calculating), so that they can be undone.
    pub fn edit_results<T>(
        &mut self,
        label: &str,
        change: impl FnOnce(&mut Results) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = self.results.clone();
        let out = match change(&mut self.results) {
            Ok(out) => out,
            Err(e) => {
                self.results = before;
                return Err(e);
            }
        };
        if self.results == before {
            return Ok(out);
        }
        self.undo.push(Snapshot {
            label: label.to_string(),
            model: self.model.clone(),
            checks: self.checks.clone(),
            results: Some(before),
            revision: self.revision,
        });
        let extra = self.undo.len().saturating_sub(self.undo_levels);
        self.undo.drain(..extra);
        self.redo.clear();
        self.group = None;
        self.results_changed();
        // An active set that no longer exists gives way to the last one.
        let sets = u32::try_from(self.results.sets.len()).unwrap_or(u32::MAX);
        self.active.output_set = self
            .active
            .output_set
            .map(|i| i.min(sets))
            .filter(|i| *i > 0);
        Ok(out)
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
        std::mem::swap(&mut s.checks, &mut self.checks);
        if let Some(r) = s.results.as_mut() {
            std::mem::swap(r, &mut self.results);
            self.results_unsaved = true;
        }
        std::mem::swap(&mut s.revision, &mut self.revision);
        let label = s.label.clone();
        self.redo.push(s);
        self.after_history();
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let mut s = self.redo.pop()?;
        std::mem::swap(&mut s.model, &mut self.model);
        std::mem::swap(&mut s.checks, &mut self.checks);
        if let Some(r) = s.results.as_mut() {
            std::mem::swap(r, &mut self.results);
            self.results_unsaved = true;
        }
        std::mem::swap(&mut s.revision, &mut self.revision);
        let label = s.label.clone();
        self.undo.push(s);
        self.after_history();
        Some(label)
    }

    fn after_history(&mut self) {
        self.group = None;
        self.touch();
        self.prune_selection();
    }

    /// Drops selected, hidden and active references to things that no longer exist.
    pub fn prune_selection(&mut self) {
        let gone: Vec<EntityRef> = self
            .selection
            .items
            .iter()
            .copied()
            .filter(|r| !entity::exists(self, *r))
            .collect();
        for r in gone {
            self.selection.items.remove(&r);
        }
        if self
            .selection
            .primary
            .is_some_and(|r| !entity::exists(self, r))
        {
            self.selection.primary = self.selection.items.iter().next().copied();
        }
        let m = &self.model;
        let a = &mut self.active;
        a.property = a.property.filter(|i| m.properties.contains_key(i));
        a.material = a.material.filter(|i| m.materials.contains_key(i));
        a.load_set = a.load_set.filter(|i| m.load_sets.contains_key(i));
        a.constraint_set = a
            .constraint_set
            .filter(|i| m.constraint_sets.contains_key(i));
        a.group = a.group.filter(|i| m.groups.contains_key(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_model::Node;

    fn add(d: &mut Document, id: u32, group: Option<u64>) {
        d.edit("add", group, |m| {
            m.nodes.insert(
                id,
                Node {
                    id,
                    ..Node::default()
                },
            );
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
    fn every_change_raises_the_revision() {
        let mut d = Document::default();
        let mut last = d.revision();
        let mut rose = |d: &Document| {
            let up = d.revision() > last;
            last = d.revision();
            up
        };
        add(&mut d, 1, Some(3));
        assert!(rose(&d));
        add(&mut d, 2, Some(3));
        assert!(rose(&d), "a merged edit");
        d.undo();
        assert!(rose(&d), "undo");
        d.redo();
        assert!(rose(&d), "redo");
        d.edit("noop", None, |_| {});
        assert!(!rose(&d));
        d.add_results(crate::demo::sample_results(&crate::demo::model()));
        assert!(rose(&d), "results");
        assert!(
            Document::default().revision() > d.revision(),
            "a new document"
        );
    }

    #[test]
    fn a_save_that_fails_leaves_the_old_file_and_keeps_backups() {
        let dir = crate::safeio::test_dir::TestDir::new("save");
        let path = dir.path("m.sfm");
        let mut model = crate::demo::model();
        let none = Results::default();
        assert_eq!(
            write_document(&Model::default(), &none, &[], &path, 1),
            Ok(())
        );
        assert_eq!(write_document(&model, &none, &[], &path, 1), Ok(()));
        assert_eq!(
            read_model(&crate::safeio::backup_path(&path, 1)),
            Ok(Model::default())
        );
        // A number the format cannot hold stops the save before anything moves.
        if let Some(n) = model.nodes.values_mut().next() {
            n.xyz[0] = f64::NAN;
        }
        assert!(write_document(&model, &none, &[], &path, 1).is_err_and(|e| e.contains("m.sfm:")));
        assert_eq!(read_model(&path), Ok(crate::demo::model()));
        assert_eq!(dir.names(), ["m.sfm", "m.sfm.bak"]);
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut p = meta.permissions();
            p.set_readonly(true);
            let _ = std::fs::set_permissions(&path, p);
        }
        assert!(write_document(&Model::default(), &none, &[], &path, 1)
            .is_err_and(|e| e.contains("read-only")));
        assert_eq!(read_model(&path), Ok(crate::demo::model()));
    }

    #[test]
    fn checks_are_saved_backed_up_and_recovered_with_the_model() {
        use crate::checks::{CheckDef, CheckType};
        let dir = crate::safeio::test_dir::TestDir::new("save-checks");
        let path = dir.path("m.sfm");
        let (model, none) = (crate::demo::model(), Results::default());
        let first = vec![CheckDef::new(1, CheckType::Isotropic)];
        let second = vec![CheckDef::new(2, CheckType::Buckling)];
        assert_eq!(write_document(&model, &none, &first, &path, 1), Ok(()));
        assert_eq!(write_document(&model, &none, &second, &path, 1), Ok(()));
        assert_eq!(read_checks(&path), (second.clone(), None));
        assert_eq!(
            read_checks(&crate::safeio::backup_path(&path, 1)),
            (first, None)
        );
        assert_eq!(write_document(&model, &none, &[], &path, 1), Ok(()));
        assert!(!dir.path("m.sfm.checks").exists());

        std::fs::write(dir.path("m.sfm.checks"), "{ torn").unwrap();
        let (list, warning) = read_checks(&path);
        assert!(list.is_empty() && warning.is_some_and(|w| w.contains("m.sfm.checks.bad")));
        assert_eq!(write_document(&model, &none, &[], &path, 0), Ok(()));
        assert!(
            dir.path("m.sfm.checks").exists(),
            "a file that is not a checks file is left alone"
        );

        // The recovery copy of an edit that only touched the checks.
        let recovery_dir = dir.path("recovery");
        let mut r = crate::recovery::Recovery::start(recovery_dir.clone()).unwrap();
        let mut doc = Document::new(model, 5);
        assert!(doc.edit_checks("add", None, |c| c.extend(second.clone())));
        assert!(doc.dirty());
        r.write_now(&doc).unwrap();
        r.close(false);
        let mut next = crate::recovery::Recovery::start(recovery_dir).unwrap();
        next.scan();
        let id = next.orphans[0].id.clone();
        let (back, warning) = next.read(&id, 5).unwrap();
        assert_eq!((back.checks, warning), (second, None));
        next.close(true);
    }

    #[test]
    fn an_unedited_import_needs_saving_unless_told_otherwise() {
        let mut d = Document::new(crate::demo::model(), 5);
        assert!(!d.needs_saving(true), "a new document");
        d.source = Some(PathBuf::from("wing.bdf"));
        assert!(!d.dirty() && d.needs_saving(true) && !d.needs_saving(false));
        d.add_results(crate::demo::sample_results(&d.model));
        assert!(d.needs_saving(false), "results are a change");
        d.mark_saved(PathBuf::from("wing.sfm"));
        assert!(!d.needs_saving(true));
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
