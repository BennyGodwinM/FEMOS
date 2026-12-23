//! FEMAP-style window behaviour: dockable, floating and auto-hiding panes,
//! several graphics views, movable toolbars and named layouts.
//!
//! `model` and `geom` are pure; `ui` and `views` draw them.

pub mod arrange;
pub mod bars;
pub mod customize;
pub mod geom;
pub mod look;
pub mod model;
pub mod shot;
pub mod ui;
pub mod views;

#[cfg(test)]
mod drag_tests;

use crate::settings::Pane;
use crate::state::AppState;
use arrange::{Arrangement, Stored};
use eframe::egui::{Pos2, Rect};
use model::What;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Window-behaviour commands.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    TileHorizontal,
    TileVertical,
    Cascade,
    /// All views as tabs again.
    TabViews,
    NextView,
    NextPane,
    ActivateView(u32),
    /// Ask for a name.
    SaveLayoutAs,
    SaveLayout(String),
    LoadLayout(String),
    DeleteLayout(String),
    /// Write the arrangement to a file the user picks, and read one back.
    ExportLayout,
    ExportLayoutTo(PathBuf),
    ImportLayout,
    ImportLayoutFrom(PathBuf),
    Customize,
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::TileHorizontal => "Tile Horizontally".into(),
            Action::TileVertical => "Tile Vertically".into(),
            Action::Cascade => "Cascade".into(),
            Action::TabViews => "Tabbed Views".into(),
            Action::NextView => "Next View".into(),
            Action::NextPane => "Next Pane".into(),
            Action::ActivateView(n) => format!("View {n}"),
            Action::SaveLayoutAs => "Save Layout As...".into(),
            Action::SaveLayout(n) => format!("Save Layout {n}"),
            Action::LoadLayout(n) => n.clone(),
            Action::DeleteLayout(n) => format!("Delete {n}"),
            Action::ExportLayout => "Save Layout to File...".into(),
            Action::ExportLayoutTo(p) => format!("Save Layout to {}", p.display()),
            Action::ImportLayout => "Load Layout from File...".into(),
            Action::ImportLayoutFrom(p) => format!("Load Layout from {}", p.display()),
            Action::Customize => "Customize...".into(),
        }
    }
}

