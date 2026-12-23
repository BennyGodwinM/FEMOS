//! The Meshing Toolbox: collapsible tools for building a mesh by hand. Tools
//! that need geometry are shown disabled until their stage lands.

use crate::commands::Command;
use crate::geometry::{Action as Geo, FormKind as Form};
use crate::icons::{self, Icon};
use crate::meshing::{form, Action, Preset, Tool};
use crate::panes::entity_editor::{category, fields};
use crate::state::AppState;
use crate::theme::rgb;
use crate::theme::stroke;
use crate::tools::Dialog;
use eframe::egui;

fn icon(tool: Tool) -> Icon {
    match tool {
        Tool::Node | Tool::NodeLine => Icon::Node,
        Tool::Element | Tool::Update => Icon::Element,
        Tool::Between => Icon::Mesh,
        Tool::Sweep => Icon::Extrude,
        Tool::Transform => Icon::Copy,
        Tool::Merge => Icon::MergeNodes,
        Tool::Edit => Icon::ElementTri,
        Tool::Renumber | Tool::Delete | Tool::Options => Icon::MeshControl,
        Tool::Quality | Tool::Check => Icon::MeshQuality,
    }
}

/// One tool on a grid line: chevron, icon and name. True when clicked.
fn header(ui: &mut egui::Ui, icon: Icon, name: &str, open: Option<bool>) -> egui::Response {
    let p = icons::palette(ui.ctx());
    let height = ui.spacing().interact_size.y + 3.0;
    let enabled = open.is_some();
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), sense);
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, open == Some(true), name)
    });
    if open == Some(true) || (enabled && r.hovered()) {
        ui.painter()
            .rect_filled(rect, crate::theme::tokens::SQUARE, rgb(p.row_alt));
    }
    let at = |x: f32, size: f32| {
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + x, rect.center().y),
            egui::Vec2::splat(size),
        )
    };
    if let Some(open) = open {
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        icons::paint(ui.painter(), at(10.0, 12.0), chevron, true);
    }
    icons::paint(ui.painter(), at(28.0, 16.0), icon, enabled);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = if enabled { p.text } else { p.weak };
    ui.painter().text(
        egui::pos2(rect.left() + 42.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        font,
        rgb(color),
    );
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(stroke::THIN, rgb(p.gridline)),
    );
    r
}

const SECTIONS: [(&str, &[Tool]); 3] = [
    (
        "Mesh Creation",
        &[
            Tool::Node,
            Tool::NodeLine,
            Tool::Element,
            Tool::Between,
            Tool::Sweep,
            Tool::Transform,
        ],
    ),
    (
        "Mesh Editing",
        &[
            Tool::Merge,
            Tool::Edit,
            Tool::Update,
            Tool::Renumber,
            Tool::Delete,
        ],
    ),
    (
        "Mesh Quality and Checks",
        &[Tool::Quality, Tool::Check, Tool::Options],
    ),
];

/// Solid meshing: tetrahedra in the docked geometry form, the others in
/// their own dialogs.
const SOLID: [(&str, Icon, Solid); 3] = [
    ("Tet Mesh", Icon::ElementTet, Solid::Tet),
    (
        "Hex Mesh",
        Icon::ElementSolid,
        Solid::Dialog(Dialog::HexMesh),
    ),
    (
        "Mid-surface",
        Icon::GeoSurface,
        Solid::Dialog(Dialog::MidSurface),
    ),
];

#[derive(Clone, Copy)]
enum Solid {
    Tet,
    Dialog(Dialog),
}

/// Sizing and meshing of geometry, drawn like the hand-meshing tools.
const SIZING: [(Form, Icon); 4] = [
    (Form::SizeCurve, Icon::MeshControl),
    (Form::SizeSurface, Icon::GeoSurface),
    (Form::MeshCurve, Icon::GeoCurve),
    (Form::MeshSurface, Icon::MeshRegion),
];

pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Vec<Command> {
    let mut out = Vec::new();
    fields::configure(
        ui,
        s.settings.chrome.property_label_width.min(128.0),
        s.settings.chrome.row_tint,
    );
    let scroll = std::mem::take(&mut s.meshing.scroll);
    egui::ScrollArea::vertical()
        .id_salt("toolbox")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (title, tools) in SECTIONS {
                category(ui, title);
                for &tool in tools {
                    let open = s.meshing.tool == Some(tool);
                    let r = header(ui, icon(tool), tool.label(), Some(open));
                    if r.clicked() {
                        if open {
                            s.meshing.tool = None;
                        } else {
                            out.push(Command::Mesh(Action::Open(tool, Preset::Keep)));
                        }
                    }
                    if open {
                        if scroll {
                            r.scroll_to_me(Some(egui::Align::TOP));
                        }
                        out.extend(form::show(ui, s, tool));
                    }
                }
            }
            category(ui, "Surface and Mesh Sizing");
            for (kind, icon) in SIZING {
                let open = s.geometry.docked && s.geometry.open == Some(kind);
                let r = header(ui, icon, kind.label(), Some(open));
                if r.clicked() {
                    out.push(Command::Geometry(if open {
                        Geo::Close
                    } else {
                        Geo::Open(kind, true)
                    }));
                }
                if open {
                    if scroll {
                        r.scroll_to_me(Some(egui::Align::TOP));
                    }
                    crate::gmsh::docked_row(ui, s, kind);
                    out.extend(crate::geometry::form::show(ui, s, kind));
                }
            }
            category(ui, "Solid Meshing");
            for (name, icon, what) in SOLID {
                match what {
                    Solid::Tet => {
                        let kind = Form::MeshSolid;
                        let open = s.geometry.docked && s.geometry.open == Some(kind);
                        let r = header(ui, icon, name, Some(open));
                        if r.clicked() {
                            out.push(Command::Geometry(if open {
                                Geo::Close
                            } else {
                                Geo::Open(kind, true)
                            }));
                        }
                        if open {
                            crate::gmsh::docked_row(ui, s, kind);
                            out.extend(crate::geometry::form::show(ui, s, kind));
                        }
                    }
                    Solid::Dialog(dialog) => {
                        let open = s.tools.open == Some(dialog);
                        if header(ui, icon, name, Some(open)).clicked() {
                            out.push(Command::Tool(if open {
                                crate::tools::Action::Close
                            } else {
                                crate::tools::Action::Open(dialog)
                            }));
                        }
                    }
                }
            }
        });
    out
}
