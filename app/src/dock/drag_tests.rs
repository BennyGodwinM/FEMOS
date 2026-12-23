//! The real window code driven by made-up pointer events in a headless egui
//! context: presses, moves and releases, as a mouse would send them.

use super::arrange::DOCK_SIZE;
use super::geom;
use super::model::Zone;
use super::{views, Action};
use crate::commands::{self, Command};
use crate::settings::Pane;
use crate::state::AppState;
use crate::toolbars::Edge;
use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect};

struct Rig {
    ctx: egui::Context,
    s: AppState,
    time: f64,
}

impl Rig {
    fn new() -> Rig {
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        commands::dispatch(&mut s, Command::OpenExample);
        let mut rig = Rig {
            ctx: egui::Context::default(),
            s,
            time: 0.0,
        };
        rig.settle();
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 880.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut queued = Vec::new();
        let s = &mut self.s;
        let mut output = self.ctx.run_ui(input, |ui| {
            queued.extend(crate::toolbars::show(ui, s, false));
            egui::CentralPanel::default_margins()
                .frame(egui::Frame::new())
                .show(ui, |ui| super::ui::show(ui, s, &mut queued));
        });
        // There is no painter to take them.
        output.textures_delta.clear();
        for c in queued {
            commands::dispatch(&mut self.s, c);
        }
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn press(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Self::button(at, true)]);
    }

    fn move_to(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(Vec::new());
    }

    fn release(&mut self, at: Pos2) {
        self.frame(vec![Self::button(at, false)]);
        self.settle();
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.press(from);
        self.move_to(from + vec2(20.0, -20.0));
        self.move_to(to);
        self.release(to);
    }

    fn click(&mut self, at: Pos2) {
        self.press(at);
        self.release(at);
    }

    fn double_click(&mut self, at: Pos2) {
        self.press(at);
        self.frame(vec![Self::button(at, false)]);
        self.frame(vec![Self::button(at, true)]);
        self.release(at);
    }

    fn tab(&self, pane: Pane) -> Pos2 {
        self.s
            .dock
            .hits
            .iter()
            .flat_map(|h| &h.tabs)
            .find(|t| t.0 == pane)
            .map_or(pos2(-1.0, -1.0), |t| t.1.center())
    }

    fn caption(&self, pane: Pane) -> Pos2 {
        self.s
            .dock
            .hits
            .iter()
            .find(|h| h.anchor == pane)
            .map_or(pos2(-1.0, -1.0), |h| {
                h.caption.left_center() + vec2(60.0, 0.0)
            })
    }

    fn edge_guide(&self, zone: Zone) -> Pos2 {
        let area = self.s.dock.area.unwrap_or(Rect::NOTHING);
        geom::edge_guides::<Pane>(area, DOCK_SIZE)
            .find(|g| g.zone == zone)
            .map_or(Pos2::ZERO, |g| g.square.center())
    }

    fn all_panes_present(&self) -> bool {
        let mut items = self.s.settings.layout.arrangement.panes.items();
        items.sort_unstable();
        items.dedup();
        items.len() == Pane::ALL.len()
    }

    fn side(&self, pane: Pane) -> Option<Zone> {
        self.s.settings.layout.arrangement.panes.side_of(pane)
    }

    fn floats(&self) -> usize {
        self.s.settings.layout.arrangement.panes.floats.len()
    }
}

#[test]
fn a_tab_dragged_to_an_edge_guide_docks_there() {
    let mut r = Rig::new();
    assert_eq!(r.side(Pane::EntityEditor), Some(Zone::Left));
    let (from, to) = (r.tab(Pane::EntityEditor), r.edge_guide(Zone::Right));
    r.drag(from, to);
    assert_eq!(r.side(Pane::EntityEditor), Some(Zone::Right));
    assert!(r.s.dock.drag.is_none() && r.all_panes_present());
}

#[test]
fn a_drag_that_ends_nowhere_floats_and_outside_the_window_returns() {
    let mut r = Rig::new();
    let before = r.s.settings.layout.arrangement.panes.clone();
    // Let go far outside: nothing changes.
    let from = r.caption(Pane::Messages);
    r.drag(from, pos2(4000.0, 3000.0));
    assert_eq!(r.s.settings.layout.arrangement.panes, before);
    // Let go over open graphics, away from the guides: it floats.
    r.drag(r.caption(Pane::Messages), pos2(1100.0, 300.0));
    assert_eq!(r.floats(), 1);
    assert!(r.all_panes_present());
    // A floating window moves with its caption and stays floating.
    let at = r.s.settings.layout.arrangement.panes.floats[0].pos;
    let from = r.caption(Pane::Messages);
    r.drag(from, from + vec2(-200.0, 90.0));
    let now = r.s.settings.layout.arrangement.panes.floats[0].pos;
    assert!((now[0] - at[0] + 200.0).abs() < 2.0 && (now[1] - at[1] - 90.0).abs() < 2.0);
    // A double click puts it back where it was.
    r.double_click(r.caption(Pane::Messages));
    assert_eq!(r.floats(), 0);
    assert_eq!(r.side(Pane::Messages), Some(Zone::Bottom));
}

