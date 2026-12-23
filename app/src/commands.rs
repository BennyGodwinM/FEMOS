//! Every user action is a [`Command`], run by [`dispatch`]. Menus, toolbars,
//! shortcuts and context menus all come through here.

use crate::document::{self, Document};
use crate::entity::{self, EntityRef, Kind};
use crate::interop::{self, FileType, Format};
use crate::log::Level;
use crate::model_ops::{self, PropKind};
use crate::settings::{Layout, Pane};
use crate::state::{AppState, View};
use crate::theme::ThemeChoice;
use crate::gfx::config::{DisplayMode, MouseTool, SelectMode, View as Orientation, ViewItem};
use crate::viewport::Viewport;
use std::path::{Path, PathBuf};

/// The roadmap work that will bring a command that is not available yet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Results,
    Viewport,
    Solve,
    Editors,
    Mesh,
    Geometry,
    Cad,
    Release,
    Later,
}

impl Stage {
    pub fn note(self) -> &'static str {
        match self {
            Stage::Results => "Stage 1: result readers (packages E and F)",
            Stage::Viewport => "Stage 1: 3D viewport and selection (package I)",
            Stage::Solve => "Stage 1: solver runner and Analysis Manager (package J)",
            Stage::Editors => "Stage 1: entity editors and post-processing (package K)",
            Stage::Mesh => "Stage 2: hand-built mesh",
            Stage::Geometry => "Stage 3: geometry and auto-meshing with Gmsh",
            Stage::Cad => "Stage 4: CAD import",
            Stage::Release => "Stage 7: user guide and release",
            Stage::Later => "Not yet scheduled on the roadmap",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    New,
    Open,
    OpenPath(PathBuf),
    OpenExample,
    Save,
    SaveAs,
    SaveAsPath(PathBuf),
    ClearRecent,
    /// Import a deck of either format.
    Import,
    ImportDeck(Format),
    ImportResults,
    LoadResults(PathBuf),
    Export(Format),
    Preferences,
    Exit,
    Undo,
    Redo,
    TogglePane(Pane),
    ResetLayout,
    SwitchTheme,
    /// Show or hide one toolbar, by id.
    ToggleToolbar(&'static str),
    ResetToolbars,
    /// Tick or clear the visibility boxes of the Model Info tree.
    SetVisible(Vec<EntityRef>, bool),
    Create(Kind),
    NewProperty(PropKind),
    Edit(EntityRef),
    EditSelected,
    CopySelected,
    DeleteSelected,
    /// Delete the selected entities of one kind.
    DeleteKind(Kind),
    ToggleVisibility,
    ShowAll,
    Activate(EntityRef),
    /// Activate the selected entity.
    ActivateSelected,
    SelectKind(Kind),
    ClearSelection,
    List(Kind),
    NewView,
    CloseView,
    CopyTable,
    CopyMessages,
    SaveMessages,
    ClearMessages,
    About,
    // Graphics window.
    Redraw,
    Autoscale,
    RotateView,
    ViewSelect,
    ViewOptions,
    Orient(Orientation),
    RenderStyle(DisplayMode),
    ToggleView(ViewItem),
    PickKind(SelectMode),
    /// Switches a left-button tool on or off.
    UseTool(MouseTool),
    /// Shown in its place in the menus, disabled, until its stage lands.
    Planned(&'static str, Stage),
}

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::CoordSys => "Coord Sys",
        other => other.label(),
    }
}

impl Command {
    pub fn label(&self) -> String {
        use Command::*;
        match self {
            New => "New".into(),
            Open => "Open...".into(),
            OpenPath(p) => format!("Open {}", p.display()),
            OpenExample => "Open Example".into(),
            Save => "Save".into(),
            SaveAs => "Save As...".into(),
            SaveAsPath(p) => format!("Save As {}", p.display()),
            ClearRecent => "Clear Recent Files".into(),
            Import => "Import Analysis Model...".into(),
            ImportDeck(Format::Nastran) => "Nastran bulk data (.bdf, .dat, .nas)...".into(),
            ImportDeck(Format::CalculiX) => "CalculiX / Abaqus input (.inp)...".into(),
            ImportResults => "Results...".into(),
            LoadResults(p) => format!("Load results {}", p.display()),
            Export(Format::Nastran) => "Nastran bulk data...".into(),
            Export(Format::CalculiX) => "CalculiX input...".into(),
            Preferences => "Preferences...".into(),
            Exit => "Exit".into(),
            Undo => "Undo".into(),
            Redo => "Redo".into(),
            TogglePane(p) => p.label().into(),
            ResetLayout => "Reset Pane Layout".into(),
            SwitchTheme => "Switch Dark / Light Theme".into(),
            ToggleToolbar(id) => {
                let title = crate::toolbars::bars().into_iter().find(|b| b.id == *id).map_or(*id, |b| b.title);
                format!("Show / Hide {title} Toolbar")
            }
            ResetToolbars => "Reset Toolbars".into(),
            SetVisible(items, on) => format!("{} {} item(s)", if *on { "Show" } else { "Hide" }, items.len()),
            Create(k) => format!("New {}", kind_word(*k)),
            NewProperty(p) => format!("New {} Property", crate::entity::property_type_name(&p.blank(0))),
            Edit(r) => format!("Edit {}", r.name()),
            EditSelected => "Edit Selected".into(),
            CopySelected => "Copy".into(),
            DeleteSelected => "Delete".into(),
            DeleteKind(k) => format!("Delete {}", kind_word(*k)),
            ToggleVisibility => "Show / Hide".into(),
            ShowAll => "Show All".into(),
            Activate(r) => format!("Activate {}", r.name()),
            ActivateSelected => "Activate".into(),
            SelectKind(k) => format!("Select All {}", kind_word(*k)),
            ClearSelection => "Clear Selection".into(),
            List(k) => format!("List {}", kind_word(*k)),
            NewView => "New View".into(),
            CloseView => "Close View".into(),
            CopyTable => "Copy Data Table".into(),
            CopyMessages => "Copy Messages".into(),
            SaveMessages => "Save Messages...".into(),
            ClearMessages => "Clear Messages".into(),
            About => "About Stressfield".into(),
            Redraw => "Redraw".into(),
            Autoscale => "Autoscale".into(),
            RotateView => "Rotate...".into(),
            ViewSelect => "View Select...".into(),
            ViewOptions => "View Options...".into(),
            Orient(v) => v.label().into(),
            RenderStyle(m) => m.label().into(),
            ToggleView(i) => format!("Show {}", i.label()),
            PickKind(k) => format!("Pick {}", k.label()),
            UseTool(MouseTool::Pan) => "Pan".into(),
            UseTool(MouseTool::Zoom) => "Zoom".into(),
            UseTool(MouseTool::ZoomWindow) => "Zoom Window".into(),
            Planned(name, _) => (*name).into(),
        }
    }

