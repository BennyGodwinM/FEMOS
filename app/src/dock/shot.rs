//! `--show dock:...` states, so the window behaviour can be seen in a picture.
//!
//! | Spec | State |
//! |---|---|
//! | `dock:floating` | PostProcessing floating, the View toolbar floating |
//! | `dock:autohide` | The left and bottom groups unpinned, Entity Editor flown out |
//! | `dock:guides` | Messages part-way through a drag, over the graphics area |
//! | `dock:tiled` | Four views tiled, each with its own direction and contour |
//! | `dock:cascade` | Three views cascaded |
//! | `dock:vertical` | Toolbars docked at the left, right and bottom |
//! | `dock:customize` | The Customize window, with a toolbar of the user's |
//! | `dock:layout:<name>` | A layout by name: `femap` or `classic` |
//! | `dock:native` | PostProcessing floating as a window of the operating system |

use super::model::What;
use super::{arrange, views, Action, Drag, Flyout, Moving};
use crate::commands::{self, Command};
use crate::gfx::config::{DisplayMode, View};
use crate::settings::Pane;
use crate::state::AppState;
use crate::toolbars::Edge;
use eframe::egui::pos2;

#[derive(Clone, PartialEq, Debug)]
pub enum Show {
    Floating,
    Autohide,
    Guides,
    Tiled,
    Cascade,
    Vertical,
    Customize,
    Layout(&'static str),
    Native,
}

impl Show {
    pub fn parse(parts: &[&str]) -> Option<Show> {
        Some(match parts {
            ["floating"] => Show::Floating,
            ["autohide"] => Show::Autohide,
            ["guides"] => Show::Guides,
            ["tiled"] => Show::Tiled,
            ["cascade"] => Show::Cascade,
            ["vertical"] => Show::Vertical,
            ["customize"] => Show::Customize,
            ["layout", "femap"] => Show::Layout(arrange::FEMAP),
            ["layout", "classic"] => Show::Layout(arrange::CLASSIC),
            ["native"] => Show::Native,
            _ => return None,
        })
    }

    pub fn apply(&self, s: &mut AppState) {
        match self {
            Show::Floating => {
                let panes = &mut s.settings.layout.arrangement.panes;
                panes.float(
                    What::Tab(Pane::PostProcessing),
                    [520.0, 70.0],
                    [340.0, 460.0],
                );
                move_bar(s, "view", Edge::Float, [900.0, 130.0]);
            }
            Show::Autohide => {
                let panes = &mut s.settings.layout.arrangement.panes;
                panes.set_pinned(Pane::ModelInfo, false);
                panes.set_pinned(Pane::Messages, false);
                panes.activate(Pane::EntityEditor);
                s.dock.flyout = Some(Flyout {
                    pane: Pane::EntityEditor,
                    sticky: true,
                    left_at: None,
                });
            }
            Show::Guides => {
                // Held over the middle of the graphics area of the usual window.
                s.dock.drag = Some(Drag {
                    moving: Moving::Pane(What::Tab(Pane::Messages)),
                    from: pos2(0.0, 0.0),
                    live: true,
                    grab: None,
                    staged: Some(pos2(923.0, 406.0)),
                });
            }
            Show::Tiled => {
                let directions = [View::Isometric, View::Top, View::Front, View::Dimetric];
                for (i, direction) in directions.into_iter().enumerate() {
                    if i > 0 {
                        views::new_view(s);
                    }
                    commands::dispatch(s, Command::Orient(direction));
                    contoured(s, i);
                }
                views::tile(s, views::Tile::Vertical);
                views::activate(s, 2);
            }
            Show::Cascade => {
                for direction in [View::Top, View::Front] {
                    views::new_view(s);
                    commands::dispatch(s, Command::Orient(direction));
                }
                views::activate(s, 2);
                commands::dispatch(s, Command::Window(Action::Cascade));
            }
            Show::Vertical => {
                move_bar(s, "orient", Edge::Left, [0.0; 2]);
                move_bar(s, "model", Edge::Left, [0.0; 2]);
                move_bar(s, "mesh", Edge::Right, [0.0; 2]);
                move_bar(s, "loads", Edge::Right, [0.0; 2]);
                move_bar(s, "post", Edge::Bottom, [0.0; 2]);
            }
            Show::Customize => {
                let t = &mut s.settings.toolbars;
                let id = t.create("My Tools").unwrap_or_default();
                t.contents.insert(
                    id.clone(),
                    [
                        "autoscale",
                        "orient_top",
                        "orient_iso",
                        crate::toolbars::SEPARATOR,
                        "post_toggle_contour",
                        "post_toggle_deform",
                    ]
                    .map(String::from)
                    .to_vec(),
                );
                s.dock.customize = Some(super::customize::Customize {
                    bar: id,
                    ..Default::default()
                });
            }
            Show::Layout(name) => super::run(s, Action::LoadLayout((*name).to_string())),
            Show::Native => {
                s.settings.chrome.native_floating = true;
                s.settings.layout.arrangement.panes.float(
                    What::Tab(Pane::PostProcessing),
                    [420.0, 120.0],
                    [340.0, 460.0],
                );
            }
        }
    }
}

fn move_bar(s: &mut AppState, id: &str, edge: Edge, pos: [f32; 2]) {
    let mut places = s.settings.toolbars.places();
    if let Some(p) = places.iter_mut().find(|p| p.id == id) {
        p.edge = edge;
        p.pos = pos;
        p.row = 0;
    }
    s.settings.toolbars.bars = places;
}

/// Gives view `i` of the tiled picture its own results.
fn contoured(s: &mut AppState, i: usize) {
    let vector = ["T3 Translation", "Plate Top VonMises Stress"][i % 2];
    let found = s.doc.results.sets.first().and_then(|r| r.vector(vector));
    let name = found
        .or_else(|| s.doc.results.sets.first().and_then(|r| r.vectors.get(i)))
        .map(|v| v.name.clone());
    if i == 2 {
        commands::dispatch(s, Command::RenderStyle(DisplayMode::Wireframe));
        return;
    }
    if let (Some(name), Some(v)) = (name, s.viewport_mut()) {
        v.display.output_set = Some(1);
        v.display.vector = Some(name);
        v.display.contour = true;
        v.display.deform = i == 3;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dock_state_applies_and_keeps_every_pane() {
        for spec in [
            "floating",
            "autohide",
            "guides",
            "tiled",
            "cascade",
            "vertical",
            "customize",
            "layout:classic",
        ] {
            let parts: Vec<&str> = spec.split(':').collect();
            let show = Show::parse(&parts);
            assert!(show.is_some(), "{spec}");
            let mut s = AppState::new(Default::default(), None);
            commands::dispatch(&mut s, Command::OpenExample);
            if let Some(show) = show {
                show.apply(&mut s);
            }
            let items = s.settings.layout.arrangement.panes.items();
            assert_eq!(items.len(), Pane::ALL.len(), "{spec}");
        }
        assert_eq!(Show::parse(&["nothing"]), None);
    }
}
