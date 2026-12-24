//! Cards for coordinate systems, grids, elements, properties, materials,
//! loads and constraints.

use sf_model::*;

use super::card::{Entry, F};
use super::Writer;
use crate::bulk::invert3;
use crate::Error;

fn bad(what: &str, id: Id, message: &str) -> Error {
    Error::Write(format!("{what} {id}: {message}"))
}

fn flat(points: &[[f64; 2]; 4]) -> Vec<f64> {
    points.iter().flatten().copied().collect()
}

impl Writer<'_> {
    fn title(&mut self, kind: &str, id: Id, title: &str) {
        if !title.is_empty() {
            self.comment(&format!("Femap {kind} {id} : {title}"));
        }
    }

    pub(super) fn entities(&mut self) -> Result<(), Error> {
        let model = self.model;
        for cs in model.coord_systems.values() {
            self.title("Coordinate System", cs.id, &cs.title);
            let mut e = Entry::new(match cs.kind {
                CoordKind::Rectangular => "CORD2R",
                CoordKind::Cylindrical => "CORD2C",
                CoordKind::Spherical => "CORD2S",
            });
            e.id(cs.id)
                .opt_id(cs.ref_cs)
                .vector(cs.origin)
                .vector(cs.z_point)
                .vector(cs.xz_point);
            self.emit(&e)?;
        }
        for n in model.nodes.values() {
            let mut e = Entry::new("GRID");
            e.id(n.id)
                .opt_id(n.cs)
                .vector(n.xyz)
                .opt_id(n.out_cs)
                .dofs(n.permanent_spc);
            self.emit(&e)?;
        }
        for element in model.elements.values() {
            if self.traits.mystran_quirks
                && element.kind == ElementKind::Spring
                && element.nodes.len() == 1
            {
                self.warnings.add(
                    "MYSTRAN does not accept a grounded spring: tie it to a fully constrained grid",
                );
            }
            let e = element_entry(element, self.model.bush_data.get(&element.id))?;
            self.emit(&e)?;
        }
        for p in model.properties.values() {
            self.title("Property", p.id, &p.title);
            self.property(p)?;
        }
        for m in model.materials.values() {
            self.title("Material", m.id, &m.title);
            self.material(m)?;
        }
        let dynamic = self
            .plan
            .as_ref()
            .map(|p| p.dynamic_sets.clone())
            .unwrap_or_default();
        let planned = self.plan.is_some();
        for set in model.load_sets.values() {
            if set.loads.is_empty() {
                self.warnings.add("an empty load set was not written");
                continue;
            }
            self.title("Load Set", set.id, &set.title);
            for load in &set.loads {
                if dynamic.contains(&set.id)
                    && matches!(load, Load::Force { .. } | Load::Moment { .. })
                {
                    continue;
                }
                match self.load_entry(set.id, load) {
                    Some(e) => self.emit(&e)?,
                    // The heat solution writes them with their surfaces.
                    None if planned => {}
                    None => self
                        .warnings
                        .add("heat loads on faces are written only with a heat analysis"),
                }
            }
        }
        for c in model.load_combinations.values() {
            if dynamic.contains(&c.id) {
                continue;
            }
            self.title("Load Combination", c.id, &c.title);
            let mut e = Entry::new("LOAD");
            e.id(c.id).real(c.scale);
            for &(factor, set) in &c.terms {
                e.real(factor).id(set);
            }
            self.emit(&e)?;
        }
        for set in model.constraint_sets.values() {
            if set.spcs.is_empty() && set.equations.is_empty() {
                self.warnings.add("an empty constraint set was not written");
                continue;
            }
            self.title("Constraint Set", set.id, &set.title);
            self.constraints(set)?;
        }
        let added = self
            .plan
            .as_ref()
            .map(|p| p.spcs.clone())
            .unwrap_or_default();
        for (set, spc) in added {
            let mut e = Entry::new("SPC");
            e.id(set).id(spc.node).dofs(spc.dofs).real(spc.value);
            self.emit(&e)?;
        }
        Ok(())
    }

    fn constraints(&mut self, set: &ConstraintSet) -> Result<(), Error> {
        let mut i = 0;
        while i < set.spcs.len() {
            let first = &set.spcs[i];
            if first.value != 0.0 {
                let mut e = Entry::new("SPC");
                e.id(set.id)
                    .id(first.node)
                    .dofs(first.dofs)
                    .real(first.value);
                self.emit(&e)?;
                i += 1;
                continue;
            }
            // Neighbouring zero constraints on the same dofs share one SPC1.
            let mut e = Entry::new("SPC1");
            e.id(set.id).dofs(first.dofs);
            while let Some(s) = set
                .spcs
                .get(i)
                .filter(|s| s.value == 0.0 && s.dofs == first.dofs)
            {
                e.id(s.node);
                i += 1;
            }
            self.emit(&e)?;
        }
        for equation in &set.equations {
            let mut e = Entry::new("MPC");
            e.id(set.id);
            for (n, &(node, dof, coefficient)) in equation.terms.iter().enumerate() {
                // Two terms per line, between a blank first and last field.
                if n > 0 && n % 2 == 0 {
                    e.blanks(2);
                }
                e.id(node).push(F::I(i64::from(dof))).real(coefficient);
            }
            self.emit(&e)?;
        }
        Ok(())
    }

    fn load_entry(&self, sid: Id, load: &Load) -> Option<Entry> {
        Some(match load {
            Load::Force { node, cs, vector } | Load::Moment { node, cs, vector } => {
                let mut e = Entry::new(if matches!(load, Load::Force { .. }) {
                    "FORCE"
                } else {
                    "MOMENT"
                });
                e.id(sid).id(*node).id(*cs).real(1.0).vector(*vector);
                e
            }
            Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } => {
                if self.traits.pload2 && face.is_none() && direction.is_none() {
                    let mut e = Entry::new("PLOAD2");
                    e.id(sid).real(*pressure).id(*element);
                    return Some(e);
                }
                let mut e = Entry::new("PLOAD4");
                e.id(sid).id(*element).real(*pressure).blanks(3);
                match face {
                    Some((g1, g34)) => e.id(*g1).opt_id(*g34),
                    None => e.blanks(2),
                };
                if let Some((cs, v)) = direction {
                    e.id(*cs).vector(*v);
                }
                e
            }
            Load::Gravity { cs, accel } => {
                let mut e = Entry::new("GRAV");
                e.id(sid).id(*cs).real(1.0).vector(*accel);
                e
            }
            Load::NodalTemperature { node, temperature } => {
                let mut e = Entry::new("TEMP");
                e.id(sid).id(*node).real(*temperature);
                e
            }
            Load::DefaultTemperature { temperature } => {
                let mut e = Entry::new("TEMPD");
                e.id(sid).real(*temperature);
                e
            }
            Load::EnforcedDisplacement { node, dofs, value } => {
                let mut e = Entry::new("SPCD");
                e.id(sid).id(*node).dofs(*dofs).real(*value);
                e
            }
            Load::RotationalVelocity {
                node,
                cs,
                omega,
                axis,
            } => {
                let mut e = Entry::new("RFORCE");
                e.id(sid).opt_id(*node).id(*cs).real(*omega).vector(*axis);
                e
            }
            Load::HeatSource { node, power } => {
                let mut e = Entry::new("SLOAD");
                e.id(sid).id(*node).real(*power);
                e
            }
            // Heat temperatures are constraints; the rest belongs to faces.
            Load::HeatFlux { .. }
            | Load::Convection { .. }
            | Load::Radiation { .. }
            | Load::HeatGeneration { .. } => return None,
        })
    }

    /// PSOLID `IN` for MYSTRAN: required by Hexa8 / Penta6, refused by Tetra10.
    fn solid_integration(&mut self, pid: Id) -> Option<u32> {
        let order = self
            .opts
            .mystran_solid_in
            .filter(|_| self.traits.mystran_quirks)?;
        let used = |kinds: &[ElementKind]| {
            self.model
                .elements
                .values()
                .any(|e| e.pid == pid && kinds.contains(&e.kind))
        };
        if !used(&[ElementKind::Hexa8, ElementKind::Penta6]) {
            return None;
        }
        if used(&[ElementKind::Tetra10]) {
            self.warnings.add(
                "MYSTRAN needs separate PSOLIDs for 10-node tetra and 8-node hexa / 6-node penta",
            );
        }
        Some(order)
    }

    fn property(&mut self, p: &Property) -> Result<(), Error> {
        let e = match &p.data {
            PropertyData::Rod {
                mid,
                area,
                j,
                c,
                nsm,
            } => {
                let mut e = Entry::new("PROD");
                e.id(p.id)
                    .id(*mid)
                    .real(*area)
                    .real(*j)
                    .real_unless(*c, 0.0)
                    .real_unless(*nsm, 0.0);
                e
            }
            PropertyData::Bar {
                mid,
                section,
                k1,
                k2,
                shape,
            } => match shape {
                Some(shape) if self.traits.library_sections => {
                    if k1.is_some() || k2.is_some() {
                        self.warnings
                            .add("PBARL takes no shear factors: K1 / K2 not written");
                    }
                    library_entry("PBARL", p.id, *mid, shape, section.nsm)
                }
                _ => {
                    if shape.is_some() {
                        self.warnings
                            .add("PBARL is not available: PBAR written with the section constants");
                        if section.area == 0.0 {
                            self.warnings.add(
                                "a section shape without computed constants was written as zeros",
                            );
                        }
                    }
                    let mut e = Entry::new("PBAR");
                    e.id(p.id)
                        .id(*mid)
                        .reals(&[section.area, section.i1, section.i2, section.j]);
                    e.real_unless(section.nsm, 0.0).new_line();
                    e.reals_if_any(&flat(&section.stress_points));
                    if k1.is_some() || k2.is_some() || section.i12 != 0.0 {
                        e.new_line()
                            .maybe_real(*k1)
                            .maybe_real(*k2)
                            .real_unless(section.i12, 0.0);
                    }
                    e
                }
            },
            PropertyData::Beam {
                mid,
                a,
                b,
                k1,
                k2,
                shape,
            } => match shape {
                Some(shape) if self.traits.library_sections && b.is_none() => {
                    if k1.is_some() || k2.is_some() {
                        self.warnings
                            .add("PBEAML takes no shear factors: K1 / K2 not written");
                    }
                    library_entry("PBEAML", p.id, *mid, shape, a.nsm)
                }
                _ => {
                    if shape.is_some() {
                        self.warnings
                            .add("PBEAML not used: PBEAM written with the section constants");
                    }
                    let mut e = Entry::new("PBEAM");
                    let values = |s: &BarSection| [s.area, s.i1, s.i2, s.i12, s.j, s.nsm];
                    e.id(p.id).id(*mid).reals(&values(a)).new_line();
                    e.reals_if_any(&flat(&a.stress_points)).new_line();
                    if let Some(b) = b {
                        let points = flat(&b.stress_points);
                        let recover = points.iter().any(|&v| v != 0.0);
                        e.text(if recover { "YES" } else { "NO" })
                            .real(1.0)
                            .reals(&values(b))
                            .new_line();
                        if recover {
                            e.reals(&points).new_line();
                        }
                    }
                    e.real(k1.unwrap_or(0.0)).real(k2.unwrap_or(0.0));
                    e
                }
            },
            PropertyData::Shell {
                mid,
                thickness,
                mid_bend,
                bend_ratio,
                mid_shear,
                shear_ratio,
                nsm,
                z1,
                z2,
                mid_coupling,
            } => {
                let mut e = Entry::new("PSHELL");
                e.id(p.id)
                    .opt_id(*mid)
                    .real(*thickness)
                    .maybe_id(*mid_bend)
                    .real_unless(*bend_ratio, 1.0);
                e.maybe_id(*mid_shear)
                    .real_unless(*shear_ratio, 0.833333)
                    .real_unless(*nsm, 0.0);
                e.maybe_real(*z1).maybe_real(*z2).maybe_id(*mid_coupling);
                e
            }
            PropertyData::Laminate {
                plies,
                z0,
                nsm,
                allowable_shear,
                failure_theory,
                tref,
                ge,
                layup,
            } => {
                let mut e = Entry::new("PCOMP");
                e.id(p.id)
                    .maybe_real(*z0)
                    .real_unless(*nsm, 0.0)
                    .real_unless(*allowable_shear, 0.0);
                e.text(failure_theory)
                    .real_unless(*tref, 0.0)
                    .real_unless(*ge, 0.0)
                    .text(layup)
                    .new_line();
                for ply in plies {
                    e.id(ply.mid)
                        .real(ply.thickness)
                        .real(ply.angle)
                        .text(if ply.output { "YES" } else { "NO" });
                }
                e
            }
            PropertyData::Solid { mid, material_cs } => {
                let mut e = Entry::new("PSOLID");
                e.id(p.id).id(*mid).maybe_id(*material_cs);
                let own = self.model.solid_options.get(&p.id);
                let own = own.cloned().unwrap_or_default();
                let order = self.solid_integration(p.id);
                // MYSTRAN takes the integration order as a number.
                let written = match own.integration.to_ascii_uppercase().as_str() {
                    "TWO" if self.traits.mystran_quirks => "2".to_string(),
                    "THREE" if self.traits.mystran_quirks => "3".to_string(),
                    _ => own.integration.clone(),
                };
                let isop = self
                    .opts
                    .mystran_solid_isop
                    .as_deref()
                    .filter(|_| order.is_some())
                    .unwrap_or(&own.isop);
                if !own.is_blank() || !isop.is_empty() {
                    if written.is_empty() {
                        e.push(order.map_or(F::Blank, |o| F::I(i64::from(o))));
                    } else {
                        e.text(&written);
                    }
                    e.text(&own.stress).text(isop).text(&own.fctn);
                } else if let Some(order) = order {
                    e.push(F::I(i64::from(order)));
                }
                e
            }
            PropertyData::Shear {
                mid,
                thickness,
                nsm,
            } => {
                let mut e = Entry::new("PSHEAR");
                e.id(p.id).id(*mid).real(*thickness).real_unless(*nsm, 0.0);
                e
            }
            PropertyData::Spring { k, ge, s } => {
                let mut e = Entry::new("PELAS");
                e.id(p.id)
                    .real(*k)
                    .real_unless(*ge, 0.0)
                    .real_unless(*s, 0.0);
                e
            }
            PropertyData::Bush { k, b, ge } => {
                let mut e = Entry::new("PBUSH");
                e.id(p.id).text("K").reals(k).new_line();
                if b.iter().any(|&v| v != 0.0) {
                    e.blanks(1).text("B").reals(b).new_line();
                }
                if *ge != 0.0 {
                    e.blanks(1).text("GE").real(*ge);
                }
                e
            }
        };
        self.emit(&e)
    }

    fn material(&mut self, m: &Material) -> Result<(), Error> {
        let e = match &m.data {
            MaterialData::Isotropic {
                e: young,
                g,
                nu,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } => {
                if young.is_none() && g.is_none() {
                    return Err(bad("material", m.id, "neither E nor G is given"));
                }
                let mut e = Entry::new("MAT1");
                e.id(m.id).maybe_real(*young).maybe_real(*g).maybe_real(*nu);
                for v in [rho, alpha, tref, ge] {
                    e.real_unless(*v, 0.0);
                }
                e.new_line().reals_if_any(allowables);
                e
            }
            MaterialData::Orthotropic2d {
                e1,
                e2,
                nu12,
                g12,
                g1z,
                g2z,
                rho,
                alpha,
                tref,
                allowables,
                ge,
            } => {
                let mut e = Entry::new("MAT8");
                e.id(m.id).reals(&[*e1, *e2, *nu12, *g12]);
                e.real_unless(*g1z, 0.0)
                    .real_unless(*g2z, 0.0)
                    .real_unless(*rho, 0.0);
                e.new_line()
                    .reals_if_any(alpha)
                    .real_unless(*tref, 0.0)
                    .reals_if_any(allowables);
                e.new_line().real_unless(*ge, 0.0);
                e
            }
            MaterialData::Anisotropic2d {
                g,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } => {
                let mut e = Entry::new("MAT2");
                e.id(m.id).reals(g).real_unless(*rho, 0.0);
                e.new_line()
                    .reals_if_any(alpha)
                    .real_unless(*tref, 0.0)
                    .real_unless(*ge, 0.0);
                e.reals_if_any(allowables);
                e
            }
            MaterialData::Orthotropic3d {
                e: young,
                nu,
                g,
                rho,
                alpha,
                tref,
                ge,
            } => {
                let [e1, e2, e3] = *young;
                let compliance = [
                    [1.0 / e1, -nu[0] / e1, -nu[2] / e3],
                    [-nu[0] / e1, 1.0 / e2, -nu[1] / e2],
                    [-nu[2] / e3, -nu[1] / e2, 1.0 / e3],
                ];
                let c = invert3(compliance)
                    .filter(|c| c.iter().flatten().all(|v| v.is_finite()))
                    .ok_or_else(|| {
                        bad(
                            "material",
                            m.id,
                            "engineering constants give no stiffness matrix",
                        )
                    })?;
                let mut t = [0.0; 21];
                (t[0], t[1], t[2]) = (c[0][0], c[0][1], c[0][2]);
                (t[6], t[7], t[11]) = (c[1][1], c[1][2], c[2][2]);
                (t[15], t[18], t[20]) = (g[0], g[1], g[2]);
                let mut e = Entry::new("MAT9");
                e.id(m.id)
                    .reals(&t)
                    .real_unless(*rho, 0.0)
                    .reals_if_any(alpha)
                    .blanks(3);
                e.real_unless(*tref, 0.0).real_unless(*ge, 0.0);
                e
            }
        };
        self.emit(&e)?;
        if let Some(t) = &m.thermal {
            let mut e = Entry::new("MAT4");
            e.id(m.id).real(t.conductivity).real(t.specific_heat);
            self.emit(&e)?;
        }
        Ok(())
    }
}