#[test]
fn escape_cancels_a_drag() {
    let mut r = Rig::new();
    let before = r.s.settings.layout.arrangement.panes.clone();
    let from = r.caption(Pane::ModelInfo);
    r.press(from);
    r.move_to(r.edge_guide(Zone::Right));
    assert!(r.s.dock.drag.as_ref().is_some_and(|d| d.live));
    r.frame(vec![Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(r.s.dock.drag.is_none());
    r.release(r.edge_guide(Zone::Right));
    assert_eq!(r.s.settings.layout.arrangement.panes, before);
}

#[test]
fn a_double_click_on_a_caption_floats_the_group() {
    let mut r = Rig::new();
    r.double_click(r.caption(Pane::Messages));
    assert_eq!(r.floats(), 1);
    assert_eq!(
        r.s.settings.layout.arrangement.panes.floats[0]
            .group
            .tabs
            .len(),
        2
    );
    r.double_click(r.caption(Pane::Messages));
    assert_eq!(r.floats(), 0);
    assert!(r.all_panes_present());
}

#[test]
fn a_splitter_drags_and_stops_at_the_minimum() {
    let mut r = Rig::new();
    let width = |r: &Rig| {
        r.s.settings
            .layout
            .arrangement
            .extent(Pane::ModelInfo, super::model::Axis::Row)
    };
    let area = r.s.dock.area.unwrap_or(Rect::NOTHING);
    let y = area.center().y;
    let bar = pos2(area.left() + width(&r) + 2.0, y);
    r.drag(bar, pos2(area.left() + 462.0, y));
    assert!((width(&r) - 460.0).abs() < 3.0, "{}", width(&r));
    let bar = pos2(area.left() + width(&r) + 2.0, y);
    r.drag(bar, pos2(area.left() + 5.0, y));
    assert_eq!(width(&r), r.s.settings.chrome.group_min_width);
}

#[test]
fn an_unpinned_group_flies_out_from_its_strip_and_goes_back() {
    let mut r = Rig::new();
    let area = r.s.dock.area.unwrap_or(Rect::NOTHING);
    r.s.settings
        .layout
        .arrangement
        .panes
        .set_pinned(Pane::ModelInfo, false);
    r.settle();
    // The first name on the left strip.
    r.click(pos2(area.left() + 12.0, area.top() + 20.0));
    assert!(r.s.dock.flyout.is_some_and(|f| f.sticky));
    r.click(pos2(area.right() - 100.0, area.top() + 200.0));
    assert!(r.s.dock.flyout.is_none());
    // Hovering opens it after the delay, leaving closes it after the delay.
    r.move_to(pos2(area.left() + 12.0, area.top() + 20.0));
    for _ in 0..10 {
        r.frame(Vec::new());
    }
    assert!(r.s.dock.flyout.is_some_and(|f| !f.sticky));
    r.move_to(pos2(area.right() - 100.0, area.top() + 200.0));
    for _ in 0..10 {
        r.frame(Vec::new());
    }
    assert!(r.s.dock.flyout.is_none());
}

#[test]
fn a_toolbar_dragged_by_its_grip_docks_to_the_side() {
    let mut r = Rig::new();
    let grip =
        r.s.dock
            .toolbars
            .hits
            .iter()
            .find(|h| h.id == "orient")
            .map_or(Pos2::ZERO, |h| h.rect.left_center() + vec2(6.0, 0.0));
    r.drag(grip, pos2(6.0, 450.0));
    let edge = |r: &Rig| {
        let places = r.s.settings.toolbars.places();
        places.iter().find(|p| p.id == "orient").map(|p| p.edge)
    };
    assert_eq!(edge(&r), Some(Edge::Left));
    let grip =
        r.s.dock
            .toolbars
            .hits
            .iter()
            .find(|h| h.id == "orient")
            .map_or(Pos2::ZERO, |h| h.rect.center_top() + vec2(0.0, 5.0));
    r.drag(grip, pos2(700.0, 420.0));
    assert_eq!(edge(&r), Some(Edge::Float));
}

#[test]
fn a_view_tab_dragged_to_a_side_splits_the_graphics_area() {
    let mut r = Rig::new();
    commands::dispatch(&mut r.s, Command::NewView);
    r.settle();
    let tab = r.s.dock.view_hits[0]
        .tabs
        .iter()
        .find(|t| t.0 == 2)
        .map_or(Pos2::ZERO, |t| t.1.center());
    let over = r.s.dock.view_hits[0].rect.center();
    // The right arrow of the cross over the views.
    r.drag(tab, over + vec2(38.0, 0.0));
    let views_dock = &r.s.settings.layout.arrangement.views;
    assert_eq!(views_dock.groups().len(), 2);
    assert_eq!(views::active_number(&r.s), 2);
    // Clicking the other view activates it.
    let other =
        r.s.dock
            .view_hits
            .iter()
            .find(|h| h.anchor == 1)
            .map_or(Pos2::ZERO, |h| h.rect.center());
    r.click(other);
    assert_eq!(views::active_number(&r.s), 1);
    commands::dispatch(&mut r.s, Command::Window(Action::TabViews));
    r.settle();
    assert_eq!(r.s.dock.view_hits.len(), 1);
}
