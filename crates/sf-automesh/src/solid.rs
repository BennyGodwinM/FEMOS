//! Meshing solids into the finite element model: shared curve nodes, a
//! watertight surface triangulation, tetrahedra inside it, and the links from
//! nodes, element faces and elements back to the geometry.

use crate::tet::{self, Progress, TetOptions, TetQuality};
use crate::{
    add_element, add_node, curve_nodes, drop_curve_mesh, invalid, next, remove_elements,
    remove_unheld, shared, to_id, Error, NodePosition, Options, Report, Result,
};
use sf_geom::param::{mesh_face, Face, Fill};
use sf_geom::vec::*;
use sf_geom::{SolidFace, SolidMesh};
use sf_model::{ElementExtra, ElementKind, Id, Model, V3};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What meshing solids did.
#[derive(Clone, Debug, Default)]
pub struct SolidReport {
    pub base: Report,
    pub quality: TetQuality,
    pub tetrahedra: usize,
    pub boundary_points_added: usize,
    /// Midside nodes left on the straight edge to keep an element valid.
    pub straight_edges: usize,
    /// Midside nodes moved onto curved geometry.
    pub curved_edges: usize,
}

impl SolidReport {
    pub fn summary(&self) -> String {
        let mut s = format!(
            "{} node(s), {} tetrahedra; dihedral angles {:.1} to {:.1} degrees, worst aspect {:.2}, {} under 10 degrees",
            self.base.nodes.len(),
            self.tetrahedra,
            self.quality.min_dihedral,
            self.quality.max_dihedral,
            self.quality.max_aspect,
            self.quality.slivers
        );
        if self.curved_edges + self.straight_edges > 0 {
            s.push_str(&format!(
                "; {} midside node(s) on curved geometry, {} kept straight",
                self.curved_edges, self.straight_edges
            ));
        }
        s
    }
}

/// Removes the volume mesh of a solid and the curve nodes nothing else needs.
pub fn clear_solid(model: &mut Model, solid: Id) {
    let Some(mesh) = model.geometry.mesh.solids.remove(&solid) else {
        return;
    };
    let gone: BTreeSet<Id> = mesh.elements.iter().copied().collect();
    remove_elements(model, &mesh.elements);
    let faces = model
        .geometry
        .solids
        .get(&solid)
        .map(|s| s.surfaces.clone())
        .unwrap_or_default();
    let mut nodes = mesh.nodes;
    for &s in &faces {
        let Some(m) = model.geometry.mesh.surfaces.get_mut(&s) else {
            continue;
        };
        m.faces.retain(|f| !gone.contains(&f.element));
        if m.faces.is_empty() && m.elements.is_empty() {
            nodes.extend(
                model
                    .geometry
                    .mesh
                    .surfaces
                    .remove(&s)
                    .map(|m| m.nodes)
                    .unwrap_or_default(),
            );
        }
    }
    remove_unheld(model, &nodes);
    for &s in &faces {
        for c in model.geometry.curves_of_surface(s) {
            let lines = model
                .geometry
                .mesh
                .curves
                .get(&c)
                .is_some_and(|m| !m.elements.is_empty());
            if !lines && !shared(model, c, None) {
                drop_curve_mesh(model, c);
            }
        }
    }
}

/// The size on a solid's surface.
fn size_on(model: &Model, solid: Id, surface: Id, o: &TetOptions) -> f64 {
    let g = &model.geometry;
    g.surfaces
        .get(&surface)
        .and_then(|s| s.mesh_size)
        .or_else(|| g.solids.get(&solid).and_then(|s| s.mesh_size))
        .unwrap_or(o.size)
}

/// Roughly how many tetrahedra the mesher would make.
pub fn estimate(model: &Model, solid: Id, o: &TetOptions) -> Result<usize> {
    let p = model.geometry.solid_properties(solid)?;
    let h = model
        .geometry
        .solid(solid)?
        .mesh_size
        .unwrap_or(o.size)
        .max(1e-30);
    Ok((12.0 * p.volume / (h * h * h)).min(1e12) as usize)
}

