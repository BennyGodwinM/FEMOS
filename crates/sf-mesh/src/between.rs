//! Mapped meshes: ruled shells between two lines of nodes, a surface from four
//! corners, a hexahedral block from eight.

use crate::create::property_fits;
use crate::quality::element_quality;
use crate::vec::*;
use crate::{invalid, stations, Alloc, Geo, IdRules, MeshError, Report, Result};
use sf_model::*;

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct BetweenOptions {
    /// Property of the new elements, 0 for none.
    pub pid: Id,
    /// Two triangles per cell instead of a quadrilateral.
    pub triangles: bool,
    /// Interpolate in this system's coordinates: in a cylindrical one, four
    /// corners at one radius give a curved surface.
    pub cs: Id,
    pub rules: IdRules,
    pub max_new: u64,
}

impl Default for BetweenOptions {
    fn default() -> Self {
        BetweenOptions {
            pid: 0,
            triangles: false,
            cs: 0,
            rules: IdRules::default(),
            max_new: 5_000_000,
        }
    }
}

fn check_property(model: &Model, pid: Id, kind: ElementKind, report: &mut Report) -> Result<()> {
    if pid == 0 {
        report.warn("The new elements have no property yet.");
        return Ok(());
    }
    let p = model
        .properties
        .get(&pid)
        .ok_or(MeshError::Missing("property", pid))?;
    if !property_fits(kind, &p.data) {
        return invalid(format!(
            "property {pid} is not of a type a {} element can use",
            kind.name()
        ));
    }
    Ok(())
}

fn limit(counts: &[u64], max: u64) -> Result<()> {
    let wanted = counts.iter().fold(1u64, |a, &b| a.saturating_mul(b));
    if wanted > max {
        Err(MeshError::TooLarge { wanted, limit: max })
    } else {
        Ok(())
    }
}

/// Interpolation coordinates of the corners, with angles unwrapped to run the
/// short way round from the first.
fn local_points(model: &Model, geo: &Geo, cs: Id, points: &[V3]) -> Result<Vec<V3>> {
    let kind = model
        .coord_systems
        .get(&cs)
        .map_or(CoordKind::Rectangular, |c| c.kind);
    let mut out: Vec<V3> = points
        .iter()
        .map(|&p| geo.local_of(cs, p))
        .collect::<Result<_>>()?;
    let angles: &[usize] = match kind {
        CoordKind::Rectangular => &[],
        CoordKind::Cylindrical => &[1],
        CoordKind::Spherical => &[1, 2],
    };
    let first = out.first().copied().unwrap_or([0.0; 3]);
    for p in &mut out {
        for &a in angles {
            while p[a] - first[a] > 180.0 {
                p[a] -= 360.0;
            }
            while p[a] - first[a] < -180.0 {
                p[a] += 360.0;
            }
        }
    }
    Ok(out)
}

fn shell(
    model: &Model,
    geo: &Geo,
    staged: &[Node],
    id: Id,
    pid: Id,
    nodes: Vec<Id>,
) -> Result<Element> {
    let kind = if nodes.len() == 3 {
        ElementKind::Tria3
    } else {
        ElementKind::Quad4
    };
    let points: Vec<V3> = nodes
        .iter()
        .map(|&n| position(model, geo, staged, n))
        .collect::<Result<_>>()?;
    if element_quality(kind, &points).is_none_or(|q| q.jacobian.is_none_or(|j| j <= 1e-9)) {
        return Err(MeshError::Degenerate(
            "the mesh would have flat or folded elements: check that the corners are in order and not in line".into(),
        ));
    }
    Ok(Element {
        id,
        kind,
        pid,
        nodes,
        extra: ElementExtra::Shell {
            material_angle: MaterialAngle::Theta(0.0),
            z_offset: 0.0,
            corner_thickness: None,
        },
    })
}

/// Position of an existing node or one staged for adding (ids rise in `staged`).
fn position(model: &Model, geo: &Geo, staged: &[Node], id: Id) -> Result<V3> {
    match staged.binary_search_by_key(&id, |n| n.id) {
        Ok(i) => match staged.get(i) {
            Some(n) => geo.to_basic(n.cs, n.xyz),
            None => Err(MeshError::Missing("node", id)),
        },
        Err(_) => geo.pos(model, id),
    }
}

/// The shared part of the surface meshes: nodes of an `(m+1) x (n+1)` grid are
/// given or made by `point`, then the cells are filled.
struct Sheet<'a> {
    m: usize,
    n: usize,
    given: &'a dyn Fn(usize, usize) -> Option<Id>,
    point: &'a dyn Fn(usize, usize) -> Result<V3>,
}

