//! Preferences, stored as JSON. Nothing the program assumes is hidden from here.

use crate::theme::{Palette, ThemeChoice};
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
            dark_top: [24, 50, 102],
            dark_bottom: [0, 0, 0],
            light_top: [176, 198, 236],
            light_bottom: [250, 251, 254],
            node: [230, 232, 236],
            line_element: [255, 196, 66],
            shell_element: [86, 156, 214],
            solid_element: [120, 180, 140],
            connection: [214, 112, 214],
            mass: [240, 130, 80],
            load: [255, 92, 92],
            constraint: [80, 200, 220],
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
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

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Visibility in the order of `Pane::ALL`.
    #[serde(deserialize_with = "pane_flags")]
    pub visible: [bool; 8],
    pub left_width: f32,
    pub right_width: f32,
    pub bottom_height: f32,
    pub right_tab: Pane,
    pub bottom_tab: Pane,
    pub window: [f32; 2],
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            visible: [true; 8],
            left_width: 270.0,
            right_width: 340.0,
            bottom_height: 180.0,
            right_tab: Pane::EntityEditor,
            bottom_tab: Pane::Messages,
            window: [1440.0, 880.0],
        }
    }
}

impl Layout {
    pub fn shows(&self, p: Pane) -> bool {
        self.visible[p as usize]
    }
    pub fn set_shown(&mut self, p: Pane, on: bool) {
        self.visible[p as usize] = on;
    }
    /// Shows a pane and brings its tab to the front.
    pub fn activate(&mut self, p: Pane) {
        self.set_shown(p, true);
        match p {
            Pane::EntityEditor
            | Pane::MeshingToolbox
            | Pane::PostProcessing
            | Pane::StrengthChecks
            | Pane::Script => self.right_tab = p,
            Pane::Messages | Pane::DataTable => self.bottom_tab = p,
            Pane::ModelInfo => {}
        }
    }
}

/// A file written before a pane existed shows the new one.
fn pane_flags<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[bool; 8], D::Error> {
    let stored = Vec::<bool>::deserialize(d)?;
    let mut out = [true; 8];
    out.iter_mut().zip(stored).for_each(|(o, s)| *o = s);
    Ok(out)
}

/// The machine-wide defaults file, looked for beside the program.
pub const DEFAULTS_FILE: &str = "stressfield.defaults.json";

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
    pub dark: Palette,
    #[serde(deserialize_with = "crate::theme::light_palette")]
    pub light: Palette,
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
    pub geometry: crate::geometry::settings::GeometrySettings,
    /// Script folders, limits and the script toolbar.
    pub script: crate::script::ScriptSettings,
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
            dark: Palette::dark(),
            light: Palette::light(),
            toolbars: Default::default(),
            chrome: Default::default(),
            ui_scale: 1.0,
            font_size: 12.5,
            undo_levels: 50,
            recent_count: 8,
            recent: Vec::new(),
            startup: Startup::Empty,
            ask_save_imported: true,
            solvers: vec![
                solver("mystran", "MYSTRAN"),
                solver("calculix", "CalculiX"),
                solver("nastran95", "NASA NASTRAN-95"),
            ],
            analysis: Default::default(),
            graphics: Graphics::default(),
            layout: Layout::default(),
            export: Default::default(),
            post: Default::default(),
            meshing: Default::default(),
            geometry: Default::default(),
            script: Default::default(),
            safety: Default::default(),
        }
    }
}

impl Settings {
    /// `%APPDATA%\Stressfield\settings.json`, if the variable is set.
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(|d| PathBuf::from(d).join("Stressfield").join("settings.json"))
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
        let clamp =
            |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.meshing.sanitise();
        self.geometry.sanitise();
        self.ui_scale = clamp(self.ui_scale, 0.6, 2.5, 1.0);
        self.font_size = clamp(self.font_size, 9.0, 22.0, 12.5);
        let l = &mut self.layout;
        l.left_width = clamp(l.left_width, 160.0, 700.0, 270.0);
        l.right_width = clamp(l.right_width, 220.0, 800.0, 340.0);
        l.bottom_height = clamp(l.bottom_height, 80.0, 600.0, 180.0);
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
        let path =
            std::env::temp_dir().join(format!("stressfield-settings-{}.json", std::process::id()));
        let mut s = Settings {
            theme: ThemeChoice::Light,
            font_size: 14.0,
            undo_levels: 7,
            ..Settings::default()
        };
        s.dark.accent = [1, 2, 3];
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
        let path =
            std::env::temp_dir().join(format!("stressfield-bad-{}.json", std::process::id()));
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
            "safety":{"backups":4,"autosave":"yes"},"layout":{"window":7,"left_width":300}}"#;
        write(&path, text);
        let (back, warning) = Settings::load(&path);
        assert_eq!(
            (back.font_size, back.undo_levels, back.safety.backups),
            (15.0, 50, 4)
        );
        assert_eq!(
            (back.safety.autosave, back.layout.left_width),
            (true, 300.0)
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
