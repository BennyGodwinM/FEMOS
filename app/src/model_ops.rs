//! Creating, copying and deleting entities, and the reference check that keeps
//! a delete from leaving the model with dangling ids.

use crate::entity::{EntityRef, Kind};
use sf_model::*;
use std::collections::BTreeMap;

pub fn next_id<T>(map: &BTreeMap<Id, T>) -> Id {
    match map.keys().next_back() {
        Some(k) if *k < Id::MAX => k + 1,
        Some(_) => (1..Id::MAX)
            .find(|i| !map.contains_key(i))
            .unwrap_or(Id::MAX),
        None => 1,
    }
}

pub fn default_isotropic() -> MaterialData {
    MaterialData::Isotropic {
        e: Some(0.0),
        g: None,
        nu: Some(0.0),
        rho: 0.0,
        alpha: 0.0,
        tref: 0.0,
        ge: 0.0,
        allowables: [0.0; 3],
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PropKind {
    Rod,
    Bar,
    Beam,
    Shell,
    Laminate,
    Solid,
    Shear,
    Spring,
    Bush,
}

impl PropKind {
    pub const ALL: [PropKind; 9] = [
        PropKind::Shell,
        PropKind::Laminate,
        PropKind::Bar,
        PropKind::Beam,
        PropKind::Rod,
        PropKind::Solid,
        PropKind::Shear,
        PropKind::Spring,
        PropKind::Bush,
    ];

    pub fn of(d: &PropertyData) -> PropKind {
        match d {
            PropertyData::Rod { .. } => PropKind::Rod,
            PropertyData::Bar { .. } => PropKind::Bar,
            PropertyData::Beam { .. } => PropKind::Beam,
            PropertyData::Shell { .. } => PropKind::Shell,
            PropertyData::Laminate { .. } => PropKind::Laminate,
            PropertyData::Solid { .. } => PropKind::Solid,
            PropertyData::Shear { .. } => PropKind::Shear,
            PropertyData::Spring { .. } => PropKind::Spring,
            PropertyData::Bush { .. } => PropKind::Bush,
        }
    }

    /// A blank property of this type using material `mid`.
    pub fn blank(self, mid: Id) -> PropertyData {
        match self {
            PropKind::Rod => PropertyData::Rod {
                mid,
                area: 0.0,
                j: 0.0,
                c: 0.0,
                nsm: 0.0,
            },
            PropKind::Bar => PropertyData::Bar {
                mid,
                section: BarSection::default(),
                k1: None,
                k2: None,
                shape: None,
            },
            PropKind::Beam => PropertyData::Beam {
                mid,
                a: BarSection::default(),
                b: None,
                k1: None,
                k2: None,
                shape: None,
            },
            PropKind::Shell => PropertyData::Shell {
                mid,
                thickness: 0.0,
                mid_bend: Some(mid),
                bend_ratio: 1.0,
                mid_shear: Some(mid),
                shear_ratio: 0.833333,
                nsm: 0.0,
                z1: None,
                z2: None,
                mid_coupling: None,
            },
            PropKind::Laminate => PropertyData::Laminate {
                plies: vec![Ply {
                    mid,
                    thickness: 0.0,
                    angle: 0.0,
                    output: true,
                }],
                z0: None,
                nsm: 0.0,
                allowable_shear: 0.0,
                failure_theory: String::new(),
                tref: 0.0,
                ge: 0.0,
                layup: String::new(),
            },
            PropKind::Solid => PropertyData::Solid {
                mid,
                material_cs: None,
            },
            PropKind::Shear => PropertyData::Shear {
                mid,
                thickness: 0.0,
                nsm: 0.0,
            },
            PropKind::Spring => PropertyData::Spring {
                k: 0.0,
                ge: 0.0,
                s: 0.0,
            },
            PropKind::Bush => PropertyData::Bush {
                k: [0.0; 6],
                b: [0.0; 6],
                ge: 0.0,
            },
        }
    }
}

/// Adds a blank entity with the next free id; `None` for kinds that cannot be created here.
pub fn create(m: &mut Model, kind: Kind, prop: PropKind, material: Id) -> Option<EntityRef> {
    let id = match kind {
        Kind::CoordSys => {
            let id = next_id(&m.coord_systems);
            m.coord_systems.insert(
                id,
                CoordSys {
                    id,
                    title: format!("Coordinate system {id}"),
                    kind: CoordKind::Rectangular,
                    ref_cs: 0,
                    origin: [0.0; 3],
                    z_point: [0.0, 0.0, 1.0],
                    xz_point: [1.0, 0.0, 0.0],
                },
            );
            id
        }
        Kind::Node => {
            let id = next_id(&m.nodes);
            m.nodes.insert(
                id,
                Node {
                    id,
                    ..Node::default()
                },
            );
            id
        }
        Kind::Material => {
            let id = next_id(&m.materials);
            m.materials.insert(
                id,
                Material {
                    id,
                    title: format!("Material {id}"),
                    data: default_isotropic(),
                    plastic: Vec::new(),
                    thermal: None,
                },
            );
            id
        }
        Kind::Property => {
            let id = next_id(&m.properties);
            m.properties.insert(
                id,
                Property {
                    id,
                    title: format!("Property {id}"),
                    data: prop.blank(material),
                },
            );
            id
        }
        Kind::LoadSet => {
            let id = sf_model::edit::next_load_set_id(m);
            m.load_sets.insert(
                id,
                LoadSet {
                    id,
                    title: format!("Load set {id}"),
                    loads: Vec::new(),
                },
            );
            id
        }
        Kind::LoadCombination => {
            let id = sf_model::edit::next_load_set_id(m);
            // Starts with the first load set; the editor adds the others.
            let terms = m.load_sets.keys().take(1).map(|s| (1.0, *s)).collect();
            let c = LoadCombination {
                id,
                title: format!("Combination {id}"),
                scale: 1.0,
                terms,
            };
            m.load_combinations.insert(id, c);
            id
        }
        Kind::ConstraintSet => {
            let id = next_id(&m.constraint_sets);
            m.constraint_sets.insert(
                id,
                ConstraintSet {
                    id,
                    title: format!("Constraint set {id}"),
                    ..Default::default()
                },
            );
            id
        }
        Kind::Group => {
            let id = next_id(&m.groups);
            m.groups.insert(
                id,
                Group {
                    id,
                    title: format!("Group {id}"),
                    ..Default::default()
                },
            );
            id
        }
        _ => return None,
    };
    Some(EntityRef::new(kind, id))
}

/// Duplicates an entity under the next free id (a load is duplicated within its set).
pub fn copy(m: &mut Model, r: EntityRef) -> Option<EntityRef> {
    macro_rules! dup {
        ($map:ident) => {{
            let mut e = m.$map.get(&r.id)?.clone();
            let id = next_id(&m.$map);
            e.id = id;
            m.$map.insert(id, e);
            Some(EntityRef::new(r.kind, id))
        }};
    }
    match r.kind {
        Kind::CoordSys => dup!(coord_systems),
        Kind::Node => dup!(nodes),
        Kind::Element => dup!(elements),
        Kind::Material => dup!(materials),
        Kind::Property => dup!(properties),
        // Load sets and combinations share their ids.
        Kind::LoadSet => {
            let mut e = m.load_sets.get(&r.id)?.clone();
            e.id = sf_model::edit::next_load_set_id(m);
            let id = e.id;
            m.load_sets.insert(id, e);
            Some(EntityRef::new(r.kind, id))
        }
        Kind::LoadCombination => {
            let mut e = m.load_combinations.get(&r.id)?.clone();
            e.id = sf_model::edit::next_load_set_id(m);
            let id = e.id;
            m.load_combinations.insert(id, e);
            Some(EntityRef::new(r.kind, id))
        }
        Kind::ConstraintSet => dup!(constraint_sets),
        Kind::Group => dup!(groups),
        // A copy would join the same nodes twice.
        Kind::Connection => None,
        Kind::Analysis => dup!(analyses),
        Kind::Load => {
            let set = m.load_sets.get_mut(&r.id)?;
            let l = set.loads.get(r.sub as usize)?.clone();
            set.loads.push(l);
            Some(EntityRef::sub(Kind::Load, r.id, set.loads.len() as u32 - 1))
        }
        // Geometry is copied with a movement, by its own form.
        Kind::OutputSet
        | Kind::OutputVector
        | Kind::Point
        | Kind::Curve
        | Kind::Surface
        | Kind::Solid => None,
    }
}

/// Removes entities. Group membership of removed nodes and elements is pruned.
/// If anything left behind would refer to something removed, the model is not
/// changed and the offending references are returned.
pub fn delete(m: &mut Model, items: &[EntityRef]) -> Result<usize, Vec<String>> {
    let before = dangling(m);
    let mut out = m.clone();
    let mut removed = 0;
    // Loads are addressed by index, so remove the highest index first.
    let mut loads: Vec<&EntityRef> = items.iter().filter(|r| r.kind == Kind::Load).collect();
    loads.sort();
    loads.dedup();
    for r in loads.iter().rev() {
        if let Some(set) = out.load_sets.get_mut(&r.id) {
            if (r.sub as usize) < set.loads.len() {
                set.loads.remove(r.sub as usize);
                removed += 1;
            }
        }
    }
    for r in items {
        let gone = match r.kind {
            Kind::CoordSys => out.coord_systems.remove(&r.id).is_some(),
            Kind::Node => {
                out.groups.values_mut().for_each(|g| {
                    g.nodes.remove(&r.id);
                });
                out.nodes.remove(&r.id).is_some()
            }
            Kind::Element => {
                out.groups.values_mut().for_each(|g| {
                    g.elements.remove(&r.id);
                });
                out.elements.remove(&r.id).is_some()
            }
            Kind::Material => out.materials.remove(&r.id).is_some(),
            Kind::Property => out.properties.remove(&r.id).is_some(),
            Kind::LoadSet => out.load_sets.remove(&r.id).is_some(),
            Kind::LoadCombination => out.load_combinations.remove(&r.id).is_some(),
            Kind::ConstraintSet => out.constraint_sets.remove(&r.id).is_some(),
            Kind::Group => out.groups.remove(&r.id).is_some(),
            Kind::Connection => sf_mesh::connect::delete(&mut out, r.id).is_ok(),
            Kind::Analysis => out.analyses.remove(&r.id).is_some(),
            Kind::Load | Kind::OutputSet | Kind::OutputVector => false,
            // Removed together below, surfaces first.
            Kind::Point | Kind::Curve | Kind::Surface | Kind::Solid => false,
        };
        removed += usize::from(gone);
    }
    removed += crate::geometry::delete(&mut out, items).map_err(|e| vec![e])?;
    let new: Vec<String> = dangling(&out)
        .into_iter()
        .filter(|p| !before.contains(p))
        .collect();
    if new.is_empty() {
        *m = out;
        Ok(removed)
    } else {
        Err(new)
    }
}

/// Every reference to an id that does not exist.
pub fn dangling(m: &Model) -> Vec<String> {
    let mut out = Vec::new();
    let mut need = |ok: bool, from: String, what: &str, id: Id| {
        if !ok {
            out.push(format!("{from} refers to missing {what} {id}"));
        }
    };
    let cs = |c: Id| c == 0 || m.coord_systems.contains_key(&c);
    for c in m.coord_systems.values() {
        need(
            cs(c.ref_cs),
            format!("Coordinate system {}", c.id),
            "coordinate system",
            c.ref_cs,
        );
    }
    for n in m.nodes.values() {
        need(
            cs(n.cs),
            format!("Node {}", n.id),
            "coordinate system",
            n.cs,
        );
        need(
            cs(n.out_cs),
            format!("Node {}", n.id),
            "coordinate system",
            n.out_cs,
        );
    }
    for e in m.elements.values() {
        let from = || format!("Element {}", e.id);
        for n in &e.nodes {
            need(m.nodes.contains_key(n), from(), "node", *n);
        }
        need(
            e.pid == 0 || m.properties.contains_key(&e.pid),
            from(),
            "property",
            e.pid,
        );
        match &e.extra {
            ElementExtra::Line {
                orient: Orient::Node(n),
                ..
            } => need(m.nodes.contains_key(n), from(), "node", *n),
            ElementExtra::Shell {
                material_angle: MaterialAngle::Cs(c),
                ..
            } => need(cs(*c), from(), "coordinate system", *c),
            ElementExtra::Mass { cs: c, .. } => need(cs(*c), from(), "coordinate system", *c),
            ElementExtra::Interp { terms, .. } => {
                for n in terms.iter().flat_map(|t| &t.nodes) {
                    need(m.nodes.contains_key(n), from(), "node", *n);
                }
            }
            _ => {}
        }
    }
    for p in m.properties.values() {
        let from = || format!("Property {}", p.id);
        let mids: Vec<Id> = match &p.data {
            PropertyData::Rod { mid, .. }
            | PropertyData::Bar { mid, .. }
            | PropertyData::Beam { mid, .. }
            | PropertyData::Shear { mid, .. } => vec![*mid],
            PropertyData::Shell {
                mid,
                mid_bend,
                mid_shear,
                mid_coupling,
                ..
            } => std::iter::once(*mid)
                .chain([*mid_bend, *mid_shear, *mid_coupling].into_iter().flatten())
                .collect(),
            PropertyData::Laminate { plies, .. } => plies.iter().map(|p| p.mid).collect(),
            PropertyData::Solid { mid, material_cs } => {
                if let Some(c) = material_cs {
                    need(cs(*c), from(), "coordinate system", *c);
                }
                vec![*mid]
            }
            PropertyData::Spring { .. } | PropertyData::Bush { .. } => Vec::new(),
        };
        for id in mids {
            need(
                id == 0 || m.materials.contains_key(&id),
                from(),
                "material",
                id,
            );
        }
    }
    for s in m.load_sets.values() {
        for (i, l) in s.loads.iter().enumerate() {
            let from = || format!("Load {} of set {}", i + 1, s.id);
            match l {
                Load::Force { node, cs: c, .. }
                | Load::Moment { node, cs: c, .. }
                | Load::RotationalVelocity { node, cs: c, .. } => {
                    need(m.nodes.contains_key(node), from(), "node", *node);
                    need(cs(*c), from(), "coordinate system", *c);
                }
                Load::Pressure {
                    element, direction, ..
                } => {
                    need(
                        m.elements.contains_key(element),
                        from(),
                        "element",
                        *element,
                    );
                    if let Some((c, _)) = direction {
                        need(cs(*c), from(), "coordinate system", *c);
                    }
                }
                Load::Gravity { cs: c, .. } => need(cs(*c), from(), "coordinate system", *c),
                Load::NodalTemperature { node, .. } | Load::EnforcedDisplacement { node, .. } => {
                    need(m.nodes.contains_key(node), from(), "node", *node)
                }
                Load::HeatSource { node, .. } => {
                    need(m.nodes.contains_key(node), from(), "node", *node)
                }
                Load::HeatFlux { element, .. }
                | Load::Radiation { element, .. }
                | Load::HeatGeneration { element, .. } => need(
                    m.elements.contains_key(element),
                    from(),
                    "element",
                    *element,
                ),
                Load::Convection {
                    element, function, ..
                } => {
                    need(
                        m.elements.contains_key(element),
                        from(),
                        "element",
                        *element,
                    );
                    if let Some(f) = function {
                        need(m.functions.contains_key(f), from(), "function", *f);
                    }
                }
                Load::DefaultTemperature { .. } => {}
            }
        }
    }
    for c in m.load_combinations.values() {
        for (_, id) in &c.terms {
            need(
                m.load_sets.contains_key(id),
                format!("Load combination {}", c.id),
                "load set",
                *id,
            );
        }
    }
    for s in m.constraint_sets.values() {
        let nodes = s
            .spcs
            .iter()
            .map(|c| c.node)
            .chain(s.equations.iter().flat_map(|e| e.terms.iter().map(|t| t.0)));
        for n in nodes {
            need(
                m.nodes.contains_key(&n),
                format!("Constraint set {}", s.id),
                "node",
                n,
            );
        }
    }
    for g in m.groups.values() {
        for n in &g.nodes {
            need(
                m.nodes.contains_key(n),
                format!("Group {}", g.id),
                "node",
                *n,
            );
        }
        for e in &g.elements {
            need(
                m.elements.contains_key(e),
                format!("Group {}", g.id),
                "element",
                *e,
            );
        }
    }
    for a in m.analyses.values() {
        for s in &a.subcases {
            let from = || format!("Subcase {} of analysis {}", s.id, a.id);
            for id in [s.load_set, s.temperature_set].into_iter().flatten() {
                need(
                    m.load_sets.contains_key(&id) || m.load_combinations.contains_key(&id),
                    from(),
                    "load set",
                    id,
                );
            }
            for id in [s.constraint_set, s.mpc_set].into_iter().flatten() {
                need(
                    m.constraint_sets.contains_key(&id),
                    from(),
                    "constraint set",
                    id,
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_refuses_to_leave_dangling_references() {
        let mut m = crate::demo::model();
        let before = m.clone();
        assert!(delete(&mut m, &[EntityRef::new(Kind::Material, 1)]).is_err());
        assert_eq!(m, before);
        let loads =
            crate::entity::all_of(&crate::document::Document::new(m.clone(), 1), Kind::Load);
        assert_eq!(delete(&mut m, &loads), Ok(loads.len()));
        assert!(dangling(&m).is_empty());
    }

    #[test]
    fn combinations_share_ids_with_load_sets_and_are_guarded() {
        let mut m = crate::demo::model();
        let c = create(&mut m, Kind::LoadCombination, PropKind::Shell, 0).unwrap();
        assert_eq!(
            (c.id, &m.load_combinations[&c.id].terms),
            (2, &vec![(1.0, 1)])
        );
        assert_eq!(
            copy(&mut m, EntityRef::new(Kind::LoadSet, 1)).map(|r| r.id),
            Some(3)
        );
        assert_eq!(copy(&mut m, c).map(|r| r.id), Some(4));
        // A load set a combination refers to stays until the combinations go.
        for id in [c.id, 4] {
            m.load_combinations.get_mut(&id).unwrap().terms = vec![(1.0, 3)];
        }
        let set = EntityRef::new(Kind::LoadSet, 3);
        assert!(delete(&mut m, &[set]).is_err_and(|e| e[0].contains("combination")));
        let all = [set, c, EntityRef::new(Kind::LoadCombination, 4)];
        assert_eq!(delete(&mut m, &all), Ok(3));
    }

    #[test]
    fn create_and_copy_take_the_next_id() {
        let mut m = Model::default();
        let a = create(&mut m, Kind::Material, PropKind::Shell, 0);
        assert_eq!(a, Some(EntityRef::new(Kind::Material, 1)));
        assert_eq!(
            copy(&mut m, EntityRef::new(Kind::Material, 1)),
            Some(EntityRef::new(Kind::Material, 2))
        );
    }
}
