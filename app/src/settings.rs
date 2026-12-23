//! Preferences, stored as JSON. Nothing the program assumes is hidden from here.

use crate::theme::tokens::data;
use crate::theme::{Appearance, Overrides, ThemeChoice};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum Startup {
    #[default]
    Empty,
    ReopenLast,
    Example,
}

impl Startup {
    pub const ALL: [Startup; 3] = [Startup::Empty, Startup::ReopenLast, Startup::Example];
    pub fn label(self) -> &'static str {
        match self {
            Startup::Empty => "Start with an empty model",
            Startup::ReopenLast => "Reopen the last file",
            Startup::Example => "Open the example model",
        }
    }
}

#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SolverEntry {
    pub key: String,
    pub name: String,
    pub path: String,
    pub extra_args: String,
    /// Optional solvers: arguments that make the program print its version.
    pub probe_args: String,
    /// Version and SHA-256 recorded when the user confirmed the program.
    pub version: String,
    pub sha256: String,
}

impl SolverEntry {
    pub fn optional(solver: &sf_solve::OptionalSolver) -> SolverEntry {
        SolverEntry {
            key: solver.key.into(),
            name: solver.name.into(),
            probe_args: solver.probe_args.into(),
            ..SolverEntry::default()
        }
    }
}

/// Stored for the 3D viewport package; the placeholder uses the background.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Graphics {
    pub dark_top: [u8; 3],
    pub dark_bottom: [u8; 3],
    pub light_top: [u8; 3],
    pub light_bottom: [u8; 3],
    pub node: [u8; 3],
    pub line_element: [u8; 3],
    pub shell_element: [u8; 3],
    pub solid_element: [u8; 3],
    pub connection: [u8; 3],
    pub mass: [u8; 3],
    pub load: [u8; 3],
    pub constraint: [u8; 3],
    /// Everything else about the graphics window.
    pub view: crate::gfx::config::ViewConfig,
}

impl Default for Graphics {
    fn default() -> Self {
        Graphics {
            // FEMAP's blue-to-black shading; the light theme fades blue to white.
            dark_top: data::DARK_TOP,
            dark_bottom: data::DARK_BOTTOM,
            light_top: data::LIGHT_TOP,
            light_bottom: data::LIGHT_BOTTOM,
            node: data::dark::NODE,
            line_element: data::dark::LINE_ELEMENT,
            shell_element: data::dark::SHELL_ELEMENT,
            solid_element: data::dark::SOLID_ELEMENT,
            connection: data::dark::CONNECTION,
            mass: data::dark::MASS,
            load: data::dark::LOAD,
            constraint: data::dark::CONSTRAINT,
            view: Default::default(),
        }
    }
}

