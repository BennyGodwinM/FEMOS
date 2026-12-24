//! The changes the entity editors make, each checked before it is applied and
//! applied as one undoable step.

use crate::document::Document;
use sf_model::coords::Frames;
use sf_model::*;

#[derive(Clone, PartialEq, Debug)]
// One is made per edit and applied at once; boxing the large ones buys nothing.
#[allow(clippy::large_enum_variant)]
pub enum EditOp {
    Node(Node),
    CoordSys(CoordSys),
    Element(Element),
    AddElement(Element),
    /// Load sets, loads, constraint sets, equations, groups and analyses.
    LoadSetTitle(Id, String),
    ConstraintSetTitle(Id, String),
    GroupTitle(Id, String),
    AddLoads(Id, Vec<Load>),
    SetLoad(Id, usize, Load),
    RemoveLoad(Id, usize),
    AddSpcs(Id, Vec<Spc>),
    SetSpc(Id, usize, Spc),
    RemoveSpc(Id, usize),
    AddEquation(Id, Equation),
    SetEquation(Id, usize, Equation),
    RemoveEquation(Id, usize),
    AddMembers {
        group: Id,
        elements: bool,
        ids: Vec<Id>,
    },
    RemoveMembers {
        group: Id,
        elements: bool,
        ids: Vec<Id>,
    },
    Analysis(Analysis),
    Material(Material),
    Property(Property),
    Combination(LoadCombination),
}

fn finite(values: &[f64], what: &str, out: &mut Vec<String>) {
    if values.iter().any(|v| !v.is_finite()) {
        out.push(format!("{what} must be a number"));
    }
}

fn need(ok: bool, what: &str, id: Id, out: &mut Vec<String>) {
    if !ok {
        out.push(format!("{what} {id} does not exist"));
    }
}

fn need_cs(m: &Model, cs: Id, out: &mut Vec<String>) {
    need(
        cs == 0 || m.coord_systems.contains_key(&cs),
        "coordinate system",
        cs,
        out,
    );
}

fn node_problems(m: &Model, n: &Node) -> Vec<String> {
    let mut out = Vec::new();
    finite(&n.xyz, "a coordinate", &mut out);
    need_cs(m, n.cs, &mut out);
    need_cs(m, n.out_cs, &mut out);
    out
}

fn coord_problems(m: &Model, c: &CoordSys) -> Vec<String> {
    let mut out = Vec::new();
    finite(
        &[c.origin, c.z_point, c.xz_point].concat(),
        "a definition point",
        &mut out,
    );
    need_cs(m, c.ref_cs, &mut out);
    if out.is_empty() {
        // Resolving the chain finds loops and points that define no axes.
        let mut trial = Model {
            coord_systems: m.coord_systems.clone(),
            ..Model::default()
        };
        trial.coord_systems.insert(c.id, c.clone());
        let (_, errors) = Frames::new(&trial);
        let before = Frames::new(&Model {
            coord_systems: m.coord_systems.clone(),
            ..Model::default()
        })
        .1;
        out.extend(
            errors
                .iter()
                .filter(|e| !before.contains(e))
                .map(|e| e.to_string()),
        );
    }
    out
}

/// The property types an element kind accepts; empty when it takes none.
pub fn accepts(kind: ElementKind, p: &PropertyData) -> bool {
    use ElementKind as E;
    use PropertyData as P;
    match kind {
        E::Rod => matches!(p, P::Rod { .. }),
        E::Bar => matches!(p, P::Bar { .. }),
        E::Beam => matches!(p, P::Beam { .. } | P::Bar { .. }),
        E::Spring => matches!(p, P::Spring { .. }),
        E::Bush => matches!(p, P::Bush { .. }),
        E::Tria3 | E::Quad4 | E::Tria6 | E::Quad8 => {
            matches!(p, P::Shell { .. } | P::Laminate { .. })
        }
        E::Shear => matches!(p, P::Shear { .. }),
        E::Tetra4 | E::Tetra10 | E::Penta6 | E::Penta15 | E::Hexa8 | E::Hexa20 => {
            matches!(p, P::Solid { .. })
        }
        E::Mass | E::Rigid | E::Interp => false,
    }
}

