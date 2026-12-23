//! The Entity Editor: a property grid for the selected entity, and for the
//! entity being created. Edits are made on a copy and written back as one
//! undoable step per field; a change that would leave a dangling id is refused
//! with a message.

mod analysis;
pub mod draft;
mod element;
pub(crate) mod fields;
mod idlist;
mod material;
pub mod ops;
mod property;
mod readonly;
mod sets;

pub use fields::category;

use crate::document::Document;
use crate::entity::{self, EntityRef, Kind};
use crate::log::MessageLog;
use crate::state::AppState;
use crate::theme::rgb;
use crate::theme::space;
use eframe::egui;
use fields::*;
use ops::EditOp;
use sf_model::{CoordKind, CoordSys, Model, Node};

/// What the editors keep between frames.
#[derive(Default)]
pub struct EditorState {
    /// The entity being created, if any.
    pub draft: Option<draft::Draft>,
    /// Why the last change was not made, and the entity it was made to.
    pub refusal: Option<(Option<EntityRef>, String)>,
    /// The chosen row of the list in a load or constraint set.
    pub row: usize,
    /// The chosen equation of a constraint set.
    pub equation: usize,
}

/// What an editor works on.
pub struct Cx<'a> {
    pub doc: &'a mut Document,
    pub state: &'a mut EditorState,
    pub log: &'a mut MessageLog,
}

impl Cx<'_> {
    /// Makes a change, or says why not. Changes from one drag or one visit to
    /// a field are one undo step.
    pub fn submit(&mut self, ui: &egui::Ui, label: &str, op: EditOp) -> bool {
        let widget = ui
            .ctx()
            .dragged_id()
            .or_else(|| ui.ctx().memory(|m| m.focused()));
        let key = widget.map(|id| egui::Id::unique((label, id)).value());
        match ops::apply(self.doc, label, key, op) {
            Ok(changed) => {
                if changed {
                    self.state.refusal = None;
                }
                changed
            }
            Err(why) => {
                self.refuse(label, why);
                false
            }
        }
    }

    pub fn refuse(&mut self, label: &str, why: String) {
        self.log.warn(format!("{label}: not changed, {why}."));
        self.state.refusal = Some((self.doc.selection.primary, why));
    }

    pub fn ids(&self) -> Ids {
        Ids::of(&self.doc.model)
    }
}

/// What the editors need to offer choices.
pub struct Ids {
    pub materials: Vec<(u32, String)>,
    pub coords: Vec<(u32, String)>,
}

impl Ids {
    fn of(m: &Model) -> Ids {
        Ids {
            materials: m
                .materials
                .values()
                .map(|x| {
                    (
                        x.id,
                        crate::entity::shown_title(m, crate::entity::Kind::Material, x.id),
                    )
                })
                .collect(),
            coords: m
                .coord_systems
                .values()
                .map(|x| {
                    (
                        x.id,
                        crate::entity::shown_title(m, crate::entity::Kind::CoordSys, x.id),
                    )
                })
                .collect(),
        }
    }
}

fn node(ui: &mut egui::Ui, n: &mut Node, ids: &Ids, m: &Model) {
    grid(ui, "node", |ui| {
        category(ui, "General");
        fixed(ui, "ID", n.id.to_string());
        category(ui, "Location");
        row(ui, "Definition CS", |ui| {
            cs_picker(ui, "cs", &mut n.cs, &ids.coords)
        });
        let names = match m.coord_systems.get(&n.cs).map(|c| c.kind) {
            Some(CoordKind::Cylindrical) => ["R", "Theta (deg)", "Z"],
            Some(CoordKind::Spherical) => ["R", "Theta (deg)", "Phi (deg)"],
            _ => ["X", "Y", "Z"],
        };
        for (name, v) in names.iter().zip(n.xyz.iter_mut()) {
            number(ui, name, v);
        }
        category(ui, "Analysis");
        row(ui, "Output CS", |ui| {
            cs_picker(ui, "out", &mut n.out_cs, &ids.coords)
        });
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
                for k in [
                    CoordKind::Rectangular,
                    CoordKind::Cylindrical,
                    CoordKind::Spherical,
                ] {
                    ui.selectable_value(&mut c.kind, k, format!("{k:?}"));
                }
            });
        });
        let others: Vec<(u32, String)> = ids
            .coords
            .iter()
            .filter(|(i, _)| *i != c.id)
            .cloned()
            .collect();
        row(ui, "Reference CS", |ui| {
            cs_picker(ui, "ref", &mut c.ref_cs, &others)
        });
        category(ui, "Definition points");
        vector(ui, "Origin", &mut c.origin);
        vector(ui, "Point on +Z", &mut c.z_point);
        vector(ui, "Point in +XZ", &mut c.xz_point);
    });
}

