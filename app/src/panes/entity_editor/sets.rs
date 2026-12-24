//! Editors of load sets, constraint sets and groups. Long lists only build the
//! rows on screen.

use super::draft::{Draft, DraftKind};
use super::fields::*;
use super::ops::EditOp;
use super::{Cx, Ids};
use crate::entity::{self, num, EntityRef, Kind};
use crate::theme::space;
use eframe::egui;
use sf_model::*;

/// A list with only the visible rows built. Returns the row clicked.
fn list(
    ui: &mut egui::Ui,
    salt: &str,
    count: usize,
    selected: Option<usize>,
    text: impl Fn(usize) -> String,
) -> Option<usize> {
    let mut clicked = None;
    let height = ui.spacing().interact_size.y;
    egui::Frame::group(ui.style())
        .inner_margin(2.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if count == 0 {
                ui.weak("None.");
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt(salt)
                .max_height(height * 8.0)
                .auto_shrink([false, true])
                .show_rows(ui, height, count, |ui, rows| {
                    for i in rows {
                        if ui.selectable_label(selected == Some(i), text(i)).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
        });
    clicked
}

pub fn combination(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: Id) {
    let Some(before) = cx.doc.model.load_combinations.get(&id).cloned() else {
        return;
    };
    let mut c = before.clone();
    let sets: Vec<(u32, String)> = cx
        .doc
        .model
        .load_sets
        .values()
        .map(|s| {
            (
                s.id,
                crate::entity::shown_title(&cx.doc.model, crate::entity::Kind::LoadSet, s.id),
            )
        })
        .collect();
    let mut remove = None;
    grid(ui, "combination", |ui| {
        category(ui, "General");
        fixed(ui, "ID", c.id.to_string());
        text(ui, "Title", &mut c.title);
        number(ui, "Overall scale", &mut c.scale);
        for (i, (factor, set)) in c.terms.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                category(ui, &format!("Term {}", i + 1));
                row(ui, "Load set", |ui| {
                    id_picker(ui, "Load set", set, &sets, "0..None")
                });
                number(ui, "Scale factor", factor);
                if button(ui, "", "Remove term") {
                    remove = Some(i);
                }
            });
        }
    });
    if let Some(i) = remove {
        c.terms.remove(i);
    }
    // The first load set that is not yet a term.
    let next = sets
        .iter()
        .map(|s| s.0)
        .find(|s| !c.terms.iter().any(|t| t.1 == *s));
    if ui
        .add_enabled(next.is_some(), egui::Button::new("Add term"))
        .clicked()
    {
        c.terms.extend(next.map(|s| (1.0, s)));
    }
    if c != before {
        cx.submit(
            ui,
            &format!("Edit Load Combination {id}"),
            EditOp::Combination(c),
        );
    }
}

fn title(ui: &mut egui::Ui, value: &str) -> Option<String> {
    let mut t = value.to_string();
    text(ui, "Title", &mut t);
    (t != value).then_some(t)
}

const LOAD_TYPES: [&str; 13] = [
    "Force",
    "Moment",
    "Pressure",
    "Gravity",
    "Nodal temperature",
    "Default temperature",
    "Enforced displacement",
    "Rotational velocity",
    "Heat source",
    "Heat flux",
    "Convection",
    "Radiation to ambient",
    "Heat generation",
];

fn type_index(l: &Load) -> usize {
    match l {
        Load::Force { .. } => 0,
        Load::Moment { .. } => 1,
        Load::Pressure { .. } => 2,
        Load::Gravity { .. } => 3,
        Load::NodalTemperature { .. } => 4,
        Load::DefaultTemperature { .. } => 5,
        Load::EnforcedDisplacement { .. } => 6,
        Load::RotationalVelocity { .. } => 7,
        Load::HeatSource { .. } => 8,
        Load::HeatFlux { .. } => 9,
        Load::Convection { .. } => 10,
        Load::Radiation { .. } => 11,
        Load::HeatGeneration { .. } => 12,
    }
}

