//! Test f: every control has a role and a name, and a hit test at its centre
//! finds it.

use super::*;
use crate::settings::Pane;

pub(super) fn cantilever() -> Harness {
    let deck = fixture("plate_cantilever/plate_cantilever_static.bdf");
    Harness::new(&[&deck])
}

#[test]
fn every_control_in_every_pane_is_reachable() {
    let mut all = Vec::new();
    let mut total = 0;
    for pane in Pane::ALL {
        let mut h = cantilever();
        h.state_mut().settings.layout.activate(pane);
        h.settle();
        let (seen, wrong) = h.audit();
        total += seen;
        all.extend(wrong.into_iter().map(|w| format!("{pane:?}: {w}")));
    }
    all.sort();
    all.dedup_by_key(|w| w.split_once(": ").map(|x| x.1.to_string()));
    eprintln!("audited {total} widgets in {} panes", Pane::ALL.len());
    assert!(
        all.is_empty(),
        "{} problems:\n{}",
        all.len(),
        all.join("\n")
    );
}

/// Tabs, menus and tree rows can be worked by "invoke" alone, as a screen
/// reader works them; a control with a tick state would offer only "toggle".
#[test]
fn tabs_menus_and_tree_rows_are_invoked_through_accessibility() {
    let mut h = cantilever();
    let tabs = h.find(|n| n.role == Role::Tab);
    assert!(tabs.len() >= 6 && tabs.iter().all(|t| t.checked.is_none()));
    h.invoke_accessible("PostProcessing");
    let layout = &h.state().settings.layout.arrangement;
    let front = layout
        .panes
        .group_of(Pane::PostProcessing)
        .and_then(|g| g.front());
    assert_eq!(front, Some(Pane::PostProcessing));

    h.invoke_accessible("File");
    let entry = h.named("Preferences...");
    let entry = entry.last().expect("the menu entry");
    assert!(entry.checked.is_none() && entry.clickable);
    h.invoke(entry);
    assert!(h.state().prefs.is_some(), "{:?}", h.log_tail(4));
}

/// A modal dialog is the top of the tree, and nothing behind it answers.
#[test]
fn a_modal_is_on_top_and_what_it_covers_is_inert() {
    let mut h = cantilever();
    h.click_role_name(Role::Button, "New Node");
    h.click_role_name(Role::Button, "Analysis Manager...");
    h.click_role_name(Role::Button, "Close window");
    h.click_role_name(Role::Button, "New");
    assert!(h.state().pending.is_some(), "{:?}", h.log_tail(4));
    let all = h.nodes();
    let dialog = all.iter().find(|n| n.modal).expect("a modal node");
    assert!(dialog.enabled);
    // The toolbar's Save comes first; the dialog's own is further on.
    let behind = h.named("Save");
    let toolbar = behind.first().expect("the toolbar button");
    assert!(!toolbar.enabled, "{behind:?}");
    let nodes = h.state().doc.model.nodes.len();
    let new_node = h.named("New Node");
    h.invoke(new_node.first().expect("the toolbar button"));
    assert_eq!(h.state().doc.model.nodes.len(), nodes, "it was behind");
    let (_, wrong) = h.audit();
    assert!(wrong.is_empty(), "{wrong:#?}");
    let cancel = h.target_named("Cancel");
    assert_eq!(h.hit(h.centre(&cancel)).map(|n| n.id), Some(cancel.id));
    h.invoke(&cancel);
    assert!(h.state().pending.is_none());
}

/// The pages of the dialogs that have several.
#[test]
fn every_page_of_the_tabbed_dialogs_is_reachable() {
    let (mut pages, mut total, mut all) = (0, 0, Vec::new());
    let openers: [(&[&str], &[&str]); 2] = [
        (
            &["File", "Preferences..."],
            &[
                "General",
                "Appearance",
                "Layout",
                "Graphics",
                "Solvers",
                "Meshing",
                "Safety",
            ],
        ),
        (
            &["File", "Analysis Manager..."],
            &["Setup", "Solver", "Functions", "Jobs", "Results"],
        ),
    ];
    for (menu, tabs) in openers {
        for tab in tabs {
            let mut h = cantilever();
            h.menu(menu);
            let found = h.find(|n| n.clickable && n.name.starts_with(tab));
            let Some(at) = found.last().and_then(|f| f.rect) else {
                continue;
            };
            h.click_at(at.center());
            let (seen, wrong) = h.audit();
            pages += 1;
            total += seen;
            all.extend(wrong.into_iter().map(|w| format!("{tab}: {w}")));
            assert!(tests_crawl::close_all(&mut h), "{tab} would not close");
        }
    }
    eprintln!("audited {total} widgets on {pages} dialog pages");
    assert!(pages >= 8, "{pages}");
    assert!(
        all.is_empty(),
        "{} problems:\n{}",
        all.len(),
        all.join("\n")
    );
}
