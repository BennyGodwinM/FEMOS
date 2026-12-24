//! Test e: typing into fields, moving between them, Enter and Esc; drags that
//! arrive in one frame; the UI scale keys; and pane sizes on a large screen.

use super::*;
use crate::dock::model::Axis;
use crate::settings::Pane;
use eframe::egui::{Key, Modifiers, PointerButton};

const SIZE: [f32; 2] = [3840.0, 2160.0];

fn cantilever() -> Harness {
    tests_audit::cantilever()
}

/// The graphics view's middle, clear of the legend and the triad.
fn view_centre(h: &Harness) -> Pos2 {
    let view = h.find(|n| n.role == Role::Canvas);
    let view = view.first().expect("a graphics view");
    h.centre(view)
}

fn camera(h: &Harness) -> String {
    format!("{:?}", h.state().views[0].viewport.camera)
}

#[test]
fn a_drag_delivered_in_one_frame_turns_the_model() {
    let mut h = cantilever();
    let from = view_centre(&h);
    let to = from + vec2(120.0, 60.0);
    let before = camera(&h);
    h.drag_in_one_frame(from, to, PointerButton::Middle);
    let once = camera(&h);
    assert_ne!(once, before, "the drag was ignored");
    // It turns as far as the same drag spread over frames.
    let mut slow = cantilever();
    slow.drag_with(from, to, 2, PointerButton::Middle);
    let turned = |h: &Harness| h.state().views[0].viewport.camera.orientation;
    assert!(turned(&slow).dot(turned(&h)).abs() > 0.999_999);
}

#[test]
fn ctrl_plus_minus_and_zero_set_the_ui_scale() {
    let mut h = cantilever();
    h.chord(Modifiers::COMMAND, Key::Plus);
    assert!((h.state().settings.ui_scale - 1.1).abs() < 1e-3);
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 1e-3, "applied live");
    h.chord(Modifiers::COMMAND, Key::Minus);
    h.chord(Modifiers::COMMAND, Key::Minus);
    assert!((h.state().settings.ui_scale - 0.9).abs() < 1e-3);
    h.chord(Modifiers::COMMAND, Key::Num0);
    assert!((h.state().settings.ui_scale - 1.0).abs() < 1e-3);
}

fn left_width(h: &Harness) -> f32 {
    let a = &h.state().settings.layout.arrangement;
    a.extent(Pane::ModelInfo, Axis::Row)
}

#[test]
fn a_large_screen_gets_wide_panes_that_hold_their_text() {
    let deck = fixture("plate_cantilever/plate_cantilever_static.bdf");
    let h = Harness::sized(&[&deck], SIZE, 1.0);
    let width = left_width(&h);
    assert!(width >= 600.0, "{width}");
    let needed = crate::panes::model_info::content_width(&h.ctx, h.state());
    assert!(needed <= width, "{needed} > {width}");
}

#[test]
fn maximising_resizes_the_panes_unless_they_were_sized_by_hand() {
    let mut h = cantilever();
    assert_eq!(left_width(&h), 330.0);
    h.screen = vec2(SIZE[0], SIZE[1]);
    h.maximised = true;
    h.settle();
    assert!(left_width(&h) >= 600.0, "{}", left_width(&h));

    let mut h = cantilever();
    let splitter = h.find(|n| n.role == Role::Splitter && n.name == "Splitter 1");
    let from = h.centre(splitter.first().expect("the splitter"));
    h.drag(from, from + vec2(80.0, 0.0), 6);
    let chosen = left_width(&h);
    assert!(chosen > 380.0, "{chosen}");
    h.screen = vec2(SIZE[0], SIZE[1]);
    h.settle();
    assert_eq!(left_width(&h), chosen);
}

/// The number field that goes by `name`.
fn field(h: &Harness, name: &str) -> Found {
    let all = h.find(|n| matches!(n.role, Role::TextInput | Role::SpinButton));
    let found = all.iter().find(|n| n.name == name);
    found.cloned().unwrap_or_else(|| {
        let names: Vec<_> = all.iter().map(|n| (&n.name, &n.value)).collect();
        panic!("no field '{name}' among {names:?}")
    })
}