/// A load of another type at the same place.
pub fn of_type(index: usize, node: Id, element: Id) -> Load {
    match index {
        0 => Load::Force {
            node,
            cs: 0,
            vector: [0.0; 3],
        },
        1 => Load::Moment {
            node,
            cs: 0,
            vector: [0.0; 3],
        },
        2 => Load::Pressure {
            element,
            pressure: 0.0,
            face: None,
            direction: None,
        },
        3 => Load::Gravity {
            cs: 0,
            accel: [0.0; 3],
        },
        4 => Load::NodalTemperature {
            node,
            temperature: 0.0,
        },
        5 => Load::DefaultTemperature { temperature: 0.0 },
        6 => Load::EnforcedDisplacement {
            node,
            dofs: Dofs(1),
            value: 0.0,
        },
        8 => Load::HeatSource { node, power: 0.0 },
        9 => Load::HeatFlux {
            element,
            face: None,
            flux: 0.0,
            bottom: false,
        },
        10 => Load::Convection {
            element,
            face: None,
            coefficient: 0.0,
            ambient: 0.0,
            bottom: false,
            function: None,
        },
        11 => Load::Radiation {
            element,
            face: None,
            emissivity: 1.0,
            ambient: 0.0,
            bottom: false,
        },
        12 => Load::HeatGeneration {
            element,
            power: 0.0,
        },
        _ => Load::RotationalVelocity {
            node,
            cs: 0,
            omega: 0.0,
            axis: [0.0, 0.0, 1.0],
        },
    }
}

fn place(m: &Model, l: &Load) -> (Id, Id) {
    let (mut node, mut element) = (None, None);
    match l {
        Load::Force { node: n, .. }
        | Load::Moment { node: n, .. }
        | Load::NodalTemperature { node: n, .. }
        | Load::EnforcedDisplacement { node: n, .. }
        | Load::RotationalVelocity { node: n, .. }
        | Load::HeatSource { node: n, .. } => node = Some(*n),
        Load::Pressure { element: e, .. }
        | Load::HeatFlux { element: e, .. }
        | Load::Convection { element: e, .. }
        | Load::Radiation { element: e, .. }
        | Load::HeatGeneration { element: e, .. } => element = Some(*e),
        Load::Gravity { .. } | Load::DefaultTemperature { .. } => {}
    }
    let shell = || {
        m.elements
            .values()
            .find(|e| e.kind.shape() == topology::Shape::Surface)
            .map(|e| e.id)
    };
    (
        node.or_else(|| m.nodes.keys().next().copied()).unwrap_or(0),
        element.or_else(shell).unwrap_or(0),
    )
}

/// The face of a solid that a new pressure starts on.
pub fn first_face(m: &Model, element: Id) -> Option<(Id, Id)> {
    let e = m.elements.get(&element)?;
    let face = e.kind.faces().first()?;
    let at = |i: usize| face.get(i).and_then(|&k| e.nodes.get(k)).copied();
    Some((at(0)?, at(face.len().saturating_sub(2).max(1))?))
}

/// Where on its element a heat load acts: the face of a solid, or one of the
/// two surfaces of a shell.
fn heat_face_rows(
    ui: &mut egui::Ui,
    m: &Model,
    element: Id,
    face: &mut Option<(Id, Id)>,
    bottom: &mut bool,
) {
    let shell = m
        .elements
        .get(&element)
        .is_some_and(|e| e.kind.shape() == topology::Shape::Surface);
    if shell {
        *face = None;
        row(ui, "Surface", |ui| {
            crate::theme::checkbox(ui, bottom, "bottom (against the normal)");
        });
    } else {
        *bottom = false;
        face_rows(ui, m, element, face);
    }
}

/// The two nodes that pick the face of a solid.
fn face_rows(ui: &mut egui::Ui, m: &Model, element: Id, face: &mut Option<(Id, Id)>) {
    if face.is_none() {
        *face = first_face(m, element);
    }
    if let Some((a, b)) = face {
        row(ui, "Face corner node", |ui| id_field(ui, a));
        row(ui, "Opposite node", |ui| id_field(ui, b));
    }
}

