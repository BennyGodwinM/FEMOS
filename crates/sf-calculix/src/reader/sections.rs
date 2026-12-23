//! Sections, springs, masses and constraint elements. These are applied after
//! all sets and materials are known.

use super::{free_id, id_in_name, Orientation, Reader};
use crate::deck::{self, Block, DataLine};
use crate::{order, section, Error};
use sf_model::coords::Frames;
use sf_model::*;
use std::collections::BTreeSet;

impl Reader {
    pub(super) fn apply_sections(
        &mut self,
        deferred: &[&Block],
        all: &[&Block],
    ) -> Result<(), Error> {
        let (frames, _) = Frames::new(&self.model);
        let mut i = 0;
        while i < deferred.len() {
            let b = deferred[i];
            i += 1;
            match b.keyword.as_str() {
                "SOLID SECTION" => self.solid_section(b)?,
                "SHELL SECTION" => self.shell_section(b)?,
                "BEAM SECTION" => self.beam_section(b, &frames)?,
                "SPRING" => self.spring(b)?,
                "MASS" => self.mass(b)?,
                "RIGID BODY" => self.rigid_body(b)?,
                "DISTRIBUTING COUPLING" => self.distributing_coupling(b)?,
                "COUPLING" => {
                    let next = deferred
                        .get(i)
                        .filter(|n| matches!(n.keyword.as_str(), "KINEMATIC" | "DISTRIBUTING"));
                    i += usize::from(next.is_some());
                    self.coupling(b, next.copied(), all)?;
                }
                _ => self.keep(b),
            }
        }
        let loose: Vec<(Id, Id)> = self
            .dcoup
            .iter()
            .map(|(a, b)| (*a, *b))
            .filter(|(id, _)| !self.model.elements.contains_key(id))
            .collect();
        for (id, node) in loose {
            self.foreign_elements.insert(id);
            self.keep_text(
                "ELEMENT",
                format!("*ELEMENT, TYPE=DCOUP3D, ELSET=SF_D{id}\n{id}, {node}"),
            );
        }
        Ok(())
    }

    /// Elements of the `ELSET` parameter that exist in the model. When there
    /// are none the block is kept as passthrough.
    fn section_elements(&mut self, b: &Block) -> Result<Vec<Id>, Error> {
        let name = b.req_param("ELSET")?.to_ascii_uppercase();
        let Some(set) = self.sets.get(&name) else {
            return Err(b.error(format!("unknown element set \"{name}\"")));
        };
        self.budget.charge(b, set.elements.len())?;
        let ids: Vec<Id> = set
            .elements
            .iter()
            .copied()
            .filter(|e| self.model.elements.contains_key(e))
            .collect();
        if ids.is_empty() {
            self.keep(b);
        }
        Ok(ids)
    }

    fn material_id(&self, b: &Block) -> Result<Id, Error> {
        let name = b.req_param("MATERIAL")?;
        match self.materials.get(&name.to_ascii_uppercase()) {
            Some(m) => Ok(m.id),
            None => Err(b.error(format!("unknown material \"{name}\""))),
        }
    }

    fn orientation_of(&self, b: &Block, name: Option<&str>) -> Result<Option<&Orientation>, Error> {
        match name {
            None | Some("") => Ok(None),
            Some(n) => match self.orientations.get(&n.to_ascii_uppercase()) {
                Some(o) => Ok(Some(o)),
                None => Err(b.error(format!("unknown orientation \"{n}\""))),
            },
        }
    }

    /// Creates a property and gives it to `elements`.
    fn property(&mut self, b: &Block, elements: &[Id], data: PropertyData) {
        let elset = b.param("ELSET").unwrap_or("");
        let id = free_id(&self.model.properties, id_in_name(elset, "P"));
        self.model.properties.insert(
            id,
            Property {
                id,
                title: elset.to_string(),
                data,
            },
        );
        for e in elements {
            if let Some(e) = self.model.elements.get_mut(e) {
                e.pid = id;
            }
        }
    }

    fn of_kind(&self, ids: &[Id], want: impl Fn(ElementKind) -> bool) -> Vec<Id> {
        ids.iter()
            .copied()
            .filter(|id| self.model.elements.get(id).is_some_and(|e| want(e.kind)))
            .collect()
    }

