//! Nodes and elements one at a time or along a line.

use crate::vec::*;
use crate::{invalid, stations, Alloc, Geo, IdRules, MeshError, Report, Result};
use sf_model::topology::Shape;
use sf_model::*;
use std::collections::HashSet;

/// One node at `xyz` in system `cs`.
pub fn node(model: &mut Model, cs: Id, xyz: V3, out_cs: Id, rules: &IdRules) -> Result<Report> {
    let geo = Geo::new(model);
    geo.has_cs(cs)?;
    geo.has_cs(out_cs)?;
    if !xyz.iter().all(|v| v.is_finite()) {
        return invalid("the coordinates must be numbers");
    }
    let id = Alloc::new(&model.nodes, rules.node, "node").take(&model.nodes)?;
    model.nodes.insert(
        id,
        Node {
            id,
            cs,
            xyz,
            out_cs,
            permanent_spc: Dofs::NONE,
        },
    );
    Ok(Report {
        created_nodes: vec![id],
        ..Report::default()
    })
}

fn add_points(
    model: &mut Model,
    geo: &Geo,
    points: &[V3],
    cs: Id,
    out_cs: Id,
    rules: &IdRules,
) -> Result<Report> {
    let mut ids = Alloc::new(&model.nodes, rules.node, "node");
    ids.room(&model.nodes, points.len() as u64)?;
    let mut made = Vec::with_capacity(points.len());
    for &p in points {
        let id = ids.take(&model.nodes)?;
        made.push(Node {
            id,
            cs,
            xyz: geo.local_of(cs, p)?,
            out_cs,
            permanent_spc: Dofs::NONE,
        });
    }
    let mut report = Report::default();
    for n in made {
        report.created_nodes.push(n.id);
        model.nodes.insert(n.id, n);
    }
    Ok(report)
}

/// The interior nodes that divide the straight line between two nodes.
pub fn nodes_between(
    model: &mut Model,
    a: Id,
    b: Id,
    divisions: u32,
    bias: f64,
    rules: &IdRules,
) -> Result<Report> {
    let geo = Geo::new(model);
    let (pa, pb) = (geo.pos(model, a)?, geo.pos(model, b)?);
    if divisions < 2 {
        return invalid("two or more divisions are needed to create nodes in between");
    }
    if dist(pa, pb) == 0.0 {
        return Err(MeshError::Degenerate(format!(
            "nodes {a} and {b} are at the same place"
        )));
    }
    let at = stations(divisions, bias)?;
    let points: Vec<V3> = at
        .iter()
        .skip(1)
        .take(divisions as usize - 1)
        .map(|&t| lerp(pa, pb, t))
        .collect();
    let (cs, out) = model.nodes.get(&a).map_or((0, 0), |n| (n.cs, n.out_cs));
    // A straight line stays straight in a curved system only through basic.
    let cs = if model
        .coord_systems
        .get(&cs)
        .is_some_and(|c| c.kind != CoordKind::Rectangular)
    {
        0
    } else {
        cs
    };
    add_points(model, &geo, &points, cs, out, rules)
}

/// `count` nodes (both ends included) from `start` to `end`, given in system `cs`.
#[allow(clippy::too_many_arguments)]
pub fn nodes_on_line(
    model: &mut Model,
    cs: Id,
    start: V3,
    end: V3,
    count: u32,
    bias: f64,
    out_cs: Id,
    rules: &IdRules,
) -> Result<Report> {
    let geo = Geo::new(model);
    geo.has_cs(cs)?;
    geo.has_cs(out_cs)?;
    if count < 2 {
        return invalid("a line needs at least two nodes");
    }
    let (a, b) = (geo.to_basic(cs, start)?, geo.to_basic(cs, end)?);
    let length = dist(a, b);
    if !(length.is_finite() && length > 0.0) {
        return Err(MeshError::Degenerate(
            "the two ends of the line are at the same place".into(),
        ));
    }
    let at = stations(count - 1, bias)?;
    let points: Vec<V3> = at.iter().map(|&t| lerp(a, b, t)).collect();
    add_points(model, &geo, &points, cs, out_cs, rules)
}

/// Everything needed to make one element from picked nodes.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct NewElement {
    pub kind: ElementKind,
    pub pid: Id,
    /// Rigid: independent first. Interp: reference first.
    pub nodes: Vec<Id>,
    /// Orientation vector of bar, beam and bush elements (end A displacement system).
    pub orient: V3,
    /// Dependent (rigid) or reference (interpolation) degrees of freedom.
    pub dofs: Dofs,
    /// Mass of a mass element.
    pub mass: f64,
    /// Stiffness of a spring without a property.
    pub stiffness: f64,
    /// Degree of freedom of a spring, 1 to 6.
    pub spring_dof: u8,
}

impl Default for NewElement {
    fn default() -> Self {
        NewElement {
            kind: ElementKind::Quad4,
            pid: 0,
            nodes: Vec::new(),
            orient: [0.0, 0.0, 1.0],
            dofs: Dofs::ALL,
            mass: 1.0,
            stiffness: 0.0,
            spring_dof: 1,
        }
    }
}