/// The typed fields of one load. `targets` false leaves out the node or element.
pub fn load_fields(ui: &mut egui::Ui, l: &mut Load, ids: &Ids, m: &Model, targets: bool) {
    let mut kind = type_index(l);
    grid(ui, "load", |ui| {
        category(ui, "Load");
        row(ui, "Type", |ui| {
            combo(ui, "load-type", LOAD_TYPES[type_index(l)].into(), |ui| {
                for (i, name) in LOAD_TYPES.iter().enumerate() {
                    ui.selectable_value(&mut kind, i, *name);
                }
            });
        });
        let node_row = |ui: &mut egui::Ui, n: &mut Id| {
            if targets {
                row(ui, "Node", |ui| id_field(ui, n));
            }
        };
        match l {
            Load::Force {
                node,
                cs,
                vector: v,
            }
            | Load::Moment {
                node,
                cs,
                vector: v,
            } => {
                node_row(ui, node);
                row(ui, "Coordinate system", |ui| {
                    cs_picker(ui, "cs", cs, &ids.coords)
                });
                vector(ui, "Component", v);
            }
            Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } => {
                if targets {
                    row(ui, "Element", |ui| id_field(ui, element));
                }
                number(ui, "Pressure", pressure);
                let solid = m
                    .elements
                    .get(element)
                    .is_some_and(|e| e.kind.shape() == topology::Shape::Solid);
                if solid || face.is_some() {
                    if face.is_none() {
                        *face = first_face(m, *element);
                    }
                    if let Some((a, b)) = face {
                        row(ui, "Face corner node", |ui| id_field(ui, a));
                        row(ui, "Opposite node", |ui| id_field(ui, b));
                    }
                }
                row(ui, "Direction", |ui| {
                    let mut given = direction.is_some();
                    if crate::theme::checkbox(ui, &mut given, "not the face normal").changed() {
                        *direction = given.then_some((0, [0.0, 0.0, 1.0]));
                    }
                });
                if let Some((cs, v)) = direction {
                    row(ui, "Coordinate system", |ui| {
                        cs_picker(ui, "dir-cs", cs, &ids.coords)
                    });
                    vector(ui, "Direction", v);
                }
            }
            Load::Gravity { cs, accel } => {
                row(ui, "Coordinate system", |ui| {
                    cs_picker(ui, "cs", cs, &ids.coords)
                });
                vector(ui, "Acceleration", accel);
            }
            Load::NodalTemperature { node, temperature } => {
                node_row(ui, node);
                number(ui, "Temperature", temperature);
            }
            Load::DefaultTemperature { temperature } => number(ui, "Temperature", temperature),
            Load::HeatSource { node, power } => {
                node_row(ui, node);
                number(ui, "Power into the node", power);
            }
            Load::HeatFlux {
                element,
                face,
                flux,
                bottom,
            } => {
                if targets {
                    row(ui, "Element", |ui| id_field(ui, element));
                }
                number(ui, "Flux into the face", flux);
                heat_face_rows(ui, m, *element, face, bottom);
            }
            Load::Convection {
                element,
                face,
                coefficient,
                ambient,
                bottom,
                function,
            } => {
                if targets {
                    row(ui, "Element", |ui| id_field(ui, element));
                }
                number(ui, "Film coefficient", coefficient);
                number(ui, "Ambient temperature", ambient);
                let against: Vec<(u32, String)> = m
                    .functions
                    .values()
                    .filter(|f| f.domain == FunctionDomain::Temperature)
                    .map(|f| (f.id, f.title.clone()))
                    .collect();
                row(ui, "Against surface temperature", |ui| {
                    let mut chosen = function.unwrap_or(0);
                    id_picker(ui, "film-function", &mut chosen, &against, "0..Constant");
                    *function = Some(chosen).filter(|&f| f != 0);
                });
                heat_face_rows(ui, m, *element, face, bottom);
            }
            Load::Radiation {
                element,
                face,
                emissivity,
                ambient,
                bottom,
            } => {
                if targets {
                    row(ui, "Element", |ui| id_field(ui, element));
                }
                number(ui, "Emissivity", emissivity);
                number(ui, "Ambient temperature", ambient);
                heat_face_rows(ui, m, *element, face, bottom);
            }
            Load::HeatGeneration { element, power } => {
                if targets {
                    row(ui, "Element", |ui| id_field(ui, element));
                }
                number(ui, "Power per volume", power);
            }
            Load::EnforcedDisplacement {
                node,
                dofs: d,
                value: v,
            } => {
                node_row(ui, node);
                row(ui, "Degrees of freedom", |ui| dofs(ui, d));
                number(ui, "Value", v);
            }
            Load::RotationalVelocity {
                node,
                cs,
                omega,
                axis,
            } => {
                node_row(ui, node);
                row(ui, "Coordinate system", |ui| {
                    cs_picker(ui, "cs", cs, &ids.coords)
                });
                number(ui, "Speed (rev/time)", omega);
                vector(ui, "Axis", axis);
            }
        }
    });
    if kind != type_index(l) {
        let (node, element) = place(m, l);
        *l = of_type(kind, node, element);
    }
}