fn sheet(
    model: &mut Model,
    geo: &Geo,
    s: Sheet<'_>,
    opts: &BetweenOptions,
    mut report: Report,
) -> Result<Report> {
    let mut node_ids = Alloc::new(&model.nodes, opts.rules.node, "node");
    let mut element_ids = Alloc::new(&model.elements, opts.rules.element, "element");
    let cells = (s.m as u64) * (s.n as u64) * if opts.triangles { 2 } else { 1 };
    node_ids.room(&model.nodes, (s.m as u64 + 1) * (s.n as u64 + 1))?;
    element_ids.room(&model.elements, cells)?;
    let mut staged = Vec::new();
    let mut grid = Vec::with_capacity((s.m + 1) * (s.n + 1));
    for j in 0..=s.n {
        for i in 0..=s.m {
            match (s.given)(i, j) {
                Some(id) => grid.push(id),
                None => {
                    let id = node_ids.take(&model.nodes)?;
                    staged.push(Node {
                        id,
                        xyz: (s.point)(i, j)?,
                        ..Node::default()
                    });
                    grid.push(id);
                }
            }
        }
    }
    let at = |i: usize, j: usize| grid.get(j * (s.m + 1) + i).copied().unwrap_or(0);
    let mut elements = Vec::with_capacity(cells as usize);
    for j in 0..s.n {
        for i in 0..s.m {
            let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            if opts.triangles {
                for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    let id = element_ids.take(&model.elements)?;
                    elements.push(shell(model, geo, &staged, id, opts.pid, t.to_vec())?);
                }
            } else {
                let id = element_ids.take(&model.elements)?;
                elements.push(shell(model, geo, &staged, id, opts.pid, q.to_vec())?);
            }
        }
    }
    for n in staged {
        report.created_nodes.push(n.id);
        model.nodes.insert(n.id, n);
    }
    for e in elements {
        report.created_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    Ok(report)
}

/// Shells ruled between two lines of nodes of equal length, `across` cells wide.
/// The given nodes are used as the two edges.
pub fn ruled(
    model: &mut Model,
    a: &[Id],
    b: &[Id],
    across: u32,
    bias: f64,
    opts: &BetweenOptions,
) -> Result<Report> {
    if a.len() != b.len() || a.len() < 2 {
        return invalid(format!(
            "the two lines need the same number of nodes, at least two ({} and {} given)",
            a.len(),
            b.len()
        ));
    }
    let mut report = Report::default();
    let kind = if opts.triangles {
        ElementKind::Tria3
    } else {
        ElementKind::Quad4
    };
    check_property(model, opts.pid, kind, &mut report)?;
    limit(&[a.len() as u64, u64::from(across) + 1], opts.max_new)?;
    let geo = Geo::new(model);
    let (pa, pb) = (geo.points(model, a)?, geo.points(model, b)?);
    let t = stations(across, bias)?;
    let (m, n) = (a.len() - 1, across as usize);
    let given = |i: usize, j: usize| {
        if j == 0 {
            a.get(i).copied()
        } else if j == n {
            b.get(i).copied()
        } else {
            None
        }
    };
    let point = |i: usize, j: usize| match (pa.get(i), pb.get(i), t.get(j)) {
        (Some(&p), Some(&q), Some(&t)) => Ok(lerp(p, q, t)),
        _ => invalid("the node lines are inconsistent"),
    };
    sheet(
        model,
        &geo,
        Sheet {
            m,
            n,
            given: &given,
            point: &point,
        },
        opts,
        report,
    )
}

fn bilinear(c: &[V3], u: f64, v: f64) -> V3 {
    match c {
        [a, b, d, e] => lerp(lerp(*a, *b, u), lerp(*e, *d, u), v),
        _ => [0.0; 3],
    }
}

/// An `m` by `n` mesh bounded by four corner nodes given in order round the
/// surface. `bias` grades the divisions along edge 1-2 and edge 1-4.
pub fn mapped_surface(
    model: &mut Model,
    corners: [Id; 4],
    m: u32,
    n: u32,
    bias: [f64; 2],
    opts: &BetweenOptions,
) -> Result<Report> {
    let mut report = Report::default();
    let kind = if opts.triangles {
        ElementKind::Tria3
    } else {
        ElementKind::Quad4
    };
    check_property(model, opts.pid, kind, &mut report)?;
    limit(&[u64::from(m) + 1, u64::from(n) + 1], opts.max_new)?;
    let geo = Geo::new(model);
    geo.has_cs(opts.cs)?;
    let points = geo.points(model, &corners)?;
    let local = local_points(model, &geo, opts.cs, &points)?;
    let (u, v) = (stations(m, bias[0])?, stations(n, bias[1])?);
    let (m, n) = (m as usize, n as usize);
    let given = |i: usize, j: usize| match (i, j) {
        (0, 0) => Some(corners[0]),
        (x, 0) if x == m => Some(corners[1]),
        (x, y) if x == m && y == n => Some(corners[2]),
        (0, y) if y == n => Some(corners[3]),
        _ => None,
    };
    let point = |i: usize, j: usize| match (u.get(i), v.get(j)) {
        (Some(&u), Some(&v)) => geo.to_basic(opts.cs, bilinear(&local, u, v)),
        _ => invalid("the divisions are inconsistent"),
    };
    sheet(
        model,
        &geo,
        Sheet {
            m,
            n,
            given: &given,
            point: &point,
        },
        opts,
        report,
    )
}