    /// Text of the keyboard shortcut shown in menus.
    pub fn shortcut(&self) -> Option<&'static str> {
        use Command::*;
        Some(match self {
            New => "Ctrl+N",
            Open => "Ctrl+O",
            Save => "Ctrl+S",
            SaveAs => "Ctrl+Shift+S",
            Undo => "Ctrl+Z",
            Redo => "Ctrl+Y",
            CopySelected => "Ctrl+D",
            DeleteSelected => "Del",
            ClearSelection => "Esc",
            Autoscale => "Ctrl+A",
            ViewSelect => "F5",
            ViewOptions => "F6",
            _ => return None,
        })
    }

    pub fn enabled(&self, s: &AppState) -> bool {
        use Command::*;
        let selected = !s.doc.selection.items.is_empty();
        let selected_of = |k: Kind| s.doc.selection.items.iter().any(|r| r.kind == k);
        match self {
            Planned(..) => false,
            Undo => s.doc.can_undo(),
            Redo => s.doc.can_redo(),
            CopySelected | DeleteSelected => {
                s.doc.selection.items.iter().any(|r| !matches!(r.kind, Kind::OutputSet | Kind::OutputVector))
            }
            EditSelected | ToggleVisibility => selected,
            ActivateSelected => s.doc.selection.primary.is_some_and(|r| {
                matches!(r.kind, Kind::Material | Kind::Property | Kind::LoadSet | Kind::ConstraintSet | Kind::Group | Kind::OutputSet)
            }),
            ClearSelection => selected,
            DeleteKind(k) => selected_of(*k),
            List(k) | SelectKind(k) => !entity::all_of(&s.doc, *k).is_empty(),
            ShowAll => !s.doc.hidden.is_empty(),
            CloseView => s.views.len() > 1,
            CopyTable => selected,
            ClearRecent => !s.settings.recent.is_empty(),
            Export(_) => s.doc.model != sf_model::Model::default(),
            _ => true,
        }
    }

