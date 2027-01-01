//! Scripting inside the application: settings, state, the script commands and
//! where scripts may work. The object model itself is `sf_script`.

pub(crate) mod app_api;
pub mod assist;
pub mod cli;
mod host;
mod object;
mod ops;
pub mod record;
pub mod run;

#[cfg(test)]
mod calc_tests;
#[cfg(test)]
mod coverage;
#[cfg(test)]
mod object_tests;
#[cfg(test)]
mod tests;

use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use run::{poll, run_blocking};

/// The extension of script files.
pub const EXTENSION: &str = "rhai";

/// Everything about scripts the user can set.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptSettings {
    /// Folder of the user's scripts; empty means `%APPDATA%\FEMOS\scripts`.
    pub scripts_folder: String,
    /// Further folders scripts may read and write.
    pub folders: Vec<String>,
    pub grant_model_folder: bool,
    pub grant_scripts_folder: bool,
    /// The folder of the script file being run.
    pub grant_script_folder: bool,
    pub allow_unc: bool,
    /// Extensions scripts may not write.
    pub blocked_extensions: Vec<String>,
    pub limits: sf_script::Limits,
    /// Lines of output kept from one run.
    pub output_lines: usize,
    /// Script files shown as buttons on the script toolbar.
    pub toolbar: Vec<PathBuf>,
    pub line_numbers: bool,
    pub editor_font_size: f32,
}

impl Default for ScriptSettings {
    fn default() -> Self {
        ScriptSettings {
            scripts_folder: String::new(),
            folders: Vec::new(),
            grant_model_folder: true,
            grant_scripts_folder: true,
            grant_script_folder: true,
            allow_unc: false,
            blocked_extensions: sf_script::sandbox::default_blocked_extensions(),
            limits: Default::default(),
            output_lines: 5000,
            toolbar: Vec::new(),
            line_numbers: true,
            editor_font_size: 12.0,
        }
    }
}

impl ScriptSettings {
    pub fn sanitise(&mut self) {
        self.limits.sanitise();
        self.output_lines = self.output_lines.clamp(100, 1_000_000);
        self.editor_font_size = if self.editor_font_size.is_finite() {
            self.editor_font_size.clamp(8.0, 30.0)
        } else {
            12.0
        };
        self.toolbar.truncate(30);
    }

    pub fn scripts_dir(&self) -> Option<PathBuf> {
        if !self.scripts_folder.trim().is_empty() {
            return Some(PathBuf::from(self.scripts_folder.trim()));
        }
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("FEMOS").join("scripts"))
    }
}

/// A script command, from the menus, the toolbar or the Script pane.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    OpenPane,
    /// The editor's text.
    Run,
    RunFile(PathBuf),
    /// Choose a file, then run it.
    RunChosen,
    Stop,
    ToggleRecord,
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::OpenPane => "Script Pane".into(),
            Action::Run => "Run Script".into(),
            Action::RunFile(p) => format!("Run script {}", p.display()),
            Action::RunChosen => "Run Script File...".into(),
            Action::Stop => "Stop Script".into(),
            Action::ToggleRecord => "Record Script".into(),
        }
    }
}

/// The text of a new script.
pub fn template() -> String {
    format!(
        "// femos-api: {}\n\nprint(`The model has ${{model.count(\"node\")}} nodes.`);\n",
        sf_script::api_version_text()
    )
}

pub struct ScriptState {
    /// The editor's text.
    pub editor: String,
    /// The file the editor holds, and its text as last read or written.
    pub file: Option<PathBuf>,
    pub saved: String,
    pub console: Vec<(sf_script::Level, String)>,
    pub running: Option<run::Running>,
    pub recorder: Option<record::Recorder>,
    /// Folders granted from the command line.
    pub allow: Vec<PathBuf>,
    /// The line of the last error, marked in the margin.
    pub error_line: Option<usize>,
    /// Where the graphics window was drawn, for pictures.
    pub view_rect: Option<eframe::egui::Rect>,
    /// Script files of the scripts folder, read when the pane asks.
    pub files: Option<Vec<PathBuf>>,
    pub show_settings: bool,
    /// What the last successful script returned, for `--json`.
    pub returned: serde_json::Value,
    /// Completion, signature help and the API browser.
    pub assist: assist::Assist,
}

