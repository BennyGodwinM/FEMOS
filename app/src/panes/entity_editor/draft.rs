//! Creating elements, loads and constraints: a form filled from the selection,
//! applied with the same checks as an edit.

use super::fields::*;
use super::ops::EditOp;
use super::{element, heading, sets, Cx};
use crate::document::Document;
use crate::entity::{EntityRef, Kind};
use crate::icons::Icon;
use crate::model_ops::next_id;
use crate::theme::space;
use eframe::egui;
use sf_model::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DraftKind {
    Element,
    NodalLoad,
    ElementLoad,
    BodyLoad,
    NodalConstraint,
    Equation,
}

impl DraftKind {
    pub const ALL: [DraftKind; 6] = [
        DraftKind::Element,
        DraftKind::NodalLoad,
        DraftKind::ElementLoad,
        DraftKind::BodyLoad,
        DraftKind::NodalConstraint,
        DraftKind::Equation,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DraftKind::Element => "New Element",
            DraftKind::NodalLoad => "New Nodal Load",
            DraftKind::ElementLoad => "New Elemental Load",
            DraftKind::BodyLoad => "New Body Load",
            DraftKind::NodalConstraint => "New Nodal Constraint",
            DraftKind::Equation => "New Constraint Equation",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            DraftKind::Element => "element",
            DraftKind::NodalLoad => "nodal-load",
            DraftKind::ElementLoad => "elemental-load",
            DraftKind::BodyLoad => "body-load",
            DraftKind::NodalConstraint => "constraint",
            DraftKind::Equation => "equation",
        }
    }

    /// The kind of set the new thing goes into.
    pub fn set_kind(self) -> Option<Kind> {
        match self {
            DraftKind::Element => None,
            DraftKind::NodalLoad | DraftKind::ElementLoad | DraftKind::BodyLoad => {
                Some(Kind::LoadSet)
            }
            DraftKind::NodalConstraint | DraftKind::Equation => Some(Kind::ConstraintSet),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Draft {
    Element(Element),
    /// One load per target; a load without a target (body loads) is added once.
    Load {
        kind: DraftKind,
        set: Id,
        load: Load,
        targets: Vec<Id>,
    },
    Constraint {
        set: Id,
        spc: Spc,
        targets: Vec<Id>,
    },
    Equation {
        set: Id,
        equation: Equation,
    },
}

const ELEMENT_KINDS: [ElementKind; 19] = {
    use ElementKind::*;
    [
        Rod, Bar, Beam, Spring, Bush, Mass, Tria3, Quad4, Tria6, Quad8, Shear, Tetra4, Tetra10,
        Penta6, Penta15, Hexa8, Hexa20, Rigid, Interp,
    ]
};

fn selected(doc: &Document, kind: Kind) -> Vec<Id> {
    doc.selection
        .items
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| r.id)
        .collect()
}

/// A new element of `kind` on as many of the chosen nodes as it takes.
pub fn element_of(doc: &Document, kind: ElementKind, chosen: &[Id]) -> Element {
    let m = &doc.model;
    let fits = element::properties_for(m, kind);
    let pid = doc
        .active
        .property
        .filter(|p| fits.iter().any(|f| f.0 == *p))
        .or_else(|| fits.first().map(|f| f.0))
        .unwrap_or(0);
    let count = match (kind.node_count(), kind) {
        (Some(n), _) => n,
        (None, ElementKind::Spring | ElementKind::Bush) => 2,
        (None, _) => chosen.len().max(2),
    };
    let mut nodes: Vec<Id> = chosen.iter().copied().take(count).collect();
    nodes.resize(count, 0);
    let mut extra = element::default_extra(kind);
    if let ElementExtra::Interp { terms, .. } = &mut extra {
        terms.push(InterpTerm {
            weight: 1.0,
            dofs: Dofs::TRANSLATIONS,
            nodes: nodes.get(1..).unwrap_or_default().to_vec(),
        });
    }
    Element {
        id: next_id(&m.elements),
        kind,
        pid,
        nodes,
        extra,
    }
}

impl Draft {
    /// A form filled in from the selection and the active entities.
    pub fn new(kind: DraftKind, doc: &Document) -> Draft {
        let m = &doc.model;
        let nodes = selected(doc, Kind::Node);
        let first_node = nodes
            .first()
            .or_else(|| m.nodes.keys().next())
            .copied()
            .unwrap_or(0);
        let load_set = doc
            .active
            .load_set
            .filter(|s| m.load_sets.contains_key(s))
            .or_else(|| m.load_sets.keys().next().copied())
            .unwrap_or(0);
        let constraint_set = doc
            .active
            .constraint_set
            .filter(|s| m.constraint_sets.contains_key(s))
            .or_else(|| m.constraint_sets.keys().next().copied())
            .unwrap_or(0);
        match kind {
            DraftKind::Element => {
                let like = if nodes.len() == 2 {
                    ElementKind::Bar
                } else {
                    ElementKind::Quad4
                };
                let like = match nodes.len() {
                    1 => ElementKind::Mass,
                    3 => ElementKind::Tria3,
                    8 => ElementKind::Hexa8,
                    _ => like,
                };
                Draft::Element(element_of(doc, like, &nodes))
            }
            DraftKind::NodalLoad => Draft::Load {
                kind,
                set: load_set,
                load: sets::of_type(0, first_node, 0),
                targets: nodes,
            },
            DraftKind::ElementLoad => {
                let elements = selected(doc, Kind::Element);
                let pressable = |e: &&Element| {
                    matches!(
                        e.kind.shape(),
                        topology::Shape::Surface | topology::Shape::Solid
                    )
                };
                let first = elements
                    .first()
                    .copied()
                    .or_else(|| m.elements.values().find(pressable).map(|e| e.id))
                    .unwrap_or(0);
                let mut load = sets::of_type(2, first_node, first);
                if let Load::Pressure { face, .. } = &mut load {
                    if m.elements
                        .get(&first)
                        .is_some_and(|e| e.kind.shape() == topology::Shape::Solid)
                    {
                        *face = sets::first_face(m, first);
                    }
                }
                Draft::Load {
                    kind,
                    set: load_set,
                    load,
                    targets: elements,
                }
            }
            DraftKind::BodyLoad => Draft::Load {
                kind,
                set: load_set,
                load: sets::of_type(3, 0, 0),
                targets: Vec::new(),
            },
            DraftKind::NodalConstraint => Draft::Constraint {
                set: constraint_set,
                spc: Spc {
                    node: first_node,
                    dofs: Dofs::ALL,
                    value: 0.0,
                },
                targets: nodes,
            },
            DraftKind::Equation => {
                let terms = if nodes.len() >= 2 {
                    nodes
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (*n, 1, if i == 0 { 1.0 } else { -1.0 }))
                        .collect()
                } else {
                    let second = m
                        .nodes
                        .keys()
                        .find(|n| **n != first_node)
                        .copied()
                        .unwrap_or(0);
                    vec![(first_node, 1, 1.0), (second, 1, -1.0)]
                };
                Draft::Equation {
                    set: constraint_set,
                    equation: Equation { terms },
                }
            }
        }
    }

    pub fn kind(&self) -> DraftKind {
        match self {
            Draft::Element(_) => DraftKind::Element,
            Draft::Load { kind, .. } => *kind,
            Draft::Constraint { .. } => DraftKind::NodalConstraint,
            Draft::Equation { .. } => DraftKind::Equation,
        }
    }

    /// The change that creates it, and the entity to show afterwards.
    pub fn change(&self) -> (EditOp, EntityRef) {
        match self.clone() {
            Draft::Element(e) => {
                let r = EntityRef::new(Kind::Element, e.id);
                (EditOp::AddElement(e), r)
            }
            Draft::Load {
                set, load, targets, ..
            } => {
                let loads = if targets.is_empty() {
                    vec![load]
                } else {
                    targets.iter().map(|t| on(&load, *t)).collect()
                };
                (
                    EditOp::AddLoads(set, loads),
                    EntityRef::new(Kind::LoadSet, set),
                )
            }
            Draft::Constraint { set, spc, targets } => {
                let spcs = if targets.is_empty() {
                    vec![spc]
                } else {
                    targets
                        .iter()
                        .map(|&node| Spc {
                            node,
                            ..spc.clone()
                        })
                        .collect()
                };
                (
                    EditOp::AddSpcs(set, spcs),
                    EntityRef::new(Kind::ConstraintSet, set),
                )
            }
            Draft::Equation { set, equation } => (
                EditOp::AddEquation(set, equation),
                EntityRef::new(Kind::ConstraintSet, set),
            ),
        }
    }
}