/// The grid of load `at` of set `set`, with a button that removes it.
fn load_grid(ui: &mut egui::Ui, cx: &mut Cx<'_>, set: Id, at: usize) {
    let Some(before) = cx
        .doc
        .model
        .load_sets
        .get(&set)
        .and_then(|s| s.loads.get(at))
        .cloned()
    else {
        return;
    };
    let mut l = before.clone();
    let ids = cx.ids();
    ui.push_id(at, |ui| load_fields(ui, &mut l, &ids, &cx.doc.model, true));
    let label = format!("Edit load {} of set {set}", at + 1);
    if l != before {
        cx.submit(ui, &label, EditOp::SetLoad(set, at, l));
    }
    ui.add_space(space::XS);
    if ui.button("Remove this load").clicked() {
        cx.submit(
            ui,
            &format!("Remove load {} of set {set}", at + 1),
            EditOp::RemoveLoad(set, at),
        );
        // Indices of the loads after it have moved.
        cx.doc.selection.set(EntityRef::new(Kind::LoadSet, set));
    }
}

pub fn single_load(ui: &mut egui::Ui, cx: &mut Cx<'_>, set: Id, at: usize) {
    if ui.button("Show the load set").clicked() {
        cx.state.row = at;
        cx.doc.selection.set(EntityRef::new(Kind::LoadSet, set));
        return;
    }
    load_grid(ui, cx, set, at);
}

fn new_button(ui: &mut egui::Ui, cx: &mut Cx<'_>, label: &str, kind: DraftKind) {
    if ui.button(label).clicked() {
        cx.state.draft = Some(Draft::new(kind, cx.doc));
        cx.state.refusal = None;
    }
}

pub fn load_set(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: Id) {
    let Some(set) = cx.doc.model.load_sets.get(&id) else {
        return;
    };
    let (count, old) = (set.loads.len(), set.title.clone());
    let mut new_title = None;
    grid(ui, "loadset", |ui| {
        category(ui, "General");
        fixed(ui, "ID", id.to_string());
        new_title = title(ui, &old);
        fixed(ui, "Loads", count.to_string());
    });
    if let Some(t) = new_title {
        cx.submit(
            ui,
            &format!("Rename load set {id}"),
            EditOp::LoadSetTitle(id, t),
        );
    }
    ui.horizontal(|ui| {
        new_button(ui, cx, "New nodal load", DraftKind::NodalLoad);
        new_button(ui, cx, "Elemental", DraftKind::ElementLoad);
        new_button(ui, cx, "Body", DraftKind::BodyLoad);
    });
    let at = cx.state.row.min(count.saturating_sub(1));
    let Some(set) = cx.doc.model.load_sets.get(&id) else {
        return;
    };
    let clicked = list(ui, "loads", set.loads.len(), Some(at), |i| {
        set.loads.get(i).map_or(String::new(), |l| {
            format!("{}. {}", i + 1, entity::load_description(l))
        })
    });
    cx.state.row = clicked.unwrap_or(at);
    if count > 0 {
        load_grid(ui, cx, id, cx.state.row);
    }
}

pub fn spc_fields(ui: &mut egui::Ui, s: &mut Spc, targets: bool) {
    grid(ui, "spc", |ui| {
        category(ui, "Nodal constraint");
        if targets {
            row(ui, "Node", |ui| id_field(ui, &mut s.node));
        }
        row(ui, "Degrees of freedom", |ui| dofs(ui, &mut s.dofs));
        number(ui, "Enforced value", &mut s.value);
        row(ui, "", |ui| {
            for (name, d) in [
                ("Fixed", Dofs::ALL),
                ("Pinned", Dofs::TRANSLATIONS),
                ("No rotation", Dofs::ROTATIONS),
            ] {
                if ui.small_button(name).clicked() {
                    s.dofs = d;
                }
            }
        });
    });
}