impl Graphics {
    pub fn colors_mut(&mut self) -> [(&'static str, &mut [u8; 3]); 12] {
        [
            ("Dark background, top", &mut self.dark_top),
            ("Dark background, bottom", &mut self.dark_bottom),
            ("Light background, top", &mut self.light_top),
            ("Light background, bottom", &mut self.light_bottom),
            ("Nodes", &mut self.node),
            ("Line elements", &mut self.line_element),
            ("Shell elements", &mut self.shell_element),
            ("Solid elements", &mut self.solid_element),
            ("Rigid / interpolation", &mut self.connection),
            ("Mass elements", &mut self.mass),
            ("Loads", &mut self.load),
            ("Constraints", &mut self.constraint),
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub enum Pane {
    #[default]
    ModelInfo,
    EntityEditor,
    MeshingToolbox,
    Messages,
    DataTable,
    PostProcessing,
    StrengthChecks,
    Script,
}

impl Pane {
    pub const ALL: [Pane; 8] = [
        Pane::ModelInfo,
        Pane::EntityEditor,
        Pane::MeshingToolbox,
        Pane::Messages,
        Pane::DataTable,
        Pane::PostProcessing,
        Pane::StrengthChecks,
        Pane::Script,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Pane::ModelInfo => "Model Info",
            Pane::EntityEditor => "Entity Editor",
            Pane::MeshingToolbox => "Meshing Toolbox",
            Pane::Messages => "Messages",
            Pane::DataTable => "Data Table",
            Pane::PostProcessing => "PostProcessing",
            Pane::StrengthChecks => "Strength Checks",
            Pane::Script => "Script",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Pane::ModelInfo => "model-info",
            Pane::EntityEditor => "entity-editor",
            Pane::MeshingToolbox => "meshing-toolbox",
            Pane::Messages => "messages",
            Pane::DataTable => "data-table",
            Pane::PostProcessing => "post",
            Pane::StrengthChecks => "strength",
            Pane::Script => "script",
        }
    }
    pub fn from_key(s: &str) -> Option<Pane> {
        Pane::ALL.into_iter().find(|p| p.key() == s)
    }
}

pub use crate::dock::arrange::Layout;

/// The machine-wide defaults file, looked for beside the program.
pub const DEFAULTS_FILE: &str = "femos.defaults.json";
/// Its name before the product was renamed; read when the new one is absent.
pub const OLD_DEFAULTS_FILE: &str = "stressfield.defaults.json";

/// The company defaults file beside `program`.
pub fn defaults_file_beside(program: &Path) -> PathBuf {
    let new = program.with_file_name(DEFAULTS_FILE);
    let old = program.with_file_name(OLD_DEFAULTS_FILE);
    if !new.exists() && old.exists() {
        old
    } else {
        new
    }
}

static COMPANY: std::sync::OnceLock<Settings> = std::sync::OnceLock::new();

/// A settings file as a JSON object; `None` when there is no file.
fn read_json(path: &Path) -> Result<Option<Value>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => Ok(Some(v)),
        Ok(_) => Err(format!("{}: not a settings file", path.display())),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Objects are merged entry by entry; anything else is replaced.
fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// Lays `user` over `base`, taking every entry that fits. Returns the result and
/// the names of the entries that did not.
fn overlay(base: &Settings, user: &Value) -> (Settings, Vec<String>) {
    let parse = |v: &Value| serde_json::from_value::<Settings>(v.clone()).ok();
    let Ok(mut good) = serde_json::to_value(base) else {
        return (base.clone(), vec!["everything".into()]);
    };
    let mut all = good.clone();
    merge(&mut all, user);
    if let Some(s) = parse(&all) {
        return (s, Vec::new());
    }
    let mut ignored = Vec::new();
    let mut todo: Vec<(Vec<String>, &Value)> = user
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (vec![k.clone()], v))
        .collect();
    while let Some((path, value)) = todo.pop() {
        let at = |root: &mut Value, new: &Value, merged: bool| {
            let mut node = root;
            for k in &path {
                let Value::Object(o) = node else { return };
                node = o.entry(k.clone()).or_insert(Value::Null);
            }
            if merged {
                merge(node, new);
            } else {
                *node = new.clone();
            }
        };
        let fits = [true, false].into_iter().find_map(|merged| {
            let mut candidate = good.clone();
            at(&mut candidate, value, merged);
            parse(&candidate).map(|_| candidate)
        });
        match (fits, value) {
            (Some(candidate), _) => good = candidate,
            (None, Value::Object(o)) if !o.is_empty() => {
                todo.extend(
                    o.iter()
                        .map(|(k, v)| (path.iter().cloned().chain([k.clone()]).collect(), v)),
                );
            }
            (None, _) => ignored.push(path.join(".")),
        }
    }
    ignored.sort();
    (parse(&good).unwrap_or_else(|| base.clone()), ignored)
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// Primary and neutral colour, radius, density, font, follow Windows.
    pub appearance: Appearance,
    /// Colours changed one by one, over the theme's own.
    pub dark_overrides: Overrides,
    pub light_overrides: Overrides,
    /// Toolbar rows, visibility and icon size.
    pub toolbars: crate::toolbars::ToolbarSettings,
    /// Caption bars, splitters, tree and property grid sizes.
    pub chrome: crate::panes::chrome::ChromeSettings,
    pub ui_scale: f32,
    pub font_size: f32,
    pub undo_levels: usize,
    pub recent_count: usize,
    pub recent: Vec<PathBuf>,
    pub startup: Startup,
    /// Ask to save an imported deck before dropping it, even if not edited.
    pub ask_save_imported: bool,
    pub solvers: Vec<SolverEntry>,
    /// Job folders, limits, searching and the programs allowed to run.
    pub analysis: crate::solve::AnalysisSettings,
    pub graphics: Graphics,
    pub layout: Layout,
    /// Autosave, backups, logs, crash reports, includes.
    pub safety: crate::safeio::SafetySettings,
    /// Deck writer choices, as last used in File > Export.
    pub export: crate::interop::ExportSettings,
    /// Legend and marker numbers, animation, results table.
    pub post: crate::post::settings::PostSettings,
    /// Meshing tolerances, id rules and quality limits.
    pub meshing: crate::meshing::settings::MeshSettings,
    /// Defaults of the Connect, Tools and Help commands.
    pub tools: crate::tools::settings::ToolSettings,
    pub geometry: crate::geometry::settings::GeometrySettings,
    /// Gmsh: mesher choice, program path, options.
    pub gmsh: crate::gmsh::GmshSettings,
    /// Script folders, limits and the script toolbar.
    pub script: crate::script::ScriptSettings,
    /// The opt-in check for a newer release.
    pub update: crate::update::UpdateSettings,
}

impl Default for Settings {
    fn default() -> Self {
        let solver = |key: &str, name: &str| SolverEntry {
            key: key.into(),
            name: name.into(),
            ..SolverEntry::default()
        };
        Settings {
            theme: ThemeChoice::Dark,
            appearance: Default::default(),
            dark_overrides: Default::default(),
            light_overrides: Default::default(),
            toolbars: Default::default(),
            chrome: Default::default(),
            ui_scale: 1.0,
            font_size: 12.5,
            undo_levels: 50,
            recent_count: 8,
            recent: Vec::new(),
            startup: Startup::Empty,
            ask_save_imported: true,
            solvers: [
                solver("mystran", "MYSTRAN"),
                solver("calculix", "CalculiX"),
                solver("nastran95", "NASA NASTRAN-95"),
            ]
            .into_iter()
            .chain(sf_solve::OPTIONAL_SOLVERS.iter().map(SolverEntry::optional))
            .collect(),
            analysis: Default::default(),
            graphics: Graphics::default(),
            layout: Layout::default(),
            export: Default::default(),
            post: Default::default(),
            meshing: Default::default(),
            tools: Default::default(),
            geometry: Default::default(),
            gmsh: Default::default(),
            script: Default::default(),
            update: Default::default(),
            safety: Default::default(),
        }
    }
}

impl Settings {
    /// `%APPDATA%\FEMOS\settings.json`, if the variable is set.
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("FEMOS").join("settings.json"))
    }

