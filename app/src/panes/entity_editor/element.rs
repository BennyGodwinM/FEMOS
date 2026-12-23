//! The element editor: property, connectivity and the data of each kind.

use super::fields::*;
use super::ops::{accepts, EditOp};
use super::{Cx, Ids};
use sf_model::*;

/// Data a kind has when none was given yet.
pub fn default_extra(kind: ElementKind) -> ElementExtra {
    use ElementKind as E;
    match kind {
        E::Bar | E::Beam | E::Bush => ElementExtra::Line {
            orient: Orient::Vector([0.0, 1.0, 0.0]),
            offset_a: [0.0; 3],
            offset_b: [0.0; 3],
            pins_a: Dofs::NONE,
            pins_b: Dofs::NONE,
        },
        E::Tria3 | E::Quad4 | E::Tria6 | E::Quad8 => ElementExtra::Shell {
            material_angle: MaterialAngle::Theta(0.0),
            z_offset: 0.0,
            corner_thickness: None,
        },
        E::Spring => ElementExtra::Spring {
            dof_a: 1,
            dof_b: 1,
            k: None,
            ge: 0.0,
            s: 0.0,
        },
        E::Mass => ElementExtra::Mass {
            cs: 0,
            mass: 0.0,
            offset: [0.0; 3],
            inertia: [0.0; 6],
        },
        E::Rigid => ElementExtra::Rigid {
            dependent_dofs: Dofs::ALL,
            alpha: 0.0,
        },
        E::Interp => ElementExtra::Interp {
            ref_dofs: Dofs::ALL,
            terms: Vec::new(),
        },
        _ => ElementExtra::None,
    }
}

/// The nodes of an interpolation element follow from its reference node and terms.
fn interp_nodes(reference: Id, terms: &[InterpTerm]) -> Vec<Id> {
    std::iter::once(reference)
        .chain(terms.iter().flat_map(|t| t.nodes.iter().copied()))
        .collect()
}

/// The properties an element of this kind can have.
pub fn properties_for(m: &Model, kind: ElementKind) -> Vec<(u32, String)> {
    m.properties
        .values()
        .filter(|p| accepts(kind, &p.data))
        .map(|p| {
            (
                p.id,
                crate::entity::shown_title(m, crate::entity::Kind::Property, p.id),
            )
        })
        .collect()
}

/// Draws the fields of `e`. A list that cannot be read comes back as the error.
pub fn fields(ui: &mut eframe::egui::Ui, e: &mut Element, ids: &Ids, m: &Model) -> Option<String> {
    let mut bad = None;
    grid(ui, "element", |ui| {
        let exists = m.elements.contains_key(&e.id);
        let takes_property = !matches!(
            e.kind,
            ElementKind::Mass | ElementKind::Rigid | ElementKind::Interp
        );
        if exists || takes_property {
            category(ui, "General");
        }
        if exists {
            fixed(ui, "ID", e.id.to_string());
            fixed(ui, "Type", e.kind.name().to_string());
        }
        if takes_property || e.pid != 0 {
            let properties = properties_for(m, e.kind);
            row(ui, "Property", |ui| {
                id_picker(ui, "pid", &mut e.pid, &properties, "0..None")
            });
        }
        category(ui, "Connectivity");
        match e.kind {
            ElementKind::Rigid => {
                if let Some(first) = e.nodes.first_mut() {
                    row(ui, "Independent node", |ui| id_field(ui, first));
                }
                match id_list(ui, "Dependent nodes", e.nodes.get(1..).unwrap_or_default()) {
                    Some(Ok(list)) => {
                        e.nodes.truncate(1);
                        e.nodes.extend(list);
                    }
                    Some(Err(why)) => bad = Some(why),
                    None => {}
                }
            }
            ElementKind::Interp => {
                let mut reference = e.nodes.first().copied().unwrap_or(0);
                row(ui, "Reference node", |ui| id_field(ui, &mut reference));
                if let ElementExtra::Interp { terms, .. } = &mut e.extra {
                    e.nodes = interp_nodes(reference, terms);
                }
            }
            ElementKind::Spring | ElementKind::Bush => {
                for (i, n) in e.nodes.iter_mut().enumerate().take(2) {
                    row(ui, &format!("Node {}", i + 1), |ui| id_field(ui, n));
                }
                if e.nodes.len() == 1 && button(ui, "Node 2", "Add second node") {
                    let next = m
                        .nodes
                        .keys()
                        .find(|n| Some(*n) != e.nodes.first())
                        .copied();
                    e.nodes.extend(next);
                } else if e.nodes.len() == 2 && button(ui, "", "Ground node 2") {
                    e.nodes.pop();
                }
            }
            _ => {
                for (i, n) in e.nodes.iter_mut().enumerate() {
                    row(ui, &format!("Node {}", i + 1), |ui| id_field(ui, n));
                }
            }
        }
        extra(ui, e, ids, m, &mut bad);
    });
    bad
}