fn element_problems(m: &Model, e: &Element) -> Vec<String> {
    let mut out = Vec::new();
    let count = e.nodes.len();
    let (fewest, most) = match (e.kind.node_count(), e.kind) {
        (Some(n), _) => (n, n),
        (None, ElementKind::Spring | ElementKind::Bush) => (1, 2),
        (None, _) => (2, usize::MAX),
    };
    if count < fewest || count > most {
        out.push(match most {
            usize::MAX => format!("{} needs at least {fewest} nodes", e.kind.name()),
            _ if fewest == most => format!("{} needs {fewest} node(s), not {count}", e.kind.name()),
            _ => format!("{} needs {fewest} or {most} nodes", e.kind.name()),
        });
    }
    let mut seen = std::collections::BTreeSet::new();
    for &n in &e.nodes {
        need(m.nodes.contains_key(&n), "node", n, &mut out);
        // A rigid element may list a node in more than one term.
        if !seen.insert(n) && e.kind != ElementKind::Interp {
            out.push(format!("node {n} is listed twice"));
        }
    }
    if e.pid != 0 {
        match m.properties.get(&e.pid) {
            None => need(false, "property", e.pid, &mut out),
            Some(p) if !accepts(e.kind, &p.data) => out.push(format!(
                "property {} is not a property for a {} element",
                e.pid,
                e.kind.name()
            )),
            Some(_) => {}
        }
    }
    match &e.extra {
        ElementExtra::Line {
            orient,
            offset_a,
            offset_b,
            ..
        } => {
            finite(&[*offset_a, *offset_b].concat(), "an offset", &mut out);
            match orient {
                Orient::Vector(v) => finite(v, "the orientation vector", &mut out),
                Orient::Node(n) => need(m.nodes.contains_key(n), "orientation node", *n, &mut out),
            }
        }
        ElementExtra::Shell {
            material_angle,
            z_offset,
            corner_thickness,
        } => {
            finite(&[*z_offset], "the offset", &mut out);
            finite(
                &corner_thickness.map_or(vec![], |t| t.to_vec()),
                "a corner thickness",
                &mut out,
            );
            match material_angle {
                MaterialAngle::Theta(t) => finite(&[*t], "the material angle", &mut out),
                MaterialAngle::Cs(c) => need_cs(m, *c, &mut out),
            }
        }
        ElementExtra::Spring {
            dof_a,
            dof_b,
            k,
            ge,
            s,
        } => {
            if *dof_a > 6 || *dof_b > 6 {
                out.push("a spring degree of freedom is 0 to 6".into());
            }
            finite(&[k.unwrap_or(0.0), *ge, *s], "a spring value", &mut out);
        }
        ElementExtra::Mass {
            cs,
            mass,
            offset,
            inertia,
        } => {
            need_cs(m, *cs, &mut out);
            finite(&[*mass], "the mass", &mut out);
            finite(offset, "an offset", &mut out);
            finite(inertia, "an inertia", &mut out);
        }
        ElementExtra::Rigid { alpha, .. } => {
            finite(&[*alpha], "the expansion coefficient", &mut out)
        }
        ElementExtra::Interp { terms, .. } => finite(
            &terms.iter().map(|t| t.weight).collect::<Vec<_>>(),
            "a weight",
            &mut out,
        ),
        ElementExtra::None => {}
    }
    out
}

/// The face a surface heat load enters by: a face of a solid.
fn need_face(m: &Model, element: Id, face: Option<(Id, Id)>, out: &mut Vec<String>) {
    let Some(e) = m.elements.get(&element) else {
        need(false, "element", element, out);
        return;
    };
    match e.kind.shape() {
        topology::Shape::Solid => {}
        // The top or bottom surface of a shell needs no nodes.
        topology::Shape::Surface => return,
        _ => {
            out.push(format!("element {element} has no surface for a heat load"));
            return;
        }
    }
    match face {
        None => out.push(format!(
            "solid element {element} needs the two nodes that pick a face"
        )),
        Some((a, b)) => {
            for n in [a, b] {
                if !e.nodes.contains(&n) {
                    out.push(format!("node {n} is not on element {element}"));
                }
            }
        }
    }
}