    /// The built-in defaults with the company's file laid over them, as read at
    /// start-up. "Restore defaults" goes back to these.
    pub fn company() -> Settings {
        COMPANY.get().cloned().unwrap_or_default()
    }

    /// Reads settings. A missing file gives the defaults. Entries of the wrong
    /// type are left at their defaults and a file that is not JSON is ignored;
    /// either way a warning is returned and the file is kept beside itself as
    /// `.bad`.
    #[cfg(test)]
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        Settings::load_layered(None, Some(path))
    }

    /// Built-in defaults, then the machine-wide `defaults` file, then `user`.
    pub fn load_layered(
        defaults: Option<&Path>,
        user: Option<&Path>,
    ) -> (Settings, Option<String>) {
        let mut base = Settings::default();
        let mut warnings = Vec::new();
        if let Some(path) = defaults {
            match read_json(path) {
                Ok(Some(value)) => {
                    let (settings, ignored) = overlay(&base, &value);
                    base = settings;
                    if !ignored.is_empty() {
                        warnings.push(format!(
                            "{}: ignored entries of the wrong kind: {}.",
                            path.display(),
                            ignored.join(", ")
                        ));
                    }
                }
                Ok(None) => {}
                Err(e) => warnings.push(format!("The company defaults were not used. {e}")),
            }
            base.sanitise();
            // The first load of the process sets what "Restore defaults" means.
            let _ = COMPANY.set(base.clone());
        }
        let mut settings = base.clone();
        if let Some(path) = user {
            let keep_aside = || {
                let bad = path.with_extension("json.bad");
                match crate::safeio::copy_atomic(path, &bad) {
                    Ok(()) => format!("a copy was kept as {}", bad.display()),
                    Err(c) => format!("it could not be copied aside ({c})"),
                }
            };
            match read_json(path) {
                Ok(Some(value)) => {
                    let (read, ignored) = overlay(&base, &value);
                    settings = read;
                    if !ignored.is_empty() {
                        warnings.push(format!(
                            "Settings file is partly damaged; defaults are used for {} and {}.",
                            ignored.join(", "),
                            keep_aside()
                        ));
                    }
                }
                Ok(None) => {}
                Err(e) => warnings.push(format!(
                    "Settings file is damaged ({e}); using defaults, {}",
                    keep_aside()
                )),
            }
        }
        settings.sanitise();
        (settings, (!warnings.is_empty()).then(|| warnings.join(" ")))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::safeio::write_atomic(path, text.as_bytes())
    }

    /// Keeps a hand-edited file from making the window unusable.
    pub fn sanitise(&mut self) {
        self.tools.sanitise();
        let clamp =
            |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.meshing.sanitise();
        self.geometry.sanitise();
        self.gmsh.sanitise();
        self.appearance.sanitise();
        self.ui_scale = clamp(self.ui_scale, 0.6, 2.5, 1.0);
        self.font_size = clamp(self.font_size, 9.0, 22.0, 12.5);
        self.layout.arrangement.sanitise();
        let l = &mut self.layout;
        l.window = [
            clamp(l.window[0], 800.0, 7680.0, 1440.0),
            clamp(l.window[1], 500.0, 4320.0, 880.0),
        ];
        self.undo_levels = self.undo_levels.min(1000);
        self.recent_count = self.recent_count.min(30);
        self.toolbars.sanitise();
        self.chrome.sanitise();
        self.graphics.view.sanitise();
        self.post.sanitise();
        self.safety.sanitise();
        self.analysis.sanitise();
        self.script.sanitise();
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(self.recent_count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_through_a_file() {
        let path = std::env::temp_dir().join(format!("femos-settings-{}.json", std::process::id()));
        let mut s = Settings {
            theme: ThemeChoice::Light,
            font_size: 14.0,
            undo_levels: 7,
            ..Settings::default()
        };
        s.dark_overrides.insert("accent".into(), [1, 2, 3]);
        s.solvers[0].path = r"C:\solvers\mystran.exe".into();
        s.layout.set_shown(Pane::Messages, false);
        s.add_recent(Path::new("panel.sfm"));
        assert_eq!(s.save(&path), Ok(()));
        let (back, warning) = Settings::load(&path);
        assert_eq!((back, warning), (s, None));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_damaged_file_is_kept_and_reported() {
        let path = std::env::temp_dir().join(format!("femos-bad-{}.json", std::process::id()));
        std::fs::write(&path, "{ not json").ok();
        let (s, warning) = Settings::load(&path);
        assert_eq!(s, Settings::default());
        assert!(warning.is_some() && path.with_extension("json.bad").exists());
        std::fs::remove_file(path.with_extension("json.bad")).ok();
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn truncated_wrong_typed_and_unknown_entries_still_load() {
        let d = crate::safeio::test_dir::TestDir::new("settings-hard");
        let path = d.path("s.json");
        let write = |p: &Path, t: &str| std::fs::write(p, t).unwrap_or_else(|e| panic!("{e}"));
        let s = Settings {
            font_size: 15.0,
            ..Settings::default()
        };
        assert_eq!(s.save(&path), Ok(()));
        let full = std::fs::read_to_string(&path).unwrap_or_default();

        write(&path, &full[..full.len() / 2]);
        let (back, warning) = Settings::load(&path);
        assert_eq!(back, Settings::default());
        assert!(
            warning.is_some_and(|w| w.contains("damaged"))
                && path.with_extension("json.bad").exists()
        );

        let text = r#"{"font_size":15.0,"undo_levels":"many","nothing_known":1,
            "safety":{"backups":4,"autosave":"yes"},"layout":{"window":7,"arrangement":3}}"#;
        write(&path, text);
        let (back, warning) = Settings::load(&path);
        assert_eq!(
            (back.font_size, back.undo_levels, back.safety.backups),
            (15.0, 50, 4)
        );
        assert_eq!(
            (back.safety.autosave, back.layout.arrangement.damaged),
            (true, true)
        );
        let w = warning.unwrap_or_default();
        assert!(
            w.contains("undo_levels")
                && w.contains("safety.autosave")
                && w.contains("layout.window"),
            "{w}"
        );

        write(&path, "\u{feff}{\"new_in_a_later_version\":true}");
        assert_eq!(Settings::load(&path), (Settings::default(), None));
    }

    #[test]
    fn names_from_before_the_product_was_renamed_are_still_read() {
        let d = crate::safeio::test_dir::TestDir::new("settings-old-names");
        let program = d.path("femos.exe");
        let write = |p: &Path, t: &str| std::fs::write(p, t).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(defaults_file_beside(&program), d.path(DEFAULTS_FILE));
        write(&d.path(OLD_DEFAULTS_FILE), r#"{"undo_levels":7}"#);
        assert_eq!(defaults_file_beside(&program), d.path(OLD_DEFAULTS_FILE));
        write(&d.path(DEFAULTS_FILE), "{}");
        assert_eq!(defaults_file_beside(&program), d.path(DEFAULTS_FILE));

        // The owner's accent as older settings files name it.
        let user = d.path("settings.json");
        write(
            &user,
            r#"{"appearance":{"primary":"Stressfield"},"undo_levels":9}"#,
        );
        let (s, warning) = Settings::load(&user);
        assert_eq!(warning, None);
        assert_eq!(
            (s.appearance.primary, s.undo_levels),
            (crate::theme::tokens::Primary::Femos, 9)
        );
        assert!(Settings::default_path().is_none_or(|p| p.ends_with("FEMOS/settings.json")));
    }

    #[test]
    fn company_defaults_lie_under_the_user_file() {
        let d = crate::safeio::test_dir::TestDir::new("settings-layers");
        let (company, user) = (d.path(DEFAULTS_FILE), d.path("user.json"));
        let write = |p: &Path, t: &str| std::fs::write(p, t).unwrap_or_else(|e| panic!("{e}"));
        write(
            &company,
            r#"{"undo_levels":7,"safety":{"backups":3,"autosave_seconds":30}}"#,
        );
        write(&user, r#"{"safety":{"backups":9}}"#);
        let (s, warning) = Settings::load_layered(Some(&company), Some(&user));
        assert_eq!(warning, None);
        assert_eq!(
            (s.undo_levels, s.safety.backups, s.safety.autosave_seconds),
            (7, 9, 30)
        );
        let (s, _) = Settings::load_layered(Some(&company), Some(&d.path("absent.json")));
        assert_eq!(s.safety.backups, 3);
    }
}