pub fn equation_fields(ui: &mut egui::Ui, e: &mut Equation, m: &Model) {
    grid(ui, "equation", |ui| {
        let mut remove = None;
        for (i, (node, dof, c)) in e.terms.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                category(
                    ui,
                    &if i == 0 {
                        "Term 1 (dependent)".to_string()
                    } else {
                        format!("Term {}", i + 1)
                    },
                );
                row(ui, "Node", |ui| id_field(ui, node));
                row(ui, "Degree of freedom", |ui| {
                    ui.add(crate::numbers::drag(ui, dof).speed(0.05).range(1..=6));
                });
                number(ui, "Coefficient", c);
                if button(ui, "", "Remove term") {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            e.terms.remove(i);
        }
        if button(ui, "", "Add term") {
            let used: std::collections::BTreeSet<Id> = e.terms.iter().map(|t| t.0).collect();
            let node = m
                .nodes
                .keys()
                .find(|n| !used.contains(n))
                .or_else(|| m.nodes.keys().next());
            e.terms.push((node.copied().unwrap_or(0), 1, -1.0));
        }
    });
}

fn equation_text(e: &Equation) -> String {
    let mut terms: Vec<String> = e
        .terms
        .iter()
        .take(6)
        .map(|(n, d, c)| format!("{} u(N{n},{d})", num(*c)))
        .collect();
    if e.terms.len() > 6 {
        terms.push("...".into());
    }
    format!("{} = 0", terms.join(" + "))
}

pub fn constraint_set(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: Id) {
    let Some(set) = cx.doc.model.constraint_sets.get(&id) else {
        return;
    };
    let (spcs, equations, old) = (set.spcs.len(), set.equations.len(), set.title.clone());
    let mut new_title = None;
    grid(ui, "constraintset", |ui| {
        category(ui, "General");
        fixed(ui, "ID", id.to_string());
        new_title = title(ui, &old);
        fixed(ui, "Nodal constraints", spcs.to_string());
        fixed(ui, "Equations", equations.to_string());
    });
    if let Some(t) = new_title {
        cx.submit(
            ui,
            &format!("Rename constraint set {id}"),
            EditOp::ConstraintSetTitle(id, t),
        );
    }

    new_button(ui, cx, "New nodal constraint", DraftKind::NodalConstraint);
    let at = cx.state.row.min(spcs.saturating_sub(1));
    let Some(set) = cx.doc.model.constraint_sets.get(&id) else {
        return;
    };
    let clicked = list(ui, "spcs", set.spcs.len(), Some(at), |i| {
        set.spcs.get(i).map_or(String::new(), |c| {
            format!(
                "Node {}: dof {} = {}",
                c.node,
                c.dofs.digits(),
                num(c.value)
            )
        })
    });
    cx.state.row = clicked.unwrap_or(at);
    let at = cx.state.row;
    if let Some(before) = cx
        .doc
        .model
        .constraint_sets
        .get(&id)
        .and_then(|s| s.spcs.get(at))
        .cloned()
    {
        let mut s = before.clone();
        ui.push_id(at, |ui| spc_fields(ui, &mut s, true));
        if s != before {
            cx.submit(
                ui,
                &format!("Edit constraint of set {id}"),
                EditOp::SetSpc(id, at, s),
            );
        }
        if ui.button("Remove this constraint").clicked() {
            cx.submit(
                ui,
                &format!("Remove constraint of set {id}"),
                EditOp::RemoveSpc(id, at),
            );
        }
    }

    ui.add_space(space::S);
    new_button(ui, cx, "New equation", DraftKind::Equation);
    let at = cx.state.equation.min(equations.saturating_sub(1));
    let Some(set) = cx.doc.model.constraint_sets.get(&id) else {
        return;
    };
    let clicked = list(ui, "equations", set.equations.len(), Some(at), |i| {
        set.equations.get(i).map_or(String::new(), equation_text)
    });
    cx.state.equation = clicked.unwrap_or(at);
    let at = cx.state.equation;
    if let Some(before) = cx
        .doc
        .model
        .constraint_sets
        .get(&id)
        .and_then(|s| s.equations.get(at))
        .cloned()
    {
        let mut e = before.clone();
        ui.push_id(("eq", at), |ui| equation_fields(ui, &mut e, &cx.doc.model));
        if e != before {
            cx.submit(
                ui,
                &format!("Edit equation of set {id}"),
                EditOp::SetEquation(id, at, e),
            );
        }
        if ui.button("Remove this equation").clicked() {
            cx.submit(
                ui,
                &format!("Remove equation of set {id}"),
                EditOp::RemoveEquation(id, at),
            );
        }
    }
}