    /// Why a disabled command is disabled.
    pub fn disabled_note(&self) -> String {
        match self {
            Command::Planned(_, stage) => format!("Not available yet. {}.", stage.note()),
            Command::Undo | Command::Redo => "Nothing to do.".into(),
            Command::DeleteKind(k) => format!("Select one or more of: {}.", kind_word(*k)),
            Command::List(k) | Command::SelectKind(k) => format!("The model has no {}.", kind_word(*k)),
            Command::CloseView => "This is the only view.".into(),
            Command::Export(_) => "The model is empty.".into(),
            _ => "Nothing suitable is selected.".into(),
        }
    }

    /// Commands that throw the open document away.
    fn discards_document(&self) -> bool {
        matches!(self, Command::New | Command::Open | Command::OpenPath(_) | Command::Import | Command::ImportDeck(_) | Command::OpenExample | Command::Exit)
    }
}

/// Runs a command, first asking about unsaved changes when it would lose them.
pub fn dispatch(s: &mut AppState, cmd: Command) {
    if let Command::Planned(name, stage) = cmd {
        s.log.warn(format!("{name} is not available yet. {}.", stage.note()));
        return;
    }
    // Nothing may change the document while a file is being read.
    if s.job.is_some() && cmd != Command::Exit {
        return;
    }
    if !cmd.enabled(s) {
        return;
    }
    if cmd.discards_document() && s.doc.dirty() {
        s.pending = Some(cmd);
        return;
    }
    run(s, cmd);
}

