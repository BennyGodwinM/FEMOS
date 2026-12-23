//! Test c: every button of every toolbar does something when pressed, or is
//! disabled and says why.

use super::*;
use crate::commands::Command;
use eframe::egui;

/// Every toolbar shown, on a screen wide enough to hold them all.
fn all_toolbars(results: bool) -> Harness {
    let deck = fixture("plate_cantilever/plate_cantilever_static.bdf");
    let mut h = Harness::sized(&[&deck], [2560.0, 1300.0], 1.0);
    let hidden: Vec<String> = h
        .state()
        .settings
        .toolbars
        .all_bars()
        .into_iter()
        .filter(|b| !h.state().settings.toolbars.shows(&b.id))
        .map(|b| b.id)
        .collect();
    for id in hidden {
        crate::commands::dispatch(h.state_mut(), Command::ToggleToolbar(id));
    }
    if results {
        for _ in 0..2 {
            let r = crate::demo::sample_results(&h.state().doc.model);
            h.state_mut().doc.add_results(r);
        }
    }
    h.settle();
    h
}

/// The controls between the menu bar and the panes, the grips left out.
fn buttons(h: &Harness) -> Vec<Found> {
    let below = h.state().dock.area.map_or(200.0, |a| a.top());
    h.find(|n| {
        n.role == Role::Button
            && !n.name.starts_with("Move ")
            && n.rect
                .is_some_and(|r| r.center().y > 26.0 && r.center().y < below)
    })
}

/// What a press could change.
fn state_of(h: &Harness) -> String {
    let s = h.state();
    let shown: Vec<_> = h
        .nodes()
        .into_iter()
        .map(|n| (n.name, n.value, n.checked, n.enabled))
        .collect();
    let views: Vec<_> = s
        .views
        .iter()
        .map(|v| (v.number, &v.viewport.display, &v.viewport.camera))
        .collect();
    format!(
        "{} {} {shown:?} {views:?} {:?}",
        s.log.entries.len(),
        h.overlays(),
        serde_json::to_string(&s.settings).unwrap_or_default()
    )
}

#[test]
fn every_toolbar_button_acts_or_says_why_not() {
    let (mut pressed, mut disabled) = (0, 0);
    let mut silent = Vec::new();
    for results in [false, true] {
        let names: Vec<(String, egui::Pos2)> = {
            let h = all_toolbars(results);
            buttons(&h)
                .iter()
                .filter_map(|b| Some((b.name.clone(), b.rect?.center())))
                .collect()
        };
        assert!(names.len() > 60, "{}", names.len());
        for (name, at) in names {
            let mut h = all_toolbars(results);
            let Some(b) = h.hit(at) else {
                panic!("nothing at {name}");
            };
            assert_eq!(b.name, name);
            let labels = |h: &Harness| -> Vec<String> {
                h.find(|n| n.role == Role::Label)
                    .into_iter()
                    .map(|n| n.name)
                    .collect()
            };
            let before = labels(&h);
            h.move_to(at);
            h.run_frames(90);
            if !b.enabled {
                disabled += 1;
                // The tooltip adds the reason to what is on screen.
                if labels(&h).iter().all(|l| before.contains(l)) {
                    silent.push(format!("disabled without a reason: {name}"));
                }
                continue;
            }
            pressed += 1;
            eprintln!("toolbar: {name}");
            let hovering = state_of(&h);
            h.click_at(at);
            h.wait_for_job();
            h.move_to(at);
            h.run_frames(90);
            if state_of(&h) == hovering {
                silent.push(format!("nothing happened: {name} (results: {results})"));
            }
        }
    }
    eprintln!("toolbar buttons: {pressed} pressed, {disabled} disabled");
    assert!(silent.is_empty(), "{silent:#?}");
}
