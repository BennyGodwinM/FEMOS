//! Data about how a model is put together that is not itself mesh: connections
//! between parts (FEMAP Connect), rule-driven groups, set operations on groups
//! and colours given to entities.

use crate::types::{Element, ElementKind, Group, Id, Model, PropertyData};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One face of an element: the element id and the index into
/// [`ElementKind::faces`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct FaceRef {
    pub element: Id,
    pub face: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ConnectionKind {
    /// RBE2 elements, one per tied node.
    #[default]
    Rigid,
    /// RBE3 elements, one per tied node.
    Interpolation,
    /// Bush elements with a stiffness.
    Spring,
    /// Surfaces tied together (CalculiX `*TIE`, otherwise constraint equations).
    Glued,
    /// Bush between two interpolation spiders.
    Fastener,
}

impl ConnectionKind {
    pub const ALL: [ConnectionKind; 5] = [
        ConnectionKind::Rigid,
        ConnectionKind::Interpolation,
        ConnectionKind::Spring,
        ConnectionKind::Glued,
        ConnectionKind::Fastener,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ConnectionKind::Rigid => "Rigid",
            ConnectionKind::Interpolation => "Interpolation",
            ConnectionKind::Spring => "Spring / Bush",
            ConnectionKind::Glued => "Glued",
            ConnectionKind::Fastener => "Fastener",
        }
    }
}

/// One connection between parts of a model. `elements`, `nodes` and
/// `properties` are what was made for it and is removed with it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub id: Id,
    pub title: String,
    pub kind: ConnectionKind,
    /// Elements created for the connection.
    pub elements: Vec<Id>,
    /// Nodes created for the connection.
    pub nodes: Vec<Id>,
    /// Properties created for the connection.
    pub properties: Vec<Id>,
    /// The nodes being tied (the slave side of a glued connection).
    pub slaves: Vec<Id>,
    /// The faces they are tied to (the master side).
    pub masters: Vec<FaceRef>,
    /// Bush or spring stiffnesses, T1 to R3.
    pub stiffness: [f64; 6],
    /// Fastener diameter.
    pub diameter: f64,
    /// Search distance used to make it.
    pub tolerance: f64,
}

/// What makes an element a member of a rule-driven group.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum GroupRule {
    Property(Id),
    Material(Id),
    Type(ElementKind),
}

impl GroupRule {
    pub fn describe(self) -> String {
        match self {
            GroupRule::Property(i) => format!("elements of property {i}"),
            GroupRule::Material(i) => format!("elements of material {i}"),
            GroupRule::Type(k) => format!("{} elements", k.name()),
        }
    }

    pub fn matches(self, model: &Model, e: &Element) -> bool {
        match self {
            GroupRule::Property(p) => e.pid == p,
            GroupRule::Type(k) => e.kind == k,
            GroupRule::Material(m) => model
                .properties
                .get(&e.pid)
                .is_some_and(|p| p.data.material_ids().contains(&m)),
        }
    }
}

/// Colours given to entities; they win over the colour-by mode.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EntityColors {
    pub elements: BTreeMap<Id, [u8; 3]>,
    pub properties: BTreeMap<Id, [u8; 3]>,
}

impl EntityColors {
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty() && self.properties.is_empty()
    }
}

/// Elements of each group with rules become exactly those its rules select, and
/// its nodes the nodes of those elements. Groups without rules are untouched.
/// Cost O(elements x rules).
pub fn apply_group_rules(model: &mut Model) {
    if model.group_rules.is_empty() {
        return;
    }
    let mut found: BTreeMap<Id, (BTreeSet<Id>, BTreeSet<Id>)> = model
        .group_rules
        .keys()
        .filter(|g| model.groups.contains_key(g))
        .map(|&g| (g, Default::default()))
        .collect();
    for e in model.elements.values() {
        for (group, (elements, nodes)) in &mut found {
            let rules = model.group_rules.get(group);
            if rules.is_some_and(|r| r.iter().any(|r| r.matches(model, e))) {
                elements.insert(e.id);
                nodes.extend(e.nodes.iter().copied());
            }
        }
    }
    for (id, (elements, nodes)) in found {
        if let Some(g) = model.groups.get_mut(&id) {
            g.elements = elements;
            g.nodes = nodes;
        }
    }
    let groups = &model.groups;
    model.group_rules.retain(|g, _| groups.contains_key(g));
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum GroupOp {
    Union,
    Intersection,
    /// The first group less all the others.
    Subtract,
    /// In an odd number of the groups.
    Difference,
}

impl GroupOp {
    pub const ALL: [GroupOp; 4] = [
        GroupOp::Union,
        GroupOp::Intersection,
        GroupOp::Subtract,
        GroupOp::Difference,
    ];
    pub fn label(self) -> &'static str {
        match self {
            GroupOp::Union => "Union",
            GroupOp::Intersection => "Intersection",
            GroupOp::Subtract => "Subtract",
            GroupOp::Difference => "Symmetric difference",
        }
    }
}