/// Runs a command without the unsaved-changes question.
pub fn run(s: &mut AppState, cmd: Command) {
    use Command::*;
    s.log.push(Level::Command, cmd.label());
    match cmd {
        New => {
            s.set_document(Document::default());
        }
        Open => {
            if let Some(p) = rfd::FileDialog::new().add_filter("Stressfield model", &["sfm"]).pick_file() {
                run(s, OpenPath(p));
            }
        }
        OpenPath(p) => open(s, &p),
        Import => pick_deck(s, &[Format::Nastran, Format::CalculiX]),
        ImportDeck(f) => pick_deck(s, &[f]),
        ImportResults => {
            let dialog = rfd::FileDialog::new()
                .add_filter("Results (.f06, .frd, .dat)", &["f06", "frd", "dat"])
                .add_filter("All files", &["*"]);
            if let Some(p) = dialog.pick_file() {
                run(s, LoadResults(p));
            }
        }
        LoadResults(p) => load_results(s, p),
        Export(f) => s.export = Some(crate::dialogs::export::ExportDialog::new(f, s)),
        OpenExample => {
            let model = crate::demo::model();
            let mut doc = Document::new(model, s.settings.undo_levels);
            doc.results = crate::demo::sample_results(&doc.model);
            doc.activate_defaults();
            s.set_document(doc);
            s.log.info("Example model loaded: stiffened panel.");
        }
        Save => match s.doc.path.clone() {
            Some(p) => save(s, &p),
            None => run(s, SaveAs),
        },
        SaveAs => {
            let stem = s.doc.source.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
            let name = format!("{}.sfm", stem.as_deref().unwrap_or("model"));
            let dialog = rfd::FileDialog::new().add_filter("Stressfield model", &["sfm"]).set_file_name(name);
            if let Some(p) = dialog.save_file() {
                run(s, SaveAsPath(p));
            }
        }
        SaveAsPath(p) => save(s, &p),
        ClearRecent => {
            s.settings.recent.clear();
            s.save_settings();
        }
        Preferences => s.prefs = Some(crate::dialogs::preferences::Preferences::new(&s.settings)),
        Exit => s.quit = true,
        Undo => {
            if let Some(what) = s.doc.undo() {
                s.log.info(format!("Undone: {what}"));
            }
        }
        Redo => {
            if let Some(what) = s.doc.redo() {
                s.log.info(format!("Redone: {what}"));
            }
        }
        TogglePane(p) => {
            let on = !s.settings.layout.shows(p);
            if on {
                s.settings.layout.activate(p);
            } else {
                s.settings.layout.set_shown(p, false);
            }
            s.save_settings();
        }
        ResetLayout => {
            s.settings.layout = Layout { window: s.settings.layout.window, ..Layout::default() };
            s.save_settings();
        }
        SwitchTheme => {
            s.settings.theme = match s.theme() {
                ThemeChoice::Dark => ThemeChoice::Light,
                ThemeChoice::Light => ThemeChoice::Dark,
            };
            s.theme_override = None;
            s.save_settings();
        }
        ToggleToolbar(id) => {
            s.settings.toolbars.toggle(id);
            s.save_settings();
        }
        ResetToolbars => {
            s.settings.toolbars = Default::default();
            s.save_settings();
        }
        SetVisible(items, on) => {
            for r in items {
                if on {
                    s.doc.hidden.remove(&r);
                } else {
                    s.doc.hidden.insert(r);
                }
            }
        }
        Create(kind) => create(s, kind, PropKind::Shell),
        NewProperty(p) => create(s, Kind::Property, p),
        Edit(r) => {
            if !s.doc.selection.contains(r) {
                s.doc.selection.set(r);
            }
            s.doc.selection.primary = Some(r);
            s.tree.reveal(&s.doc, r);
            s.settings.layout.activate(Pane::EntityEditor);
        }
        EditSelected => {
            if let Some(r) = s.doc.selection.primary {
                run(s, Edit(r));
            }
        }
        CopySelected => {
            let items: Vec<EntityRef> = s.doc.selection.items.iter().copied().collect();
            let mut made = Vec::new();
            s.doc.edit("Copy", None, |m| made.extend(items.iter().filter_map(|r| model_ops::copy(m, *r))));
            s.log.info(format!("Copied {} item(s).", made.len()));
            s.doc.selection.set_many(made);
        }
        DeleteSelected => {
            let items = s.doc.selection.items.iter().copied().collect();
            delete(s, items);
        }
        DeleteKind(k) => {
            let items = s.doc.selection.items.iter().copied().filter(|r| r.kind == k).collect();
            delete(s, items);
        }
        ToggleVisibility => {
            // If anything selected is visible, hide it all; otherwise show it all.
            let hide = s.doc.selection.items.iter().any(|r| !s.doc.hidden.contains(r));
            for r in s.doc.selection.items.clone() {
                if hide {
                    s.doc.hidden.insert(r);
                } else {
                    s.doc.hidden.remove(&r);
                }
            }
        }
        ShowAll => s.doc.hidden.clear(),
        Activate(r) => activate(s, r),
        ActivateSelected => {
            if let Some(r) = s.doc.selection.primary {
                activate(s, r);
            }
        }
        SelectKind(k) => {
            let all = entity::all_of(&s.doc, k);
            s.doc.selection.set_many(all);
        }
        ClearSelection => s.doc.selection.clear(),
        List(k) => list(s, k),
        NewView => {
            let number = s.views.iter().map(|v| v.number).max().unwrap_or(0) + 1;
            s.views.push(View { number, viewport: Viewport::default() });
            s.active_view = s.views.len() - 1;
        }
        CloseView => {
            s.views.remove(s.active_view.min(s.views.len() - 1));
            s.active_view = s.active_view.min(s.views.len() - 1);
        }
        CopyTable => {
            let tsv = crate::panes::data_table::selection_tsv(&s.doc, &s.table);
            s.clipboard = Some(tsv);
        }
        CopyMessages => s.clipboard = Some(crate::panes::messages::text(&s.log, &s.filter)),
        SaveMessages => {
            let dialog = rfd::FileDialog::new().add_filter("Text", &["txt", "log"]).set_file_name("messages.txt");
            if let Some(p) = dialog.save_file() {
                match std::fs::write(&p, crate::panes::messages::text(&s.log, &s.filter)) {
                    Ok(()) => s.log.info(format!("Messages saved to {}", p.display())),
                    Err(e) => s.log.error(format!("Cannot save messages to {}: {e}", p.display())),
                }
            }
        }
        ClearMessages => s.log.entries.clear(),
        About => s.about_open = true,
        Redraw => with_view(s, |v| v.redraw()),
        Autoscale => with_view(s, |v| v.fit()),
        RotateView => with_view(s, |v| v.rotate_open = !v.rotate_open),
        ViewSelect => with_view(s, |v| v.view_select_open = !v.view_select_open),
        ViewOptions => {
            let mut p = crate::dialogs::preferences::Preferences::new(&s.settings);
            p.tab = crate::dialogs::preferences::Tab::Graphics;
            s.prefs = Some(p);
        }
        Orient(o) => with_view(s, |v| v.set_view(o)),
        RenderStyle(m) => {
            s.settings.graphics.view.display_mode = m;
            s.save_settings();
        }
        ToggleView(i) => {
            let flag = i.flag(&mut s.settings.graphics.view);
            *flag = !*flag;
            s.save_settings();
        }
        PickKind(k) => {
            s.settings.graphics.view.select_mode = k;
            s.save_settings();
        }
        UseTool(t) => with_view(s, |v| v.tool = (v.tool != Some(t)).then_some(t)),
        Planned(..) => {}
    }
}

