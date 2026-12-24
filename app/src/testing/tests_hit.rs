//! What is found at a point where one thing lies over another: menus, pop-up
//! lists, tool tips, floating panes and dialogs over dialogs. Asked both ways
//! (see [`Harness::hit`] and [`Harness::walked`]).

use super::*;
use crate::commands::Command;
use std::collections::HashSet;

fn ids(h: &Harness) -> HashSet<accesskit::NodeId> {
    h.nodes().into_iter().map(|n| n.id).collect()
}

/// The controls that have come since `before`, each found at its own centre.
/// Returns how many there were.
fn found_where_they_are(h: &Harness, before: &HashSet<accesskit::NodeId>) -> usize {
    let new: Vec<Found> = h.find(|n| {
        !before.contains(&n.id) && n.clickable && n.enabled && n.role != Role::GenericContainer
    });
    let mut checked = 0;
    for n in &new {
        let Some(rect) = h.visible_rect(n) else {
            continue;
        };
        let at = rect.center();
        let got = |f: Option<Found>| f.map(|f| (f.id, f.role, f.name));
        let want = Some((n.id, n.role, n.name.clone()));
        assert_eq!(got(h.hit(at)), want, "hit test at {at:?}");
        assert_eq!(got(h.walked(at)), want, "walk at {at:?}");
        checked += 1;
    }
    checked
}

fn no_complaints(h: &Harness) {
    let (_, wrong) = h.audit();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn menus_and_submenus_are_found_over_the_panes() {
    let mut h = tests_audit::cantilever();
    let before = ids(&h);
    h.menu(&["File"]);
    assert!(found_where_they_are(&h, &before) > 4);
    no_complaints(&h);
    let before = ids(&h);
    let import = h.target_named("Import");
    let at = h.centre(&import);
    h.click_at(at);
    assert!(found_where_they_are(&h, &before) > 1);
    no_complaints(&h);
}

#[test]
fn a_combo_box_list_is_found_over_its_dialog() {
    let mut h = tests_audit::cantilever();
    h.menu(&["File", "Preferences..."]);
    let combos = h.find(|n| n.role == Role::ComboBox && n.enabled);
    let combo = combos.first().expect("a list in the preferences");
    let before = ids(&h);
    let at = h.centre(combo);
    h.click_at(at);
    assert!(
        found_where_they_are(&h, &before) > 1,
        "{:?}",
        h.button_names()
    );
}

#[test]
fn a_tool_tip_hides_nothing_it_does_not_cover() {
    let mut h = tests_audit::cantilever();
    let button = h.target_named("New Node");
    let at = h.centre(&button);
    h.move_to(at);
    h.run_frames(90);
    assert!(!h.find(|n| n.role == Role::Tooltip).is_empty());
    assert_eq!(h.hit(at).map(|n| n.id), Some(button.id));
    assert_eq!(h.walked(at).map(|n| n.id), Some(button.id));
    let tip = h.find(|n| n.role == Role::Tooltip);
    let inside = h.centre(tip.last().expect("a tool tip"));
    // What is under the pointer there is the tool tip or something in it.
    let found = h.walked(inside).expect("something");
    assert!(
        matches!(found.role, Role::Tooltip | Role::Label),
        "{found:?}"
    );
    assert_eq!(h.hit(inside).map(|n| n.id), Some(found.id));
}

#[test]
fn a_dialog_over_a_dialog_is_the_one_found() {
    let mut h = tests_audit::cantilever();
    h.click_role_name(Role::Button, "New Node");
    h.menu(&["File", "Preferences..."]);
    let before = ids(&h);
    let lower: Vec<Found> = h.find(|n| n.modal);
    assert_eq!(lower.len(), 1, "{lower:?}");
    // A question asked while the preferences are up.
    h.state_mut().pending = Some(Command::New);
    h.settle();
    assert!(found_where_they_are(&h, &before) >= 2);
    let modal = h.find(|n| n.modal);
    let top = modal.iter().find(|n| n.enabled).expect("the upper dialog");
    assert_ne!(top.id, lower[0].id);
    for at in [pos2(5.0, 5.0), pos2(1400.0, 860.0)] {
        assert_eq!(h.hit(at).map(|n| n.id), Some(top.id));
        assert_eq!(h.walked(at).map(|n| n.id), Some(top.id));
    }
}