    fn wrong_kind(&mut self, b: &Block, total: usize, used: usize) {
        if used < total {
            self.warn(format!(
                "line {}: *{} ignores {} element(s) of another type",
                b.line,
                b.keyword,
                total - used
            ));
        }
    }

    fn solid_section(&mut self, b: &Block) -> Result<(), Error> {
        use ElementKind::*;
        self.check_params(b, &["ELSET", "MATERIAL", "ORIENTATION"]);
        let ids = self.section_elements(b)?;
        if ids.is_empty() {
            return Ok(());
        }
        let mid = self.material_id(b)?;
        let material_cs = match self.orientation_of(b, b.param("ORIENTATION"))? {
            Some(Orientation::Cs(c)) => Some(*c),
            _ => None,
        };
        let rods = self.of_kind(&ids, |k| k == Rod);
        let solids = self.of_kind(&ids, |k| {
            matches!(k, Tetra4 | Tetra10 | Penta6 | Penta15 | Hexa8 | Hexa20)
        });
        self.wrong_kind(b, ids.len(), rods.len() + solids.len());
        if !rods.is_empty() {
            let area = match b.lines().next() {
                Some(ref d) => b.opt_real(d, 0)?.unwrap_or(1.0),
                None => 1.0,
            };
            self.property(
                b,
                &rods,
                PropertyData::Rod {
                    mid,
                    area,
                    j: 0.0,
                    c: 0.0,
                    nsm: 0.0,
                },
            );
        }
        if !solids.is_empty() {
            self.property(b, &solids, PropertyData::Solid { mid, material_cs });
        }
        Ok(())
    }

    /// Angle in degrees from the element's G1-G2 edge to the projection of `a`.
    fn angle_on(&self, element: Id, a: V3) -> Option<f64> {
        let e = self.model.elements.get(&element)?;
        let n = match e.kind {
            ElementKind::Tria3 | ElementKind::Tria6 => 3,
            _ => 4,
        };
        let corners: Vec<V3> = e
            .nodes
            .iter()
            .take(n)
            .map(|i| self.model.nodes.get(i).map(|n| n.xyz))
            .collect::<Option<_>>()?;
        let (normal, e1) = order::shell_frame(&corners)?;
        let e2 = order::cross(normal, e1);
        let angle = order::dot(a, e2).atan2(order::dot(a, e1)).to_degrees();
        Some((angle * 1e9).round() / 1e9).filter(|a| a.is_finite())
    }