pub fn load_problems(m: &Model, l: &Load) -> Vec<String> {
    let mut out = Vec::new();
    let node = |n: Id, out: &mut Vec<String>| need(m.nodes.contains_key(&n), "node", n, out);
    match l {
        Load::Force {
            node: n,
            cs,
            vector,
        }
        | Load::Moment {
            node: n,
            cs,
            vector,
        } => {
            node(*n, &mut out);
            need_cs(m, *cs, &mut out);
            finite(vector, "a component", &mut out);
        }
        Load::Pressure {
            element,
            pressure,
            face,
            direction,
        } => {
            finite(&[*pressure], "the pressure", &mut out);
            match m.elements.get(element) {
                None => need(false, "element", *element, &mut out),
                Some(e) => {
                    match e.kind.shape() {
                        topology::Shape::Surface => {}
                        topology::Shape::Solid => match face {
                            None => out.push(format!(
                                "solid element {element} needs the two nodes that pick a face"
                            )),
                            Some((a, b)) => {
                                for n in [a, b] {
                                    if !e.nodes.contains(n) {
                                        out.push(format!("node {n} is not on element {element}"));
                                    }
                                }
                            }
                        },
                        _ => out.push(format!("element {element} has no surface to press on")),
                    };
                }
            }
            if let Some((cs, v)) = direction {
                need_cs(m, *cs, &mut out);
                finite(v, "the direction", &mut out);
            }
        }
        Load::HeatSource { node: n, power } => {
            node(*n, &mut out);
            finite(&[*power], "the power", &mut out);
        }
        Load::HeatFlux {
            element,
            face,
            flux,
            ..
        } => {
            finite(&[*flux], "the flux", &mut out);
            need_face(m, *element, *face, &mut out);
        }
        Load::Convection {
            element,
            face,
            coefficient,
            ambient,
            function,
            ..
        } => {
            finite(&[*coefficient, *ambient], "a convection value", &mut out);
            need_face(m, *element, *face, &mut out);
            if let Some(f) = function {
                need(m.functions.contains_key(f), "function", *f, &mut out);
            }
        }
        Load::Radiation {
            element,
            face,
            emissivity,
            ambient,
            ..
        } => {
            finite(&[*emissivity, *ambient], "a radiation value", &mut out);
            if !(0.0..=1.0).contains(emissivity) {
                out.push("an emissivity is between 0 and 1".into());
            }
            need_face(m, *element, *face, &mut out);
        }
        Load::HeatGeneration { element, power } => {
            need(
                m.elements.contains_key(element),
                "element",
                *element,
                &mut out,
            );
            finite(&[*power], "the power per volume", &mut out);
        }
        Load::Gravity { cs, accel } => {
            need_cs(m, *cs, &mut out);
            finite(accel, "an acceleration", &mut out);
        }
        Load::NodalTemperature {
            node: n,
            temperature,
        } => {
            node(*n, &mut out);
            finite(&[*temperature], "the temperature", &mut out);
        }
        Load::DefaultTemperature { temperature } => {
            finite(&[*temperature], "the temperature", &mut out)
        }
        Load::EnforcedDisplacement {
            node: n,
            dofs,
            value,
        } => {
            node(*n, &mut out);
            finite(&[*value], "the value", &mut out);
            if dofs.is_empty() {
                out.push("tick at least one degree of freedom".into());
            }
        }
        Load::RotationalVelocity {
            node: n,
            cs,
            omega,
            axis,
        } => {
            // Node 0 is the origin of the basic system.
            if *n != 0 {
                node(*n, &mut out);
            }
            need_cs(m, *cs, &mut out);
            finite(&[*omega], "the speed", &mut out);
            finite(axis, "the axis", &mut out);
        }
    }
    out
}

pub fn spc_problems(m: &Model, s: &Spc) -> Vec<String> {
    let mut out = Vec::new();
    need(m.nodes.contains_key(&s.node), "node", s.node, &mut out);
    finite(&[s.value], "the enforced value", &mut out);
    if s.dofs.is_empty() {
        out.push("tick at least one degree of freedom".into());
    }
    out
}

pub fn equation_problems(m: &Model, e: &Equation) -> Vec<String> {
    let mut out = Vec::new();
    if e.terms.is_empty() {
        out.push("an equation needs at least one term".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for &(n, dof, c) in &e.terms {
        need(m.nodes.contains_key(&n), "node", n, &mut out);
        if !(1..=6).contains(&dof) {
            out.push("a degree of freedom is 1 to 6".into());
        }
        finite(&[c], "a coefficient", &mut out);
        if !seen.insert((n, dof)) {
            out.push(format!("node {n} dof {dof} appears twice"));
        }
    }
    if e.terms.first().is_some_and(|t| t.2 == 0.0) {
        out.push("the first (dependent) coefficient must not be zero".into());
    }
    out
}

fn analysis_problems(m: &Model, a: &Analysis) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for s in &a.subcases {
        if !ids.insert(s.id) {
            out.push(format!("subcase {} appears twice", s.id));
        }
        for set in [s.load_set, s.temperature_set].into_iter().flatten() {
            need(
                m.load_sets.contains_key(&set) || m.load_combinations.contains_key(&set),
                "load set",
                set,
                &mut out,
            );
        }
        for set in [s.constraint_set, s.mpc_set].into_iter().flatten() {
            need(
                m.constraint_sets.contains_key(&set),
                "constraint set",
                set,
                &mut out,
            );
        }
    }
    match &a.kind {
        AnalysisKind::Modes {
            f_min,
            f_max,
            count,
            ..
        } => {
            finite(
                &[f_min.unwrap_or(0.0), f_max.unwrap_or(0.0)],
                "a frequency",
                &mut out,
            );
            if let (Some(a), Some(b)) = (f_min, f_max) {
                if a >= b {
                    out.push("the lowest frequency must be below the highest".into());
                }
            }
            if *count == 0 && f_max.is_none() {
                out.push("ask for at least one mode, or give a highest frequency".into());
            }
        }
        AnalysisKind::Buckling { count: 0 } => {
            out.push("ask for at least one buckling mode".into())
        }
        AnalysisKind::FrequencyResponse {
            f_start,
            f_end,
            damping,
            ..
        } => {
            finite(
                &[*f_start, *f_end, *damping],
                "a frequency or damping value",
                &mut out,
            );
        }
        AnalysisKind::Transient {
            time_step, damping, ..
        } => {
            finite(
                &[*time_step, *damping],
                "the time step or damping",
                &mut out,
            );
        }
        _ => {}
    }
    out
}

fn material_problems(x: &Material) -> Vec<String> {
    let mut out = Vec::new();
    let values: Vec<f64> = match &x.data {
        MaterialData::Isotropic {
            e,
            g,
            nu,
            rho,
            alpha,
            tref,
            ge,
            allowables,
        } => [
            &[*e, *g, *nu].map(|v| v.unwrap_or(0.0))[..],
            &[*rho, *alpha, *tref, *ge],
            allowables,
        ]
        .concat(),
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
        } => [
            &[*e1, *e2, *nu12, *g12, *g1z, *g2z, *rho, *tref, *ge][..],
            alpha,
            allowables,
        ]
        .concat(),
        MaterialData::Anisotropic2d {
            g,
            rho,
            alpha,
            tref,
            ge,
            allowables,
        } => [&g[..], &[*rho, *tref, *ge], alpha, allowables].concat(),
        MaterialData::Orthotropic3d {
            e,
            nu,
            g,
            rho,
            alpha,
            tref,
            ge,
        } => [&e[..], nu, g, &[*rho, *tref, *ge], alpha].concat(),
    };
    finite(&values, "a material value", &mut out);
    if let Some(t) = &x.thermal {
        finite(
            &[t.conductivity, t.specific_heat],
            "a thermal value",
            &mut out,
        );
    }
    out
}