fn combine(op: GroupOp, sets: &[&BTreeSet<Id>]) -> BTreeSet<Id> {
    let Some((first, rest)) = sets.split_first() else {
        return BTreeSet::new();
    };
    let mut out = (*first).clone();
    for s in rest {
        match op {
            GroupOp::Union => out.extend(s.iter().copied()),
            GroupOp::Intersection => out.retain(|i| s.contains(i)),
            GroupOp::Subtract => out.retain(|i| !s.contains(i)),
            GroupOp::Difference => {
                for i in s.iter() {
                    if !out.remove(i) {
                        out.insert(*i);
                    }
                }
            }
        }
    }
    out
}

fn next_group(model: &Model) -> Id {
    model
        .groups
        .keys()
        .next_back()
        .map_or(1, |i| i.saturating_add(1))
}

fn insert_group(model: &mut Model, title: String, e: BTreeSet<Id>, n: BTreeSet<Id>) -> Id {
    let id = next_group(model);
    model.groups.insert(
        id,
        Group {
            id,
            title,
            elements: e,
            nodes: n,
        },
    );
    id
}

/// A new group made from others. `None` when a group is missing or fewer than
/// two are given.
pub fn group_operation(model: &mut Model, op: GroupOp, ids: &[Id]) -> Option<Id> {
    if ids.len() < 2 {
        return None;
    }
    let groups: Vec<&Group> = ids
        .iter()
        .map(|i| model.groups.get(i))
        .collect::<Option<_>>()?;
    let elements = combine(op, &groups.iter().map(|g| &g.elements).collect::<Vec<_>>());
    let nodes = combine(op, &groups.iter().map(|g| &g.nodes).collect::<Vec<_>>());
    let list = ids.iter().map(Id::to_string).collect::<Vec<_>>().join(", ");
    Some(insert_group(
        model,
        format!("{} of {list}", op.label()),
        elements,
        nodes,
    ))
}

/// What can be added to a group from what it already holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Related {
    /// The nodes of the group's elements.
    NodesOfElements,
    /// Elements using any of the group's nodes.
    ElementsOfNodes,
    /// Elements sharing a property with the group's elements.
    SameProperty,
    /// Elements sharing a material with the group's elements.
    SameMaterial,
}

impl Related {
    pub const ALL: [Related; 4] = [
        Related::NodesOfElements,
        Related::ElementsOfNodes,
        Related::SameProperty,
        Related::SameMaterial,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Related::NodesOfElements => "Nodes of its elements",
            Related::ElementsOfNodes => "Elements using its nodes",
            Related::SameProperty => "Elements with the same property",
            Related::SameMaterial => "Elements with the same material",
        }
    }
}

/// Adds related entities to a group; returns (nodes, elements) added.
pub fn add_related(model: &mut Model, group: Id, what: Related) -> Option<(usize, usize)> {
    let g = model.groups.get(&group)?;
    let mut elements = g.elements.clone();
    let mut nodes = g.nodes.clone();
    let materials_of = |pid: Id| -> Vec<Id> {
        model
            .properties
            .get(&pid)
            .map(|p| p.data.material_ids())
            .unwrap_or_default()
    };
    match what {
        Related::NodesOfElements => {
            for e in g.elements.iter().filter_map(|i| model.elements.get(i)) {
                nodes.extend(e.nodes.iter().copied());
            }
        }
        Related::ElementsOfNodes => elements.extend(
            model
                .elements
                .values()
                .filter(|e| e.nodes.iter().any(|n| g.nodes.contains(n)))
                .map(|e| e.id),
        ),
        Related::SameProperty | Related::SameMaterial => {
            let pids: BTreeSet<Id> = g
                .elements
                .iter()
                .filter_map(|i| model.elements.get(i))
                .map(|e| e.pid)
                .filter(|&p| p != 0)
                .collect();
            let mids: BTreeSet<Id> = pids.iter().flat_map(|&p| materials_of(p)).collect();
            for e in model.elements.values() {
                let same = if what == Related::SameProperty {
                    pids.contains(&e.pid)
                } else {
                    materials_of(e.pid).iter().any(|m| mids.contains(m))
                };
                if same {
                    elements.insert(e.id);
                }
            }
        }
    }
    let added = (
        nodes.len() - g.nodes.len(),
        elements.len() - g.elements.len(),
    );
    let g = model.groups.get_mut(&group)?;
    g.nodes = nodes;
    g.elements = elements;
    Some(added)
}

/// How groups are made automatically.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum AutoBy {
    Property,
    Material,
    Type,
}

impl AutoBy {
    pub const ALL: [AutoBy; 3] = [AutoBy::Property, AutoBy::Material, AutoBy::Type];
    pub fn label(self) -> &'static str {
        match self {
            AutoBy::Property => "Property",
            AutoBy::Material => "Material",
            AutoBy::Type => "Element type",
        }
    }
}