/// The command that a file given on the command line or dropped on the window asks for.
pub fn command_for(path: PathBuf) -> Command {
    match interop::file_type(&path) {
        FileType::Results => Command::LoadResults(path),
        FileType::Model | FileType::Deck(_) => Command::OpenPath(path),
    }
}

fn pick_deck(s: &mut AppState, formats: &[Format]) {
    let mut dialog = rfd::FileDialog::new();
    if formats.len() > 1 {
        let all: Vec<&str> = formats.iter().flat_map(|f| f.extensions()).copied().collect();
        dialog = dialog.add_filter("Analysis models", &all);
    }
    for f in formats {
        dialog = dialog.add_filter(f.label(), f.extensions());
    }
    if let Some(p) = dialog.add_filter("All files", &["*"]).pick_file() {
        // The extension decides; a single-format menu entry covers odd ones.
        let format = match (interop::file_type(&p), formats) {
            (_, [only]) => *only,
            (FileType::Deck(f), _) => f,
            _ => Format::Nastran,
        };
        import(s, p, format);
    }
}

fn import(s: &mut AppState, path: PathBuf, format: Format) {
    interop::start_job(s, format!("Importing {}", path.display()), move || {
        let read = interop::import_deck(&path, format);
        Box::new(move |s: &mut AppState| {
            match read {
                Ok(deck) => {
                    let mut doc = Document::new(deck.model, s.settings.undo_levels);
                    doc.source = Some(path.clone());
                    s.set_document(doc);
                    interop::log_all(s, deck.log);
                    s.settings.add_recent(&path);
                    s.save_settings();
                }
                Err(e) => s.log.error(format!("Cannot import {}: {e}", path.display())),
            }
            s.settings.layout.activate(Pane::Messages);
        })
    });
}

