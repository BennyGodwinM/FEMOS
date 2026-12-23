//! Test d: a pane dragged out, docked on each side and brought back; two views
//! tiled; a layout saved and loaded. All by pointer and keys.

use super::*;
use crate::dock::arrange::DOCK_SIZE;
use crate::dock::geom;
use crate::dock::model::Zone;
use crate::settings::Pane;
use eframe::egui::Key;

/// What a pane is picked up by: its tab, or its caption when it stands alone.
fn handle(h: &Harness, pane: Pane) -> Pos2 {
    let found = h.find(|n| n.role == Role::Tab && n.name == pane.label());
    match found.first() {
        Some(tab) => h.centre(tab),
        None => caption(h, pane),
    }
}

/// A point on a pane's caption, clear of its buttons.
fn caption(h: &Harness, pane: Pane) -> Pos2 {
    let name = format!("{} caption", pane.label());
    let found = h.find(|n| n.role == Role::TitleBar && n.name == name);
    let rect = found
        .last()
        .and_then(|f| f.rect)
        .expect("the pane's caption");
    pos2(rect.left() + 60.0, rect.center().y)
}

fn guide(h: &Harness, zone: Zone) -> Pos2 {
    let area = h.state().dock.area.expect("the dock area");
    geom::edge_guides::<Pane>(area, DOCK_SIZE)
        .find(|g| g.zone == zone)
        .map(|g| g.square.center())
        .expect("a guide on that side")
}

fn floats(h: &Harness) -> usize {
    h.state().settings.layout.arrangement.panes.floats.len()
}

#[test]
fn a_tab_floats_and_docks_on_every_side() {
    let mut h = tests_audit::cantilever();
    let pane = Pane::PostProcessing;
    let side = |h: &Harness| h.state().settings.layout.arrangement.panes.side_of(pane);
    for zone in [Zone::Right, Zone::Top, Zone::Bottom, Zone::Left] {
        let from = handle(&h, pane);
        let open = pos2(1000.0, 330.0);
        h.drag(from, open, 8);
        assert_eq!(floats(&h), 1, "{zone:?}: {:?}", h.log_tail(4));
        let (_, wrong) = h.audit();
        assert!(wrong.is_empty(), "floating: {wrong:#?}");
        let from = caption(&h, pane);
        let to = guide(&h, zone);
        h.drag(from, to, 8);
        assert_eq!(floats(&h), 0, "{zone:?}");
        assert_eq!(side(&h), Some(zone));
    }
}

#[test]
fn two_views_tile_and_a_saved_layout_comes_back() {
    let mut h = tests_audit::cantilever();
    h.click_role_name(Role::Button, "New View");
    assert_eq!(h.state().views.len(), 2);
    let canvases = |h: &Harness| h.find(|n| n.role == Role::Canvas).len();
    assert_eq!(canvases(&h), 1);
    h.menu(&["Window", "Tile Vertically"]);
    assert_eq!(canvases(&h), 2, "{:?}", h.log_tail(4));

    h.menu(&["Window", "Save Layout As..."]);
    h.type_text("Two views");
    h.key(Key::Enter);
    let kept = h.state().settings.layout.arrangement.clone();
    assert!(h.state().settings.layout.named.contains_key("Two views"));

    h.menu(&["Window", "Tabbed Views"]);
    assert_ne!(h.state().settings.layout.arrangement.views, kept.views);
    h.menu(&["Window", "Load Layout", "Two views"]);
    assert_eq!(h.state().settings.layout.arrangement.views, kept.views);
    assert_eq!(h.state().settings.layout.arrangement.panes, kept.panes);
    assert_eq!(canvases(&h), 2);
    // It is on disk, not only in memory.
    let written = std::fs::read_to_string(h.dir.path("settings.json")).expect("settings");
    assert!(written.contains("Two views"));
}