fn property_problems(m: &Model, p: &Property) -> Vec<String> {
    use PropertyData as P;
    let mut out = Vec::new();
    let section = |s: &BarSection| {
        [
            &[s.area, s.i1, s.i2, s.i12, s.j, s.nsm][..],
            s.stress_points.as_flattened(),
        ]
        .concat()
    };
    let factors = |a: &Option<f64>, b: &Option<f64>| [a.unwrap_or(0.0), b.unwrap_or(0.0)];
    let dims = |s: &Option<SectionShape>| s.as_ref().map_or(Vec::new(), |s| s.dims.clone());
    // Material 0 stands for "none".
    let mut materials = Vec::new();
    let values: Vec<f64> = match &p.data {
        P::Rod {
            mid,
            area,
            j,
            c,
            nsm,
        } => {
            materials.push(*mid);
            vec![*area, *j, *c, *nsm]
        }
        P::Bar {
            mid,
            section: s,
            k1,
            k2,
            shape,
        } => {
            materials.push(*mid);
            [&section(s)[..], &factors(k1, k2), &dims(shape)].concat()
        }
        P::Beam {
            mid,
            a,
            b,
            k1,
            k2,
            shape,
        } => {
            materials.push(*mid);
            [
                &section(a)[..],
                &b.as_ref().map_or(Vec::new(), section),
                &factors(k1, k2),
                &dims(shape),
            ]
            .concat()
        }
        P::Shell {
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
            materials.push(*mid);
            materials.extend([*mid_bend, *mid_shear, *mid_coupling].into_iter().flatten());
            vec![
                *thickness,
                *bend_ratio,
                *shear_ratio,
                *nsm,
                z1.unwrap_or(0.0),
                z2.unwrap_or(0.0),
            ]
        }
        P::Laminate {
            plies,
            z0,
            nsm,
            allowable_shear,
            tref,
            ge,
            ..
        } => {
            materials.extend(plies.iter().map(|p| p.mid));
            let mut v = vec![z0.unwrap_or(0.0), *nsm, *allowable_shear, *tref, *ge];
            v.extend(plies.iter().flat_map(|p| [p.thickness, p.angle]));
            v
        }
        P::Solid { mid, material_cs } => {
            materials.push(*mid);
            // -1 is Nastran's element coordinate system.
            if let Some(c) = material_cs.filter(|c| *c != Id::MAX) {
                need_cs(m, c, &mut out);
            }
            Vec::new()
        }
        P::Shear {
            mid,
            thickness,
            nsm,
        } => {
            materials.push(*mid);
            vec![*thickness, *nsm]
        }
        P::Spring { k, ge, s } => vec![*k, *ge, *s],
        P::Bush { k, b, ge } => [&k[..], b, &[*ge]].concat(),
    };
    for id in materials {
        need(
            id == 0 || m.materials.contains_key(&id),
            "material",
            id,
            &mut out,
        );
    }
    finite(&values, "a property value", &mut out);
    out
}

fn combination_problems(m: &Model, c: &LoadCombination) -> Vec<String> {
    let mut out = Vec::new();
    finite(&[c.scale], "the overall scale", &mut out);
    for &(factor, set) in &c.terms {
        finite(&[factor], "a scale factor", &mut out);
        need(m.load_sets.contains_key(&set), "load set", set, &mut out);
    }
    out
}

/// Problems of the new value that the old one did not already have, so that an
/// imported fault never blocks an unrelated edit.
fn newly(before: Vec<String>, after: Vec<String>) -> Result<(), String> {
    let fresh: Vec<String> = after.into_iter().filter(|p| !before.contains(p)).collect();
    if fresh.is_empty() {
        Ok(())
    } else {
        let mut unique = fresh;
        unique.dedup();
        Err(unique.join("; "))
    }
}