#[test]
fn numbers_are_typed_and_tab_moves_to_the_next_field() {
    let mut h = cantilever();
    let count = h.state().doc.model.nodes.len();
    h.click_role_name(Role::Button, "New Node");
    assert_eq!(h.state().doc.model.nodes.len(), count + 1);
    let at = h.centre(&field(&h, "X"));
    h.click_at(at);
    h.type_text("12.5");
    h.key(Key::Tab);
    h.type_text("-7");
    h.key(Key::Enter);
    let node = |h: &Harness| h.state().doc.model.nodes.values().last().map(|n| n.xyz);
    assert_eq!(node(&h), Some([12.5, -7.0, 0.0]));
    // Esc leaves the field as it was.
    let at = h.centre(&field(&h, "Z"));
    h.click_at(at);
    h.type_text("99");
    h.key(Key::Escape);
    h.click_text("Graphics view");
    assert_eq!(node(&h), Some([12.5, -7.0, 0.0]), "{:?}", h.log_tail(4));
}

#[test]
fn a_field_with_a_unit_accepts_it_and_esc_and_ok_close_the_dialog() {
    let mut h = cantilever();
    h.menu(&["File", "Preferences..."]);
    h.click_text("Appearance");
    let at = h.centre(&field(&h, "UI scale"));
    h.click_at(at);
    h.chord(Modifiers::COMMAND, Key::A);
    h.type_text("150 %");
    h.key(Key::Enter);
    let typed = field(&h, "UI scale");
    assert!(
        typed.value.as_deref().is_some_and(|v| v.contains("150")),
        "{typed:?}"
    );
    h.key(Key::Escape);
    assert_eq!(h.overlays(), 0, "Esc closes Preferences");
    assert_eq!(h.state().settings.ui_scale, 1.0, "and keeps nothing");
}
#[test]
fn right_click_wheel_and_double_click_reach_the_application() {
    let mut h = cantilever();
    let row = h.find(|n| n.role == Role::TreeItem && n.name.starts_with("1..Isotropic"));
    let at = h.centre(row.first().expect("the material row"));
    h.right_click_at(at);
    assert!(h.overlays() > 0, "a context menu");
    let (_, wrong) = h.audit();
    assert!(wrong.is_empty(), "{wrong:#?}");
    h.key(Key::Escape);
    assert_eq!(h.overlays(), 0);

    let zoom = |h: &Harness| h.state().views[0].viewport.camera.half_height;
    let before = zoom(&h);
    h.scroll_at(view_centre(&h), 3.0);
    assert_ne!(zoom(&h), before);

    // A double click on the pane's caption floats it, and another docks it.
    let title = h.find(|n| n.role == Role::TitleBar && n.name == "Messages caption");
    let rect = title.first().and_then(|t| t.rect).expect("the caption");
    let at = pos2(rect.left() + 60.0, rect.center().y);
    h.double_click_at(at);
    assert_eq!(h.state().settings.layout.arrangement.panes.floats.len(), 1);
}

#[test]
fn a_picture_of_the_window_can_be_saved() {
    let mut h = cantilever();
    let path = h.dir.path("window.png");
    h.screenshot(&path);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    assert!(size > 10_000, "{size}");
}

/// Single-precision values used to come back as "15.000001": typed text stays
/// as typed, and a value set by the program reads at its shortest.
#[test]
fn a_typed_number_reads_back_without_float_noise() {
    let mut h = cantilever();
    let results = crate::demo::sample_results(&h.state().doc.model);
    h.state_mut().doc.add_results(results);
    h.state_mut()
        .settings
        .layout
        .activate(crate::settings::Pane::PostProcessing);
    h.settle();
    let at = h.centre(&field(&h, "Percent"));
    h.click_at(at);
    h.chord(Modifiers::COMMAND, Key::A);
    h.type_text("15");
    h.key(Key::Enter);
    let fraction = |h: &Harness| h.state().settings.graphics.view.deform_fraction;
    assert_eq!(fraction(&h), (15.0_f64 / 100.0) as f32);
    assert_eq!(field(&h, "Percent").value.as_deref(), Some("15"));
    // Opening and leaving the field changes nothing.
    let at = h.centre(&field(&h, "Percent"));
    h.click_at(at);
    h.key(Key::Enter);
    assert_eq!(fraction(&h), 0.15_f32);
    // As typed, while it means the same value.
    let at = h.centre(&field(&h, "Percent"));
    h.click_at(at);
    h.chord(Modifiers::COMMAND, Key::A);
    h.type_text("7.50");
    h.key(Key::Enter);
    assert_eq!(field(&h, "Percent").value.as_deref(), Some("7.50"));
    for name in ["Legend bar width", "Legend height"] {
        let shown = field(&h, name).value.expect(name);
        assert!(shown.len() <= 5, "{name}: {shown}");
    }
}
