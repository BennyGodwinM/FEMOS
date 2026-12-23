//! Preferences, stored as JSON. Nothing the program assumes is hidden from here.

use crate::theme::{Palette, ThemeChoice};
use serde::{Deserialize, Serialize};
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
}

impl Pane {
    pub const ALL: [Pane; 5] = [Pane::ModelInfo, Pane::EntityEditor, Pane::MeshingToolbox, Pane::Messages, Pane::DataTable];
    pub fn label(self) -> &'static str {
        match self {
            Pane::ModelInfo => "Model Info",
            Pane::EntityEditor => "Entity Editor",
            Pane::MeshingToolbox => "Meshing Toolbox",
            Pane::Messages => "Messages",
            Pane::DataTable => "Data Table",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Pane::ModelInfo => "model-info",
            Pane::EntityEditor => "entity-editor",
            Pane::MeshingToolbox => "meshing-toolbox",
            Pane::Messages => "messages",
            Pane::DataTable => "data-table",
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
    pub visible: [bool; 5],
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
            visible: [true; 5],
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
            Pane::EntityEditor | Pane::MeshingToolbox => self.right_tab = p,
            Pane::Messages | Pane::DataTable => self.bottom_tab = p,
            Pane::ModelInfo => {}
        }
    }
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
    pub solvers: Vec<SolverEntry>,
    pub graphics: Graphics,
    pub layout: Layout,
    /// Deck writer choices, as last used in File > Export.
    pub export: crate::interop::ExportSettings,
}

impl Default for Settings {
    fn default() -> Self {
        let solver = |key: &str, name: &str| SolverEntry { key: key.into(), name: name.into(), ..SolverEntry::default() };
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
            solvers: vec![solver("mystran", "MYSTRAN"), solver("calculix", "CalculiX"), solver("nastran95", "NASA NASTRAN-95")],
            graphics: Graphics::default(),
            layout: Layout::default(),
            export: Default::default(),
        }
    }
}

impl Settings {
    /// `%APPDATA%\Stressfield\settings.json`, if the variable is set.
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Stressfield").join("settings.json"))
    }

    /// Reads settings. A missing file gives the defaults. An unreadable one also
    /// gives the defaults, plus a warning, and is kept beside itself as `.bad`.
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), None),
            Err(e) => return (Settings::default(), Some(format!("Cannot read {}: {e}", path.display()))),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut s) => {
                s.sanitise();
                (s, None)
            }
            Err(e) => {
                let bad = path.with_extension("json.bad");
                let kept = match std::fs::copy(path, &bad) {
                    Ok(_) => format!("a copy was kept as {}", bad.display()),
                    Err(c) => format!("it could not be copied aside ({c})"),
                };
                (Settings::default(), Some(format!("Settings file is damaged ({e}); using defaults, {kept}")))
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    /// Keeps a hand-edited file from making the window unusable.
    pub fn sanitise(&mut self) {
        let clamp = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.ui_scale = clamp(self.ui_scale, 0.6, 2.5, 1.0);
        self.font_size = clamp(self.font_size, 9.0, 22.0, 12.5);
        let l = &mut self.layout;
        l.left_width = clamp(l.left_width, 160.0, 700.0, 270.0);
        l.right_width = clamp(l.right_width, 220.0, 800.0, 340.0);
        l.bottom_height = clamp(l.bottom_height, 80.0, 600.0, 180.0);
        l.window = [clamp(l.window[0], 800.0, 7680.0, 1440.0), clamp(l.window[1], 500.0, 4320.0, 880.0)];
        self.undo_levels = self.undo_levels.min(1000);
        self.recent_count = self.recent_count.min(30);
        self.toolbars.sanitise();
        self.chrome.sanitise();
        self.graphics.view.sanitise();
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
        let path = std::env::temp_dir().join(format!("stressfield-settings-{}.json", std::process::id()));
        let mut s = Settings { theme: ThemeChoice::Light, font_size: 14.0, undo_levels: 7, ..Settings::default() };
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
        let path = std::env::temp_dir().join(format!("stressfield-bad-{}.json", std::process::id()));
        std::fs::write(&path, "{ not json").ok();
        let (s, warning) = Settings::load(&path);
        assert_eq!(s, Settings::default());
        assert!(warning.is_some() && path.with_extension("json.bad").exists());
        std::fs::remove_file(path.with_extension("json.bad")).ok();
        std::fs::remove_file(&path).ok();
    }
}