fn all<T>(items: &[T], problems: impl Fn(&T) -> Vec<String>) -> Result<(), String> {
    newly(Vec::new(), items.iter().flat_map(problems).collect())
}

/// Says why a change cannot be made.
pub fn check(m: &Model, op: &EditOp) -> Result<(), String> {
    use EditOp as O;
    let gone = |what: &str, id: Id| format!("{what} {id} no longer exists");
    match op {
        O::Node(n) => {
            let old = m.nodes.get(&n.id).ok_or_else(|| gone("Node", n.id))?;
            newly(node_problems(m, old), node_problems(m, n))
        }
        O::CoordSys(c) => {
            let old = m
                .coord_systems
                .get(&c.id)
                .ok_or_else(|| gone("Coordinate system", c.id))?;
            newly(coord_problems(m, old), coord_problems(m, c))
        }
        O::Element(e) => {
            let old = m.elements.get(&e.id).ok_or_else(|| gone("Element", e.id))?;
            newly(element_problems(m, old), element_problems(m, e))
        }
        O::AddElement(e) => {
            if e.id == 0 || m.elements.contains_key(&e.id) {
                return Err(format!("element id {} is not free", e.id));
            }
            newly(Vec::new(), element_problems(m, e))
        }
        O::LoadSetTitle(id, _) => m
            .load_sets
            .get(id)
            .map(drop)
            .ok_or_else(|| gone("Load set", *id)),
        O::ConstraintSetTitle(id, _) => m
            .constraint_sets
            .get(id)
            .map(drop)
            .ok_or_else(|| gone("Constraint set", *id)),
        O::GroupTitle(id, _) => m.groups.get(id).map(drop).ok_or_else(|| gone("Group", *id)),
        O::AddLoads(id, loads) => {
            m.load_sets.get(id).ok_or_else(|| gone("Load set", *id))?;
            if loads.is_empty() {
                return Err("there is nothing to put the load on".into());
            }
            all(loads, |l| load_problems(m, l))
        }
        O::SetLoad(id, at, l) => {
            let old = m
                .load_sets
                .get(id)
                .and_then(|s| s.loads.get(*at))
                .ok_or_else(|| gone("Load of set", *id))?;
            newly(load_problems(m, old), load_problems(m, l))
        }
        O::RemoveLoad(id, at) => m
            .load_sets
            .get(id)
            .and_then(|s| s.loads.get(*at))
            .map(drop)
            .ok_or_else(|| gone("Load of set", *id)),
        O::AddSpcs(id, spcs) => {
            m.constraint_sets
                .get(id)
                .ok_or_else(|| gone("Constraint set", *id))?;
            if spcs.is_empty() {
                return Err("there is nothing to constrain".into());
            }
            all(spcs, |s| spc_problems(m, s))
        }
        O::SetSpc(id, at, s) => {
            let old = m.constraint_sets.get(id).and_then(|c| c.spcs.get(*at));
            let old = old.ok_or_else(|| gone("Constraint of set", *id))?;
            newly(spc_problems(m, old), spc_problems(m, s))
        }
        O::RemoveSpc(id, at) => m
            .constraint_sets
            .get(id)
            .and_then(|c| c.spcs.get(*at))
            .map(drop)
            .ok_or_else(|| gone("Constraint of set", *id)),
        O::AddEquation(id, e) => {
            m.constraint_sets
                .get(id)
                .ok_or_else(|| gone("Constraint set", *id))?;
            newly(Vec::new(), equation_problems(m, e))
        }
        O::SetEquation(id, at, e) => {
            let old = m.constraint_sets.get(id).and_then(|c| c.equations.get(*at));
            let old = old.ok_or_else(|| gone("Equation of set", *id))?;
            newly(equation_problems(m, old), equation_problems(m, e))
        }
        O::RemoveEquation(id, at) => m
            .constraint_sets
            .get(id)
            .and_then(|c| c.equations.get(*at))
            .map(drop)
            .ok_or_else(|| gone("Equation of set", *id)),
        O::AddMembers {
            group,
            elements,
            ids,
        } => {
            m.groups.get(group).ok_or_else(|| gone("Group", *group))?;
            if ids.is_empty() {
                return Err("there is nothing to add".into());
            }
            let what = if *elements { "element" } else { "node" };
            let missing: Vec<String> = ids
                .iter()
                .filter(|i| {
                    if *elements {
                        !m.elements.contains_key(i)
                    } else {
                        !m.nodes.contains_key(i)
                    }
                })
                .take(8)
                .map(|i| format!("{what} {i} does not exist"))
                .collect();
            newly(Vec::new(), missing)
        }
        O::RemoveMembers { group, .. } => m
            .groups
            .get(group)
            .map(drop)
            .ok_or_else(|| gone("Group", *group)),
        O::Analysis(a) => {
            let old = m
                .analyses
                .get(&a.id)
                .ok_or_else(|| gone("Analysis", a.id))?;
            newly(analysis_problems(m, old), analysis_problems(m, a))
        }
        O::Material(x) => {
            let old = m
                .materials
                .get(&x.id)
                .ok_or_else(|| gone("Material", x.id))?;
            newly(material_problems(old), material_problems(x))
        }
        O::Property(x) => {
            let old = m
                .properties
                .get(&x.id)
                .ok_or_else(|| gone("Property", x.id))?;
            newly(property_problems(m, old), property_problems(m, x))
        }
        O::Combination(c) => {
            let old = m
                .load_combinations
                .get(&c.id)
                .ok_or_else(|| gone("Load combination", c.id))?;
            newly(combination_problems(m, old), combination_problems(m, c))
        }
    }
}

