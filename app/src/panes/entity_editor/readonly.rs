//! Read-only fields for the entity kinds that cannot be edited yet.

use super::fields::*;
use crate::document::Document;
use crate::entity::{self, num, EntityRef, Kind};
use eframe::egui;

pub fn show(ui: &mut egui::Ui, doc: &Document, r: EntityRef) {
    let (headers, rows) = crate::panes::data_table::table(doc, r.kind, &[r]);
    grid(ui, "readonly", |ui| {
        category(ui, "General");
        if let Some(cells) = rows.first() {
            for (h, c) in headers.iter().zip(cells) {
                fixed(ui, h, c.text());
            }
        }
        let m = &doc.model;
        match r.kind {
            Kind::Element => {
                if let Some(e) = m.elements.get(&r.id) {
                    if let Some(p) = m.properties.get(&e.pid) {
                        fixed(ui, "Property title", p.title.clone());
                    }
                }
            }
            Kind::ConstraintSet => {
                if let Some(set) = m.constraint_sets.get(&r.id) {
                    for c in set.spcs.iter().take(200) {
                        fixed(ui, &format!("Node {}", c.node), format!("dof {} = {}", c.dofs.digits(), num(c.value)));
                    }
                }
            }
            Kind::Analysis => {
                if let Some(a) = m.analyses.get(&r.id) {
                    for s in &a.subcases {
                        let set = |v: Option<u32>| v.map_or("none".to_string(), |i| i.to_string());
                        fixed(
                            ui,
                            &format!("Subcase {}", s.id),
                            format!("{}: load {}, constraint {}", s.title, set(s.load_set), set(s.constraint_set)),
                        );
                    }
                }
            }
            _ => {}
        }
    });
    ui.add_space(6.0);
    let note = if matches!(r.kind, Kind::OutputSet | Kind::OutputVector) {
        "Results are read-only.".to_string()
    } else {
        format!("{} fields are read-only for now.", entity::Kind::label(r.kind))
    };
    ui.horizontal_wrapped(|ui| {
        ui.add_space(4.0);
        ui.weak(note);
    });
}
