//! Every user action is a [`Command`], run by [`dispatch`]. Menus, toolbars,
//! shortcuts and context menus all come through here.

use crate::document::{self, Document};
use crate::entity::{self, EntityRef, Kind};
use crate::gfx::config::{DisplayMode, MouseTool, SelectMode, View as Orientation, ViewItem};
use crate::interop::{self, FileType, Format};
use crate::log::Level;
use crate::model_ops::{self, PropKind};
use crate::panes::entity_editor::draft::{Draft, DraftKind};
use crate::post;
use crate::settings::Pane;
use crate::state::AppState;
use crate::theme::ThemeChoice;
use crate::viewport::Viewport;
use std::path::{Path, PathBuf};

/// Why a menu entry cannot be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    SolidVolume,
    MeshRegion,
}

impl Reason {
    pub fn note(self) -> &'static str {
        match self {
            Reason::SolidVolume => {
                "A solid here is a closed set of surfaces: make one with Geometry > Solid; there is no separate volume entity"
            }
            Reason::MeshRegion => {
                "The meshers take no per-region (attribute) controls yet: size curves and surfaces in the Meshing Toolbox instead"
            }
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
    /// Offer the recovery copies of sessions that did not end cleanly.
    RecoverWork,
    OpenRecovery(String),
    OpenLogFolder,
    CollectDiagnostics,
    CollectDiagnosticsTo(PathBuf),
    Undo,
    Redo,
    TogglePane(Pane),
    ResetLayout,
    SwitchTheme,
    /// Show or hide one toolbar, by id.
    ToggleToolbar(String),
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
    /// Open the form that creates an element, load or constraint.
    NewDraft(DraftKind),
    /// Post-processing.
    Post(post::Action),
    /// Geometry, sizing and automatic meshing.
    Geometry(crate::geometry::Action),
    /// Gmsh: CAD import and meshing.
    Gmsh(crate::gmsh::Action),
    /// Hand-built mesh.
    Mesh(crate::meshing::Action),
    /// Analysis Manager and running solvers.
    Analysis(crate::solve::Action),
    /// Scripts and command recording.
    Script(crate::script::Action),
    /// Shown in its place in the menus, disabled, until its stage lands.
    /// Views, panes and layouts.
    Window(crate::dock::Action),
    Planned(&'static str, Reason),
    /// The dialogs of Connect, Tools, Modify, Output and Group, and Help.
    Tool(crate::tools::Action),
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
            RecoverWork => "Recover Unsaved Work...".into(),
            OpenRecovery(_) => "Open Recovered Work".into(),
            OpenLogFolder => "Open Log Folder".into(),
            CollectDiagnostics => "Collect Diagnostics...".into(),
            CollectDiagnosticsTo(p) => format!("Collect Diagnostics {}", p.display()),
            Undo => "Undo".into(),
            Redo => "Redo".into(),
            TogglePane(p) => p.label().into(),
            ResetLayout => "Reset Pane Layout".into(),
            SwitchTheme => "Switch Dark / Light Theme".into(),
            ToggleToolbar(id) => {
                let title = crate::toolbars::bars()
                    .into_iter()
                    .find(|b| b.id == *id)
                    .map_or_else(|| id.clone(), |b| b.title);
                format!("Show / Hide {title} Toolbar")
            }
            ResetToolbars => "Reset Toolbars".into(),
            SetVisible(items, on) => format!(
                "{} {} item(s)",
                if *on { "Show" } else { "Hide" },
                items.len()
            ),
            Create(k) => format!("New {}", kind_word(*k)),
            NewProperty(p) => format!(
                "New {} Property",
                crate::entity::property_type_name(&p.blank(0))
            ),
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
            About => "About FEMOS".into(),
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
            NewDraft(k) => format!("{}...", k.label()),
            Post(a) => a.label(),
            Geometry(a) => a.label(),
            Gmsh(a) => a.label(),
            Mesh(a) => a.label(),
            Analysis(a) => a.label(),
            Script(a) => a.label(),
            Window(a) => a.label(),
            Planned(name, _) => (*name).into(),
            Tool(a) => a.label(),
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
            ViewOptions => "Shift+F6",
            Window(crate::dock::Action::NextPane) => "F6",
            Window(crate::dock::Action::NextView) => "Ctrl+Tab",
            _ => return None,
        })
    }

    pub fn enabled(&self, s: &AppState) -> bool {
        use Command::*;
        let selected = !s.doc.selection.items.is_empty();
        let selected_of = |k: Kind| s.doc.selection.items.iter().any(|r| r.kind == k);
        match self {
            Planned(..) => false,
            Tool(crate::tools::Action::Open(d)) => crate::tools::can_open(s, *d),
            NewDraft(_) => !s.doc.model.nodes.is_empty(),
            Post(a) => crate::panes::postprocessing::enabled(s, a),
            Script(crate::script::Action::Stop) => s.script.running(),
            Script(
                crate::script::Action::Run
                | crate::script::Action::RunFile(_)
                | crate::script::Action::RunChosen
                | crate::script::Action::ToggleRecord,
            ) => !s.script.running(),
            Undo => s.doc.can_undo(),
            Redo => s.doc.can_redo(),
            CopySelected | DeleteSelected => s
                .doc
                .selection
                .items
                .iter()
                .any(|r| !matches!(r.kind, Kind::OutputSet | Kind::OutputVector)),
            EditSelected | ToggleVisibility => selected,
            ActivateSelected => s.doc.selection.primary.is_some_and(|r| {
                matches!(
                    r.kind,
                    Kind::Material
                        | Kind::Property
                        | Kind::LoadSet
                        | Kind::ConstraintSet
                        | Kind::Group
                        | Kind::OutputSet
                )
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
            Command::Planned(_, reason) => format!("Not available. {}.", reason.note()),
            Command::Tool(crate::tools::Action::Open(d)) => crate::tools::needs(*d).into(),
            Command::Undo | Command::Redo => "Nothing to do.".into(),
            Command::DeleteKind(k) => format!("Select one or more of: {}.", kind_word(*k)),
            Command::List(k) | Command::SelectKind(k) => {
                format!("The model has no {}.", kind_word(*k))
            }
            Command::CloseView => "This is the only view.".into(),
            Command::Export(_) => "The model is empty.".into(),
            Command::NewDraft(_) => "The model has no nodes.".into(),
            Command::Post(crate::post::Action::NextSet | crate::post::Action::PreviousSet) => {
                "Needs at least two output sets.".into()
            }
            Command::Post(crate::post::Action::StepFrame(_)) => "Start an animation first.".into(),
            Command::Post(_) => {
                "There are no results yet: run an analysis or import a results file.".into()
            }
            Command::Script(crate::script::Action::Stop) => "No script is running.".into(),
            Command::Script(_) => "A script is running.".into(),
            _ => "Nothing suitable is selected.".into(),
        }
    }

    /// Commands that throw the open document away.
    fn discards_document(&self) -> bool {
        matches!(
            self,
            Command::New
                | Command::Open
                | Command::OpenPath(_)
                | Command::Import
                | Command::ImportDeck(_)
                | Command::OpenExample
                | Command::Exit
                | Command::OpenRecovery(_)
        )
    }
}

/// Runs a command, first asking about unsaved changes when it would lose them.
pub fn dispatch(s: &mut AppState, cmd: Command) {
    if let Command::Planned(name, reason) = cmd {
        s.log
            .warn(format!("{name} is not available. {}.", reason.note()));
        return;
    }
    // Nothing may change the document while a file is being read.
    let stopping = cmd == Command::Script(crate::script::Action::Stop);
    if (s.job.is_some() && cmd != Command::Exit)
        || (s.script.running() && cmd != Command::Exit && !stopping)
    {
        return;
    }
    if !cmd.enabled(s) {
        return;
    }
    if cmd.discards_document() && s.needs_saving() {
        if !crate::solve::hold_for_jobs(s, &cmd) {
            s.pending = Some(cmd);
        }
        return;
    }
    if cmd.discards_document() && crate::solve::hold_for_jobs(s, &cmd) {
        return;
    }
    run(s, cmd);
}

/// Runs a command without the unsaved-changes question.
pub fn run(s: &mut AppState, cmd: Command) {
    crate::script::record::before(s, &cmd);
    let done = cmd.clone();
    execute(s, cmd);
    crate::script::record::after(s, &done);
}

fn execute(s: &mut AppState, cmd: Command) {
    use Command::*;
    s.log.push(Level::Command, cmd.label());
    match cmd {
        New => {
            s.set_document(Document::default());
        }
        Open => {
            if let Some(p) = crate::filedialog::FileDialog::new()
                .add_filter("FEMOS model", &["sfm"])
                .pick_file()
            {
                run(s, OpenPath(p));
            }
        }
        OpenPath(p) => open(s, &p),
        Import => pick_deck(s, &[Format::Nastran, Format::CalculiX]),
        ImportDeck(f) => pick_deck(s, &[f]),
        ImportResults => {
            let dialog = crate::filedialog::FileDialog::new()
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
            let stem = s
                .doc
                .source
                .as_ref()
                .and_then(|p| p.file_stem())
                .map(|n| n.to_string_lossy().into_owned());
            let name = format!("{}.sfm", stem.as_deref().unwrap_or("model"));
            let dialog = crate::filedialog::FileDialog::new()
                .add_filter("FEMOS model", &["sfm"])
                .set_file_name(name);
            if let Some(p) = dialog.save_file() {
                run(s, SaveAsPath(p));
            }
        }
        SaveAsPath(p) => save(s, &p),
        ClearRecent => {
            s.settings.recent.clear();
            s.save_settings();
        }
        Geometry(a) => crate::gmsh::geometry(s, a),
        Gmsh(a) => crate::gmsh::run(s, a),
        Mesh(a) => crate::meshing::run(s, a),
        Preferences => s.prefs = Some(crate::dialogs::preferences::Preferences::new(&s.settings)),
        Exit => s.quit = true,
        RecoverWork => recover_work(s),
        OpenRecovery(id) => open_recovery(s, &id),
        OpenLogFolder => open_log_folder(s),
        CollectDiagnostics => {
            let name = format!("femos-diagnostics-{}.zip", crate::log::now().compact());
            if let Some(p) = crate::filedialog::FileDialog::new()
                .add_filter("Zip archive", &["zip"])
                .set_file_name(name)
                .save_file()
            {
                run(s, CollectDiagnosticsTo(p));
            }
        }
        CollectDiagnosticsTo(p) => collect_diagnostics(s, &p),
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
            let name = s.settings.chrome.default_layout.clone();
            crate::dock::reset(s, &name);
        }
        SwitchTheme => {
            let shown = s.theme();
            s.settings.theme = match shown {
                ThemeChoice::Dark => ThemeChoice::Light,
                ThemeChoice::Light => ThemeChoice::Dark,
            };
            s.settings.appearance.follow_system = false;
            s.theme_override = None;
            s.save_settings();
        }
        ToggleToolbar(id) => {
            s.settings.toolbars.toggle(&id);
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
            s.editor.draft = None;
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
            s.doc.edit("Copy", None, |m| {
                made.extend(items.iter().filter_map(|r| model_ops::copy(m, *r)))
            });
            s.log.info(format!("Copied {} item(s).", made.len()));
            s.doc.selection.set_many(made);
        }
        DeleteSelected => {
            let items = s.doc.selection.items.iter().copied().collect();
            delete(s, items);
        }
        DeleteKind(k) => {
            let items = s
                .doc
                .selection
                .items
                .iter()
                .copied()
                .filter(|r| r.kind == k)
                .collect();
            delete(s, items);
        }
        ToggleVisibility => {
            // If anything selected is visible, hide it all; otherwise show it all.
            let hide = s
                .doc
                .selection
                .items
                .iter()
                .any(|r| !s.doc.hidden.contains(r));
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
        NewView => crate::dock::views::new_view(s),
        CloseView => {
            let number = crate::dock::views::active_number(s);
            crate::dock::views::close(s, number);
        }
        Window(action) => crate::dock::run(s, action),
        CopyTable => {
            let tsv = crate::panes::data_table::selection_tsv(&s.doc, &s.table);
            s.clipboard = Some(tsv);
        }
        CopyMessages => s.clipboard = Some(crate::panes::messages::text(&s.log, &s.filter)),
        SaveMessages => {
            let dialog = crate::filedialog::FileDialog::new()
                .add_filter("Text", &["txt", "log"])
                .set_file_name("messages.txt");
            if let Some(p) = dialog.save_file() {
                match crate::safeio::write_atomic(
                    &p,
                    crate::panes::messages::text(&s.log, &s.filter).as_bytes(),
                ) {
                    Ok(()) => s.log.info(format!("Messages saved to {}", p.display())),
                    Err(e) => s
                        .log
                        .error(format!("Cannot save messages to {}: {e}", p.display())),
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
        NewDraft(kind) => new_draft(s, kind),
        Post(a) => crate::panes::postprocessing::run(s, a),
        Analysis(a) => crate::solve::command(s, a),
        Script(a) => crate::script::command(s, a),
        Planned(..) => {}
        Tool(a) => crate::tools::act(s, a),
    }
}

/// The command that a file given on the command line or dropped on the window asks for.
pub fn command_for(path: PathBuf) -> Command {
    // A CAD file is imported as geometry, not opened as a model.
    if sf_gmsh::is_cad_file(&path) {
        return Command::Geometry(crate::geometry::Action::ImportOpen(path));
    }
    match interop::file_type(&path) {
        FileType::Results => Command::LoadResults(path),
        FileType::Model | FileType::Deck(_) => Command::OpenPath(path),
    }
}

fn pick_deck(s: &mut AppState, formats: &[Format]) {
    let mut dialog = crate::filedialog::FileDialog::new();
    if formats.len() > 1 {
        let all: Vec<&str> = formats
            .iter()
            .flat_map(|f| f.extensions())
            .copied()
            .collect();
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
    // A reader can fail badly enough to take the program with it.
    s.checkpoint();
    let allow_outside = s.settings.safety.allow_outside_includes;
    interop::start_job(s, format!("Importing {}", path.display()), move || {
        let read = crate::includes::check(&path, format, allow_outside)
            .and_then(|()| interop::import_deck(&path, format));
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
                Err(e) => s
                    .log
                    .error(format!("Cannot import {}: {e}", path.display())),
            }
            s.settings.layout.activate(Pane::Messages);
        })
    });
}

fn load_results(s: &mut AppState, path: PathBuf) {
    s.checkpoint();
    let model = s.doc.model.clone();
    interop::start_job(s, format!("Reading {}", path.display()), move || {
        let read = interop::load_results(&path, &model);
        Box::new(move |s: &mut AppState| {
            match read {
                Ok((results, log)) => {
                    s.doc.add_results(results);
                    interop::log_all(s, log);
                }
                Err(e) => s
                    .log
                    .error(format!("Results not loaded from {}: {e}.", path.display())),
            }
            s.settings.layout.activate(Pane::Messages);
        })
    });
}

fn recover_work(s: &mut AppState) {
    let found = match &mut s.recovery {
        Some(r) => {
            r.scan();
            r.dialog = !r.orphans.is_empty();
            r.orphans.len()
        }
        None => 0,
    };
    if found == 0 {
        s.log.info("There is no unsaved work to recover.");
        s.settings.layout.activate(Pane::Messages);
    }
}

fn open_recovery(s: &mut AppState, id: &str) {
    let Some(recovery) = &s.recovery else { return };
    match recovery.read(id, s.settings.undo_levels) {
        Ok((doc, warning)) => {
            s.set_document(doc);
            if let Some(w) = warning {
                s.log.warn(w);
            }
            // The old copy is removed only once this session has its own.
            if let Some(r) = &mut s.recovery {
                if let Err(e) = r.adopted(id, &s.doc) {
                    s.log.warn(format!("The recovered work is open, but its copy was not renewed: {e}. Save it now."));
                }
            }
            s.log.info(format!(
                "Recovered unsaved work ({}). Save it to keep it.",
                s.doc.file_name()
            ));
        }
        Err(e) => s.log.error(format!("Cannot open the recovery copy: {e}")),
    }
}

fn open_log_folder(s: &mut AppState) {
    let opened = s
        .settings
        .safety
        .log_folder()
        .ok_or_else(|| "no log folder is set".to_string())
        .and_then(|dir| {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            crate::filedialog::show_folder(&dir).map_err(|e| e.to_string())
        });
    if let Err(e) = opened {
        s.log.error(format!("Cannot open the log folder: {e}"));
        s.settings.layout.activate(Pane::Messages);
    }
}

fn collect_diagnostics(s: &mut AppState, to: &Path) {
    match crate::diagnostics::collect(to, &s.settings) {
        Ok(files) => s.log.info(format!(
            "Diagnostics written to {} ({} files). No model is included.",
            to.display(),
            files.len()
        )),
        Err(e) => s.log.error(format!("Cannot write the diagnostics: {e}")),
    }
    s.settings.layout.activate(Pane::Messages);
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
            let (checks, checks_warning) = document::read_checks(path);
            doc.checks = checks;
            if let Some(w) = checks_warning {
                s.log.warn(w);
            }
            doc.activate_defaults();
            if let Some(w) = warning {
                s.log.warn(w);
            }
            s.set_document(doc);
            s.settings.add_recent(path);
            s.save_settings();
            let m = &s.doc.model;
            s.log.info(format!(
                "Opened {}: {} nodes, {} elements.",
                path.display(),
                m.nodes.len(),
                m.elements.len()
            ));
        }
        Err(e) => s.log.error(format!("Cannot open {}: {e}", path.display())),
    }
}