/// What a drag is moving.
#[derive(Clone, PartialEq, Debug)]
pub enum Moving {
    Pane(What<Pane>),
    View(u32),
    Toolbar(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Drag {
    pub moving: Moving,
    pub from: Pos2,
    /// Past the threshold, so that a click is not a move.
    pub live: bool,
    /// Where the pointer holds a floating window, and where the window was.
    pub grab: Option<([f32; 2], [f32; 2])>,
    /// A pointer position given by a picture run, in place of the mouse.
    pub staged: Option<Pos2>,
}

/// An auto-hidden group shown over the window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flyout {
    pub pane: Pane,
    /// Opened by a click: stays until a click elsewhere.
    pub sticky: bool,
    /// When the pointer left it.
    pub left_at: Option<f64>,
}

/// A place something can be dropped on, as drawn in the last frame.
#[derive(Clone, PartialEq, Debug)]
pub struct Hit<T> {
    pub anchor: T,
    pub rect: Rect,
    pub caption: Rect,
    pub tabs: Vec<(T, Rect)>,
    pub floating: bool,
}

/// What the window behaviour remembers between frames; nothing here is saved.
#[derive(Default)]
pub struct Workspace {
    pub drag: Option<Drag>,
    pub flyout: Option<Flyout>,
    /// A strip tab the pointer rests on, and since when.
    pub hover: Option<(Pane, f64)>,
    pub hits: Vec<Hit<Pane>>,
    pub view_hits: Vec<Hit<u32>>,
    /// The window size and file the pane sizes were last worked out for.
    pub sized_for: Option<([f32; 2], String)>,
    /// The area the panes and views share, and the graphics part of it.
    pub area: Option<Rect>,
    pub view_area: Option<Rect>,
    /// The view whose options the settings hold.
    pub owner: u32,
    /// The name being typed in Save Layout As.
    pub naming: Option<String>,
    pub customize: Option<customize::Customize>,
    pub toolbars: bars::Runtime,
    /// Floating panes that have their own OS window open.
    pub native_open: BTreeSet<Pane>,
    /// The pane last clicked in, and one a key asked to make current.
    pub current: Option<Pane>,
    pub focus: Option<Pane>,
    /// Bring floating windows to the front at the next frame.
    pub raise_floats: bool,
}

/// Handles the window commands.
pub fn run(s: &mut AppState, action: Action) {
    match action {
        Action::TileHorizontal => views::tile(s, views::Tile::Horizontal),
        Action::TileVertical => views::tile(s, views::Tile::Vertical),
        Action::Cascade => views::tile(s, views::Tile::Cascade),
        Action::TabViews => views::tile(s, views::Tile::Tabs),
        Action::NextView => views::next(s),
        Action::NextPane => ui::next_pane(s),
        Action::ActivateView(n) => views::activate(s, n),
        Action::SaveLayoutAs => s.dock.naming = Some(String::new()),
        Action::SaveLayout(name) => save_named(s, &name),
        Action::LoadLayout(name) => load_named(s, &name),
        Action::DeleteLayout(name) => {
            if s.settings.layout.named.remove(&name).is_some() {
                s.log.info(format!("Layout '{name}' deleted."));
                s.save_settings();
            }
        }
        Action::ExportLayout => {
            let dialog = crate::filedialog::FileDialog::new()
                .add_filter("Stressfield layout", &["json"])
                .set_file_name("layout.json");
            if let Some(path) = dialog.save_file() {
                run(s, Action::ExportLayoutTo(path));
            }
        }
        Action::ExportLayoutTo(path) => {
            let written = current(s)
                .to_json()
                .and_then(|t| crate::safeio::write_atomic(&path, t.as_bytes()));
            match written {
                Ok(()) => s.log.info(format!("Layout saved to {}", path.display())),
                Err(e) => s
                    .log
                    .error(format!("Cannot save the layout to {}: {e}", path.display())),
            }
        }
        Action::ImportLayout => {
            let dialog =
                crate::filedialog::FileDialog::new().add_filter("Stressfield layout", &["json"]);
            if let Some(path) = dialog.pick_file() {
                run(s, Action::ImportLayoutFrom(path));
            }
        }
        Action::ImportLayoutFrom(path) => {
            let read = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| Stored::from_json(&t));
            match read {
                Ok(stored) => apply(s, stored),
                Err(e) => {
                    s.log.warn(format!(
                        "The layout file {} cannot be used ({e}); the FEMAP default is shown.",
                        path.display()
                    ));
                    s.settings.layout.activate(Pane::Messages);
                    reset(s, arrange::FEMAP);
                }
            }
        }
        Action::Customize => s.dock.customize = Some(customize::Customize::default()),
    }
}

/// The arrangement and toolbars as they are now.
pub fn current(s: &mut AppState) -> Stored {
    views::capture(s);
    Stored {
        arrangement: s.settings.layout.arrangement.clone(),
        toolbars: s.settings.toolbars.places(),
    }
}

fn save_named(s: &mut AppState, name: &str) {
    let name = name.trim().to_string();
    if name.is_empty() || arrange::BUILT_IN.contains(&name.as_str()) {
        s.log
            .warn("Give the layout a name of its own; the built-in ones cannot be replaced.");
        return;
    }
    let stored = current(s);
    s.settings.layout.named.insert(name.clone(), stored);
    s.log.info(format!("Layout '{name}' saved."));
    s.save_settings();
}

/// Loads a layout by name. A name that is not known leaves things as they are.
fn load_named(s: &mut AppState, name: &str) {
    if let Some(mut a) = Arrangement::built_in(name) {
        a.sanitise();
        apply(
            s,
            Stored {
                arrangement: a,
                toolbars: Vec::new(),
            },
        );
    } else if let Some(stored) = s.settings.layout.named.get(name).cloned() {
        apply(s, stored);
    } else {
        s.log.warn(format!("There is no layout called '{name}'."));
    }
}