    fn shell_section(&mut self, b: &Block) -> Result<(), Error> {
        use ElementKind::*;
        self.check_params(
            b,
            &["ELSET", "MATERIAL", "ORIENTATION", "COMPOSITE", "OFFSET"],
        );
        let all = self.section_elements(b)?;
        let ids = self.of_kind(&all, |k| matches!(k, Tria3 | Quad4 | Tria6 | Quad8));
        if all.is_empty() {
            return Ok(());
        }
        self.wrong_kind(b, all.len(), ids.len());
        if ids.is_empty() {
            return Ok(());
        }
        let offset = match b.param("OFFSET").map(deck::normalize).as_deref() {
            None => 0.0,
            Some("SPOS") => 0.5,
            Some("SNEG") => -0.5,
            Some(v) => deck::parse_real(v).ok_or_else(|| b.error("OFFSET should be a number"))?,
        };
        let element_angle = self.orientation_of(b, b.param("ORIENTATION"))?;
        let (angle_cs, angle_vector) = match element_angle {
            Some(Orientation::Cs(c)) => (Some(*c), None),
            Some(Orientation::Angle(a)) => (None, Some(*a)),
            None => (None, None),
        };

        let data = if b.has("COMPOSITE") {
            let mut plies = Vec::new();
            for ref d in b.lines() {
                let thickness = b.real(d, 0)?;
                let name = d.fields.get(2).copied().unwrap_or("");
                let mid = self
                    .materials
                    .get(&name.to_ascii_uppercase())
                    .map(|m| m.id)
                    .ok_or_else(|| b.error_at(d, format!("unknown material \"{name}\"")))?;
                let angle = self.ply_angle(b, d, &ids)?;
                plies.push(Ply {
                    mid,
                    thickness,
                    angle,
                    output: true,
                });
            }
            let total: f64 = plies.iter().map(|p| p.thickness).sum();
            PropertyData::Laminate {
                plies,
                z0: (offset != 0.0).then_some(-total / 2.0 - offset * total),
                nsm: 0.0,
                allowable_shear: 0.0,
                failure_theory: String::new(),
                tref: 0.0,
                ge: 0.0,
                layup: String::new(),
            }
        } else {
            let mid = self.material_id(b)?;
            let thickness = match b.lines().next() {
                Some(ref d) => b.real(d, 0)?,
                None => return Err(b.error("a thickness line is required")),
            };
            PropertyData::Shell {
                mid,
                thickness,
                mid_bend: Some(mid),
                bend_ratio: 1.0,
                mid_shear: Some(mid),
                shear_ratio: 0.833333,
                nsm: 0.0,
                z1: None,
                z2: None,
                mid_coupling: None,
            }
        };
        let z_offset = match &data {
            PropertyData::Shell { thickness, .. } if offset != 0.0 => -offset * thickness,
            _ => 0.0,
        };
        if let PropertyData::Laminate { z0: Some(z), .. } = &data {
            finite(b, &[*z])?;
        }
        finite(b, &[z_offset])?;
        self.property(b, &ids, data);
        for id in ids {
            let angle = match (angle_cs, angle_vector) {
                (Some(c), _) => MaterialAngle::Cs(c),
                (None, Some(a)) => MaterialAngle::Theta(self.angle_on(id, a).unwrap_or(0.0)),
                _ => MaterialAngle::Theta(0.0),
            };
            if let Some(e) = self.model.elements.get_mut(&id) {
                e.extra = ElementExtra::Shell {
                    material_angle: angle,
                    z_offset,
                    corner_thickness: None,
                };
            }
        }
        Ok(())
    }

    /// The fourth field of a composite ply: an orientation name or an angle.
    fn ply_angle(&mut self, b: &Block, d: &DataLine, ids: &[Id]) -> Result<f64, Error> {
        let name = d.fields.get(3).copied().unwrap_or("");
        if name.is_empty() {
            return Ok(0.0);
        }
        if let Some(v) = deck::parse_real(name) {
            return Ok(v);
        }
        match self.orientations.get(&name.to_ascii_uppercase()) {
            Some(Orientation::Angle(a)) => {
                let a = *a;
                self.budget.charge(b, ids.len())?;
                let angles: Vec<f64> = ids.iter().filter_map(|&id| self.angle_on(id, a)).collect();
                let first = angles.first().copied().unwrap_or(0.0);
                if angles.iter().any(|v| (v - first).abs() > 1e-6) {
                    self.warn(format!("line {}: ply direction differs between elements; the angle of the first is used", d.line));
                }
                Ok(first)
            }
            Some(Orientation::Cs(_)) => {
                self.warn(format!(
                    "line {}: ply orientation \"{name}\" cannot be expressed as an angle; 0 used",
                    d.line
                ));
                Ok(0.0)
            }
            None => Err(b.error_at(d, format!("unknown orientation \"{name}\""))),
        }
    }