pub fn group(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: Id) {
    let Some(g) = cx.doc.model.groups.get(&id) else {
        return;
    };
    let (old, nodes, elements) = (g.title.clone(), g.nodes.len(), g.elements.len());
    let mut new_title = None;
    let mut add: Option<(bool, Result<Vec<Id>, String>)> = None;
    grid(ui, "group", |ui| {
        category(ui, "General");
        fixed(ui, "ID", id.to_string());
        new_title = title(ui, &old);
        fixed(ui, "Nodes", nodes.to_string());
        fixed(ui, "Elements", elements.to_string());
        category(ui, "Add by id (e.g. 1-20, 35)");
        if let Some(list) = id_list(ui, "Add nodes", &[]) {
            add = Some((false, list));
        }
        if let Some(list) = id_list(ui, "Add elements", &[]) {
            add = Some((true, list));
        }
    });
    if let Some(t) = new_title {
        cx.submit(ui, &format!("Rename group {id}"), EditOp::GroupTitle(id, t));
    }
    let label = format!("Edit group {id}");
    match add {
        Some((elements, Ok(ids))) => {
            cx.submit(
                ui,
                &label,
                EditOp::AddMembers {
                    group: id,
                    elements,
                    ids,
                },
            );
        }
        Some((_, Err(why))) => cx.refuse(&label, why),
        None => {}
    }
    let selected = |k: Kind| -> Vec<Id> {
        cx.doc
            .selection
            .items
            .iter()
            .filter(|r| r.kind == k)
            .map(|r| r.id)
            .collect()
    };
    let (chosen_nodes, chosen_elements) = (selected(Kind::Node), selected(Kind::Element));
    for (elements, ids, word) in [
        (false, chosen_nodes, "nodes"),
        (true, chosen_elements, "elements"),
    ] {
        if ids.is_empty() {
            continue;
        }
        ui.horizontal(|ui| {
            if ui
                .button(format!("Add {} selected {word}", ids.len()))
                .clicked()
            {
                cx.submit(
                    ui,
                    &label,
                    EditOp::AddMembers {
                        group: id,
                        elements,
                        ids: ids.clone(),
                    },
                );
            }
            if ui.button("Remove them").clicked() {
                cx.submit(
                    ui,
                    &label,
                    EditOp::RemoveMembers {
                        group: id,
                        elements,
                        ids: ids.clone(),
                    },
                );
            }
        });
    }
    let Some(g) = cx.doc.model.groups.get(&id) else {
        return;
    };
    // Member ids are collected once per frame only for the rows shown.
    let nodes = g.nodes.len();
    let clicked = list(ui, "members", nodes + g.elements.len(), None, |i| {
        let found = if i < nodes {
            g.nodes.iter().nth(i).map(|n| format!("Node {n}"))
        } else {
            g.elements
                .iter()
                .nth(i - nodes)
                .map(|e| format!("Element {e}"))
        };
        found.unwrap_or_default()
    });
    if let Some(i) = clicked {
        let member = if i < nodes {
            g.nodes
                .iter()
                .nth(i)
                .map(|n| EntityRef::new(Kind::Node, *n))
        } else {
            g.elements
                .iter()
                .nth(i - nodes)
                .map(|e| EntityRef::new(Kind::Element, *e))
        };
        if let Some(r) = member {
            cx.doc.selection.set(r);
        }
    }
}
