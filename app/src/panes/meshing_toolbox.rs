//! The Meshing Toolbox. Its tools arrive with the meshing stages; until then it
//! shows what is coming, disabled.

use crate::commands::{Command, Stage};
use crate::icons::{self, Icon};
use crate::panes::entity_editor::category;
use crate::theme::rgb;
use eframe::egui;

fn row_note(ui: &mut egui::Ui, text: &str) {
    let p = icons::palette(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(text).small().color(rgb(p.weak)));
    });
}

/// One tool: icon and name on a grid line, disabled until its stage lands.
fn row(ui: &mut egui::Ui, icon: Icon, tool: &'static str, stage: Stage) {
    let p = icons::palette(ui.ctx());
    let height = ui.spacing().interact_size.y + 3.0;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, tool));
    let at = egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), egui::Vec2::splat(16.0));
    icons::paint(ui.painter(), at, icon, false);
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, tool, font, rgb(p.weak));
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, rgb(p.gridline)));
    r.on_hover_text(Command::Planned(tool, stage).disabled_note());
}

type Tools = &'static [(&'static str, Icon)];

const SECTIONS: [(&str, Stage, Tools); 5] = [
    ("Surface and Mesh Sizing", Stage::Geometry, &[("Size on Curve", Icon::MeshControl), ("Size on Surface", Icon::GeoSurface), ("Mapped Approach", Icon::Mesh), ("Mesh Surface", Icon::MeshRegion)]),
    ("Solid Meshing", Stage::Geometry, &[("Tet Mesh", Icon::ElementTet), ("Hex Mesh", Icon::ElementSolid), ("Mid-surface", Icon::GeoSurface)]),
    ("Mesh Editing", Stage::Mesh, &[("Split", Icon::ElementTri), ("Combine", Icon::ElementQuad), ("Project Nodes", Icon::Node), ("Smooth", Icon::Redraw)]),
    ("Mesh Creation", Stage::Mesh, &[("Extrude", Icon::Extrude), ("Revolve", Icon::Revolve), ("Copy", Icon::Copy), ("Reflect", Icon::Reflect), ("Merge Nodes", Icon::MergeNodes)]),
    ("Mesh Quality", Stage::Later, &[("Aspect Ratio", Icon::MeshQuality), ("Warping", Icon::MeshQuality), ("Skew", Icon::MeshQuality), ("Jacobian", Icon::MeshQuality)]),
];

pub fn show(ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().id_salt("toolbox").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (title, stage, tools) in SECTIONS {
            category(ui, title);
            row_note(ui, stage.note());
            for (tool, icon) in tools {
                row(ui, *icon, tool, stage);
            }
        }
    });
}
