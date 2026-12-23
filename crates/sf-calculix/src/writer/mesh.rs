//! Nodes, elements, sets, coordinate systems, sections and constraint elements.

use super::{clean_name, Writer};
use crate::{
    order, section, BarType, Error, Hexa20Type, Hexa8Type, Quad4Type, Quad8Type, RigidStyle,
    Tetra10Type,
};
use sf_model::*;
use std::collections::{BTreeMap, BTreeSet};

/// What an element set needs as its section keyword.
pub(super) enum Section {
    Solid {
        mid: Id,
        material_cs: Option<Id>,
    },
    Rod {
        mid: Id,
        area: f64,
    },
    Shell {
        mid: Id,
        thickness: f64,
        offset: f64,
        orientation: Option<String>,
    },
    Composite {
        plies: Vec<(f64, Id, Option<String>)>,
        offset: f64,
    },
    Beam {
        mid: Id,
        name: &'static str,
        dims: Vec<f64>,
        direction: V3,
    },
    Spring {
        dofs: String,
        k: f64,
    },
    Mass {
        mass: f64,
    },
    None,
}

pub(super) struct ElementSet {
    pub name: String,
    pub section: Section,
    pub members: BTreeSet<Id>,
}

/// (CalculiX type, set index) -> (element id, nodes in Abaqus order)
type Blocks = BTreeMap<(&'static str, usize), Vec<(Id, Vec<Id>)>>;

#[derive(Default)]
pub(super) struct Plan {
    blocks: Blocks,
    pub sets: Vec<ElementSet>,
    keys: BTreeMap<String, usize>,
    /// Orientation name -> (rectangular?, a, b)
    orientations: BTreeMap<String, (bool, V3, V3)>,
    /// Material directions already named.
    directions: BTreeMap<String, String>,
    mid_nodes: Vec<(Id, V3)>,
    /// Independent node -> generated rotation node.
    pub rot_nodes: BTreeMap<Id, Id>,
    pub coords_written: BTreeSet<Id>,
    /// Elements that carry mass (for gravity, rotation and printing).
    pub loaded: Vec<Id>,
    pub emitted: BTreeSet<Id>,
}

impl Writer<'_> {
    pub(super) fn plan(&mut self) -> Result<Plan, Error> {
        let mut plan = Plan::default();
        let model = self.model;
        for e in model.elements.values() {
            if let Some(n) = e.nodes.iter().find(|n| !self.positions.contains_key(n)) {
                self.warn(format!(
                    "element {} is not written: node {n} is missing or has no position",
                    e.id
                ));
                continue;
            }
            self.plan_element(&mut plan, e);
        }
        plan.rot_nodes = self.rotation_nodes();
        Ok(plan)
    }

    fn plan_element(&mut self, plan: &mut Plan, e: &Element) {
        use ElementKind::*;
        let o = self.opts;
        if e.kind == Rigid {
            return;
        }
        let expected = match e.kind {
            Interp => None,
            Spring => (!(1..=2).contains(&e.nodes.len())).then_some(2),
            Mass => (e.nodes.len() != 1).then_some(1),
            Rod | Bar | Beam => (e.nodes.len() != 2).then_some(2),
            Tria3 => (e.nodes.len() != 3).then_some(3),
            Quad4 | Tetra4 => (e.nodes.len() != 4).then_some(4),
            Tria6 | Penta6 => (e.nodes.len() != 6).then_some(6),
            Quad8 | Hexa8 => (e.nodes.len() != 8).then_some(8),
            Tetra10 => (e.nodes.len() != 10).then_some(10),
            Penta15 => (e.nodes.len() != 15).then_some(15),
            Hexa20 => (e.nodes.len() != 20).then_some(20),
            _ => None,
        };
        if let Some(n) = expected {
            self.warn(format!(
                "element {} is not written: it needs {n} nodes",
                e.id
            ));
            return;
        }
        let ty: &'static str = match e.kind {
            Rod => "T3D2",
            Bar | Beam => match o.bar {
                BarType::B31 => "B31",
                BarType::B31R => "B31R",
                BarType::B32 => "B32",
                BarType::B32R => "B32R",
            },
            Tria3 => "S3",
            Quad4 => match o.quad4 {
                Quad4Type::S4 => "S4",
                Quad4Type::S4R => "S4R",
            },
            Tria6 => "S6",
            Quad8 => match o.quad8 {
                Quad8Type::S8 => "S8",
                Quad8Type::S8R => "S8R",
            },
            Tetra4 => "C3D4",
            Tetra10 => match o.tetra10 {
                Tetra10Type::C3D10 => "C3D10",
                Tetra10Type::C3D10T => "C3D10T",
            },
            Penta6 => "C3D6",
            Penta15 => "C3D15",
            Hexa8 => match o.hexa8 {
                Hexa8Type::C3D8 => "C3D8",
                Hexa8Type::C3D8R => "C3D8R",
                Hexa8Type::C3D8I => "C3D8I",
            },
            Hexa20 => match o.hexa20 {
                Hexa20Type::C3D20 => "C3D20",
                Hexa20Type::C3D20R => "C3D20R",
            },
            Spring => match (&e.extra, e.nodes.len()) {
                (
                    ElementExtra::Spring {
                        dof_a: 0, dof_b: 0, ..
                    },
                    2,
                ) => "SPRINGA",
                (ElementExtra::Spring { dof_a, dof_b, .. }, 2) if *dof_a > 0 && *dof_b > 0 => {
                    "SPRING2"
                }
                (ElementExtra::Spring { dof_a, .. }, 1) if *dof_a > 0 => "SPRING1",
                _ => {
                    self.count("springs without usable degrees of freedom are not written");
                    return;
                }
            },
            Mass => "MASS",
            Interp => "DCOUP3D",
            Bush => {
                self.count("Bush (CBUSH) elements cannot be expressed and are not written");
                return;
            }
            Shear => {
                self.count("shear panel elements cannot be expressed and are not written");
                return;
            }
            Rigid => return,
        };

        let mut nodes = order::to_abaqus(e.kind, &e.nodes);
        if matches!(ty, "B32" | "B32R") {
            let (a, b) = (self.positions.get(&nodes[0]), self.positions.get(&nodes[1]));
            if let (Some(&a), Some(&b)) = (a, b) {
                let id = self.next_node;
                self.next_node = self.next_node.saturating_add(1);
                plan.mid_nodes
                    .push((id, order::scale(order::add(a, b), 0.5)));
                nodes.insert(1, id);
                self.count("mid-side nodes were generated for B32 elements");
            }
        }
        if e.kind == Interp {
            nodes.truncate(1);
        }

        let (key, base, section) = self.section_for(plan, e, ty);
        let set = match plan.keys.get(&key) {
            Some(&i) => i,
            None => {
                let name = self.set_name(plan, &base);
                plan.keys.insert(key, plan.sets.len());
                plan.sets.push(ElementSet {
                    name,
                    section,
                    members: BTreeSet::new(),
                });
                plan.sets.len() - 1
            }
        };
        plan.sets[set].members.insert(e.id);
        plan.blocks
            .entry((ty, set))
            .or_default()
            .push((e.id, nodes));
        plan.emitted.insert(e.id);
        if !matches!(e.kind, Spring | Interp) {
            plan.loaded.push(e.id);
        }
    }

    /// Set names `P<pid>`, `P<pid>_2`, ... that no earlier section uses. A group
    /// of the same name is handled when the sets are written.
    fn set_name(&self, plan: &Plan, base: &str) -> String {
        let used = |name: &str| plan.sets.iter().any(|s| s.name.eq_ignore_ascii_case(name));
        let exact = base.starts_with("SF_D");
        if exact || !used(base) && !base.ends_with('_') {
            return base.to_string();
        }
        let stem = base.trim_end_matches('_');
        let first = if base.ends_with('_') { 1 } else { 2 };
        (first..)
            .map(|k| format!("{stem}_{k}"))
            .find(|n| !used(n))
            .unwrap_or_else(|| base.to_string())
    }

    fn section_for(&mut self, plan: &mut Plan, e: &Element, ty: &str) -> (String, String, Section) {
        use ElementKind::*;
        let none = |w: &mut Self| {
            w.count("elements without a usable property are written without a section");
            ("none".to_string(), "SF_NOSEC".to_string(), Section::None)
        };
        let base = format!("P{}", e.pid);
        let property = self.model.properties.get(&e.pid).map(|p| &p.data);
        match e.kind {
            Interp => (format!("d{}", e.id), format!("SF_D{}", e.id), Section::None),
            Mass => {
                let ElementExtra::Mass {
                    cs,
                    mass,
                    offset,
                    inertia,
                } = e.extra
                else {
                    return none(self);
                };
                if offset != [0.0; 3] || inertia != [0.0; 6] || cs != 0 {
                    self.count("mass offsets and rotary inertia cannot be expressed");
                }
                (format!("m{mass}"), "SF_M_".into(), Section::Mass { mass })
            }
            Spring => {
                let ElementExtra::Spring {
                    dof_a,
                    dof_b,
                    k,
                    ge,
                    s,
                } = e.extra
                else {
                    return none(self);
                };
                let (k, base, ge, s) = match (k, property) {
                    (Some(k), _) => (k, "SF_K_".to_string(), ge, s),
                    (None, Some(&PropertyData::Spring { k, ge: pge, s: ps })) => (k, base, pge, ps),
                    _ => return none(self),
                };
                if ge != 0.0 || s != 0.0 {
                    self.count("spring damping and stress coefficients are not written");
                }
                let dofs = match ty {
                    "SPRINGA" => String::new(),
                    "SPRING1" => dof_a.to_string(),
                    _ => format!("{dof_a}, {dof_b}"),
                };
                (
                    format!("k{base} {ty} {dofs} {k}"),
                    base,
                    Section::Spring { dofs, k },
                )
            }
            Rod => match property {
                Some(&PropertyData::Rod {
                    mid, area, j, nsm, ..
                }) => {
                    if j != 0.0 || nsm != 0.0 {
                        self.count(
                            "rod torsion constant and non-structural mass cannot be expressed",
                        );
                    }
                    (format!("r{}", e.pid), base, Section::Rod { mid, area })
                }
                _ => none(self),
            },
            Tetra4 | Tetra10 | Penta6 | Penta15 | Hexa8 | Hexa20 => match property {
                Some(&PropertyData::Solid { mid, material_cs }) => {
                    let material_cs = material_cs
                        .filter(|&c| c != 0 && self.coordinate_orientation(plan, c).is_some());
                    (
                        format!("s{}", e.pid),
                        base,
                        Section::Solid { mid, material_cs },
                    )
                }
                _ => none(self),
            },
            Bar | Beam => self.beam_section(e, ty, base),
            Tria3 | Quad4 | Tria6 | Quad8 => self.shell_section(plan, e, base),
            _ => none(self),
        }
    }

    fn beam_section(&mut self, e: &Element, ty: &str, base: String) -> (String, String, Section) {
        if e.kind == ElementKind::Beam {
            self.count("Beam (CBEAM) elements are written as CalculiX beams and read back as Bar");
        }
        if let Some(PropertyData::Bar { k1, k2, .. } | PropertyData::Beam { k1, k2, .. }) =
            self.model.properties.get(&e.pid).map(|p| &p.data)
        {
            if k1.is_some() || k2.is_some() {
                self.count("beam shear factors cannot be expressed; CalculiX uses its own shear flexibility");
            }
        }
        let (mid, constants, shape) = match self.model.properties.get(&e.pid).map(|p| &p.data) {
            Some(PropertyData::Bar {
                mid,
                section,
                shape,
                ..
            }) => (*mid, section, shape),
            Some(PropertyData::Beam {
                mid, a, b, shape, ..
            }) => {
                if b.as_ref().is_some_and(|b| b != a) {
                    self.count("tapered beams are written with the end A section");
                }
                (*mid, a, shape)
            }
            _ => {
                self.count("elements without a usable property are written without a section");
                return ("none".into(), "SF_NOSEC".into(), Section::None);
            }
        };
        if constants.nsm != 0.0 || constants.i12 != 0.0 {
            self.count("beam non-structural mass and I12 cannot be expressed");
        }
        let (name, dims) = match shape.as_ref().and_then(section::shape_data) {
            Some(found) => found,
            None => {
                let (a, i1, i2) = (constants.area, constants.i1, constants.i2);
                let ratio = if i1 > 0.0 && i2 > 0.0 {
                    (i1 / i2).sqrt()
                } else {
                    1.0
                };
                let t1 = (a * ratio).max(0.0).sqrt();
                let t2 = if t1 > 0.0 { a / t1 } else { 0.0 };
                let message = format!(
                    "property {}: no CalculiX cross-section; written as a {t1} x {t2} rectangle matching A and I1/I2 (I1 {} instead of {i1})",
                    e.pid,
                    t2 * t1.powi(3) / 12.0
                );
                if !self.warnings.contains(&message) {
                    self.warn(message);
                }
                ("RECT", vec![t1, t2])
            }
        };
        if matches!(name, "PIPE" | "BOX") && ty != "B32R" {
            self.count("CalculiX needs B32R elements for PIPE and BOX sections");
        }
        let mut direction = [0.0, 0.0, -1.0];
        let start = e.nodes.first().and_then(|n| self.model.nodes.get(n));
        match (&e.extra, start) {
            (
                ElementExtra::Line {
                    orient,
                    offset_a,
                    offset_b,
                    pins_a,
                    pins_b,
                },
                Some(node),
            ) => {
                let at = self.positions.get(&node.id).copied().unwrap_or(node.xyz);
                let v = match orient {
                    Orient::Vector(v) if node.out_cs != 0 => {
                        self.frames.vector_to_basic(node.out_cs, at, *v)
                    }
                    Orient::Vector(v) => Some(*v),
                    Orient::Node(n) => self.positions.get(n).map(|&p| order::sub(p, at)),
                };
                match v.filter(|v| *v != [0.0; 3]) {
                    Some(v) => direction = v,
                    None => self.count(
                        "bar orientations that cannot be resolved use the default direction",
                    ),
                }
                if *offset_a != [0.0; 3] || *offset_b != [0.0; 3] {
                    self.count("bar end offsets are not written");
                }
                if !pins_a.is_empty() || !pins_b.is_empty() {
                    self.count("bar pin flags are not written");
                }
            }
            _ => self.count("bars without orientation use the default direction"),
        }
        let key = format!("b{} {direction:?}", e.pid);
        (
            key,
            base,
            Section::Beam {
                mid,
                name,
                dims,
                direction,
            },
        )
    }

    /// Name of the `*ORIENTATION` for coordinate system `cs`, adding it to the plan.
    fn coordinate_orientation(&mut self, plan: &mut Plan, cs: Id) -> Option<String> {
        let name = format!("CS{cs}");
        if plan.orientations.contains_key(&name) {
            return Some(name);
        }
        let definition = self.frames.get(cs).and_then(|f| match f.kind {
            CoordKind::Rectangular => Some((true, f.axes[0], f.axes[1])),
            CoordKind::Cylindrical => Some((false, f.origin, order::add(f.origin, f.axes[2]))),
            CoordKind::Spherical => None,
        });
        match definition {
            Some(d) => {
                plan.orientations.insert(name.clone(), d);
                plan.coords_written.insert(cs);
                Some(name)
            }
            None => {
                self.warn(format!(
                    "coordinate system {cs} cannot be written as an orientation"
                ));
                None
            }
        }
    }

    /// Name of the orientation whose local x lies `angle` degrees from G1-G2.
    fn angle_orientation(&mut self, plan: &mut Plan, e: &Element, angle: f64) -> Option<String> {
        let n = if matches!(e.kind, ElementKind::Tria3 | ElementKind::Tria6) {
            3
        } else {
            4
        };
        let corners: Vec<V3> = e
            .nodes
            .iter()
            .take(n)
            .filter_map(|i| self.positions.get(i).copied())
            .collect();
        let Some((normal, e1)) = order::shell_frame(&corners) else {
            self.count("degenerate shells get no material orientation");
            return None;
        };
        let (s, c) = angle.to_radians().sin_cos();
        let x = order::add(
            order::scale(e1, c),
            order::scale(order::cross(normal, e1), s),
        );
        let y = order::cross(normal, x);
        // Adding zero turns -0 into 0 so equal directions share a name.
        let key: Vec<i64> = x
            .iter()
            .chain(&y)
            .map(|v| (v * 1e9).round() as i64)
            .collect();
        let next = format!("SF_A{}", plan.directions.len() + 1);
        let name = plan
            .directions
            .entry(format!("{key:?}"))
            .or_insert(next)
            .clone();
        plan.orientations
            .entry(name.clone())
            .or_insert((true, x, y));
        Some(name)
    }

    fn shell_section(
        &mut self,
        plan: &mut Plan,
        e: &Element,
        base: String,
    ) -> (String, String, Section) {
        let (angle, z_offset) = match &e.extra {
            ElementExtra::Shell {
                material_angle,
                z_offset,
                corner_thickness,
            } => {
                if corner_thickness.is_some() {
                    self.count("per-corner shell thickness cannot be expressed; the property thickness is used");
                }
                (material_angle.clone(), *z_offset)
            }
            _ => (MaterialAngle::Theta(0.0), 0.0),
        };
        let model = self.model;
        let isotropic = |mid: Id| {
            model
                .materials
                .get(&mid)
                .is_none_or(|m| matches!(m.data, MaterialData::Isotropic { .. }))
        };
        // CalculiX moves the mid surface by OFFSET thicknesses against the
        // Nastran sign.
        let offset_of = |z: f64, t: f64| if t != 0.0 && z != 0.0 { -z / t } else { 0.0 };
        let data = model.properties.get(&e.pid).map(|p| &p.data);
        match data {
            Some(&PropertyData::Shell {
                mid,
                thickness,
                mid_bend,
                bend_ratio,
                mid_shear,
                nsm,
                mid_coupling,
                ..
            }) => {
                if mid_bend != Some(mid)
                    || bend_ratio != 1.0
                    || mid_shear.is_some_and(|m| m != mid)
                    || mid_coupling.is_some()
                    || nsm != 0.0
                {
                    let message = format!(
                        "property {}: separate membrane/bending/shear behaviour and non-structural mass cannot be expressed; written as a solid plate",
                        e.pid
                    );
                    if !self.warnings.contains(&message) {
                        self.warn(message);
                    }
                }
                let orientation = match angle {
                    MaterialAngle::Cs(0) => None,
                    MaterialAngle::Cs(c) => self.coordinate_orientation(plan, c),
                    MaterialAngle::Theta(t) if t != 0.0 || !isotropic(mid) => {
                        self.angle_orientation(plan, e, t)
                    }
                    MaterialAngle::Theta(_) => None,
                };
                let offset = offset_of(z_offset, thickness);
                let key = format!("p{} {offset} {orientation:?}", e.pid);
                (
                    key,
                    base,
                    Section::Shell {
                        mid,
                        thickness,
                        offset,
                        orientation,
                    },
                )
            }
            Some(PropertyData::Laminate {
                plies,
                z0,
                nsm,
                layup,
                failure_theory,
                ge,
                tref,
                allowable_shear,
            }) => {
                if !failure_theory.is_empty()
                    || *ge != 0.0
                    || *tref != 0.0
                    || *allowable_shear != 0.0
                {
                    self.count("laminate failure theory, damping and reference temperature are not written");
                }
                let layup = layup.trim().to_ascii_uppercase();
                let mut all = plies.clone();
                if layup == "SYM" {
                    all.extend(plies.iter().rev().cloned());
                } else if !layup.is_empty() {
                    self.count(format!("laminate option {layup} cannot be expressed"));
                }
                if *nsm != 0.0 {
                    self.count("laminate non-structural mass cannot be expressed");
                }
                if !matches!(e.kind, ElementKind::Quad8 | ElementKind::Tria6) {
                    self.count("CalculiX supports COMPOSITE shells only for S8R and S6 elements");
                }
                let total: f64 = all.iter().map(|p| p.thickness).sum();
                let mut written = Vec::new();
                for p in &all {
                    let orientation = match angle {
                        MaterialAngle::Cs(c) if c != 0 => {
                            if p.angle != 0.0 {
                                self.count("ply angles relative to a coordinate system cannot be expressed");
                            }
                            self.coordinate_orientation(plan, c)
                        }
                        MaterialAngle::Theta(t) if t + p.angle != 0.0 || !isotropic(p.mid) => {
                            self.angle_orientation(plan, e, t + p.angle)
                        }
                        _ => None,
                    };
                    written.push((p.thickness, p.mid, orientation));
                }
                let bottom = z0.map_or(0.0, |z| z + total / 2.0);
                let offset = offset_of(bottom + z_offset, total);
                let key = format!(
                    "l{} {offset} {:?}",
                    e.pid,
                    written.iter().map(|w| &w.2).collect::<Vec<_>>()
                );
                (
                    key,
                    base,
                    Section::Composite {
                        plies: written,
                        offset,
                    },
                )
            }
            _ => {
                self.count("elements without a usable property are written without a section");
                ("none".into(), "SF_NOSEC".into(), Section::None)
            }
        }
    }

    fn node_line(&mut self, id: Id, xyz: V3) {
        let line = format!("{id}, {}", self.reals(&xyz));
        self.line(line);
    }

    pub(super) fn mesh(&mut self, plan: &Plan) -> Result<(), Error> {
        let positions: Vec<(Id, V3)> = self.positions.iter().map(|(i, p)| (*i, *p)).collect();
        let unplaced = self.model.nodes.len() - positions.len();
        if unplaced > 0 {
            self.warn(format!(
                "{unplaced} node(s) with unresolved coordinate systems are not written"
            ));
        }
        if !positions.is_empty() {
            self.line("*NODE, NSET=SF_NALL");
            for (id, p) in positions {
                self.node_line(id, p);
            }
        }
        if !plan.mid_nodes.is_empty() {
            self.line("*NODE, NSET=SF_MID");
            for &(id, p) in &plan.mid_nodes {
                self.node_line(id, p);
            }
        }
        if !plan.rot_nodes.is_empty() {
            self.line("*NODE, NSET=SF_ROT");
            for (&reference, &id) in &plan.rot_nodes {
                let p = self.positions.get(&reference).copied().unwrap_or_default();
                self.node_line(id, p);
            }
        }
        for (&(ty, set), elements) in &plan.blocks {
            let name = plan.sets[set].name.clone();
            self.line(format!("*ELEMENT, TYPE={ty}, ELSET={name}"));
            for (id, nodes) in elements {
                let fields: Vec<String> = std::iter::once(*id)
                    .chain(nodes.iter().copied())
                    .map(|n| n.to_string())
                    .collect();
                let lines: Vec<String> = fields.chunks(10).map(|c| c.join(", ")).collect();
                self.line(lines.join(",\n"));
            }
        }
        for block in std::mem::take(&mut self.passthrough.elements) {
            self.line(block);
        }
        Ok(())
    }

    pub(super) fn sets(&mut self, plan: &Plan) {
        let model = self.model;
        if !self.opts.write_groups {
            if !model.groups.is_empty() {
                self.warn(format!(
                    "{} group(s) are not written (write_groups is off)",
                    model.groups.len()
                ));
            }
            return;
        }
        let mut node_names = BTreeSet::new();
        let mut element_names: BTreeSet<String> = plan
            .sets
            .iter()
            .map(|s| s.name.to_ascii_uppercase())
            .collect();
        for g in model.groups.values() {
            let mut name = clean_name(&g.title);
            if name.is_empty() {
                name = format!("G{}", g.id);
            } else if name.to_ascii_uppercase().starts_with("SF_") || name.parse::<u32>().is_ok() {
                name = format!("G_{name}");
            }
            let nodes: Vec<Id> = g
                .nodes
                .iter()
                .copied()
                .filter(|n| self.positions.contains_key(n))
                .collect();
            let elements: Vec<Id> = g
                .elements
                .iter()
                .copied()
                .filter(|e| plan.emitted.contains(e))
                .collect();
            if nodes.len() + elements.len() < g.nodes.len() + g.elements.len() {
                self.warn(format!(
                    "group {}: members that are not written as nodes or elements are left out",
                    g.id
                ));
            }
            // A section set holding exactly these elements already is the group.
            let same_section = plan.sets.iter().any(|s| {
                s.name.eq_ignore_ascii_case(&name)
                    && s.members.iter().copied().eq(elements.iter().copied())
            });
            let stem = name.clone();
            let mut k = 1;
            while (!nodes.is_empty() && node_names.contains(&name.to_ascii_uppercase()))
                || (!elements.is_empty()
                    && !same_section
                    && element_names.contains(&name.to_ascii_uppercase()))
            {
                k += 1;
                name = format!("{stem}_{k}");
            }
            if name != g.title {
                self.warn(format!("group \"{}\" is written as set {name}", g.title));
            }
            if nodes.is_empty() && elements.is_empty() {
                self.warn(format!("group {name} is empty and is not written"));
            }
            if !nodes.is_empty() {
                node_names.insert(name.to_ascii_uppercase());
                self.line(format!("*NSET, NSET={name}"));
                self.id_lines(&nodes);
            }
            if !elements.is_empty() && !(same_section && name == stem) {
                element_names.insert(name.to_ascii_uppercase());
                self.line(format!("*ELSET, ELSET={name}"));
                self.id_lines(&elements);
            }
        }
    }

    /// Sets and `*TRANSFORM` for the local displacement systems.
    pub(super) fn transforms(&mut self, plan: &Plan) -> Result<Vec<String>, Error> {
        let mut systems: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for n in self
            .model
            .nodes
            .values()
            .filter(|n| n.out_cs != 0 && self.positions.contains_key(&n.id))
        {
            let list = systems.entry(n.out_cs).or_default();
            list.push(n.id);
            list.extend(plan.rot_nodes.get(&n.id));
        }
        let mut transforms = Vec::new();
        for (cs, nodes) in systems {
            let Some(f) = self.frames.get(cs) else {
                self.warn(format!(
                    "output system {cs} cannot be resolved; its nodes use the basic system"
                ));
                continue;
            };
            let (ty, a, b) = match f.kind {
                CoordKind::Rectangular => ("R", f.axes[0], f.axes[1]),
                CoordKind::Cylindrical => ("C", f.origin, order::add(f.origin, f.axes[2])),
                CoordKind::Spherical => {
                    return Err(Error::Unsupported("a spherical nodal output system".into()))
                }
            };
            let a = self.reals(&a);
            let b = self.reals(&b);
            self.line(format!("*NSET, NSET=SF_TR{cs}"));
            self.id_lines(&nodes);
            transforms.push(format!("*TRANSFORM, NSET=SF_TR{cs}, TYPE={ty}\n{a}, {b}"));
        }
        let unused = self
            .model
            .coord_systems
            .keys()
            .filter(|&&c| {
                !plan.coords_written.contains(&c)
                    && !self
                        .model
                        .nodes
                        .values()
                        .any(|n| n.out_cs == c || n.cs == c)
            })
            .count();
        if unused > 0 {
            self.warn(format!(
                "{unused} coordinate system(s) not used by nodes or sections are not written"
            ));
        }
        Ok(transforms)
    }

    pub(super) fn orientations(&mut self, plan: &Plan) {
        for (name, &(rectangular, a, b)) in &plan.orientations {
            let system = if rectangular {
                "RECTANGULAR"
            } else {
                "CYLINDRICAL"
            };
            self.line(format!("*ORIENTATION, NAME={name}, SYSTEM={system}"));
            let line = format!("{}, {}", self.reals(&a), self.reals(&b));
            self.line(line);
        }
    }

    fn material_name(&mut self, mid: Id) -> String {
        match self.materials.get(&mid) {
            Some(n) => n.clone(),
            None => {
                self.warn(format!(
                    "material {mid} is missing; the deck refers to M{mid}"
                ));
                format!("M{mid}")
            }
        }
    }

    pub(super) fn sections(&mut self, plan: &Plan) {
        for set in &plan.sets {
            let name = &set.name;
            match &set.section {
                Section::Solid { mid, material_cs } => {
                    let m = self.material_name(*mid);
                    let o = material_cs
                        .map(|c| format!(", ORIENTATION=CS{c}"))
                        .unwrap_or_default();
                    self.line(format!("*SOLID SECTION, ELSET={name}, MATERIAL={m}{o}"));
                }
                Section::Rod { mid, area } => {
                    let m = self.material_name(*mid);
                    self.line(format!("*SOLID SECTION, ELSET={name}, MATERIAL={m}"));
                    let area = self.real(*area);
                    self.line(area);
                }
                Section::Shell {
                    mid,
                    thickness,
                    offset,
                    orientation,
                } => {
                    let mut head = format!(
                        "*SHELL SECTION, ELSET={name}, MATERIAL={}",
                        self.material_name(*mid)
                    );
                    if *offset != 0.0 {
                        head += &format!(", OFFSET={}", self.real(*offset));
                    }
                    if let Some(o) = orientation {
                        head += &format!(", ORIENTATION={o}");
                    }
                    self.line(head);
                    let t = self.real(*thickness);
                    self.line(t);
                }
                Section::Composite { plies, offset } => {
                    let mut head = format!("*SHELL SECTION, ELSET={name}, COMPOSITE");
                    if *offset != 0.0 {
                        head += &format!(", OFFSET={}", self.real(*offset));
                    }
                    self.line(head);
                    for (t, mid, o) in plies {
                        let line = format!(
                            "{}, , {}, {}",
                            self.real(*t),
                            self.material_name(*mid),
                            o.as_deref().unwrap_or("")
                        );
                        self.line(line.trim_end_matches([' ', ',']));
                    }
                }
                Section::Beam {
                    mid,
                    name: shape,
                    dims,
                    direction,
                } => {
                    let m = self.material_name(*mid);
                    self.line(format!(
                        "*BEAM SECTION, ELSET={name}, MATERIAL={m}, SECTION={shape}"
                    ));
                    let dims = self.reals(dims);
                    self.line(dims);
                    let direction = self.reals(direction);
                    self.line(direction);
                }
                Section::Spring { dofs, k } => {
                    self.line(format!("*SPRING, ELSET={name}"));
                    self.line(dofs);
                    let k = self.real(*k);
                    self.line(k);
                }
                Section::Mass { mass } => {
                    self.line(format!("*MASS, ELSET={name}"));
                    let mass = self.real(*mass);
                    self.line(mass);
                }
                Section::None => {}
            }
        }
    }

    pub(super) fn uses_rigid_body(&self, e: &Element) -> bool {
        let all = matches!(e.extra, ElementExtra::Rigid { dependent_dofs, .. } if dependent_dofs == Dofs::ALL)
            || e.extra == ElementExtra::None;
        self.opts.rigid == RigidStyle::RigidBody && all
    }

    /// `*RIGID BODY`, couplings and distributing couplings.
    pub(super) fn constraint_elements(&mut self, plan: &Plan) {
        let model = self.model;
        for e in model.elements.values() {
            let id = e.id;
            match e.kind {
                ElementKind::Rigid => {
                    let Some((&reference, rest)) = e.nodes.split_first() else {
                        continue;
                    };
                    let nodes: Vec<Id> = rest
                        .iter()
                        .copied()
                        .filter(|n| self.positions.contains_key(n))
                        .collect();
                    if nodes.is_empty() || !self.positions.contains_key(&reference) {
                        self.warn(format!(
                            "rigid element {id} is not written: nodes are missing"
                        ));
                        continue;
                    }
                    let (dofs, alpha) = match e.extra {
                        ElementExtra::Rigid {
                            dependent_dofs,
                            alpha,
                        } => (dependent_dofs, alpha),
                        _ => (Dofs::ALL, 0.0),
                    };
                    if alpha != 0.0 {
                        self.count("rigid element thermal expansion cannot be expressed");
                    }
                    if self.uses_rigid_body(e) {
                        self.line(format!("*NSET, NSET=SF_R{id}"));
                        self.id_lines(&nodes);
                        let rot = plan
                            .rot_nodes
                            .get(&reference)
                            .map(|r| format!(", ROT NODE={r}"))
                            .unwrap_or_default();
                        self.line(format!(
                            "*RIGID BODY, NSET=SF_R{id}, REF NODE={reference}{rot}"
                        ));
                        continue;
                    }
                    if self.opts.rigid == RigidStyle::RigidBody {
                        self.count("rigid elements tying only some dofs are written as *KINEMATIC couplings");
                    }
                    self.line(format!("*SURFACE, NAME=SF_S{id}, TYPE=NODE"));
                    for n in &nodes {
                        self.line(n.to_string());
                    }
                    self.line(format!("*COUPLING, CONSTRAINT NAME=SF_C{id}, REF NODE={reference}, SURFACE=SF_S{id}"));
                    self.line("*KINEMATIC");
                    let mut dof = 1;
                    while dof <= 6 {
                        if dofs.has(dof) {
                            let start = dof;
                            while dof < 6 && dofs.has(dof + 1) {
                                dof += 1;
                            }
                            self.line(format!("{start}, {dof}"));
                        }
                        dof += 1;
                    }
                }
                ElementKind::Interp if plan.emitted.contains(&id) => {
                    let ElementExtra::Interp { ref_dofs, terms } = &e.extra else {
                        self.warn(format!(
                            "interpolation element {id} has no weights and is not coupled"
                        ));
                        continue;
                    };
                    if *ref_dofs != Dofs::TRANSLATIONS
                        || terms.iter().any(|t| t.dofs != Dofs::TRANSLATIONS)
                    {
                        self.count("distributing couplings connect translations (123) only; other dofs differ");
                    }
                    self.line(format!("*DISTRIBUTING COUPLING, ELSET=SF_D{id}"));
                    for t in terms {
                        let weight = self.real(t.weight);
                        for n in &t.nodes {
                            self.line(format!("{n}, {weight}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Plan {
    /// Whether any element is written as a `*COUPLING`.
    pub(super) fn has_couplings(&self, w: &Writer<'_>) -> bool {
        w.model
            .elements
            .values()
            .any(|e| e.kind == ElementKind::Rigid && !w.uses_rigid_body(e))
    }
}