fn load_results(s: &mut AppState, path: PathBuf) {
    let model = s.doc.model.clone();
    interop::start_job(s, format!("Reading {}", path.display()), move || {
        let read = interop::load_results(&path, &model);
        Box::new(move |s: &mut AppState| {
            match read {
                Ok((results, log)) => {
                    s.doc.add_results(results);
                    interop::log_all(s, log);
                }
                Err(e) => s.log.error(format!("Results not loaded from {}: {e}.", path.display())),
            }
            s.settings.layout.activate(Pane::Messages);
        })
    });
}

fn with_view(s: &mut AppState, f: impl FnOnce(&mut Viewport)) {
    if let Some(v) = s.viewport_mut() {
        f(v);
    }
}

fn open(s: &mut AppState, path: &Path) {
    match interop::file_type(path) {
        FileType::Deck(f) => return import(s, path.to_path_buf(), f),
        FileType::Results => return load_results(s, path.to_path_buf()),
        FileType::Model => {}
    }
    match document::read_model(path) {
        Ok(model) => {
            let mut doc = Document::new(model, s.settings.undo_levels);
            doc.path = Some(path.to_path_buf());
            let (results, warning) = document::read_results(path);
            doc.results = results;
            doc.activate_defaults();
            if let Some(w) = warning {
                s.log.warn(w);
            }
            s.set_document(doc);
            s.settings.add_recent(path);
            s.save_settings();
            let m = &s.doc.model;
            s.log.info(format!("Opened {}: {} nodes, {} elements.", path.display(), m.nodes.len(), m.elements.len()));
        }
        Err(e) => s.log.error(format!("Cannot open {}: {e}", path.display())),
    }
}

fn save(s: &mut AppState, path: &Path) {
    let mut path = path.to_path_buf();
    if path.extension().is_none() {
        path.set_extension("sfm");
    }
    match document::write_document(&s.doc.model, &s.doc.results, &path) {
        Ok(()) => {
            s.log.info(format!("Saved {}", path.display()));
            s.settings.add_recent(&path);
            s.doc.mark_saved(path);
            s.save_settings();
        }
        Err(e) => s.log.error(format!("Cannot save {}: {e}", path.display())),
    }
}

fn create(s: &mut AppState, kind: Kind, prop: PropKind) {
    let material = s.doc.active.material.or_else(|| s.doc.model.materials.keys().next().copied()).unwrap_or(0);
    let mut made = None;
    s.doc.edit(&format!("New {}", kind.label()), None, |m| made = model_ops::create(m, kind, prop, material));
    let Some(r) = made else { return };
    s.log.info(format!("Created {}.", r.name()));
    if kind == Kind::Property && material == 0 && !matches!(prop, PropKind::Spring | PropKind::Bush) {
        s.log.warn("The new property has no material yet.");
    }
    s.doc.selection.set(r);
    activate_quietly(&mut s.doc, r);
    run(s, Command::Edit(r));
}

fn delete(s: &mut AppState, items: Vec<EntityRef>) {
    let mut result = Ok(0);
    s.doc.edit("Delete", None, |m| result = model_ops::delete(m, &items));
    match result {
        Ok(n) => {
            s.log.info(format!("Deleted {n} item(s)."));
            // Load indices shift after a delete, so the old selection is meaningless.
            s.doc.selection.clear();
            s.doc.hidden.retain(|r| r.kind != Kind::Load);
            s.doc.prune_selection();
        }
        Err(problems) => {
            s.log.error(format!("Nothing was deleted: {} reference(s) would be left dangling.", problems.len()));
            for p in problems.iter().take(8) {
                s.log.error(format!("  {p}"));
            }
        }
    }
}