fn extra(
    ui: &mut eframe::egui::Ui,
    e: &mut Element,
    ids: &Ids,
    m: &Model,
    bad: &mut Option<String>,
) {
    if e.extra == ElementExtra::None {
        let start = default_extra(e.kind);
        if start != ElementExtra::None {
            category(ui, "Element data");
            if button(ui, "Orientation, offsets", "Add") {
                e.extra = start;
            }
        }
        return;
    }
    let reference = e.nodes.first().copied().unwrap_or(0);
    let mut nodes = None;
    match &mut e.extra {
        ElementExtra::None => {}
        ElementExtra::Line {
            orient,
            offset_a,
            offset_b,
            pins_a,
            pins_b,
        } => {
            category(ui, "Orientation");
            row(ui, "Given by", |ui| {
                let now = if matches!(orient, Orient::Node(_)) {
                    "Third node"
                } else {
                    "Vector"
                };
                combo(ui, "orient", now.into(), |ui| {
                    if ui.selectable_label(now == "Vector", "Vector").clicked() && now != "Vector" {
                        *orient = Orient::Vector([0.0, 1.0, 0.0]);
                    }
                    if ui
                        .selectable_label(now == "Third node", "Third node")
                        .clicked()
                        && now != "Third node"
                    {
                        let other = m
                            .nodes
                            .keys()
                            .find(|n| !e.nodes.contains(n))
                            .copied()
                            .unwrap_or(0);
                        *orient = Orient::Node(other);
                    }
                });
            });
            match orient {
                Orient::Vector(v) => vector(ui, "Vector", v),
                Orient::Node(n) => row(ui, "Orientation node", |ui| id_field(ui, n)),
            }
            category(ui, "Offsets and releases");
            vector(ui, "Offset A", offset_a);
            vector(ui, "Offset B", offset_b);
            row(ui, "Releases A", |ui| dofs(ui, pins_a));
            row(ui, "Releases B", |ui| dofs(ui, pins_b));
        }
        ElementExtra::Shell {
            material_angle,
            z_offset,
            corner_thickness,
        } => {
            category(ui, "Material orientation");
            row(ui, "Given by", |ui| {
                let now = if matches!(material_angle, MaterialAngle::Cs(_)) {
                    "Coordinate system"
                } else {
                    "Angle"
                };
                combo(ui, "angle", now.into(), |ui| {
                    if ui.selectable_label(now == "Angle", "Angle").clicked() && now != "Angle" {
                        *material_angle = MaterialAngle::Theta(0.0);
                    }
                    if ui
                        .selectable_label(now != "Angle", "Coordinate system")
                        .clicked()
                        && now == "Angle"
                    {
                        *material_angle = MaterialAngle::Cs(0);
                    }
                });
            });
            match material_angle {
                MaterialAngle::Theta(t) => number(ui, "Angle (deg)", t),
                MaterialAngle::Cs(c) => {
                    row(ui, "Material CS", |ui| cs_picker(ui, "mcs", c, &ids.coords))
                }
            }
            category(ui, "Thickness");
            number(ui, "Mid-surface offset", z_offset);
            row(ui, "Corner values", |ui| {
                let mut given = corner_thickness.is_some();
                if crate::theme::checkbox(ui, &mut given, "override the property").changed() {
                    *corner_thickness = given.then_some([0.0; 4]);
                }
            });
            if let Some(t) = corner_thickness {
                let corners = e.kind.corner_count().min(4);
                for (i, v) in t.iter_mut().enumerate().take(corners) {
                    number(ui, &format!("Thickness {}", i + 1), v);
                }
            }
        }
        ElementExtra::Spring {
            dof_a,
            dof_b,
            k,
            ge,
            s,
        } => {
            category(ui, "Spring");
            for (name, d) in [("Dof at end 1", dof_a), ("Dof at end 2", dof_b)] {
                row(ui, name, |ui| {
                    ui.add(eframe::egui::DragValue::new(d).speed(0.05).range(0..=6));
                });
            }
            optional(ui, "Stiffness", k, 0.0, "from property");
            number(ui, "Damping", ge);
            number(ui, "Stress coefficient", s);
        }
        ElementExtra::Mass {
            cs,
            mass,
            offset,
            inertia,
        } => {
            category(ui, "Mass");
            number(ui, "Mass", mass);
            row(ui, "Offset CS", |ui| {
                cs_picker(ui, "mass-cs", cs, &ids.coords)
            });
            vector(ui, "Offset", offset);
            several(ui, &["I11", "I21", "I22", "I31", "I32", "I33"], inertia);
        }
        ElementExtra::Rigid {
            dependent_dofs,
            alpha,
        } => {
            category(ui, "Rigid");
            row(ui, "Dependent dofs", |ui| dofs(ui, dependent_dofs));
            number(ui, "Thermal expansion", alpha);
        }
        ElementExtra::Interp { ref_dofs, terms } => {
            category(ui, "Reference");
            row(ui, "Reference dofs", |ui| dofs(ui, ref_dofs));
            let mut remove = None;
            for (i, t) in terms.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    category(ui, &format!("Term {}", i + 1));
                    number(ui, "Weight", &mut t.weight);
                    row(ui, "Dofs", |ui| dofs(ui, &mut t.dofs));
                    match id_list(ui, "Nodes", &t.nodes) {
                        Some(Ok(list)) => t.nodes = list,
                        Some(Err(why)) => *bad = Some(why),
                        None => {}
                    }
                    if button(ui, "", "Remove term") {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                terms.remove(i);
            }
            if button(ui, "", "Add term") {
                terms.push(InterpTerm {
                    weight: 1.0,
                    dofs: Dofs::TRANSLATIONS,
                    nodes: Vec::new(),
                });
            }
            nodes = Some(interp_nodes(reference, terms));
        }
    }
    if let Some(n) = nodes {
        e.nodes = n;
    }
}

pub fn show(ui: &mut eframe::egui::Ui, cx: &mut Cx<'_>, id: Id) {
    let Some(before) = cx.doc.model.elements.get(&id).cloned() else {
        return;
    };
    let mut e = before.clone();
    let ids = cx.ids();
    let bad = fields(ui, &mut e, &ids, &cx.doc.model);
    let label = format!("Edit Element {id}");
    if let Some(why) = bad {
        cx.refuse(&label, why);
    } else if e != before {
        cx.submit(ui, &label, EditOp::Element(e));
    }
}