    fn beam_section(&mut self, b: &Block, frames: &Frames) -> Result<(), Error> {
        self.check_params(b, &["ELSET", "MATERIAL", "SECTION"]);
        let all = self.section_elements(b)?;
        if all.is_empty() {
            return Ok(());
        }
        let ids = self.of_kind(&all, |k| matches!(k, ElementKind::Bar | ElementKind::Beam));
        self.wrong_kind(b, all.len(), ids.len());
        if ids.is_empty() {
            return Ok(());
        }
        let mid = self.material_id(b)?;
        let kind = b.req_param("SECTION")?.to_ascii_uppercase();
        let lines: Vec<DataLine> = b
            .all_lines()
            .skip_while(|d| d.fields.iter().all(|f| f.is_empty()))
            .collect();
        let first = lines
            .first()
            .ok_or_else(|| b.error("a dimension line is required"))?;
        let dim = |i: usize| b.real(first, i);
        let (constants, shape) = match kind.as_str() {
            "RECT" => section::rect(dim(0)?, dim(1)?),
            "CIRC" => match b.opt_real(first, 1)? {
                Some(t2) => section::circ(dim(0)?, t2),
                None => {
                    self.warn(format!(
                        "line {}: one value for a CIRC section is read as the radius",
                        first.line
                    ));
                    let r = dim(0)?;
                    section::circ(2.0 * r, 2.0 * r)
                }
            },
            "PIPE" => section::pipe(dim(0)?, dim(1)?),
            "BOX" => section::boxed(dim(0)?, dim(1)?, [dim(2)?, dim(3)?, dim(4)?, dim(5)?]),
            _ => {
                self.keep(b);
                return Ok(());
            }
        };
        let direction = match lines.get(1) {
            Some(d) if d.fields.iter().any(|f| !f.is_empty()) => {
                [b.real(d, 0)?, b.real(d, 1)?, b.real(d, 2)?]
            }
            _ => [0.0, 0.0, -1.0],
        };
        let c = &constants;
        finite(b, &[c.area, c.i1, c.i2, c.i12, c.j])?;
        finite(b, &c.stress_points.concat())?;
        finite(b, shape.as_ref().map_or(&[], |s| &s.dims))?;
        self.property(
            b,
            &ids,
            PropertyData::Bar {
                mid,
                section: constants,
                k1: None,
                k2: None,
                shape,
            },
        );
        for id in ids {
            let node = self
                .model
                .elements
                .get(&id)
                .and_then(|e| e.nodes.first())
                .and_then(|n| self.model.nodes.get(n));
            let local = match node {
                Some(n) if n.out_cs != 0 => frames
                    .vector_from_basic(n.out_cs, n.xyz, direction)
                    .filter(|v| v.iter().all(|x| x.is_finite()))
                    .unwrap_or(direction),
                _ => direction,
            };
            if let Some(e) = self.model.elements.get_mut(&id) {
                e.extra = ElementExtra::Line {
                    orient: Orient::Vector(local),
                    offset_a: [0.0; 3],
                    offset_b: [0.0; 3],
                    pins_a: Dofs::NONE,
                    pins_b: Dofs::NONE,
                };
            }
        }
        Ok(())
    }

    fn spring(&mut self, b: &Block) -> Result<(), Error> {
        self.check_params(b, &["ELSET"]);
        let all = self.section_elements(b)?;
        if all.is_empty() {
            return Ok(());
        }
        let ids = self.of_kind(&all, |k| k == ElementKind::Spring);
        self.wrong_kind(b, all.len(), ids.len());
        let Some(first) = ids.first() else {
            return Ok(());
        };
        let axial = self.spring_types.get(first).is_some_and(|t| t == "SPRINGA");
        let lines: Vec<DataLine> = b.lines().collect();
        let (dof_line, k_line) = if axial {
            (None, lines.first())
        } else {
            (lines.first(), lines.get(1))
        };
        let k_line = k_line.ok_or_else(|| b.error("a stiffness line is required"))?;
        let k = b.real(k_line, 0)?;
        let (mut dof_a, mut dof_b) = (0, 0);
        if let Some(d) = dof_line {
            dof_a = b.int(d, 0)?;
            if d.fields.get(1).is_some_and(|f| !f.is_empty()) {
                dof_b = b.int(d, 1)?;
            }
            if dof_a > 6 || dof_b > 6 {
                return Err(b.error_at(d, "spring degree of freedom must be 1 to 6"));
            }
        }
        if lines.len() > if axial { 1 } else { 2 } {
            self.warn(format!(
                "line {}: *SPRING table has several rows; only the first is used",
                b.line
            ));
        }
        self.property(b, &ids, PropertyData::Spring { k, ge: 0.0, s: 0.0 });
        for id in ids {
            if let Some(e) = self.model.elements.get_mut(&id) {
                let dof_b = if e.nodes.len() > 1 { dof_b as u8 } else { 0 };
                e.extra = ElementExtra::Spring {
                    dof_a: dof_a as u8,
                    dof_b,
                    k: None,
                    ge: 0.0,
                    s: 0.0,
                };
            }
        }
        Ok(())
    }