/// Makes a change that [`check`] accepted.
fn mutate(m: &mut Model, op: EditOp) {
    use EditOp as O;
    fn put<T>(list: &mut [T], at: usize, v: T) {
        if let Some(slot) = list.get_mut(at) {
            *slot = v;
        }
    }
    match op {
        O::Node(n) => {
            m.nodes.insert(n.id, n);
        }
        O::CoordSys(c) => {
            m.coord_systems.insert(c.id, c);
        }
        O::Element(e) | O::AddElement(e) => {
            m.elements.insert(e.id, e);
        }
        O::LoadSetTitle(id, t) => m
            .load_sets
            .get_mut(&id)
            .into_iter()
            .for_each(|s| s.title.clone_from(&t)),
        O::ConstraintSetTitle(id, t) => m
            .constraint_sets
            .get_mut(&id)
            .into_iter()
            .for_each(|s| s.title.clone_from(&t)),
        O::GroupTitle(id, t) => m
            .groups
            .get_mut(&id)
            .into_iter()
            .for_each(|s| s.title.clone_from(&t)),
        O::AddLoads(id, loads) => {
            if let Some(s) = m.load_sets.get_mut(&id) {
                s.loads.extend(loads);
            }
        }
        O::SetLoad(id, at, l) => m
            .load_sets
            .get_mut(&id)
            .into_iter()
            .for_each(|s| put(&mut s.loads, at, l.clone())),
        O::RemoveLoad(id, at) => {
            if let Some(s) = m.load_sets.get_mut(&id).filter(|s| at < s.loads.len()) {
                s.loads.remove(at);
            }
        }
        O::AddSpcs(id, spcs) => {
            if let Some(s) = m.constraint_sets.get_mut(&id) {
                s.spcs.extend(spcs);
            }
        }
        O::SetSpc(id, at, v) => m
            .constraint_sets
            .get_mut(&id)
            .into_iter()
            .for_each(|s| put(&mut s.spcs, at, v.clone())),
        O::RemoveSpc(id, at) => {
            if let Some(s) = m.constraint_sets.get_mut(&id).filter(|s| at < s.spcs.len()) {
                s.spcs.remove(at);
            }
        }
        O::AddEquation(id, e) => {
            if let Some(s) = m.constraint_sets.get_mut(&id) {
                s.equations.push(e);
            }
        }
        O::SetEquation(id, at, e) => m
            .constraint_sets
            .get_mut(&id)
            .into_iter()
            .for_each(|s| put(&mut s.equations, at, e.clone())),
        O::RemoveEquation(id, at) => {
            if let Some(s) = m
                .constraint_sets
                .get_mut(&id)
                .filter(|s| at < s.equations.len())
            {
                s.equations.remove(at);
            }
        }
        O::AddMembers {
            group,
            elements,
            ids,
        } => {
            if let Some(g) = m.groups.get_mut(&group) {
                if elements {
                    g.elements.extend(ids);
                } else {
                    g.nodes.extend(ids);
                }
            }
        }
        O::RemoveMembers {
            group,
            elements,
            ids,
        } => {
            if let Some(g) = m.groups.get_mut(&group) {
                let list = if elements {
                    &mut g.elements
                } else {
                    &mut g.nodes
                };
                for id in ids {
                    list.remove(&id);
                }
            }
        }
        O::Analysis(a) => {
            m.analyses.insert(a.id, a);
        }
        O::Material(x) => {
            m.materials.insert(x.id, x);
        }
        O::Property(x) => {
            m.properties.insert(x.id, x);
        }
        O::Combination(c) => {
            m.load_combinations.insert(c.id, c);
        }
    }
}

