//! The Meshing Toolbox. Its tools arrive with the meshing stages; until then it
//! shows what is coming, disabled.

use crate::commands::{Command, Stage};
use eframe::egui;

const SECTIONS: [(&str, Stage, &[&str]); 5] = [
    ("Surface and Mesh Sizing", Stage::Geometry, &["Size on Curve", "Size on Surface", "Mapped Approach", "Mesh Surface"]),
    ("Solid Meshing", Stage::Geometry, &["Tet Mesh", "Hex Mesh", "Mid-surface"]),
    ("Mesh Editing", Stage::Mesh, &["Split", "Combine", "Project Nodes", "Smooth"]),
    ("Mesh Creation", Stage::Mesh, &["Extrude", "Revolve", "Copy", "Reflect", "Merge Nodes"]),
    ("Mesh Quality", Stage::Later, &["Aspect Ratio", "Warping", "Skew", "Jacobian"]),
];

pub fn show(ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().id_salt("toolbox").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        for (title, stage, tools) in SECTIONS {
            egui::CollapsingHeader::new(title).default_open(true).show(ui, |ui| {
                ui.weak(stage.note());
                ui.horizontal_wrapped(|ui| {
                    for tool in tools {
                        let cmd = Command::Planned(tool, stage);
                        ui.add_enabled(false, egui::Button::new(*tool)).on_disabled_hover_text(cmd.disabled_note());
                    }
                });
            });
        }
    });
}