fn save(s: &mut AppState, path: &Path) {
    let mut path = path.to_path_buf();
    if path.extension().is_none() {
        path.set_extension("sfm");
    }
    let backups = s.settings.safety.backups;
    match document::write_document(&s.doc.model, &s.doc.results, &s.doc.checks, &path, backups) {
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
    let material = s
        .doc
        .active
        .material
        .or_else(|| s.doc.model.materials.keys().next().copied())
        .unwrap_or(0);
    let mut made = None;
    s.doc.edit(&format!("New {}", kind.label()), None, |m| {
        made = model_ops::create(m, kind, prop, material)
    });
    let Some(r) = made else { return };
    s.log.info(format!("Created {}.", r.name()));
    if kind == Kind::Property && material == 0 && !matches!(prop, PropKind::Spring | PropKind::Bush)
    {
        s.log.warn("The new property has no material yet.");
    }
    s.doc.selection.set(r);
    activate_quietly(&mut s.doc, r);
    run(s, Command::Edit(r));
}

fn delete(s: &mut AppState, items: Vec<EntityRef>) {
    let mut result = Ok(0);
    s.doc
        .edit("Delete", None, |m| result = model_ops::delete(m, &items));
    match result {
        Ok(n) => {
            s.log.info(format!("Deleted {n} item(s)."));
            // Load indices shift after a delete, so the old selection is meaningless.
            s.doc.selection.clear();
            s.doc.hidden.retain(|r| r.kind != Kind::Load);
            s.doc.prune_selection();
        }
        Err(problems) => {
            s.log.error(format!(
                "Nothing was deleted: {} reference(s) would be left dangling.",
                problems.len()
            ));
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
    // The views follow the active output set again.
    if r.kind == Kind::OutputSet {
        s.views
            .iter_mut()
            .for_each(|v| v.viewport.display.output_set = None);
    }
}

fn new_draft(s: &mut AppState, kind: DraftKind) {
    // A load or constraint needs a set to go into; one is made if there is none.
    if let Some(set) = kind.set_kind() {
        if entity::all_of(&s.doc, set).is_empty() {
            create(s, set, PropKind::Shell);
        }
    }
    s.editor.draft = Some(Draft::new(kind, &s.doc));
    s.editor.refusal = None;
    s.settings.layout.activate(Pane::EntityEditor);
}

/// Writes entities of one kind to Messages: the selected ones, or all of them.
fn list(s: &mut AppState, kind: Kind) {
    let mut items: Vec<EntityRef> = s
        .doc
        .selection
        .items
        .iter()
        .copied()
        .filter(|r| r.kind == kind)
        .collect();
    if items.is_empty() {
        items = entity::all_of(&s.doc, kind);
    }
    let (headers, rows) = crate::panes::data_table::table(&s.doc, kind, &items);
    const MOST: usize = 200;
    s.log.content(headers.join(" | "));
    for row in rows.iter().take(MOST) {
        s.log
            .content(row.iter().map(|c| c.text()).collect::<Vec<_>>().join(" | "));
    }
    if rows.len() > MOST {
        s.log.info(format!(
            "... {} more. The Data Table shows every row.",
            rows.len() - MOST
        ));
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
        let path = std::env::temp_dir().join(format!("femos-cmd-{}.sfm", std::process::id()));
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
        assert_eq!(
            document::read_model(&path).map(|m| m.nodes.len()),
            Ok(model.nodes.len() + 1)
        );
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
        assert!(s
            .log
            .entries
            .iter()
            .any(|e| e.level == Level::Command && e.text == "New Laminate Property"));
        dispatch(&mut s, Command::Undo);
        assert!(s.doc.model.properties.is_empty());
        dispatch(&mut s, Command::Redo);
        assert_eq!(s.doc.model.properties.len(), 1);
    }

    #[test]
    fn every_way_of_discarding_unsaved_work_asks_first() {
        let mut s = state();
        dispatch(&mut s, Command::Create(Kind::Material));
        for c in [
            Command::New,
            Command::Open,
            Command::OpenPath("other.sfm".into()),
            Command::OpenExample,
            Command::Import,
            Command::ImportDeck(Format::Nastran),
            Command::OpenRecovery("x".into()),
            Command::Exit,
        ] {
            s.pending = None;
            dispatch(&mut s, c.clone());
            assert_eq!(s.pending, Some(c));
        }
        assert_eq!(s.doc.model.materials.len(), 1);
    }

    #[test]
    fn an_import_that_names_a_share_is_refused_and_logged() {
        let dir = crate::safeio::test_dir::TestDir::new("cmd-include");
        let deck = dir.path("a.bdf");
        std::fs::write(
            &deck,
            "BEGIN BULK\nINCLUDE '\\\\server\\share\\x.bdf'\nENDDATA\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let mut s = state();
        dispatch(&mut s, Command::OpenPath(deck));
        assert!(s
            .log
            .entries
            .iter()
            .any(|e| e.level == Level::Error && e.text.contains("blocked include")));
        assert!(s.doc.model.nodes.is_empty());
    }
}