/// Meshes solids with tetrahedra. A solid already meshed is meshed again. On an
/// error the model is left as it was.
pub fn mesh_solids(
    model: &mut Model,
    solids: &[Id],
    o: &TetOptions,
    smoothing: u32,
    progress: Progress<'_>,
) -> Result<SolidReport> {
    if solids.is_empty() {
        return invalid("pick at least one solid");
    }
    let mut m = model.clone();
    for &s in solids {
        m.geometry.solid(s)?;
    }
    for &s in solids {
        clear_solid(&mut m, s);
    }
    let mut report = SolidReport::default();
    let mut made = Vec::new();
    let total = solids.len() as f32;
    for (k, &s) in solids.iter().enumerate() {
        let part =
            |f: f32, what: &str| progress((k as f32 + f) / total, &format!("Solid {s}: {what}"));
        mesh_one(&mut m, s, o, smoothing, &part, &mut report)?;
        made.push(s);
    }
    report.base.method = "tetrahedral";
    report.base.nodes.retain(|n| m.nodes.contains_key(n));
    if o.pid == 0 {
        report
            .base
            .warnings
            .push("The new elements have no property yet.".into());
    }
    *model = m;
    Ok(report)
}

fn mesh_one(
    m: &mut Model,
    solid: Id,
    o: &TetOptions,
    smoothing: u32,
    progress: Progress<'_>,
    report: &mut SolidReport,
) -> Result<()> {
    let surfaces = m.geometry.solid(solid)?.surfaces.clone();
    let named = |e: Error| match e {
        Error::Invalid(t) => Error::Invalid(format!("solid {solid}: {t}")),
        Error::Degenerate(t) => Error::Degenerate(format!("solid {solid}: {t}")),
        e => e,
    };
    let check = m.geometry.check_shell(&surfaces)?;
    if !check.closed() {
        return invalid(format!(
            "solid {solid} is not closed: {}",
            check.messages.join("; ")
        ));
    }
    if !progress(0.0, "meshing the surfaces") {
        return invalid("cancelled");
    }
    // Curves first: the finest size any face asks for.
    let mut curve_size: BTreeMap<Id, f64> = BTreeMap::new();
    for &s in &surfaces {
        if m.geometry
            .mesh
            .surfaces
            .get(&s)
            .is_some_and(|x| !x.elements.is_empty())
        {
            crate::clear_surface(m, s);
            report.base.warnings.push(format!(
                "Surface {s}: its shell mesh was removed to mesh solid {solid}."
            ));
        }
        let size = size_on(m, solid, s, o);
        if !(size > 0.0 && size.is_finite()) {
            return invalid(format!("surface {s}: the element size must be above zero"));
        }
        for c in m.geometry.curves_of_surface(s) {
            let e = curve_size.entry(c).or_insert(size);
            *e = e.min(size);
        }
    }
    let divide = Options {
        min_circle_divisions: o.min_circle_divisions,
        max_nodes: o.max_nodes,
        ..Options::default()
    };
    // Point index of each node, and node of each point.
    let mut point_of: HashMap<Id, u32> = HashMap::new();
    let mut nodes: Vec<Option<Id>> = Vec::new();
    let mut points: Vec<V3> = Vec::new();
    let mut curve_edge: HashMap<(u32, u32), Id> = HashMap::new();
    let mut chains: BTreeMap<Id, Vec<u32>> = BTreeMap::new();
    for (&c, &size) in &curve_size {
        let ids = curve_nodes(m, c, size, None, &divide, &mut report.base)?;
        let mut chain = Vec::with_capacity(ids.len());
        for n in ids {
            let at = m.node_position_of(n).ok_or(Error::Missing("node", n))?;
            let i = *point_of.entry(n).or_insert_with(|| {
                points.push(at);
                nodes.push(Some(n));
                (points.len() - 1) as u32
            });
            chain.push(i);
        }
        for w in chain.windows(2) {
            curve_edge.insert((w[0].min(w[1]), w[0].max(w[1])), c);
        }
        chains.insert(c, chain);
    }
    let mut triangles: Vec<([u32; 3], u32)> = Vec::new();
    for &s in &surfaces {
        let surface = m.geometry.surface(s)?;
        let loops: Vec<Vec<u32>> = surface
            .loops
            .iter()
            .map(|l| {
                let mut ids = Vec::new();
                for u in l {
                    let mut chain = chains.get(&u.curve).cloned().unwrap_or_default();
                    if u.reversed {
                        chain.reverse();
                    }
                    chain.pop();
                    ids.extend(chain);
                }
                ids
            })
            .collect();
        let fill = Fill::Size {
            size: size_on(m, solid, s, o),
            growth: o.growth,
            smoothing,
            max_points: o.max_nodes as usize,
        };
        let made = mesh_face(&m.geometry, s, &loops, &mut points, fill).map_err(named)?;
        triangles.extend(made.into_iter().map(|t| (t, s)));
        nodes.resize(points.len(), None);
    }
    // The tag of each point added by a surface.
    let mut on_surface: HashMap<u32, Id> = HashMap::new();
    for (t, s) in &triangles {
        for &v in t {
            if nodes[v as usize].is_none() {
                on_surface.insert(v, *s);
            }
        }
    }
    let surface_count = points.len();

    // Added boundary points go onto their curve or surface.
    let faces: BTreeMap<Id, Face> = surfaces
        .iter()
        .map(|&s| Ok((s, Face::new(&m.geometry, s)?)))
        .collect::<Result<_>>()?;
    let mut beside: HashMap<(u32, u32), Id> = HashMap::new();
    for (t, s) in &triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            beside.insert((a.min(b), a.max(b)), *s);
        }
    }
    let shapes: BTreeMap<Id, sf_geom::curve::Shape> = curve_size
        .keys()
        .map(|&c| Ok((c, m.geometry.shape(c)?)))
        .collect::<Result<_>>()?;
    // Edges made by splitting: (ends) -> curve, or surface; and what each split
    // point lies on.
    struct Added {
        curve_edge: HashMap<(u32, u32), Id>,
        beside: HashMap<(u32, u32), Id>,
        on: Vec<(Option<Id>, Id)>,
    }
    let added = RefCell::new(Added {
        curve_edge: curve_edge.clone(),
        beside,
        on: Vec::new(),
    });
    let next_split = std::cell::Cell::new(0u32);
    let snap = |ends: [u32; 2], middle: V3| -> V3 {
        let mut a = added.borrow_mut();
        let key = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        // The mesher numbers added points after its interior points; remember
        // them by the order in which they were asked for.
        let new = u32::MAX - next_split.get();
        next_split.set(next_split.get() + 1);
        if let Some(&c) = a.curve_edge.get(&key) {
            a.curve_edge.remove(&key);
            for e in ends {
                a.curve_edge.insert((e.min(new), e.max(new)), c);
            }
            let surface = a.beside.get(&key).copied().unwrap_or(0);
            a.on.push((Some(c), surface));
            return shapes.get(&c).map_or(middle, |s| s.closest(middle).1);
        }
        let surface = a.beside.get(&key).copied().unwrap_or(0);
        for e in ends {
            a.beside.insert((e.min(new), e.max(new)), surface);
        }
        a.on.push((None, surface));
        faces
            .get(&surface)
            .map_or(middle, |f| f.point(f.invert(middle, None)))
    };
    let out = tet::tetrahedralize(&points, &triangles, o, &snap, progress)
        .map_err(|e| Error::Invalid(format!("solid {solid}: {e}")))?;
    let added = added.into_inner();
    report.boundary_points_added += out.splits.len();
    report.base.warnings.extend(out.warnings.clone());

    // Nodes for the other points.
    let used: BTreeSet<u32> = out.tets.iter().flatten().copied().collect();
    let mut node_of: Vec<Id> = nodes.iter().map(|n| n.unwrap_or(0)).collect();
    node_of.resize(out.points.len(), 0);
    let mut inside = SolidMesh::default();
    let mut face_nodes: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    let split_on: HashMap<u32, (Option<Id>, Id)> = out
        .splits
        .iter()
        .map(|s| s.point)
        .zip(added.on.iter().copied())
        .collect();
    for v in 0..out.points.len() as u32 {
        if node_of[v as usize] != 0 || !used.contains(&v) {
            continue;
        }
        let id = add_node(m, out.points[v as usize], &mut report.base)?;
        node_of[v as usize] = id;
        if let Some(&(curve, surface)) = split_on.get(&v) {
            if curve.is_none() {
                face_nodes.entry(surface).or_default().push(id);
            }
        } else if (v as usize) < surface_count {
            let s = on_surface.get(&v).copied().unwrap_or(0);
            face_nodes.entry(s).or_default().push(id);
        } else {
            inside.nodes.push(id);
        }
    }
    // Split points on curves join the curve's list, between their ends.
    for split in &out.splits {
        let Some(&(Some(curve), _)) = split_on.get(&split.point) else {
            continue;
        };
        let (a, b) = (
            node_of[split.ends[0] as usize],
            node_of[split.ends[1] as usize],
        );
        if let Some(c) = m.geometry.mesh.curves.get_mut(&curve) {
            let at = c
                .nodes
                .windows(2)
                .position(|w| (w[0], w[1]) == (a, b) || (w[0], w[1]) == (b, a));
            if let Some(at) = at {
                c.nodes.insert(at + 1, node_of[split.point as usize]);
            }
        }
    }

    // Elements.
    let first = next(&m.elements)?;
    let mut face_at: HashMap<[u32; 3], Id> = HashMap::new();
    for (t, tag) in &out.boundary {
        let mut k = *t;
        k.sort_unstable();
        face_at.insert(k, *tag);
    }
    let mut solid_faces: BTreeMap<Id, Vec<SolidFace>> = BTreeMap::new();
    for (t, id) in out.tets.iter().zip(first..) {
        let element = to_id(id)?;
        let e = t.map(|v| node_of[v as usize]).to_vec();
        add_element(
            m,
            ElementKind::Tetra4,
            o.pid,
            e,
            ElementExtra::None,
            &mut report.base,
        )?;
        inside.elements.push(element);
        for (f, ring) in ElementKind::Tetra4.faces().iter().enumerate() {
            let mut k = [t[ring[0]], t[ring[1]], t[ring[2]]];
            k.sort_unstable();
            if let Some(&tag) = face_at.get(&k) {
                solid_faces.entry(tag).or_default().push(SolidFace {
                    element,
                    face: f as u8,
                });
            }
        }
    }
    report.tetrahedra += out.tets.len();
    let q = out.quality;
    if report.tetrahedra == out.tets.len() {
        report.quality = q;
    } else {
        report.quality.min_dihedral = report.quality.min_dihedral.min(q.min_dihedral);
        report.quality.max_dihedral = report.quality.max_dihedral.max(q.max_dihedral);
        report.quality.max_aspect = report.quality.max_aspect.max(q.max_aspect);
        report.quality.slivers += q.slivers;
    }
    for &s in &surfaces {
        let entry = m.geometry.mesh.surfaces.entry(s).or_default();
        entry.faces = solid_faces.remove(&s).unwrap_or_default();
        entry.nodes = face_nodes.remove(&s).unwrap_or_default();
    }

    if o.quadratic {
        if !progress(0.99, "adding midside nodes") {
            return invalid("cancelled");
        }
        // Edges of the boundary with what they lie on.
        let mut boundary: BTreeMap<(Id, Id), (Option<Id>, Id)> = BTreeMap::new();
        for (t, tag) in &out.boundary {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let key = (a.min(b), a.max(b));
                let (na, nb) = (node_of[a as usize], node_of[b as usize]);
                boundary.insert((na.min(nb), na.max(nb)), (None, *tag));
                if let Some(&c) = curve_edge.get(&key) {
                    boundary.insert((na.min(nb), na.max(nb)), (Some(c), *tag));
                }
            }
        }
        for (&c, mesh) in &m.geometry.mesh.curves {
            for w in mesh.nodes.windows(2) {
                if let Some(e) = boundary.get_mut(&(w[0].min(w[1]), w[0].max(w[1]))) {
                    e.0 = Some(c);
                }
            }
        }
        curve_midsides(
            m,
            &inside.elements,
            &boundary,
            &shapes,
            &faces,
            report,
            &mut inside.nodes,
        )?;
    }
    m.geometry.mesh.solids.insert(solid, inside);
    Ok(())
}