impl Default for ScriptState {
    fn default() -> Self {
        let text = template();
        ScriptState {
            editor: text.clone(),
            file: None,
            saved: text,
            console: Vec::new(),
            running: None,
            recorder: None,
            allow: Vec::new(),
            error_line: None,
            view_rect: None,
            files: None,
            show_settings: false,
            returned: serde_json::Value::Null,
            assist: Default::default(),
        }
    }
}

impl ScriptState {
    pub fn running(&self) -> bool {
        self.running.is_some()
    }
    pub fn recording(&self) -> bool {
        self.recorder.is_some()
    }
}

/// Where a script run from `script` (a file, or the editor) may work.
pub fn grants(s: &AppState, script: Option<&Path>) -> sf_script::Grants {
    let settings = &s.settings.script;
    let folder_of = |p: &Path| {
        std::path::absolute(p)
            .ok()
            .and_then(|a| a.parent().map(Path::to_path_buf))
    };
    let model = s
        .doc
        .path
        .as_deref()
        .or(s.doc.source.as_deref())
        .and_then(folder_of);
    let own = script.and_then(folder_of);
    let scripts = settings.scripts_dir();
    let mut folders = Vec::new();
    for (wanted, f) in [
        (settings.grant_model_folder, &model),
        (settings.grant_scripts_folder, &scripts),
        (settings.grant_script_folder, &own),
    ] {
        if let (true, Some(f)) = (wanted, f) {
            folders.push(f.clone());
        }
    }
    folders.extend(
        settings
            .folders
            .iter()
            .filter(|f| !f.trim().is_empty())
            .map(PathBuf::from),
    );
    folders.extend(s.script.allow.iter().cloned());
    let mut protected: Vec<PathBuf> = s.settings_path.iter().cloned().collect();
    protected.extend(crate::settings::Settings::default_path());
    protected.extend(
        std::env::current_exe()
            .ok()
            .map(|p| crate::settings::defaults_file_beside(&p)),
    );
    sf_script::Grants {
        base: model.or(own).or(scripts),
        folders,
        allow_unc: settings.allow_unc,
        blocked_extensions: settings.blocked_extensions.clone(),
        protected,
    }
}

/// Carries out a script command.
pub fn command(s: &mut AppState, action: Action) {
    use crate::settings::Pane;
    match action {
        Action::OpenPane => s.settings.layout.activate(Pane::Script),
        Action::Run => {
            let (source, file) = (s.script.editor.clone(), s.script.file.clone());
            run::start(s, source, file);
        }
        Action::RunFile(path) => match read_script(&path) {
            Ok(source) => run::start(s, source, Some(path)),
            Err(e) => s.log.error(e),
        },
        Action::RunChosen => {
            let mut dialog = crate::filedialog::FileDialog::new()
                .add_filter("Script", &[EXTENSION])
                .add_filter("All files", &["*"]);
            if let Some(dir) = s.settings.script.scripts_dir() {
                dialog = dialog.set_directory(dir);
            }
            if let Some(p) = dialog.pick_file() {
                command(s, Action::RunFile(p));
            }
        }
        Action::Stop => run::stop(s),
        Action::ToggleRecord => {
            if s.script.recording() {
                record::stop(s);
            } else {
                record::start(s);
            }
            s.settings.layout.activate(Pane::Script);
        }
    }
}

/// Reads a script file.
pub fn read_script(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    String::from_utf8(bytes)
        .map(|t| {
            t.strip_prefix('\u{feff}')
                .map_or_else(|| t.clone(), str::to_string)
        })
        .map_err(|_| format!("Cannot read {}: it is not UTF-8 text", path.display()))
}

/// Loads a file into the editor.
pub fn open_in_editor(s: &mut AppState, path: PathBuf) {
    match read_script(&path) {
        Ok(text) => {
            s.script.editor = text.clone();
            s.script.saved = text;
            s.script.file = Some(path);
            s.script.error_line = None;
        }
        Err(e) => s.log.error(e),
    }
}

