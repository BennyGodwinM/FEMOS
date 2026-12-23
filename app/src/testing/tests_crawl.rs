//! Test b: "click everything". Every menu of the menu bar opens, every enabled
//! command in it runs, and every dialog it opens passes the audit and closes.

use super::*;
use crate::commands::Command;
use crate::entity::{EntityRef, Kind};
use crate::menus::{self, Item};
use eframe::egui::Key;

/// The cantilever with two made-up output sets and an element selected, so that
/// as many commands as possible are enabled.
pub(super) fn busy_model() -> Harness {
    let mut h = tests_audit::cantilever();
    let s = h.state_mut();
    for _ in 0..2 {
        let results = crate::demo::sample_results(&s.doc.model);
        s.doc.add_results(results);
    }
    s.doc.selection.set(EntityRef::new(Kind::Element, 1));
    h.settle();
    h
}

fn leaves(list: Vec<Item>, path: &[String], out: &mut Vec<(Vec<String>, Command)>) {
    for item in list {
        let (label, command) = match item {
            Item::Do(c) | Item::Check(c, _) => (c.label(), c),
            Item::As(label, c) | Item::CheckAs(label, c, _) => (label.to_string(), c),
            Item::Named(label, c, _) => (label, c),
            Item::Sub(name, inner) => {
                let mut path = path.to_vec();
                path.push(name.to_string());
                leaves(inner, &path, out);
                continue;
            }
            Item::Sep => continue,
        };
        let mut path = path.to_vec();
        path.push(label);
        out.push((path, command));
    }
}

/// Closes what is open as a person would. `false` when it will not close.
pub(super) fn close_all(h: &mut Harness) -> bool {
    for _ in 0..4 {
        if h.overlays() == 0 {
            return true;
        }
        h.key(Key::Escape);
        if h.overlays() == 0 {
            return true;
        }
        for name in ["Cancel", "Do not run", "Close", "Close window"] {
            if h.named(name).iter().any(|n| n.clickable && n.enabled) {
                h.click_text(name);
                break;
            }
        }
    }
    h.overlays() == 0
}

#[test]
fn every_menu_command_runs_and_every_dialog_closes() {
    let all = {
        let h = busy_model();
        let mut all = Vec::new();
        for name in menus::MENUS {
            leaves(menus::items(name, h.state()), &[name.to_string()], &mut all);
        }
        all
    };
    // Each menu opens and shows its entries.
    let mut h = busy_model();
    for name in menus::MENUS {
        h.menu(&[name]);
        assert!(h.overlays() > 0, "menu {name} did not open");
        let (_, wrong) = h.audit();
        assert!(wrong.is_empty(), "menu {name}: {wrong:#?}");
        h.key(Key::Escape);
        assert_eq!(h.overlays(), 0, "menu {name} did not close");
    }
    let (mut run, mut disabled, mut dialogs) = (0, 0, 0);
    let (mut stuck, mut wrong) = (Vec::new(), Vec::new());
    for (path, command) in &all {
        let said = path.join(" > ");
        let mut h = busy_model();
        if !command.enabled(h.state()) {
            assert!(!command.disabled_note().is_empty(), "{said}");
            disabled += 1;
            continue;
        }
        eprintln!("menu: {said}");
        h.menu(&path.iter().map(String::as_str).collect::<Vec<_>>());
        h.wait_for_job();
        run += 1;
        if h.overlays() == 0 {
            continue;
        }
        dialogs += 1;
        let (_, problems) = h.audit();
        wrong.extend(problems.into_iter().map(|p| format!("{said}: {p}")));
        if !close_all(&mut h) {
            stuck.push(said);
        }
    }
    eprintln!(
        "{} menus, {} entries: {run} run, {disabled} disabled, {dialogs} dialogs",
        menus::MENUS.len(),
        all.len()
    );
    assert!(stuck.is_empty(), "dialogs that would not close: {stuck:#?}");
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