/// An `m` by `n` by `k` block of hexahedra between eight corner nodes given as
/// for a Hexa8: one face in order, then the opposite face.
pub fn mapped_block(
    model: &mut Model,
    corners: [Id; 8],
    divisions: [u32; 3],
    bias: [f64; 3],
    opts: &BetweenOptions,
) -> Result<Report> {
    let mut report = Report::default();
    check_property(model, opts.pid, ElementKind::Hexa8, &mut report)?;
    let [m, n, k] = divisions;
    limit(
        &[u64::from(m) + 1, u64::from(n) + 1, u64::from(k) + 1],
        opts.max_new,
    )?;
    let geo = Geo::new(model);
    geo.has_cs(opts.cs)?;
    let points = geo.points(model, &corners)?;
    let local = local_points(model, &geo, opts.cs, &points)?;
    let (u, v, w) = (
        stations(m, bias[0])?,
        stations(n, bias[1])?,
        stations(k, bias[2])?,
    );
    let (m, n, k) = (m as usize, n as usize, k as usize);
    let ends = [0usize, 1, 2, 3, 4, 5, 6, 7].map(|c| {
        let i = if matches!(c % 4, 1 | 2) { m } else { 0 };
        let j = if matches!(c % 4, 2 | 3) { n } else { 0 };
        (i, j, if c >= 4 { k } else { 0 })
    });
    let mut node_ids = Alloc::new(&model.nodes, opts.rules.node, "node");
    let mut element_ids = Alloc::new(&model.elements, opts.rules.element, "element");
    node_ids.room(&model.nodes, ((m + 1) * (n + 1) * (k + 1)) as u64)?;
    element_ids.room(&model.elements, (m * n * k) as u64)?;
    let mut staged = Vec::new();
    let mut grid = Vec::with_capacity((m + 1) * (n + 1) * (k + 1));
    for l in 0..=k {
        for j in 0..=n {
            for i in 0..=m {
                if let Some(c) = ends.iter().position(|&e| e == (i, j, l)) {
                    grid.push(corners[c]);
                    continue;
                }
                let (Some(&u), Some(&v), Some(&w)) = (u.get(i), v.get(j), w.get(l)) else {
                    return invalid("the divisions are inconsistent");
                };
                let bottom = bilinear(local.get(..4).unwrap_or(&[]), u, v);
                let top = bilinear(local.get(4..).unwrap_or(&[]), u, v);
                let id = node_ids.take(&model.nodes)?;
                staged.push(Node {
                    id,
                    xyz: geo.to_basic(opts.cs, lerp(bottom, top, w))?,
                    ..Node::default()
                });
                grid.push(id);
            }
        }
    }
    let at = |i: usize, j: usize, l: usize| {
        grid.get((l * (n + 1) + j) * (m + 1) + i)
            .copied()
            .unwrap_or(0)
    };
    let mut elements = Vec::with_capacity(m * n * k);
    let mut mirrored = None;
    for l in 0..k {
        for j in 0..n {
            for i in 0..m {
                let q = |l| {
                    [
                        at(i, j, l),
                        at(i + 1, j, l),
                        at(i + 1, j + 1, l),
                        at(i, j + 1, l),
                    ]
                };
                let nodes: Vec<Id> = q(l).into_iter().chain(q(l + 1)).collect();
                let id = element_ids.take(&model.elements)?;
                let mut e = Element {
                    id,
                    kind: ElementKind::Hexa8,
                    pid: opts.pid,
                    nodes,
                    extra: ElementExtra::None,
                };
                let jacobian = |e: &Element| -> Result<f64> {
                    let p: Vec<V3> = e
                        .nodes
                        .iter()
                        .map(|&i| position(model, &geo, &staged, i))
                        .collect::<Result<_>>()?;
                    Ok(element_quality(ElementKind::Hexa8, &p)
                        .and_then(|q| q.jacobian)
                        .unwrap_or(0.0))
                };
                // Corners given the other way round are turned once for all.
                let turn = match mirrored {
                    Some(t) => t,
                    None => *mirrored.insert(jacobian(&e)? < 0.0),
                };
                if turn {
                    crate::topo::reorder(&mut e, crate::topo::mirrored_corners(ElementKind::Hexa8));
                }
                if jacobian(&e)? <= 1e-9 {
                    return Err(MeshError::Degenerate(
                        "the block would have flat or folded elements: check the corner order"
                            .into(),
                    ));
                }
                elements.push(e);
            }
        }
    }
    for n in staged {
        report.created_nodes.push(n.id);
        model.nodes.insert(n.id, n);
    }
    for e in elements {
        report.created_elements.push(e.id);
        model.elements.insert(e.id, e);
    }
    Ok(report)
}
