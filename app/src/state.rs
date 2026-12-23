//! Everything the window shows, independent of the window itself, so commands
//! can be run and tested without one.

use crate::document::Document;
use crate::log::MessageLog;
use crate::settings::Settings;
use crate::theme::ThemeChoice;
use crate::viewport::Viewport;
use std::path::PathBuf;

pub struct AppState {
    pub doc: Document,
    pub settings: Settings,
    /// Where settings are written. `None` means they are not written at all.
    pub settings_path: Option<PathBuf>,
    /// `--theme`, for this run only.
    pub theme_override: Option<ThemeChoice>,
    /// Whether Windows is set to dark, for "follow the system".
    pub system_dark: bool,
    pub log: MessageLog,
    pub views: Vec<View>,
    pub active_view: usize,
    pub tree: crate::panes::model_info::TreeState,
    pub table: crate::panes::data_table::TableState,
    pub filter: crate::panes::messages::Filter,
    pub editor: crate::panes::entity_editor::EditorState,
    pub prefs: Option<crate::dialogs::preferences::Preferences>,
    pub about_open: bool,
    /// A web page to open in the default browser.
    pub open_url: Option<String>,
    /// The dialogs of `tools`.
    pub tools: crate::tools::ToolsState,
    /// A command waiting for the user to decide about unsaved changes.
    pub pending: Option<crate::commands::Command>,
    pub quit: bool,
    /// Text a command wants put on the clipboard.
    pub clipboard: Option<String>,
    /// Whether a Windows icon font was loaded.
    pub icons: bool,
    /// The open export dialog.
    pub export: Option<crate::dialogs::export::ExportDialog>,
    /// A file being read on another thread.
    pub job: Option<crate::interop::Job>,
    /// Whether file reads may use a thread (only once the window is up).
    pub background: bool,
    /// Autosave and crash recovery; `None` when nothing is to be written.
    pub recovery: Option<Box<crate::recovery::Recovery>>,
    pub strength: crate::panes::strength::StrengthState,
    pub meshing: crate::meshing::MeshingState,
    pub geometry: crate::geometry::GeometryState,
    /// Gmsh runs and the imported CAD shape.
    pub gmsh: crate::gmsh::GmshState,
    /// Analysis jobs and the Analysis Manager.
    pub solve: crate::solve::SolveState,
    /// The script editor, its output, the running script and the recorder.
    pub script: crate::script::ScriptState,
    /// Drags, fly-outs and dialogs of the window arrangement.
    pub dock: crate::dock::Workspace,
}

pub struct View {
    pub number: u32,
    pub viewport: Viewport,
    /// Display options and hidden entities while the view is not the active one.
    pub look: crate::dock::look::Look,
    pub hidden: std::collections::BTreeSet<crate::entity::EntityRef>,
}

impl AppState {
    pub fn new(settings: Settings, settings_path: Option<PathBuf>) -> Self {
        let mut doc = Document::default();
        doc.undo_levels = settings.undo_levels;
        let mut state = AppState {
            doc,
            settings,
            settings_path,
            theme_override: None,
            system_dark: true,
            log: MessageLog::default(),
            views: Vec::new(),
            active_view: 0,
            tree: Default::default(),
            table: Default::default(),
            filter: Default::default(),
            editor: Default::default(),
            prefs: None,
            about_open: false,
            open_url: None,
            tools: Default::default(),
            pending: None,
            quit: false,
            clipboard: None,
            icons: false,
            export: None,
            job: None,
            background: false,
            recovery: None,
            strength: Default::default(),
            meshing: Default::default(),
            geometry: Default::default(),
            gmsh: Default::default(),
            solve: Default::default(),
            script: Default::default(),
            dock: Default::default(),
        };
        crate::dock::views::restore(&mut state);
        state
    }

    pub fn theme(&self) -> ThemeChoice {
        let system = if self.system_dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        };
        let set = if self.settings.appearance.follow_system {
            system
        } else {
            self.settings.theme
        };
        self.theme_override.unwrap_or(set)
    }

    pub fn palette(&self) -> crate::theme::Palette {
        let dark = self.theme() == ThemeChoice::Dark;
        let changed = if dark {
            &self.settings.dark_overrides
        } else {
            &self.settings.light_overrides
        };
        crate::theme::Palette::make(dark, &self.settings.appearance).with(changed)
    }

    /// Whether replacing or closing the document must ask first.
    pub fn needs_saving(&self) -> bool {
        self.doc.needs_saving(self.settings.ask_save_imported)
    }

    pub fn save_settings(&mut self) {
        crate::dock::views::capture(self);
        if let Some(path) = &self.settings_path {
            if let Err(e) = self.settings.save(path) {
                self.log.error(format!("Settings were not saved: {e}"));
            }
        }
    }

    /// Puts changed log and crash folder settings into effect. Autosave reads
    /// its settings as it goes; a new recovery folder is used from the next start.
    pub fn apply_safety_settings(&mut self) {
        let safety = &self.settings.safety;
        crate::crash::set_folder(safety.crash_folder(), safety.crash_log_lines as usize);
        if let Some(dir) = safety.log_folder() {
            self.log.reconfigure(crate::log::LogFile::new(
                dir,
                u64::from(safety.log_max_kb) * 1024,
                safety.log_files,
            ));
        }
    }

    /// Writes a recovery copy of unsaved work ahead of something risky.
    pub fn checkpoint(&mut self) {
        if let Some(r) = &mut self.recovery {
            r.checkpoint(&self.doc, &mut self.log);
        }
    }

    /// Replaces the document, keeping the user's undo depth.
    pub fn set_document(&mut self, mut doc: Document) {
        doc.undo_levels = self.settings.undo_levels;
        self.tools = Default::default();
        self.doc = doc;
        self.strength.reset();
        self.meshing = Default::default();
        self.geometry = Default::default();
        self.gmsh.document_replaced();
        self.solve.generation += 1;
        self.solve.pane.selected = None;
        self.solve.pane.checked.clear();
        self.solve.pane.issues = None;
        self.editor = Default::default();
        self.table = Default::default();
        self.tree.reset();
        self.views.iter_mut().for_each(|v| {
            v.viewport.document_replaced();
            v.hidden.clear();
        });
    }

    /// The graphics window that view commands act on.
    pub fn viewport_mut(&mut self) -> Option<&mut Viewport> {
        let i = self.active_view.min(self.views.len().saturating_sub(1));
        self.views.get_mut(i).map(|v| &mut v.viewport)
    }
}