    fn mass(&mut self, b: &Block) -> Result<(), Error> {
        self.check_params(b, &["ELSET"]);
        let all = self.section_elements(b)?;
        if all.is_empty() {
            return Ok(());
        }
        let ids = self.of_kind(&all, |k| k == ElementKind::Mass);
        self.wrong_kind(b, all.len(), ids.len());
        let d = &b
            .lines()
            .next()
            .ok_or_else(|| b.error("a mass line is required"))?;
        let value = b.real(d, 0)?;
        for id in ids {
            if let Some(ElementExtra::Mass { mass, .. }) =
                self.model.elements.get_mut(&id).map(|e| &mut e.extra)
            {
                *mass = value;
            }
        }
        Ok(())
    }

    fn next_element_id(&self, preferred: Option<Id>) -> Id {
        let used = |id: Id| {
            self.model.elements.contains_key(&id)
                || self.foreign_elements.contains(&id)
                || self.dcoup.contains_key(&id)
        };
        match preferred {
            Some(p) if !used(p) => p,
            _ => {
                let top = [
                    self.model.elements.keys().next_back(),
                    self.foreign_elements.iter().next_back(),
                    self.dcoup.keys().next_back(),
                ];
                top.iter()
                    .flatten()
                    .map(|&&i| i)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1)
            }
        }
    }

    fn add_rigid(
        &mut self,
        preferred: Option<Id>,
        independent: Id,
        dependents: BTreeSet<Id>,
        dofs: Dofs,
    ) {
        let id = self.next_element_id(preferred);
        let mut nodes = vec![independent];
        nodes.extend(dependents.into_iter().filter(|&n| n != independent));
        let extra = ElementExtra::Rigid {
            dependent_dofs: dofs,
            alpha: 0.0,
        };
        self.model.elements.insert(
            id,
            Element {
                id,
                kind: ElementKind::Rigid,
                pid: 0,
                nodes,
                extra,
            },
        );
    }

    fn single_node(&self, b: &Block, name: &str) -> Result<Id, Error> {
        let value = b.req_param(name)?;
        if let Ok(n) = value.parse() {
            return Ok(n);
        }
        match self
            .sets
            .get(&value.to_ascii_uppercase())
            .map(|s| (s.nodes.len(), s.nodes.first()))
        {
            Some((1, Some(&n))) => Ok(n),
            _ => Err(b.error(format!("{name} should be a node or a one-node set"))),
        }
    }

    fn rigid_body(&mut self, b: &Block) -> Result<(), Error> {
        self.check_params(b, &["NSET", "ELSET", "REF NODE", "ROT NODE"]);
        let reference = self.single_node(b, "REF NODE")?;
        let (name, nodes) = if let Some(set) = b.param("NSET") {
            let s = self
                .sets
                .get(&set.to_ascii_uppercase())
                .ok_or_else(|| b.error(format!("unknown node set \"{set}\"")))?;
            self.budget.charge(b, s.nodes.len())?;
            (set, s.nodes.clone())
        } else {
            let set = b.req_param("ELSET")?;
            let s = self
                .sets
                .get(&set.to_ascii_uppercase())
                .ok_or_else(|| b.error(format!("unknown element set \"{set}\"")))?;
            let mut nodes = BTreeSet::new();
            for e in s.elements.iter().filter_map(|e| self.model.elements.get(e)) {
                self.budget.charge(b, e.nodes.len())?;
                nodes.extend(e.nodes.iter().copied());
            }
            (set, nodes)
        };
        if b.has("ROT NODE") {
            let rot = self.single_node(b, "ROT NODE")?;
            self.rot_nodes.insert(rot, reference);
            self.warn(format!("rotation node {rot} of a rigid body is folded into the rotations of node {reference}"));
        }
        self.add_rigid(id_in_name(name, "SF_R"), reference, nodes, Dofs::ALL);
        Ok(())
    }

    fn coupling(&mut self, b: &Block, kind: Option<&Block>, all: &[&Block]) -> Result<(), Error> {
        let surface = b
            .param("SURFACE")
            .map(str::to_ascii_uppercase)
            .and_then(|n| self.surfaces.get(&n).map(|&i| (n, all[i])));
        let usable = match (&surface, kind) {
            (Some((_, s)), Some(_)) => self.is_node_surface(s) && !b.has("ORIENTATION"),
            _ => false,
        };
        let (Some((surface_name, s)), Some(kind), true) = (surface, kind, usable) else {
            self.warn(format!(
                "line {}: *COUPLING needs a nodal surface and no orientation; kept as passthrough",
                b.line
            ));
            self.keep(b);
            if let Some(k) = kind {
                self.keep(k);
            }
            return Ok(());
        };
        self.check_params(b, &["REF NODE", "SURFACE", "CONSTRAINT NAME"]);
        let reference = self.single_node(b, "REF NODE")?;
        let mut nodes = BTreeSet::new();
        for ref d in s.lines() {
            nodes.extend(self.nodes_named(s, d, d.fields[0])?);
        }
        let mut dofs = Dofs::NONE;
        for ref d in kind.lines() {
            let from = kind.int(d, 0)?;
            let to = if d.fields.get(1).is_some_and(|f| !f.is_empty()) {
                kind.int(d, 1)?
            } else {
                from
            };
            for dof in from.max(1)..=to.min(6) {
                dofs = dofs.with(dof as u8);
            }
        }
        let preferred = b
            .param("CONSTRAINT NAME")
            .and_then(|n| id_in_name(n, "SF_C"))
            .or_else(|| id_in_name(&surface_name, "SF_S"));
        if kind.keyword == "KINEMATIC" {
            self.add_rigid(preferred, reference, nodes, dofs);
        } else {
            let id = self.next_element_id(preferred);
            nodes.remove(&reference);
            let terms = vec![InterpTerm {
                weight: 1.0,
                dofs: Dofs::TRANSLATIONS,
                nodes: nodes.iter().copied().collect(),
            }];
            let mut list = vec![reference];
            list.extend(nodes);
            let extra = ElementExtra::Interp {
                ref_dofs: dofs,
                terms,
            };
            self.model.elements.insert(
                id,
                Element {
                    id,
                    kind: ElementKind::Interp,
                    pid: 0,
                    nodes: list,
                    extra,
                },
            );
        }
        Ok(())
    }

    fn distributing_coupling(&mut self, b: &Block) -> Result<(), Error> {
        self.check_params(b, &["ELSET"]);
        let name = b.req_param("ELSET")?.to_ascii_uppercase();
        let found: Vec<(Id, Id)> = self
            .sets
            .get(&name)
            .map(|s| {
                s.elements
                    .iter()
                    .filter_map(|e| self.dcoup.get(e).map(|&n| (*e, n)))
                    .collect()
            })
            .unwrap_or_default();
        self.budget
            .charge(b, self.sets.get(&name).map_or(0, |s| s.elements.len()))?;
        let [(id, reference)] = found[..] else {
            self.warn(format!(
                "line {}: *DISTRIBUTING COUPLING needs one DCOUP3D element; kept as passthrough",
                b.line
            ));
            self.keep(b);
            return Ok(());
        };
        let mut terms: Vec<InterpTerm> = Vec::new();
        for ref d in b.lines() {
            let weight = b.opt_real(d, 1)?.unwrap_or(1.0);
            let nodes = self.nodes_named(b, d, d.fields[0])?;
            match terms.iter_mut().find(|t| t.weight == weight) {
                Some(t) => t.nodes.extend(nodes),
                None => terms.push(InterpTerm {
                    weight,
                    dofs: Dofs::TRANSLATIONS,
                    nodes,
                }),
            }
        }
        let mut list = vec![reference];
        list.extend(terms.iter().flat_map(|t| t.nodes.iter().copied()));
        let extra = ElementExtra::Interp {
            ref_dofs: Dofs::TRANSLATIONS,
            terms,
        };
        self.model.elements.insert(
            id,
            Element {
                id,
                kind: ElementKind::Interp,
                pid: 0,
                nodes: list,
                extra,
            },
        );
        Ok(())
    }
}

/// Fails unless every number is finite: huge values can overflow once combined.
fn finite(b: &Block, values: &[f64]) -> Result<(), Error> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(b.error("the values are too large: a number computed from them overflows"))
    }
}
