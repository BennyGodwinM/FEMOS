//! The Entity Editor: a property grid for the selected entity. Edits are made
//! on a copy and written back as one undoable step per field.

mod fields;
mod material;
mod property;
mod readonly;

pub use fields::category;

use crate::document::Document;
use crate::entity::{self, Kind};
use eframe::egui;
use fields::*;
use sf_model::{CoordKind, CoordSys, Model, Node};

/// What the editors need to offer choices.
pub struct Ids {
    pub materials: Vec<(u32, String)>,
    pub coords: Vec<(u32, String)>,
}

impl Ids {
    fn of(m: &Model) -> Ids {
        Ids {
            materials: m.materials.values().map(|x| (x.id, x.title.clone())).collect(),
            coords: m.coord_systems.values().map(|x| (x.id, x.title.clone())).collect(),
        }
    }
}

fn node(ui: &mut egui::Ui, n: &mut Node, ids: &Ids, m: &Model) {
    grid(ui, "node", |ui| {
        category(ui, "General");
        fixed(ui, "ID", n.id.to_string());
        category(ui, "Location");
        row(ui, "Definition CS", |ui| cs_picker(ui, "cs", &mut n.cs, &ids.coords));
        let names = match m.coord_systems.get(&n.cs).map(|c| c.kind) {
            Some(CoordKind::Cylindrical) => ["R", "Theta (deg)", "Z"],
            Some(CoordKind::Spherical) => ["R", "Theta (deg)", "Phi (deg)"],
            _ => ["X", "Y", "Z"],
        };
        for (name, v) in names.iter().zip(n.xyz.iter_mut()) {
            number(ui, name, v);
        }
        category(ui, "Analysis");
        row(ui, "Output CS", |ui| cs_picker(ui, "out", &mut n.out_cs, &ids.coords));
        row(ui, "Permanent SPC", |ui| dofs(ui, &mut n.permanent_spc));
    });
}

fn coord_sys(ui: &mut egui::Ui, c: &mut CoordSys, ids: &Ids) {
    grid(ui, "coord", |ui| {
        category(ui, "General");
        fixed(ui, "ID", c.id.to_string());
        text(ui, "Title", &mut c.title);
        row(ui, "Type", |ui| {
            combo(ui, "kind", format!("{:?}", c.kind), |ui| {
                for k in [CoordKind::Rectangular, CoordKind::Cylindrical, CoordKind::Spherical] {
                    ui.selectable_value(&mut c.kind, k, format!("{k:?}"));
                }
            });
        });
        let others: Vec<(u32, String)> = ids.coords.iter().filter(|(i, _)| *i != c.id).cloned().collect();
        row(ui, "Reference CS", |ui| cs_picker(ui, "ref", &mut c.ref_cs, &others));
        category(ui, "Definition points");
        vector(ui, "Origin", &mut c.origin);
        vector(ui, "Point on +Z", &mut c.z_point);
        vector(ui, "Point in +XZ", &mut c.xz_point);
    });
}

/// Writes an edited copy back as one undo step, merging the changes made by one
/// drag or one visit to a field.
fn commit<T: PartialEq>(
    ui: &egui::Ui,
    doc: &mut Document,
    label: String,
    before: &T,
    after: T,
    store: impl FnOnce(&mut Model, T),
) {
    if *before == after {
        return;
    }
    let widget = ui.ctx().dragged_id().or_else(|| ui.ctx().memory(|m| m.focused()));
    let key = widget.map(|id| egui::Id::unique((&label, id)).value());
    doc.edit(&label, key, |m| store(m, after));
}

pub fn show(ui: &mut egui::Ui, doc: &mut Document, chrome: &crate::panes::chrome::ChromeSettings) {
    let Some(r) = doc.selection.primary.filter(|r| entity::exists(doc, *r)) else {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| ui.weak("Nothing selected."));
        return;
    };
    let ids = Ids::of(&doc.model);
    configure(ui, chrome.property_label_width, chrome.row_tint);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        crate::icons::image(ui, crate::icons::for_kind(r.kind), 18.0);
        ui.strong(r.name());
        let extra = doc.selection.items.len().saturating_sub(1);
        if extra > 0 {
            ui.weak(format!("(+{extra} more selected)"));
        }
    });
    ui.add_space(2.0);
    egui::ScrollArea::both().id_salt("editor").auto_shrink([false, false]).show(ui, |ui| {
        // Separate widget ids per entity, so typing never carries over to another one.
        ui.push_id(r, |ui| {
            let id = r.id;
            let label = format!("Edit {}", r.name());
            match r.kind {
                Kind::Node => {
                    if let Some(before) = doc.model.nodes.get(&id).cloned() {
                        let mut n = before.clone();
                        node(ui, &mut n, &ids, &doc.model);
                        commit(ui, doc, label, &before, n, |m, v| {
                            m.nodes.insert(id, v);
                        });
                    }
                }
                Kind::Material => {
                    if let Some(before) = doc.model.materials.get(&id).cloned() {
                        let mut x = before.clone();
                        material::show(ui, &mut x);
                        commit(ui, doc, label, &before, x, |m, v| {
                            m.materials.insert(id, v);
                        });
                    }
                }
                Kind::Property => {
                    if let Some(before) = doc.model.properties.get(&id).cloned() {
                        let mut x = before.clone();
                        property::show(ui, &mut x, &ids);
                        commit(ui, doc, label, &before, x, |m, v| {
                            m.properties.insert(id, v);
                        });
                    }
                }
                Kind::CoordSys => {
                    if let Some(before) = doc.model.coord_systems.get(&id).cloned() {
                        let mut x = before.clone();
                        coord_sys(ui, &mut x, &ids);
                        commit(ui, doc, label, &before, x, |m, v| {
                            m.coord_systems.insert(id, v);
                        });
                    }
                }
                _ => readonly::show(ui, doc, r),
            }
        });
    });
}