/// Ten-node elements, midside nodes moved onto curves and curved faces where
/// that leaves every element valid.
fn curve_midsides(
    m: &mut Model,
    elements: &[Id],
    boundary: &BTreeMap<(Id, Id), (Option<Id>, Id)>,
    shapes: &BTreeMap<Id, sf_geom::curve::Shape>,
    faces: &BTreeMap<Id, Face>,
    report: &mut SolidReport,
    interior: &mut Vec<Id>,
) -> Result<()> {
    let before = next(&m.nodes)?;
    let (_, promotion) =
        sf_mesh::refine::to_quadratic(m, Some(elements), &sf_mesh::IdRules::default())
            .map_err(|e| Error::Invalid(e.to_string()))?;
    let mut fresh = BTreeSet::new();
    for &(_, _, mid) in &promotion.edges {
        if u64::from(mid) >= before {
            fresh.insert(mid);
        }
    }
    interior.extend(fresh.iter().copied());
    report.base.nodes.extend(fresh.iter().copied());
    // Where each midside node on the boundary should go.
    let mut moves: BTreeMap<Id, (V3, V3)> = BTreeMap::new();
    for &(a, b, mid) in &promotion.edges {
        let Some(&(curve, surface)) = boundary.get(&(a.min(b), a.max(b))) else {
            continue;
        };
        let (Some(pa), Some(pb), Some(old)) = (
            m.node_position_of(a),
            m.node_position_of(b),
            m.node_position_of(mid),
        ) else {
            continue;
        };
        let target = match curve.and_then(|c| shapes.get(&c)) {
            Some(shape) => {
                // Half way along the arc, not the foot of the chord's middle.
                let (ta, tb) = (shape.closest(pa).0, shape.closest(pb).0);
                let mut t = (ta + tb) / 2.0;
                if (ta - tb).abs() > 0.5 && dist(shape.point(0.0), shape.point(1.0)) < 1e-9 {
                    t = (t + 0.5).fract();
                }
                shape.point(t)
            }
            None => match faces.get(&surface) {
                Some(f) => f.point(f.invert(old, None)),
                None => continue,
            },
        };
        if dist(target, old) > 1e-9 * dist(pa, pb) && dist(target, old) < 0.5 * dist(pa, pb) {
            moves.insert(mid, (old, target));
        }
    }
    let mut touching: HashMap<Id, Vec<Id>> = HashMap::new();
    for &e in elements {
        if let Some(el) = m.elements.get(&e) {
            for n in el.nodes.iter().filter(|n| moves.contains_key(n)) {
                touching.entry(*n).or_default().push(e);
            }
        }
    }
    for (&n, &(_, target)) in &moves {
        if let Some(node) = m.nodes.get_mut(&n) {
            node.xyz = target;
        }
    }
    // Put back whatever turns an element inside out; repeat as neighbours change.
    let mut straight = BTreeSet::new();
    loop {
        let mut back = BTreeSet::new();
        for list in touching.values() {
            for &e in list {
                let Some(el) = m.elements.get(&e) else {
                    continue;
                };
                let p: Vec<V3> = el
                    .nodes
                    .iter()
                    .filter_map(|&n| m.node_position_of(n))
                    .collect();
                let Ok(p) = <[V3; 10]>::try_from(p) else {
                    continue;
                };
                if !valid_tet10(&p) {
                    back.extend(
                        el.nodes
                            .iter()
                            .filter(|n| moves.contains_key(n) && !straight.contains(*n)),
                    );
                }
            }
        }
        if back.is_empty() {
            break;
        }
        for n in back {
            if let (Some(node), Some(&(old, _))) = (m.nodes.get_mut(&n), moves.get(&n)) {
                node.xyz = old;
                straight.insert(n);
            }
        }
    }
    report.curved_edges += moves.len() - straight.len();
    report.straight_edges += straight.len();
    if !straight.is_empty() {
        report.base.warnings.push(format!(
            "{} midside node(s) were left on straight edges to keep the elements valid.",
            straight.len()
        ));
    }
    Ok(())
}