fn library_entry(card: &'static str, pid: Id, mid: Id, shape: &SectionShape, nsm: f64) -> Entry {
    let mut e = Entry::new(card);
    e.id(pid)
        .id(mid)
        .text("MSCBML0")
        .text(&shape.kind)
        .new_line();
    e.reals(&shape.dims).real_unless(nsm, 0.0);
    e
}

fn element_entry(element: &Element, bush: Option<&BushData>) -> Result<Entry, Error> {
    use ElementKind as K;
    let id = element.id;
    let nodes = &element.nodes;
    let err = |message: &str| bad("element", id, message);
    let (name, count): (&'static str, (usize, usize)) = match element.kind {
        K::Rod => ("CROD", (2, 2)),
        K::Bar => ("CBAR", (2, 2)),
        K::Beam => ("CBEAM", (2, 2)),
        K::Spring => match element.extra {
            ElementExtra::Spring { k: Some(_), .. } => ("CELAS2", (1, 2)),
            ElementExtra::Spring { .. } => ("CELAS1", (1, 2)),
            _ => return Err(err("spring without spring data")),
        },
        K::Bush => ("CBUSH", (1, 2)),
        K::Mass => ("CONM2", (1, 1)),
        K::Tria3 => ("CTRIA3", (3, 3)),
        K::Quad4 => ("CQUAD4", (4, 4)),
        K::Tria6 => ("CTRIA6", (6, 6)),
        K::Quad8 => ("CQUAD8", (8, 8)),
        K::Shear => ("CSHEAR", (4, 4)),
        K::Tetra4 => ("CTETRA", (4, 4)),
        K::Tetra10 => ("CTETRA", (10, 10)),
        K::Penta6 => ("CPENTA", (6, 6)),
        K::Penta15 => ("CPENTA", (15, 15)),
        K::Hexa8 => ("CHEXA", (8, 8)),
        K::Hexa20 => ("CHEXA", (20, 20)),
        K::Rigid => ("RBE2", (2, usize::MAX)),
        K::Interp => ("RBE3", (2, usize::MAX)),
    };
    if nodes.len() < count.0 || nodes.len() > count.1 {
        return Err(err("wrong number of nodes"));
    }
    let pid = element.pid;
    let needs_pid = !matches!(element.kind, K::Mass | K::Rigid | K::Interp) && name != "CELAS2";
    if needs_pid && pid == 0 {
        return Err(err("no property"));
    }
    let mut e = Entry::new(name);
    e.id(id);
    match element.kind {
        K::Bar | K::Beam | K::Bush => {
            let ElementExtra::Line {
                orient,
                offset_a,
                offset_b,
                pins_a,
                pins_b,
            } = &element.extra
            else {
                return Err(err("line element without orientation data"));
            };
            e.id(pid)
                .opt_id(nodes[0])
                .opt_id(nodes.get(1).copied().unwrap_or(0));
            match orient {
                Orient::Node(n) => e.id(*n),
                Orient::Vector(v) if element.kind == K::Bush && *v == [0.0; 3] => &mut e,
                Orient::Vector(v) => e.vector(*v),
            };
            if let Some(data) = bush.filter(|_| element.kind == K::Bush) {
                // CID follows the three orientation fields, S starts the next line.
                while e.fields.len() < 7 {
                    e.blanks(1);
                }
                e.maybe_id(data.cid).new_line();
                e.maybe_real(data.s).maybe_id(data.ocid);
                if data.ocid.is_some() {
                    e.vector(data.offset);
                }
            }
            if element.kind != K::Bush {
                let offsets = [*offset_a, *offset_b].concat();
                if !pins_a.is_empty() || !pins_b.is_empty() || offsets.iter().any(|&v| v != 0.0) {
                    e.new_line()
                        .dofs(*pins_a)
                        .dofs(*pins_b)
                        .reals_if_any(&offsets);
                }
            }
        }
        K::Spring => {
            let ElementExtra::Spring {
                dof_a,
                dof_b,
                k,
                ge,
                s,
            } = element.extra
            else {
                return Err(err("spring without spring data"));
            };
            match k {
                Some(k) => e.real(k),
                None => e.id(pid),
            };
            e.id(nodes[0]).push(F::I(i64::from(dof_a)));
            match nodes.get(1) {
                Some(&g) => e.id(g).push(F::I(i64::from(dof_b))),
                None => e.blanks(2),
            };
            if k.is_some() {
                e.real_unless(ge, 0.0).real_unless(s, 0.0);
            }
        }
        K::Mass => {
            let ElementExtra::Mass {
                cs,
                mass,
                offset,
                inertia,
            } = element.extra
            else {
                return Err(err("mass without mass data"));
            };
            e.id(nodes[0]).id(cs).real(mass).vector(offset);
            e.new_line().reals_if_any(&inertia);
        }
        K::Tria3 | K::Quad4 | K::Tria6 | K::Quad8 => {
            let (angle, z_offset, thickness) = match &element.extra {
                ElementExtra::Shell {
                    material_angle,
                    z_offset,
                    corner_thickness,
                } => (material_angle.clone(), *z_offset, *corner_thickness),
                _ => (MaterialAngle::Theta(0.0), 0.0, None),
            };
            let angle = match angle {
                MaterialAngle::Theta(0.0) => F::Blank,
                MaterialAngle::Theta(t) => F::R(t),
                MaterialAngle::Cs(cs) => F::I(i64::from(cs)),
            };
            let z = if z_offset == 0.0 {
                F::Blank
            } else {
                F::R(z_offset)
            };
            let corners = element.kind.corner_count();
            // A blank corner means "as the property"; keep one value so an
            // all-zero set is still read back.
            let thick: Vec<F> = thickness.map_or_else(Vec::new, |t| {
                let all_zero = t.iter().all(|&v| v == 0.0);
                (0..corners)
                    .map(|i| {
                        if t[i] != 0.0 || all_zero {
                            F::R(t[i])
                        } else {
                            F::Blank
                        }
                    })
                    .collect()
            });
            e.id(pid);
            for &n in nodes {
                e.opt_id(n);
            }
            match element.kind {
                K::Tria3 | K::Quad4 => {
                    e.push(angle).push(z).new_line();
                    e.blanks(2);
                    e.fields.extend(thick);
                }
                K::Tria6 => {
                    e.push(angle).push(z);
                    e.fields.extend(thick);
                }
                _ => {
                    if thick.is_empty() {
                        e.blanks(4);
                    }
                    e.fields.extend(thick);
                    e.push(angle).push(z);
                }
            }
        }
        K::Rigid => {
            let (dofs, alpha) = match element.extra {
                ElementExtra::Rigid {
                    dependent_dofs,
                    alpha,
                } => (dependent_dofs, alpha),
                _ => (Dofs::ALL, 0.0),
            };
            e.id(nodes[0]).dofs(dofs);
            for &n in &nodes[1..] {
                e.id(n);
            }
            if alpha != 0.0 {
                e.real(alpha);
            }
        }
        K::Interp => {
            let ElementExtra::Interp { ref_dofs, terms } = &element.extra else {
                return Err(err("RBE3 without weight data"));
            };
            e.blanks(1).id(nodes[0]).dofs(*ref_dofs);
            for t in terms {
                e.real(t.weight).dofs(t.dofs);
                for &n in &t.nodes {
                    e.id(n);
                }
            }
        }
        _ => {
            e.id(pid);
            for &n in nodes {
                e.opt_id(n);
            }
        }
    }
    Ok(e)
}