fn heading(ui: &mut egui::Ui, icon: crate::icons::Icon, title: &str, note: &str) {
    ui.add_space(space::XXS);
    ui.horizontal(|ui| {
        ui.add_space(space::XS);
        crate::icons::image(ui, icon, 18.0);
        ui.strong(title);
        if !note.is_empty() {
            ui.weak(note);
        }
    });
    ui.add_space(space::XXS);
}

fn refusal(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let Some((at, why)) = &cx.state.refusal else {
        return;
    };
    if at.is_some() && *at != cx.doc.selection.primary && cx.state.draft.is_none() {
        cx.state.refusal = None;
        return;
    }
    let p = crate::icons::palette(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.add_space(space::XS);
        ui.colored_label(rgb(p.warning), format!("Not changed: {why}."));
    });
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) {
    let chrome = s.settings.chrome.clone();
    let mut cx = Cx {
        doc: &mut s.doc,
        state: &mut s.editor,
        log: &mut s.log,
    };
    configure(ui, chrome.property_label_width, chrome.row_tint);
    if cx.state.draft.is_some() {
        refusal(ui, &mut cx);
        draft::show(ui, &mut cx);
        return;
    }
    let Some(r) = cx
        .doc
        .selection
        .primary
        .filter(|r| entity::exists(cx.doc, *r))
    else {
        ui.add_space(space::M);
        ui.vertical_centered(|ui| ui.weak("Nothing selected."));
        return;
    };
    let extra = cx.doc.selection.items.len().saturating_sub(1);
    let note = if extra > 0 {
        format!("(+{extra} more selected)")
    } else {
        String::new()
    };
    heading(ui, crate::icons::for_kind(r.kind), &r.name(), &note);
    refusal(ui, &mut cx);
    egui::ScrollArea::both()
        .id_salt("editor")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Separate widget ids per entity, so typing never carries over to another one.
            ui.push_id(r, |ui| entity_fields(ui, &mut cx, r));
        });
}

fn entity_fields(ui: &mut egui::Ui, cx: &mut Cx<'_>, r: EntityRef) {
    let ids = cx.ids();
    let id = r.id;
    let label = format!("Edit {}", r.name());
    match r.kind {
        Kind::Node => {
            if let Some(before) = cx.doc.model.nodes.get(&id).cloned() {
                let mut n = before.clone();
                node(ui, &mut n, &ids, &cx.doc.model);
                if n != before {
                    cx.submit(ui, &label, EditOp::Node(n));
                }
            }
        }
        Kind::CoordSys => {
            if let Some(before) = cx.doc.model.coord_systems.get(&id).cloned() {
                let mut x = before.clone();
                coord_sys(ui, &mut x, &ids);
                if x != before {
                    cx.submit(ui, &label, EditOp::CoordSys(x));
                }
            }
        }
        Kind::Material => {
            if let Some(before) = cx.doc.model.materials.get(&id).cloned() {
                let mut x = before.clone();
                material::show(ui, &mut x);
                if x != before {
                    cx.submit(ui, &label, EditOp::Material(x));
                }
            }
        }
        Kind::Property => {
            if let Some(before) = cx.doc.model.properties.get(&id).cloned() {
                let mut x = before.clone();
                property::show(ui, &mut x, &ids);
                if x != before {
                    cx.submit(ui, &label, EditOp::Property(x));
                }
            }
        }
        Kind::Element => element::show(ui, cx, id),
        Kind::LoadSet => sets::load_set(ui, cx, id),
        Kind::Load => sets::single_load(ui, cx, id, r.sub as usize),
        Kind::ConstraintSet => sets::constraint_set(ui, cx, id),
        Kind::Group => sets::group(ui, cx, id),
        Kind::Analysis => analysis::show(ui, cx, id),
        Kind::Connection => {
            if let Some(c) = cx.doc.model.connections.get(&id) {
                fields::grid(ui, "connection", |ui| {
                    fields::fixed(ui, "ID", id.to_string());
                    fields::fixed(ui, "Title", c.title.clone());
                    fields::fixed(ui, "Type", c.kind.label().into());
                    fields::fixed(ui, "Elements", c.elements.len().to_string());
                    fields::fixed(ui, "Nodes joined", c.slaves.len().to_string());
                    fields::fixed(ui, "To change", "Connect > Connection Property".into());
                });
            }
        }
        Kind::LoadCombination => sets::combination(ui, cx, id),
        Kind::OutputSet
        | Kind::OutputVector
        | Kind::Point
        | Kind::Curve
        | Kind::Surface
        | Kind::Solid => readonly::show(ui, cx.doc, r),
    }
}