/// Puts the default layout the settings name back, toolbars excluded.
pub fn reset(s: &mut AppState, name: &str) {
    let name =
        if Arrangement::built_in(name).is_some() || s.settings.layout.named.contains_key(name) {
            name.to_string()
        } else {
            arrange::FEMAP.to_string()
        };
    load_named(s, &name);
}

fn apply(s: &mut AppState, mut stored: Stored) {
    stored.arrangement.sanitise();
    if stored.arrangement.damaged {
        s.log
            .warn("That layout was damaged; the FEMAP default is shown.");
        stored.arrangement.damaged = false;
    }
    // A layout without views of its own keeps the ones open.
    if stored.arrangement.saved.is_empty() {
        views::capture(s);
        let now = &s.settings.layout.arrangement;
        stored.arrangement.views = now.views.clone();
        stored.arrangement.saved = now.saved.clone();
        stored.arrangement.active_view = now.active_view;
    }
    s.settings.layout.arrangement = stored.arrangement;
    if !stored.toolbars.is_empty() {
        s.settings.toolbars.bars = stored.toolbars;
        s.settings.toolbars.sanitise();
    }
    s.dock.flyout = None;
    s.dock.drag = None;
    s.dock.native_open.clear();
    views::restore(s);
    s.save_settings();
}

/// Says once when the stored arrangement could not be read.
pub fn report_damage(s: &mut AppState) {
    if std::mem::take(&mut s.settings.layout.arrangement.damaged) {
        s.log
            .warn("The saved window layout was damaged; the FEMAP default is shown.");
        s.settings.layout.activate(Pane::Messages);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrange::{CLASSIC, FEMAP};
    use model::Zone;

    fn state() -> AppState {
        AppState::new(crate::settings::Settings::default(), None)
    }

    #[test]
    fn named_layouts_save_and_load() {
        let mut s = state();
        run(&mut s, Action::LoadLayout(CLASSIC.into()));
        let side = |s: &AppState| {
            s.settings
                .layout
                .arrangement
                .panes
                .side_of(Pane::EntityEditor)
        };
        assert_eq!(side(&s), Some(Zone::Right));
        run(&mut s, Action::SaveLayout("  mine ".into()));
        run(&mut s, Action::SaveLayout(FEMAP.into()));
        assert_eq!(s.settings.layout.names(), [FEMAP, CLASSIC, "mine"]);
        run(&mut s, Action::LoadLayout(FEMAP.into()));
        assert_eq!(side(&s), Some(Zone::Left));
        run(&mut s, Action::LoadLayout("mine".into()));
        assert_eq!(side(&s), Some(Zone::Right));
        run(&mut s, Action::LoadLayout("nothing".into()));
        assert_eq!(side(&s), Some(Zone::Right));
        run(&mut s, Action::DeleteLayout("mine".into()));
        assert_eq!(s.settings.layout.names(), [FEMAP, CLASSIC]);
    }

    #[test]
    fn a_layout_file_round_trips_and_a_bad_one_gives_the_default() {
        let d = crate::safeio::test_dir::TestDir::new("layout-file");
        let path = d.path("l.json");
        let mut s = state();
        run(&mut s, Action::LoadLayout(CLASSIC.into()));
        run(&mut s, Action::ExportLayoutTo(path.clone()));
        run(&mut s, Action::LoadLayout(FEMAP.into()));
        run(&mut s, Action::ImportLayoutFrom(path.clone()));
        let side = |s: &AppState| {
            s.settings
                .layout
                .arrangement
                .panes
                .side_of(Pane::EntityEditor)
        };
        assert_eq!(side(&s), Some(Zone::Right));
        assert_eq!(std::fs::write(&path, "{ broken").ok(), Some(()));
        run(&mut s, Action::ImportLayoutFrom(path));
        assert_eq!(side(&s), Some(Zone::Left));
        assert!(s
            .log
            .entries
            .iter()
            .any(|e| e.text.contains("cannot be used")));
    }
}