/// Writes the editor to `path`.
pub fn save_editor(s: &mut AppState, mut path: PathBuf) {
    if path.extension().is_none() {
        path.set_extension(EXTENSION);
    }
    let written = match path.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(dir) => std::fs::create_dir_all(dir).map_err(|e| e.to_string()),
        None => Ok(()),
    };
    match written.and_then(|()| crate::safeio::write_atomic(&path, s.script.editor.as_bytes())) {
        Ok(()) => {
            s.script.saved = s.script.editor.clone();
            s.script.file = Some(path.clone());
            s.script.files = None;
            s.log.info(format!("Script saved to {}", path.display()));
        }
        Err(e) => s.log.error(format!("Cannot save {}: {e}", path.display())),
    }
}

/// The script files of the scripts folder, sorted.
pub fn list_scripts(s: &AppState) -> Vec<PathBuf> {
    let Some(dir) = s.settings.script.scripts_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION))
                && p.is_file()
        })
        .collect();
    out.sort();
    out
}

/// The custom toolbar: one button per pinned script.
pub fn toolbar(ui: &mut eframe::egui::Ui, s: &AppState) -> Option<crate::commands::Command> {
    let mut picked = None;
    if s.settings.script.toolbar.is_empty() {
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        ui.weak("Scripts");
        for path in &s.settings.script.toolbar {
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let button = ui.add_enabled(!s.script.running(), eframe::egui::Button::new(name));
            if button.on_hover_text(path.display().to_string()).clicked() {
                picked = Some(crate::commands::Command::Script(Action::RunFile(
                    path.clone(),
                )));
            }
        }
    });
    picked
}

/// A `--show script:...` item, for pictures.
#[derive(Clone, PartialEq, Debug)]
pub enum Show {
    Load(PathBuf),
    Run,
    /// Run while frames are drawn, as from the Script pane.
    Start,
    Record,
    StopRecording,
    Command(String),
    /// Put text at the end of the editor, with the cursor after it.
    Type(String),
    /// Open the API browser with a search.
    Browse(String),
    /// Width of the right-hand panes.
    Width(f32),
    Settings,
}

impl Show {
    pub fn parse(parts: &[&str]) -> Option<Show> {
        Some(match parts {
            // A drive letter brings its own colon.
            ["load", path @ ..] if !path.is_empty() => Show::Load(PathBuf::from(path.join(":"))),
            ["run"] => Show::Run,
            ["start"] => Show::Start,
            ["record"] => Show::Record,
            ["stop-recording"] => Show::StopRecording,
            ["command", name] => Show::Command((*name).to_string()),
            ["width", w] => Show::Width(w.parse().ok().filter(|w| (220.0..=800.0).contains(w))?),
            ["settings"] => Show::Settings,
            ["type", text @ ..] if !text.is_empty() => Show::Type(text.join(":")),
            ["browse", words @ ..] => Show::Browse(words.join(" ")),
            _ => return None,
        })
    }

    pub fn apply(&self, s: &mut AppState) {
        s.settings.layout.activate(crate::settings::Pane::Script);
        match self {
            Show::Load(p) => open_in_editor(s, p.clone()),
            Show::Run => {
                crate::commands::dispatch(s, crate::commands::Command::Script(Action::Run))
            }
            Show::Start => {
                let was = std::mem::replace(&mut s.background, true);
                crate::commands::dispatch(s, crate::commands::Command::Script(Action::Run));
                s.background = was;
            }
            Show::Record if !s.script.recording() => record::start(s),
            Show::Record => {}
            Show::StopRecording => record::stop(s),
            Show::Command(name) => match app_api::table().into_iter().find(|t| t.0 == *name) {
                Some((_, c)) => {
                    crate::commands::dispatch(s, c);
                    s.settings.layout.activate(crate::settings::Pane::Script);
                }
                None => s
                    .log
                    .error(format!("--show: there is no script command '{name}'.")),
            },
            Show::Width(w) => s.settings.layout.arrangement.set_extent(
                crate::settings::Pane::Script,
                crate::dock::model::Axis::Row,
                *w,
                false,
            ),
            Show::Settings => s.script.show_settings = true,
            Show::Type(text) => {
                if !s.script.editor.ends_with('\n') {
                    s.script.editor.push('\n');
                }
                s.script.editor.push_str(text);
                s.script.assist.cursor = s.script.editor.chars().count();
                s.script.assist.place = true;
            }
            Show::Browse(words) => {
                s.script.assist.browser = true;
                s.script.assist.filter = words.clone();
            }
        }
    }
}
