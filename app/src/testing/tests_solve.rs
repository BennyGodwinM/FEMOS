//! Test a: the cantilever from deck to contour, by mouse alone.

use super::*;
use eframe::egui::{self, pos2};

/// Imports the cantilever, opens the Analysis Manager, analyses and confirms.
/// `None`, said aloud, when the solvers are not there.
pub(super) fn solved_cantilever(settings: &str) -> Option<Harness> {
    let Some(solvers) = solvers() else {
        eprintln!("SKIPPED: no solvers in solvers/");
        return None;
    };
    let dir = TestDir::new("harness");
    if !settings.is_empty() {
        std::fs::write(dir.path("settings.json"), settings).expect("settings");
    }
    let deck = fixture("plate_cantilever/plate_cantilever_static.bdf");
    let args = ["--solvers", solvers.as_str()];
    let mut h = Harness::in_dir(dir, &args, [1440.0, 880.0], 1.0);
    // Imported as a person does it; only the file chooser is answered for them.
    crate::filedialog::answers::push(deck.into());
    h.menu(&["File", "Import", "Nastran bulk data (.bdf, .dat, .nas)..."]);
    h.wait_for_job();
    assert_eq!(crate::filedialog::answers::asked(), 1);
    assert_eq!(
        h.state().doc.model.elements.len(),
        20,
        "{:?}",
        h.log_tail(8)
    );
    h.click_role_name(Role::Button, "Analysis Manager...");
    h.click_role_name(Role::Button, "Analyze");
    // The confirmation is a modal on top of the manager.
    h.click_role_name(Role::Button, "Run it");
    h.wait_for_job();
    assert!(
        !h.state().doc.results.sets.is_empty(),
        "{:?}",
        h.log_tail(8)
    );
    // The manager lies over the toolbars: close it, as a person would.
    h.click_role_name(Role::Button, "Close window");
    Some(h)
}

#[test]
fn analyze_shows_the_deformed_contour_at_once() {
    let Some(h) = solved_cantilever("") else {
        return;
    };
    let s = h.state();
    let d = &s.views[s.active_view].viewport.display;
    assert!(d.contour && d.deform, "{:?}", h.log_tail(8));
    assert_eq!(s.doc.active.output_set, Some(1));
    assert!(
        h.button_names()
            .iter()
            .any(|n| n.starts_with("Vec: Total Translation")),
        "{:?}",
        h.button_names()
    );
}

/// The click-through: results attached, contour off, one click on the toolbar
/// button. It must draw the contour of a named vector and say which.
#[test]
fn contour_button_picks_a_vector_and_says_so() {
    let Some(mut h) = solved_cantilever(r#"{"post":{"show_results_after_analyze":false}}"#) else {
        return;
    };
    assert!(!h.state().views[0].viewport.display.contour);
    h.click_role_name(Role::Button, "Contour Style");
    assert!(
        h.state().views[0].viewport.display.contour,
        "{:?}",
        h.log_tail(8)
    );
    assert!(h.logged("Total Translation"), "{:?}", h.log_tail(8));
    assert!(h
        .button_names()
        .iter()
        .any(|n| n.starts_with("Vec: Total Translation")));
}

/// A button that can do nothing is disabled and says why.
#[test]
fn without_results_the_post_buttons_are_disabled_with_a_reason() {
    let deck = fixture("plate_cantilever/plate_cantilever_static.bdf");
    let mut h = Harness::new(&[&deck]);
    for name in ["Contour Style", "Deformed Style", "Animate"] {
        let b = h.named(name);
        let b = b.iter().find(|b| b.role == Role::Button).expect(name);
        assert!(!b.enabled, "{name}");
        let at = h.centre(b);
        h.move_to(at);
        h.run_frames(90);
        assert!(h.shows("There are no results yet"), "{name}");
        h.move_to(egui::pos2(700.0, 500.0));
        h.run_frames(30);
    }
}

/// The confirmation over the Analysis Manager answers a hit test and "invoke".
#[test]
fn run_it_is_invoked_through_accessibility() {
    let Some(solvers) = solvers() else {
        eprintln!("SKIPPED: no solvers in solvers/");
        return;
    };
    let deck = fixture("plate_cantilever/plate_cantilever_static.bdf");
    let mut h = Harness::new(&[&deck, "--solvers", &solvers]);
    h.invoke_accessible("Analysis Manager...");
    h.invoke_accessible("Analyze");
    let run = h.target_named("Run it");
    for button in [run.clone(), h.target_named("Do not run")] {
        let at = h.centre(&button);
        assert_eq!(h.hit(at).map(|n| n.id), Some(button.id), "{}", button.name);
        // The dialog had no rectangle: this found the Analysis Manager.
        assert_eq!(
            h.walked(at).map(|n| n.id),
            Some(button.id),
            "{}",
            button.name
        );
    }
    let dialog = h.named("Run this program?");
    let dialog = dialog
        .iter()
        .find(|n| n.modal)
        .expect("a named modal dialog");
    assert_eq!(dialog.role, Role::Dialog);
    // Beside the dialog there is its backdrop, never what lies behind.
    for found in [h.hit(pos2(5.0, 5.0)), h.walked(pos2(5.0, 5.0))] {
        assert_eq!(found.map(|n| n.id), Some(dialog.id));
    }
    assert!(
        h.named("Analyze").iter().all(|n| !n.enabled),
        "behind the modal"
    );
    h.invoke(&run);
    h.wait_for_job();
    assert!(
        !h.state().doc.results.sets.is_empty(),
        "{:?}",
        h.log_tail(8)
    );
}