/// The same load on another node or element.
fn on(load: &Load, target: Id) -> Load {
    let mut l = load.clone();
    match &mut l {
        Load::Force { node, .. }
        | Load::Moment { node, .. }
        | Load::NodalTemperature { node, .. }
        | Load::EnforcedDisplacement { node, .. }
        | Load::RotationalVelocity { node, .. }
        | Load::HeatSource { node, .. } => *node = target,
        Load::Pressure { element, .. }
        | Load::HeatFlux { element, .. }
        | Load::Convection { element, .. }
        | Load::Radiation { element, .. }
        | Load::HeatGeneration { element, .. } => *element = target,
        Load::Gravity { .. } | Load::DefaultTemperature { .. } => {}
    }
    l
}

fn targets_row(ui: &mut egui::Ui, targets: &mut Vec<Id>, word: &str, bad: &mut Option<String>) {
    match id_list(ui, word, targets) {
        Some(Ok(list)) => *targets = list,
        Some(Err(why)) => *bad = Some(why),
        None => {}
    }
}

fn set_row(ui: &mut egui::Ui, set: &mut Id, list: &[(u32, String)]) {
    row(ui, "Into set", |ui| {
        id_picker(ui, "set", set, list, "0..None")
    });
}

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let Some(mut draft) = cx.state.draft.clone() else {
        return;
    };
    let kind = draft.kind();
    let icon = match kind {
        DraftKind::Element => Icon::Element,
        DraftKind::NodalLoad => Icon::NodalLoad,
        DraftKind::ElementLoad => Icon::ElementLoad,
        DraftKind::BodyLoad => Icon::Gravity,
        DraftKind::NodalConstraint => Icon::NodalConstraint,
        DraftKind::Equation => Icon::Equation,
    };
    heading(ui, icon, kind.label(), "");
    let mut create = false;
    let mut cancel = false;
    let mut bad = None;
    ui.horizontal(|ui| {
        ui.add_space(space::XS);
        create = crate::theme::primary(ui, "Create").clicked();
        cancel = ui.button("Cancel").clicked();
    });
    egui::ScrollArea::both()
        .id_salt("draft")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let ids = cx.ids();
            let m = &cx.doc.model;
            let load_sets: Vec<(u32, String)> = m
                .load_sets
                .values()
                .map(|s| {
                    (
                        s.id,
                        crate::entity::shown_title(m, crate::entity::Kind::LoadSet, s.id),
                    )
                })
                .collect();
            let constraint_sets: Vec<(u32, String)> = m
                .constraint_sets
                .values()
                .map(|s| {
                    (
                        s.id,
                        crate::entity::shown_title(m, crate::entity::Kind::ConstraintSet, s.id),
                    )
                })
                .collect();
            match &mut draft {
                Draft::Element(e) => {
                    let mut chosen = e.kind;
                    grid(ui, "new-element", |ui| {
                        category(ui, "New element");
                        row(ui, "ID", |ui| id_field(ui, &mut e.id));
                        row(ui, "Type", |ui| {
                            combo(ui, "new-kind", chosen.name().into(), |ui| {
                                for k in ELEMENT_KINDS {
                                    ui.selectable_value(&mut chosen, k, k.name());
                                }
                            });
                        });
                    });
                    if chosen != e.kind {
                        let nodes: Vec<Id> = e.nodes.iter().copied().filter(|n| *n != 0).collect();
                        *e = Element {
                            id: e.id,
                            ..element_of(cx.doc, chosen, &nodes)
                        };
                    } else {
                        bad = element::fields(ui, e, &ids, m);
                    }
                }
                Draft::Load {
                    set,
                    load,
                    targets,
                    kind,
                } => {
                    let elemental = *kind == DraftKind::ElementLoad;
                    grid(ui, "new-load", |ui| {
                        category(ui, "Where");
                        set_row(ui, set, &load_sets);
                        if *kind != DraftKind::BodyLoad {
                            targets_row(
                                ui,
                                targets,
                                if elemental { "Elements" } else { "Nodes" },
                                &mut bad,
                            );
                        }
                    });
                    // With targets listed, the single node or element is not asked for.
                    sets::load_fields(
                        ui,
                        load,
                        &ids,
                        m,
                        targets.is_empty() && *kind != DraftKind::BodyLoad,
                    );
                }
                Draft::Constraint { set, spc, targets } => {
                    grid(ui, "new-spc", |ui| {
                        category(ui, "Where");
                        set_row(ui, set, &constraint_sets);
                        targets_row(ui, targets, "Nodes", &mut bad);
                    });
                    sets::spc_fields(ui, spc, targets.is_empty());
                }
                Draft::Equation { set, equation } => {
                    grid(ui, "new-equation", |ui| {
                        category(ui, "Where");
                        set_row(ui, set, &constraint_sets);
                    });
                    sets::equation_fields(ui, equation, m);
                }
            }
        });
    if let Some(why) = bad {
        cx.refuse(kind.label(), why);
    }
    if cancel {
        cx.state.draft = None;
        cx.state.refusal = None;
        return;
    }
    if create {
        let (op, shown) = draft.change();
        if cx.submit(ui, kind.label(), op) {
            cx.log.info(format!(
                "Created: {} ({}).",
                kind.label().trim_start_matches("New ").to_lowercase(),
                shown.name()
            ));
            cx.state.draft = None;
            cx.doc.selection.set(shown);
            return;
        }
    }
    cx.state.draft = Some(draft);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::entity_editor::ops;

    fn doc() -> Document {
        let mut m = crate::demo::model();
        m.load_sets.insert(
            1,
            LoadSet {
                id: 1,
                title: "s".into(),
                loads: vec![],
            },
        );
        m.constraint_sets.insert(
            1,
            ConstraintSet {
                id: 1,
                title: "c".into(),
                ..Default::default()
            },
        );
        Document::new(m, 50)
    }

    #[test]
    fn drafts_take_the_selection_and_create_in_one_undo_step() {
        let mut d = doc();
        let nodes: Vec<Id> = d.model.nodes.keys().copied().take(3).collect();
        d.selection.set_many(
            nodes
                .iter()
                .map(|&n| EntityRef::new(Kind::Node, n))
                .collect::<Vec<_>>(),
        );
        for kind in [
            DraftKind::Element,
            DraftKind::NodalLoad,
            DraftKind::BodyLoad,
            DraftKind::NodalConstraint,
            DraftKind::Equation,
        ] {
            let before = d.model.clone();
            let (op, _) = Draft::new(kind, &d).change();
            assert_eq!(ops::apply(&mut d, "new", None, op), Ok(true), "{kind:?}");
            d.undo();
            assert_eq!(d.model, before, "{kind:?}");
        }
        let (op, _) = Draft::new(DraftKind::NodalLoad, &d).change();
        assert!(matches!(op, EditOp::AddLoads(1, l) if l.len() == 3));
        let Draft::Element(e) = Draft::new(DraftKind::Element, &d) else {
            panic!("an element")
        };
        assert_eq!((e.kind, e.nodes.len()), (ElementKind::Tria3, 3));
    }

    #[test]
    fn an_empty_model_refuses_every_draft_with_a_message() {
        let mut d = Document::default();
        for kind in DraftKind::ALL {
            let (op, _) = Draft::new(kind, &d).change();
            assert!(ops::apply(&mut d, "new", None, op).is_err(), "{kind:?}");
        }
    }

    #[test]
    fn every_element_kind_has_a_form() {
        let d = doc();
        for kind in ELEMENT_KINDS {
            let e = element_of(&d, kind, &[]);
            assert_eq!(e.kind, kind);
            assert!(kind.node_count().is_none_or(|n| e.nodes.len() == n));
        }
    }
}