/// Checks a change and makes it as one undo step. `Ok(false)` when nothing
/// differed. `merge` joins the changes of one drag or one visit to a field.
pub fn apply(
    doc: &mut Document,
    label: &str,
    merge: Option<u64>,
    op: EditOp,
) -> Result<bool, String> {
    check(&doc.model, &op)?;
    Ok(doc.edit(label, merge, |m| mutate(m, op)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        let mut m = crate::demo::model();
        m.load_sets.insert(
            9,
            LoadSet {
                id: 9,
                title: "s".into(),
                loads: vec![],
            },
        );
        m.constraint_sets.insert(
            9,
            ConstraintSet {
                id: 9,
                title: "c".into(),
                ..Default::default()
            },
        );
        m.groups.insert(
            9,
            Group {
                id: 9,
                title: "g".into(),
                ..Default::default()
            },
        );
        Document::new(m, 50)
    }

    /// Applies, undoes and redoes, checking the model at each step.
    fn round_trip(doc: &mut Document, op: EditOp) {
        let before = doc.model.clone();
        assert_eq!(apply(doc, "test", None, op.clone()), Ok(true), "{op:?}");
        let after = doc.model.clone();
        assert_ne!(before, after);
        doc.undo();
        assert_eq!(doc.model, before, "{op:?}");
        doc.redo();
        assert_eq!(doc.model, after, "{op:?}");
    }

    fn refused(doc: &mut Document, op: EditOp, why: &str) {
        let before = doc.model.clone();
        let said = apply(doc, "test", None, op);
        assert!(
            said.as_ref().is_err_and(|e| e.contains(why)),
            "{said:?} should mention {why}"
        );
        assert_eq!(doc.model, before);
    }

    #[test]
    fn every_editor_change_applies_and_undoes() {
        let mut d = doc();
        let ids: Vec<Id> = d.model.nodes.keys().copied().take(4).collect();
        let (a, b) = (ids[0], ids[1]);
        let element = d
            .model
            .elements
            .values()
            .next()
            .cloned()
            .expect("demo elements");

        let mut n = d.model.nodes[&a].clone();
        n.xyz[2] = 3.0;
        n.permanent_spc = Dofs::ALL;
        round_trip(&mut d, EditOp::Node(n));
        let c = CoordSys {
            id: 77,
            title: "c".into(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [0.0; 3],
            z_point: [0.0, 0.0, 1.0],
            xz_point: [1.0, 0.0, 0.0],
        };
        d.edit("add", None, |m| {
            m.coord_systems.insert(77, c.clone());
        });
        round_trip(
            &mut d,
            EditOp::CoordSys(CoordSys {
                title: "renamed".into(),
                ..c
            }),
        );
        let mut e = element.clone();
        e.extra = ElementExtra::Shell {
            material_angle: MaterialAngle::Theta(30.0),
            z_offset: 1.0,
            corner_thickness: None,
        };
        round_trip(&mut d, EditOp::Element(e.clone()));
        round_trip(
            &mut d,
            EditOp::AddElement(Element {
                id: 9000,
                ..element
            }),
        );

        round_trip(&mut d, EditOp::LoadSetTitle(9, "loads".into()));
        let force = Load::Force {
            node: a,
            cs: 0,
            vector: [0.0, 0.0, -1.0],
        };
        round_trip(
            &mut d,
            EditOp::AddLoads(
                9,
                vec![
                    force,
                    Load::Gravity {
                        cs: 0,
                        accel: [0.0; 3],
                    },
                ],
            ),
        );
        round_trip(
            &mut d,
            EditOp::SetLoad(
                9,
                0,
                Load::NodalTemperature {
                    node: b,
                    temperature: 5.0,
                },
            ),
        );
        round_trip(&mut d, EditOp::RemoveLoad(9, 1));

        round_trip(&mut d, EditOp::ConstraintSetTitle(9, "fix".into()));
        round_trip(
            &mut d,
            EditOp::AddSpcs(
                9,
                vec![Spc {
                    node: a,
                    dofs: Dofs::ALL,
                    value: 0.0,
                }],
            ),
        );
        round_trip(
            &mut d,
            EditOp::SetSpc(
                9,
                0,
                Spc {
                    node: b,
                    dofs: Dofs::TRANSLATIONS,
                    value: 0.1,
                },
            ),
        );
        round_trip(&mut d, EditOp::RemoveSpc(9, 0));
        let eq = Equation {
            terms: vec![(a, 1, 1.0), (b, 1, -1.0)],
        };
        round_trip(&mut d, EditOp::AddEquation(9, eq.clone()));
        round_trip(
            &mut d,
            EditOp::SetEquation(
                9,
                0,
                Equation {
                    terms: vec![(a, 2, 1.0)],
                },
            ),
        );
        round_trip(&mut d, EditOp::RemoveEquation(9, 0));

        round_trip(&mut d, EditOp::GroupTitle(9, "tip".into()));
        round_trip(
            &mut d,
            EditOp::AddMembers {
                group: 9,
                elements: false,
                ids: vec![a, b],
            },
        );
        round_trip(
            &mut d,
            EditOp::RemoveMembers {
                group: 9,
                elements: false,
                ids: vec![a],
            },
        );

        let analysis = Analysis {
            id: 5,
            title: "a".into(),
            solver: "mystran".into(),
            kind: AnalysisKind::Static,
            subcases: vec![],
            outputs: Default::default(),
            params: Default::default(),
            extra_lines: vec![],
            solution: Default::default(),
            settings: Default::default(),
        };
        d.edit("add", None, |m| {
            m.analyses.insert(5, analysis.clone());
        });
        let subcase = Subcase {
            id: 1,
            load_set: Some(9),
            constraint_set: Some(9),
            ..Default::default()
        };
        round_trip(
            &mut d,
            EditOp::Analysis(Analysis {
                subcases: vec![subcase],
                ..analysis
            }),
        );
    }

    #[test]
    fn dangling_ids_and_bad_values_are_refused() {
        let mut d = doc();
        let a = *d.model.nodes.keys().next().expect("demo nodes");
        let element = d
            .model
            .elements
            .values()
            .next()
            .cloned()
            .expect("demo elements");

        let mut n = d.model.nodes[&a].clone();
        n.cs = 500;
        refused(&mut d, EditOp::Node(n.clone()), "coordinate system 500");
        n.cs = 0;
        n.xyz[0] = f64::NAN;
        refused(&mut d, EditOp::Node(n), "number");

        let mut e = element.clone();
        e.nodes[0] = 999_999;
        refused(&mut d, EditOp::Element(e), "node 999999 does not exist");
        let mut e = element.clone();
        e.nodes[0] = e.nodes[1];
        refused(&mut d, EditOp::Element(e), "twice");
        let mut e = element.clone();
        e.pid = 999;
        refused(&mut d, EditOp::Element(e), "property 999");
        let mut e = element.clone();
        e.nodes.pop();
        refused(&mut d, EditOp::Element(e), "needs 4");
        refused(&mut d, EditOp::AddElement(element.clone()), "not free");

        refused(&mut d, EditOp::AddLoads(9, vec![]), "nothing");
        refused(&mut d, EditOp::AddLoads(1234, vec![]), "no longer exists");
        let pressure = Load::Pressure {
            element: 424242,
            pressure: 1.0,
            face: None,
            direction: None,
        };
        refused(
            &mut d,
            EditOp::AddLoads(9, vec![pressure]),
            "element 424242",
        );
        refused(
            &mut d,
            EditOp::AddSpcs(
                9,
                vec![Spc {
                    node: a,
                    dofs: Dofs::NONE,
                    value: 0.0,
                }],
            ),
            "freedom",
        );
        refused(
            &mut d,
            EditOp::AddEquation(
                9,
                Equation {
                    terms: vec![(a, 7, 1.0)],
                },
            ),
            "1 to 6",
        );
        refused(
            &mut d,
            EditOp::AddMembers {
                group: 9,
                elements: true,
                ids: vec![424242],
            },
            "element 424242",
        );
        refused(
            &mut d,
            EditOp::SetLoad(9, 3, Load::DefaultTemperature { temperature: 1.0 }),
            "no longer",
        );
    }

    #[test]
    fn material_property_and_combination_edits_are_checked_and_undone() {
        let mut d = doc();
        let mut x = d
            .model
            .materials
            .values()
            .next()
            .cloned()
            .expect("demo materials");
        x.title = "renamed".into();
        round_trip(&mut d, EditOp::Material(x.clone()));
        x.thermal = Some(Thermal {
            conductivity: f64::INFINITY,
            specific_heat: 1.0,
        });
        refused(
            &mut d,
            EditOp::Material(x),
            "thermal value must be a number",
        );

        let p = d
            .model
            .properties
            .values()
            .next()
            .cloned()
            .expect("demo properties");
        let id = p.id;
        let shell = |mid, thickness| Property {
            data: crate::model_ops::PropKind::Rod.blank(mid),
            title: format!("{thickness}"),
            id,
        };
        round_trip(&mut d, EditOp::Property(shell(1, 2.0)));
        refused(
            &mut d,
            EditOp::Property(shell(4040, 2.0)),
            "material 4040 does not exist",
        );
        let mut bad = shell(1, 2.0);
        bad.data = PropertyData::Shear {
            mid: 1,
            thickness: f64::NAN,
            nsm: 0.0,
        };
        refused(&mut d, EditOp::Property(bad), "number");

        d.edit("add", None, |m| {
            m.load_combinations.insert(
                20,
                LoadCombination {
                    id: 20,
                    title: "c".into(),
                    scale: 1.0,
                    terms: vec![],
                },
            );
        });
        let mut c = d.model.load_combinations[&20].clone();
        c.terms = vec![(1.5, 1), (-1.0, 9)];
        round_trip(&mut d, EditOp::Combination(c.clone()));
        c.terms.push((1.0, 555));
        refused(
            &mut d,
            EditOp::Combination(c.clone()),
            "load set 555 does not exist",
        );
        c.terms.pop();
        c.scale = f64::NAN;
        refused(&mut d, EditOp::Combination(c), "scale must be a number");
    }

    #[test]
    fn a_fault_that_was_imported_does_not_block_other_edits() {
        let mut d = doc();
        let mut e = d
            .model
            .elements
            .values()
            .next()
            .cloned()
            .expect("demo elements");
        e.pid = 999;
        d.edit("break", None, |m| {
            m.elements.insert(e.id, e.clone());
        });
        e.nodes.rotate_left(1);
        assert_eq!(apply(&mut d, "turn", None, EditOp::Element(e)), Ok(true));
    }
}