/// One rule-driven group per property, material or element type in use. A group
/// that already has exactly that rule is not made again. Returns the new ids.
pub fn auto_groups(model: &mut Model, by: AutoBy) -> Vec<Id> {
    let mut wanted: Vec<(GroupRule, String)> = Vec::new();
    let used: BTreeSet<Id> = model.elements.values().map(|e| e.pid).collect();
    match by {
        AutoBy::Property => {
            for (&id, p) in &model.properties {
                if used.contains(&id) {
                    wanted.push((
                        GroupRule::Property(id),
                        format!("Property {id} {}", p.title),
                    ));
                }
            }
        }
        AutoBy::Material => {
            let mids: BTreeSet<Id> = model
                .properties
                .iter()
                .filter(|(id, _)| used.contains(id))
                .flat_map(|(_, p): (&Id, &crate::types::Property)| match &p.data {
                    PropertyData::Laminate { plies, .. } => plies.iter().map(|p| p.mid).collect(),
                    d => d.material_ids(),
                })
                .collect();
            for id in mids {
                if let Some(m) = model.materials.get(&id) {
                    wanted.push((
                        GroupRule::Material(id),
                        format!("Material {id} {}", m.title),
                    ));
                }
            }
        }
        AutoBy::Type => {
            let mut kinds: Vec<ElementKind> = Vec::new();
            for e in model.elements.values() {
                if !kinds.contains(&e.kind) {
                    kinds.push(e.kind);
                }
            }
            kinds.sort_by_key(|k| *k as u8);
            for k in kinds {
                wanted.push((GroupRule::Type(k), format!("{} elements", k.name())));
            }
        }
    }
    let mut made = Vec::new();
    for (rule, title) in wanted {
        if model.group_rules.values().any(|r| r == &[rule]) {
            continue;
        }
        let id = insert_group(
            model,
            title.trim().to_string(),
            BTreeSet::new(),
            BTreeSet::new(),
        );
        model.group_rules.insert(id, vec![rule]);
        made.push(id);
    }
    apply_group_rules(model);
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ElementExtra;

    fn quad(id: Id, pid: Id, first: Id) -> Element {
        Element {
            id,
            kind: ElementKind::Quad4,
            pid,
            nodes: (first..first + 4).collect(),
            extra: ElementExtra::None,
        }
    }

    fn model() -> Model {
        let mut m = Model::default();
        for (id, pid, first) in [(1, 1, 1), (2, 1, 3), (3, 2, 7)] {
            m.elements.insert(id, quad(id, pid, first));
        }
        m
    }

    #[test]
    fn set_operations_give_hand_counted_members() {
        let mut m = model();
        let a = insert_group(&mut m, "a".into(), [1, 2].into(), [1, 2, 3].into());
        let b = insert_group(&mut m, "b".into(), [2, 3].into(), [3, 4].into());
        let get = |m: &mut Model, op| {
            let id = group_operation(m, op, &[a, b]).unwrap_or(0);
            let g = &m.groups[&id];
            (
                g.elements.iter().copied().collect::<Vec<_>>(),
                g.nodes.len(),
            )
        };
        assert_eq!(get(&mut m, GroupOp::Union), (vec![1, 2, 3], 4));
        assert_eq!(get(&mut m, GroupOp::Intersection), (vec![2], 1));
        assert_eq!(get(&mut m, GroupOp::Subtract), (vec![1], 2));
        assert_eq!(get(&mut m, GroupOp::Difference), (vec![1, 3], 3));
        assert!(group_operation(&mut m, GroupOp::Union, &[a]).is_none());
    }

    #[test]
    fn rules_follow_the_model() {
        let mut m = model();
        m.properties.insert(
            1,
            crate::types::Property {
                id: 1,
                title: "skin".into(),
                data: PropertyData::Spring {
                    k: 1.0,
                    ge: 0.0,
                    s: 0.0,
                },
            },
        );
        let made = auto_groups(&mut m, AutoBy::Property);
        assert_eq!(made.len(), 1);
        let g = made[0];
        assert_eq!(m.groups[&g].elements.len(), 2);
        assert_eq!(m.groups[&g].nodes.len(), 6);
        m.elements.insert(4, quad(4, 1, 20));
        apply_group_rules(&mut m);
        assert_eq!(m.groups[&g].elements.len(), 3);
        assert!(
            auto_groups(&mut m, AutoBy::Property).is_empty(),
            "not twice"
        );
        m.groups.remove(&g);
        apply_group_rules(&mut m);
        assert!(m.group_rules.is_empty());
    }

    #[test]
    fn related_entities_are_added() {
        let mut m = model();
        let g = insert_group(&mut m, "g".into(), [1].into(), BTreeSet::new());
        assert_eq!(
            add_related(&mut m, g, Related::NodesOfElements),
            Some((4, 0))
        );
        assert_eq!(add_related(&mut m, g, Related::SameProperty), Some((0, 1)));
        assert_eq!(
            add_related(&mut m, g, Related::ElementsOfNodes),
            Some((0, 0))
        );
    }
}