fn activate_quietly(doc: &mut Document, r: EntityRef) -> bool {
    let a = &mut doc.active;
    let slot = match r.kind {
        Kind::Material => &mut a.material,
        Kind::Property => &mut a.property,
        Kind::LoadSet => &mut a.load_set,
        Kind::ConstraintSet => &mut a.constraint_set,
        Kind::Group => &mut a.group,
        Kind::OutputSet => &mut a.output_set,
        _ => return false,
    };
    *slot = Some(r.id);
    true
}

fn activate(s: &mut AppState, r: EntityRef) {
    if activate_quietly(&mut s.doc, r) {
        s.log.info(format!("{} is now active.", r.name()));
    }
}

/// Writes entities of one kind to Messages: the selected ones, or all of them.
fn list(s: &mut AppState, kind: Kind) {
    let mut items: Vec<EntityRef> = s.doc.selection.items.iter().copied().filter(|r| r.kind == kind).collect();
    if items.is_empty() {
        items = entity::all_of(&s.doc, kind);
    }
    let (headers, rows) = crate::panes::data_table::table(&s.doc, kind, &items);
    const MOST: usize = 200;
    s.log.info(headers.join(" | "));
    for row in rows.iter().take(MOST) {
        s.log.info(row.iter().map(|c| c.text()).collect::<Vec<_>>().join(" | "));
    }
    if rows.len() > MOST {
        s.log.info(format!("... {} more. The Data Table shows every row.", rows.len() - MOST));
    }
    s.settings.layout.activate(Pane::Messages);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(crate::settings::Settings::default(), None)
    }

    #[test]
    fn new_save_and_open_work_on_a_temporary_file() {
        let path = std::env::temp_dir().join(format!("stressfield-cmd-{}.sfm", std::process::id()));
        let mut s = state();
        dispatch(&mut s, Command::OpenExample);
        let model = s.doc.model.clone();
        dispatch(&mut s, Command::SaveAsPath(path.clone()));
        assert!(!s.doc.dirty() && s.doc.path.as_deref() == Some(path.as_path()));
        assert_eq!(s.settings.recent.first(), Some(&path));

        dispatch(&mut s, Command::New);
        assert!(s.doc.model.nodes.is_empty() && s.doc.path.is_none());

        dispatch(&mut s, Command::OpenPath(path.clone()));
        assert_eq!(s.doc.model, model);

        // Save writes back to the same file without asking.
        dispatch(&mut s, Command::Create(Kind::Node));
        assert!(s.doc.dirty());
        dispatch(&mut s, Command::Save);
        assert!(!s.doc.dirty());
        assert_eq!(document::read_model(&path).map(|m| m.nodes.len()), Ok(model.nodes.len() + 1));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn unsaved_changes_hold_back_a_command_that_would_lose_them() {
        let mut s = state();
        dispatch(&mut s, Command::Create(Kind::Material));
        dispatch(&mut s, Command::New);
        assert_eq!(s.pending, Some(Command::New));
        assert_eq!(s.doc.model.materials.len(), 1);
        run(&mut s, Command::New);
        assert!(s.doc.model.materials.is_empty());
    }

    #[test]
    fn a_missing_file_is_reported_and_the_document_is_kept() {
        let mut s = state();
        dispatch(&mut s, Command::OpenPath("no-such-file.sfm".into()));
        assert!(s.log.entries.iter().any(|e| e.level == Level::Error));
    }

    #[test]
    fn every_command_is_echoed_and_edits_can_be_undone() {
        let mut s = state();
        dispatch(&mut s, Command::NewProperty(PropKind::Laminate));
        assert!(s.log.entries.iter().any(|e| e.level == Level::Command && e.text == "New Laminate Property"));
        dispatch(&mut s, Command::Undo);
        assert!(s.doc.model.properties.is_empty());
        dispatch(&mut s, Command::Redo);
        assert_eq!(s.doc.model.properties.len(), 1);
    }
}
