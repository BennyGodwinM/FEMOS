//! The menu bar, laid out like FEMAP's. Menus are data, drawn in one place.

use crate::commands::{Command, Stage};
use crate::entity::Kind;
use crate::model_ops::PropKind;
use crate::settings::Pane;
use crate::state::AppState;
use eframe::egui::{self, text::LayoutJob};

pub enum Item {
    Do(Command),
    /// A command with a label of its own.
    As(&'static str, Command),
    Check(Command, bool),
    Sub(&'static str, Vec<Item>),
    Sep,
}

pub const MENUS: [&str; 13] =
    ["File", "Tools", "Geometry", "Connect", "Model", "Mesh", "Modify", "List", "Delete", "Group", "View", "Window", "Help"];

fn planned(stage: Stage, names: &[&'static str]) -> Vec<Item> {
    names.iter().map(|n| Item::Do(Command::Planned(n, stage))).collect()
}

fn per_entity(make: fn(Kind) -> Command) -> Vec<Item> {
    use Kind::*;
    [
        ("Coord Sys", CoordSys), ("Node", Node), ("Element", Element), ("Material", Material), ("Property", Property),
        ("Load Set", LoadSet), ("Load", Load), ("Constraint Set", ConstraintSet), ("Group", Group), ("Analysis", Analysis),
    ]
    .into_iter()
    .map(|(label, k)| Item::As(label, make(k)))
    .collect()
}

pub fn items(name: &str, s: &AppState) -> Vec<Item> {
    use Command as C;
    use Item::{Do, Sep, Sub};
    let plan = |n: &'static str, st: Stage| Do(C::Planned(n, st));
    match name {
        "File" => {
            let mut recent: Vec<Item> = s.settings.recent.iter().map(|p| Do(C::OpenPath(p.clone()))).collect();
            recent.push(Sep);
            recent.push(Do(C::ClearRecent));
            vec![
                Do(C::New), Do(C::Open), Do(C::Save), Do(C::SaveAs), Sep,
                Sub("Import", vec![
                    plan("Analysis Model...", Stage::Import),
                    plan("Analysis Results...", Stage::Results),
                    plan("Geometry...", Stage::Cad),
                ]),
                Sub("Export", vec![plan("Analysis Model...", Stage::Import)]),
                Sep, Do(C::Preferences), Sub("Recent", recent), Sep, Do(C::Exit),
            ]
        }
        "Tools" => {
            let mut v = vec![Do(C::Undo), Do(C::Redo), Sep];
            v.extend(Pane::ALL.map(|p| Item::Check(C::TogglePane(p), s.settings.layout.shows(p))));
            v.extend([Do(C::ResetLayout), Do(C::SwitchTheme), Sep]);
            v.extend(planned(Stage::Later, &["Measure...", "Mass Properties...", "Check Model..."]));
            v
        }
        "Geometry" => planned(Stage::Geometry, &["Point...", "Curve - Line", "Curve - Arc", "Curve - Circle", "Curve - Spline", "Surface", "Volume", "Solid"]),
        "Connect" => planned(Stage::Editors, &["Automatic...", "Connection Property...", "Connection Region...", "Connector..."]),
        "Model" => vec![
            Sub("Coord Sys", vec![Item::As("New...", C::Create(Kind::CoordSys)), Item::As("Edit Selected", C::EditSelected)]),
            Sub("Node", vec![Item::As("New...", C::Create(Kind::Node)), Item::As("Edit Selected", C::EditSelected)]),
            Sub("Element", vec![plan("New...", Stage::Mesh)]),
            Sub("Material", vec![Item::As("New...", C::Create(Kind::Material)), Item::As("Edit Selected", C::EditSelected)]),
            Sub("Property", PropKind::ALL.map(|p| Do(C::NewProperty(p))).into_iter().collect()),
            Sep,
            Sub("Load", vec![Item::As("New Load Set", C::Create(Kind::LoadSet)), plan("Nodal...", Stage::Editors), plan("Elemental...", Stage::Editors), plan("Body...", Stage::Editors)]),
            Sub("Constraint", vec![Item::As("New Constraint Set", C::Create(Kind::ConstraintSet)), plan("Nodal...", Stage::Editors), plan("Equation...", Stage::Editors)]),
            Sep,
            Sub("Analysis", vec![plan("Analysis Manager...", Stage::Solve), plan("New...", Stage::Solve), plan("Analyze", Stage::Solve)]),
            Sub("Output", vec![plan("Vector...", Stage::Results), plan("Set...", Stage::Results), plan("Calculate...", Stage::Editors)]),
        ],
        "Mesh" => {
            let mut v = planned(Stage::Geometry, &["Mesh Control...", "Geometry...", "Between...", "Region..."]);
            v.push(Sep);
            v.extend(planned(Stage::Mesh, &["Extrude...", "Revolve...", "Copy...", "Radial Copy...", "Scale...", "Rotate...", "Reflect..."]));
            v
        }
        "Modify" => {
            let mut v = vec![Item::As("Edit Selected", C::EditSelected), Item::As("Copy Selected", C::CopySelected), Sep];
            v.extend(planned(Stage::Mesh, &["Move To...", "Move By...", "Rotate To...", "Rotate By...", "Project...", "Update Elements...", "Renumber...", "Color..."]));
            v
        }
        "List" => per_entity(C::List),
        "Delete" => {
            let mut v = vec![Item::As("Selected", C::DeleteSelected), Sep];
            v.extend(per_entity(C::DeleteKind));
            v
        }
        "Group" => vec![
            Item::As("New Group", C::Create(Kind::Group)),
            Item::As("Activate Selected", C::ActivateSelected),
            Sep,
            plan("Operations...", Stage::Later),
            plan("Automatic Add...", Stage::Later),
        ],
        "View" => vec![
            plan("Rotate...", Stage::Viewport), plan("Autoscale", Stage::Viewport),
            plan("View Select...", Stage::Viewport), plan("View Options...", Stage::Viewport), Sep,
            Sub("Orientation", planned(Stage::Viewport, &["Top (XY)", "Bottom", "Front (XZ)", "Back", "Right (YZ)", "Left", "Isometric", "Dimetric", "Trimetric"])),
            Sep,
            Do(C::ToggleVisibility), Do(C::ShowAll), Do(C::ClearSelection),
        ],
        "Window" => {
            let mut v = vec![Do(C::NewView), Do(C::CloseView), Sep];
            v.extend(planned(Stage::Viewport, &["Tile Horizontally", "Tile Vertically", "Cascade"]));
            v
        }
        "Help" => vec![plan("User Guide", Stage::Release), Do(C::OpenExample), Sep, Do(C::About)],
        _ => Vec::new(),
    }
}

/// A menu label with room for a tick before it.
fn checked(ui: &egui::Ui, icons: bool, on: bool, label: &str) -> LayoutJob {
    let body = egui::TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let (tick, font) = if icons {
        ("\u{E73E}", egui::FontId::new(body.size * 0.9, egui::FontFamily::Name(crate::theme::ICONS.into())))
    } else {
        ("x", body.clone())
    };
    let mut job = LayoutJob::default();
    let format = |font_id, color| egui::TextFormat { font_id, color, valign: egui::Align::Center, ..Default::default() };
    // An unticked entry keeps the same width, drawn invisibly, so labels line up.
    job.append(tick, 0.0, format(font, if on { color } else { egui::Color32::TRANSPARENT }));
    job.append(label, 7.0, format(body, color));
    job
}

fn entry(ui: &mut egui::Ui, s: &AppState, label: String, cmd: &Command, check: Option<bool>, out: &mut Option<Command>) {
    let mut button = match check {
        Some(on) => egui::Button::new(checked(ui, s.icons, on, &label)),
        None => egui::Button::new(label),
    };
    if let Some(key) = cmd.shortcut() {
        button = button.shortcut_text(key);
    }
    let enabled = cmd.enabled(s);
    let r = ui.add_enabled(enabled, button);
    if !enabled {
        r.on_disabled_hover_text(cmd.disabled_note());
    } else if r.clicked() {
        *out = Some(cmd.clone());
        ui.close();
    }
}

fn draw(ui: &mut egui::Ui, s: &AppState, list: &[Item], out: &mut Option<Command>) {
    for item in list {
        match item {
            Item::Do(c) => entry(ui, s, c.label(), c, None, out),
            Item::As(label, c) => entry(ui, s, (*label).to_string(), c, None, out),
            Item::Check(c, on) => entry(ui, s, c.label(), c, Some(*on), out),
            Item::Sub(name, inner) => {
                ui.menu_button(*name, |ui| {
                    ui.set_min_width(190.0);
                    draw(ui, s, inner, out);
                });
            }
            Item::Sep => {
                ui.separator();
            }
        }
    }
}

/// Draws the menu bar. `force_open` names a menu to hold open (`--show menu:<name>`).
pub fn bar(ui: &mut egui::Ui, s: &AppState, force_open: Option<&str>) -> Option<Command> {
    let mut out = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for name in MENUS {
            let r = ui.menu_button(name, |ui| {
                ui.set_min_width(if name == "File" { 230.0 } else { 200.0 });
                draw(ui, s, &items(name, s), &mut out);
            });
            if force_open.is_some_and(|f| f.eq_ignore_ascii_case(name)) {
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r.response));
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_has_entries() {
        let s = AppState::new(crate::settings::Settings::default(), None);
        for name in MENUS {
            assert!(!items(name, &s).is_empty(), "{name}");
        }
    }
}
