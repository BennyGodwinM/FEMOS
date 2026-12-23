//! Two rows of small icon buttons under the menu bar.

use crate::commands::{Command, Stage};
use crate::entity::Kind;
use crate::icons::{self, Icon};
use crate::model_ops::PropKind;
use crate::settings::Pane;
use crate::state::AppState;
use eframe::egui;

/// `None` draws a group separator.
type Tool = Option<(Icon, Command)>;

fn rows() -> [Vec<Tool>; 2] {
    use Command as C;
    let plan = |i: Icon, n: &'static str, s: Stage| Some((i, C::Planned(n, s)));
    [
        vec![
            Some((icons::NEW, C::New)),
            Some((icons::OPEN, C::Open)),
            Some((icons::SAVE, C::Save)),
            plan(icons::IMPORT, "Import Analysis Model", Stage::Import),
            None,
            Some((icons::UNDO, C::Undo)),
            Some((icons::REDO, C::Redo)),
            Some((icons::COPY, C::CopySelected)),
            Some((icons::DELETE, C::DeleteSelected)),
            None,
            Some((icons::SETTINGS, C::Preferences)),
            Some((icons::HELP, C::About)),
        ],
        vec![
            Some((icons::COORD, C::Create(Kind::CoordSys))),
            Some((icons::NODE, C::Create(Kind::Node))),
            Some((icons::MATERIAL, C::Create(Kind::Material))),
            Some((icons::PROPERTY, C::NewProperty(PropKind::Shell))),
            Some((icons::LOAD, C::Create(Kind::LoadSet))),
            Some((icons::CONSTRAINT, C::Create(Kind::ConstraintSet))),
            Some((icons::GROUP, C::Create(Kind::Group))),
            None,
            plan(icons::AUTOSCALE, "Autoscale", Stage::Viewport),
            plan(icons::ROTATE, "Rotate...", Stage::Viewport),
            plan(icons::VIEW, "View Select...", Stage::Viewport),
            plan(icons::OPTIONS, "View Options...", Stage::Viewport),
            None,
            Some((icons::TREE, C::TogglePane(Pane::ModelInfo))),
            Some((icons::EDITOR, C::TogglePane(Pane::EntityEditor))),
            Some((icons::MESSAGES, C::TogglePane(Pane::Messages))),
            Some((icons::TABLE, C::TogglePane(Pane::DataTable))),
        ],
    ]
}

pub fn show(ui: &mut egui::Ui, s: &AppState) -> Option<Command> {
    let mut out = None;
    for row in rows() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);
            for tool in row {
                let Some((icon, cmd)) = tool else {
                    ui.add_space(3.0);
                    ui.separator();
                    ui.add_space(3.0);
                    continue;
                };
                let label = cmd.label();
                let enabled = cmd.enabled(s);
                let r = icons::button(ui, icon, s.icons, &label, enabled);
                let tip = match cmd.shortcut() {
                    Some(k) => format!("{label}  ({k})"),
                    None => label,
                };
                if !enabled {
                    r.on_disabled_hover_text(format!("{tip}\n{}", cmd.disabled_note()));
                } else if r.on_hover_text(tip).clicked() {
                    out = Some(cmd);
                }
            }
        });
    }
    out
}
