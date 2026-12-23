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
    pub log: MessageLog,
    pub views: Vec<View>,
    pub active_view: usize,
    pub tree: crate::panes::model_info::TreeState,
    pub table: crate::panes::data_table::TableState,
    pub filter: crate::panes::messages::Filter,
    pub prefs: Option<crate::dialogs::preferences::Preferences>,
    pub about_open: bool,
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
}

pub struct View {
    pub number: u32,
    pub viewport: Viewport,
}

impl AppState {
    pub fn new(settings: Settings, settings_path: Option<PathBuf>) -> Self {
        let mut doc = Document::default();
        doc.undo_levels = settings.undo_levels;
        AppState {
            doc,
            settings,
            settings_path,
            theme_override: None,
            log: MessageLog::default(),
            views: vec![View { number: 1, viewport: Viewport::default() }],
            active_view: 0,
            tree: Default::default(),
            table: Default::default(),
            filter: Default::default(),
            prefs: None,
            about_open: false,
            pending: None,
            quit: false,
            clipboard: None,
            icons: false,
            export: None,
            job: None,
            background: false,
        }
    }

    pub fn theme(&self) -> ThemeChoice {
        self.theme_override.unwrap_or(self.settings.theme)
    }

    pub fn palette(&self) -> crate::theme::Palette {
        match self.theme() {
            ThemeChoice::Dark => self.settings.dark,
            ThemeChoice::Light => self.settings.light,
        }
    }

    pub fn save_settings(&mut self) {
        if let Some(path) = &self.settings_path {
            if let Err(e) = self.settings.save(path) {
                self.log.error(format!("Settings were not saved: {e}"));
            }
        }
    }

    /// Replaces the document, keeping the user's undo depth.
    pub fn set_document(&mut self, mut doc: Document) {
        doc.undo_levels = self.settings.undo_levels;
        self.doc = doc;
        self.tree.reset();
        self.views.iter_mut().for_each(|v| v.viewport.document_replaced());
    }

    /// The graphics window that view commands act on.
    pub fn viewport_mut(&mut self) -> Option<&mut Viewport> {
        let i = self.active_view.min(self.views.len().saturating_sub(1));
        self.views.get_mut(i).map(|v| &mut v.viewport)
    }
}