/// Whether a property can be given to an element of this kind.
pub fn property_fits(kind: ElementKind, data: &PropertyData) -> bool {
    use ElementKind as K;
    use PropertyData as P;
    match data {
        P::Rod { .. } => kind == K::Rod,
        P::Bar { .. } => matches!(kind, K::Bar | K::Beam),
        P::Beam { .. } => kind == K::Beam,
        P::Shell { .. } | P::Laminate { .. } => {
            matches!(kind, K::Tria3 | K::Quad4 | K::Tria6 | K::Quad8)
        }
        P::Solid { .. } => kind.shape() == Shape::Solid,
        P::Shear { .. } => kind == K::Shear,
        P::Spring { .. } => kind == K::Spring,
        P::Bush { .. } => kind == K::Bush,
    }
}

/// The per-element data a new element of this kind starts with.
pub fn default_extra(kind: ElementKind, new: &NewElement) -> ElementExtra {
    use ElementKind as K;
    match kind {
        K::Bar | K::Beam | K::Bush => ElementExtra::Line {
            orient: Orient::Vector(new.orient),
            offset_a: [0.0; 3],
            offset_b: [0.0; 3],
            pins_a: Dofs::NONE,
            pins_b: Dofs::NONE,
        },
        K::Tria3 | K::Quad4 | K::Tria6 | K::Quad8 => ElementExtra::Shell {
            material_angle: MaterialAngle::Theta(0.0),
            z_offset: 0.0,
            corner_thickness: None,
        },
        K::Spring => ElementExtra::Spring {
            dof_a: new.spring_dof,
            dof_b: new.spring_dof,
            k: (new.pid == 0).then_some(new.stiffness),
            ge: 0.0,
            s: 0.0,
        },
        K::Mass => ElementExtra::Mass {
            cs: 0,
            mass: new.mass,
            offset: [0.0; 3],
            inertia: [0.0; 6],
        },
        K::Rigid => ElementExtra::Rigid {
            dependent_dofs: new.dofs,
            alpha: 0.0,
        },
        K::Interp => ElementExtra::Interp {
            ref_dofs: new.dofs,
            terms: vec![InterpTerm {
                weight: 1.0,
                dofs: Dofs::TRANSLATIONS,
                nodes: new.nodes.iter().skip(1).copied().collect(),
            }],
        },
        _ => ElementExtra::None,
    }
}

/// One element from picked nodes, checked before it is added.
pub fn element(model: &mut Model, new: &NewElement, rules: &IdRules) -> Result<Report> {
    use ElementKind as K;
    let kind = new.kind;
    let n = new.nodes.len();
    let fits = match kind.node_count() {
        Some(c) => n == c,
        None => match kind {
            K::Spring | K::Bush => n == 1 || n == 2,
            _ => n >= 2,
        },
    };
    if !fits {
        let wanted = kind
            .node_count()
            .map_or_else(|| "a different number of".to_string(), |c| c.to_string());
        return invalid(format!(
            "a {} element needs {wanted} nodes, {n} were given",
            kind.name()
        ));
    }
    let geo = Geo::new(model);
    let points = geo.points(model, &new.nodes)?;
    let mut seen = HashSet::new();
    if let Some(&twice) = new.nodes.iter().find(|i| !seen.insert(**i)) {
        return invalid(format!("node {twice} is used twice"));
    }
    if !(1..=6).contains(&new.spring_dof) {
        return invalid("the spring degree of freedom must be 1 to 6");
    }
    if !(new.mass.is_finite()
        && new.stiffness.is_finite()
        && new.orient.iter().all(|v| v.is_finite()))
    {
        return invalid("the element values must be numbers");
    }
    let mut report = Report::default();
    if new.pid != 0 {
        let p = model
            .properties
            .get(&new.pid)
            .ok_or(MeshError::Missing("property", new.pid))?;
        if !property_fits(kind, &p.data) {
            return invalid(format!(
                "property {} is not of a type a {} element can use",
                new.pid,
                kind.name()
            ));
        }
    } else if !matches!(kind, K::Mass | K::Rigid | K::Interp | K::Spring) {
        report.warn("The new element has no property yet.");
    }
    match kind.shape() {
        Shape::Surface | Shape::Solid => {
            let report_q = crate::quality::element_quality(kind, &points);
            if report_q.is_none_or(|q| q.jacobian.is_none_or(|j| j <= 0.0)) {
                return Err(MeshError::Degenerate(
                    "these nodes make a flat, twisted or inside-out element; check the pick order"
                        .into(),
                ));
            }
        }
        Shape::Line if matches!(kind, K::Rod | K::Bar | K::Beam) => {
            let (Some(&a), Some(&b)) = (points.first(), points.get(1)) else {
                return invalid("two nodes are needed");
            };
            let axis = unit(sub(b, a)).ok_or_else(|| {
                MeshError::Degenerate("the two end nodes are at the same place".into())
            })?;
            if kind != K::Rod {
                let out = new
                    .nodes
                    .first()
                    .and_then(|i| model.nodes.get(i))
                    .map_or(0, |n| n.out_cs);
                let v = geo
                    .frames
                    .vector_to_basic(out, a, new.orient)
                    .and_then(unit);
                if v.is_none_or(|v| norm(cross(v, axis)) < 1e-6) {
                    return Err(MeshError::Degenerate(
                        "the orientation vector is zero or along the element".into(),
                    ));
                }
            }
        }
        _ => {}
    }
    let id = Alloc::new(&model.elements, rules.element, "element").take(&model.elements)?;
    let e = Element {
        id,
        kind,
        pid: new.pid,
        nodes: new.nodes.clone(),
        extra: default_extra(kind, new),
    };
    model.elements.insert(id, e);
    report.created_elements.push(id);
    Ok(report)
}