/// Whether the Jacobian of a ten-node tetrahedron (Nastran node order) stays
/// clearly positive at its corners, edge middles and centre.
pub fn valid_tet10(p: &[V3; 10]) -> bool {
    const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
    let straight = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), sub(p[3], p[0]));
    if !(straight > 0.0) {
        return false;
    }
    let mut samples: Vec<[f64; 4]> = vec![[0.25; 4]];
    for i in 0..4 {
        let mut l = [0.0; 4];
        l[i] = 1.0;
        samples.push(l);
    }
    for [a, b] in EDGES {
        let mut l = [0.0; 4];
        l[a] = 0.5;
        l[b] = 0.5;
        samples.push(l);
    }
    // The four Gauss points of the second order rule.
    for i in 0..4 {
        let mut l = [0.138_196_601_125_010_5; 4];
        l[i] = 0.585_410_196_624_968_5;
        samples.push(l);
    }
    samples.iter().all(|l| {
        // d x / d L_i, then differences against L0.
        let mut d = [[0.0; 3]; 4];
        for i in 0..4 {
            d[i] = scale(p[i], 4.0 * l[i] - 1.0);
        }
        for (k, [a, b]) in EDGES.iter().enumerate() {
            d[*a] = add(d[*a], scale(p[4 + k], 4.0 * l[*b]));
            d[*b] = add(d[*b], scale(p[4 + k], 4.0 * l[*a]));
        }
        let j = dot(cross(sub(d[1], d[0]), sub(d[2], d[0])), sub(d[3], d[0]));
        j > 0.1 * straight
    })
}
