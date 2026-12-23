//! Meshing Stressfield geometry with Gmsh: script, run, and the result put
//! into the model with its geometry links.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use sf_geom::{CurveMesh, SolidFace, SolidMesh, SurfaceKind, SurfaceMesh};
use sf_mesh::quality::{self, Metric, Thresholds};
use sf_model::{Element, ElementExtra, Group, Id, Model, Node, V3};

use crate::faces::group_faces;
use crate::geo::{write_geo, Geo, GeoJob};
use crate::{
    convert, invalid, run_gmsh, type_name, Error, Line, Msh, MshElement, Options, RunRequest,
    RunSettings,
};

/// A job ready to run: the model it will change and the script.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// The model with the old meshes of the job's surfaces removed.
    pub model: Model,
    pub geo: Geo,
    pub job: GeoJob,
    pub options: Options,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Report {
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
    /// Elements made, by kind name.
    pub counts: BTreeMap<String, usize>,
    /// Gmsh elements the model has no kind for, by Gmsh's name.
    pub unsupported: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
    pub quality: Vec<(Metric, f64)>,
    /// Elements with a Jacobian that is not positive.
    pub inverted: usize,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut s = format!("{} node(s)", self.nodes.len());
        for (kind, n) in &self.counts {
            s.push_str(&format!(", {n} {kind}"));
        }
        s
    }

    pub fn quality_text(&self) -> String {
        self.quality
            .iter()
            .map(|(m, v)| format!("{} {v:.3}", m.label()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(crate) fn measure(&mut self, model: &Model) {
        let Ok(measured) = quality::check(model, Some(&self.elements), &Thresholds::default())
        else {
            return;
        };
        self.inverted = measured
            .values
            .iter()
            .filter(|(_, q)| q.jacobian.is_some_and(|j| j <= 0.0))
            .count();
        self.quality = Metric::ALL
            .iter()
            .filter_map(|&m| Some((m, measured.worst(m)?.1)))
            .collect();
        if self.inverted > 0 {
            self.warnings.push(format!(
                "{} element(s) have a Jacobian that is not positive.",
                self.inverted
            ));
        }
    }
}

/// Checks the request and writes the script. The model is not changed.
pub fn prepare(model: &Model, job: &GeoJob, options: &Options) -> Result<Prepared, Error> {
    let mut m = model.clone();
    let all = job
        .surfaces
        .iter()
        .chain(job.volumes.iter().flat_map(|v| &v.1));
    for &s in all.clone() {
        m.geometry.surface(s)?;
    }
    for (solid, _) in &job.volumes {
        sf_automesh::clear_solid(&mut m, *solid);
    }
    for &s in all {
        sf_automesh::clear_surface(&mut m, s);
    }
    let geo = write_geo(&m, job, options)?;
    Ok(Prepared {
        model: m,
        geo,
        job: job.clone(),
        options: options.clone(),
    })
}

/// Arguments of a meshing run on `script`, writing `mesh.msh`.
pub(crate) fn mesh_args(script: &str, dimension: u8, options: &Options) -> Vec<String> {
    let mut args: Vec<String> = [
        script,
        if dimension >= 3 { "-3" } else { "-2" },
        "-o",
        "mesh.msh",
        "-format",
        "msh41",
        "-nopopup",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(n) = options.threads {
        args.extend(["-nt".to_string(), n.to_string()]);
    }
    args
}

pub(crate) fn write_file(folder: &Path, name: &str, text: &str) -> Result<(), Error> {
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(folder.join(name), text))
        .map_err(|e| Error::Io(format!("{}: {e}", folder.join(name).display())))
}

pub(crate) fn read_result(folder: &Path, name: &str) -> Result<Msh, Error> {
    let path = folder.join(name);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        Error::Io(format!(
            "Gmsh's mesh {} could not be read: {e}",
            path.display()
        ))
    })?;
    crate::read_msh(&text)
}

/// Runs Gmsh on a prepared job in `folder` and reads the mesh.
pub fn run_prepared(
    prepared: &Prepared,
    program: &Path,
    folder: &Path,
    settings: RunSettings,
    cancel: &AtomicBool,
    on_line: Line<'_>,
) -> Result<(Msh, Vec<String>), Error> {
    write_file(folder, "model.geo", &prepared.geo.text)?;
    let request = RunRequest {
        program: program.to_path_buf(),
        folder: folder.to_path_buf(),
        args: mesh_args("model.geo", prepared.geo.dimension, &prepared.options),
        settings,
    };
    let result = run_gmsh(&request, cancel, on_line)?;
    Ok((read_result(folder, "mesh.msh")?, result.warnings))
}

fn next_id<T>(map: &BTreeMap<Id, T>) -> Result<Id, Error> {
    match map.keys().next_back() {
        None => Ok(1),
        Some(&k) => k
            .checked_add(1)
            .map_or_else(|| invalid("no ids are left"), Ok),
    }
}

/// Msh nodes turned into model nodes as elements ask for them.
pub(crate) struct Nodes<'a> {
    positions: &'a BTreeMap<u64, V3>,
    pub ids: BTreeMap<u64, Id>,
}

impl<'a> Nodes<'a> {
    pub fn new(msh: &'a Msh) -> Self {
        Nodes {
            positions: &msh.nodes,
            ids: BTreeMap::new(),
        }
    }

    pub fn id(&mut self, model: &mut Model, tag: u64, report: &mut Report) -> Result<Id, Error> {
        if let Some(&id) = self.ids.get(&tag) {
            return Ok(id);
        }
        let Some(&xyz) = self.positions.get(&tag) else {
            return invalid(format!("Gmsh's mesh lacks node {tag}"));
        };
        let id = next_id(&model.nodes)?;
        model.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
        report.nodes.push(id);
        self.ids.insert(tag, id);
        Ok(id)
    }
}

/// Adds one converted element; `None` (and counted) when the model has no
/// element of its type.
pub(crate) fn add_element(
    model: &mut Model,
    msh: &Msh,
    nodes: &mut Nodes<'_>,
    e: &MshElement,
    pid: Id,
    flip: bool,
    report: &mut Report,
) -> Result<Option<Id>, Error> {
    let Some(c) = convert(e.kind, &e.nodes, &msh.nodes, flip) else {
        *report.unsupported.entry(type_name(e.kind)).or_default() += 1;
        return Ok(None);
    };
    let ids: Vec<Id> = c
        .nodes
        .iter()
        .map(|&t| nodes.id(model, t, report))
        .collect::<Result<_, _>>()?;
    let id = next_id(&model.elements)?;
    model.elements.insert(
        id,
        Element {
            id,
            kind: c.kind,
            pid,
            nodes: ids,
            extra: ElementExtra::None,
        },
    );
    report.elements.push(id);
    *report.counts.entry(c.kind.name().to_string()).or_default() += 1;
    Ok(Some(id))
}

pub(crate) fn add_group(
    model: &mut Model,
    title: String,
    nodes: BTreeSet<Id>,
    elements: BTreeSet<Id>,
) -> Result<Id, Error> {
    // A group of the same title is replaced, so remeshing does not pile them up.
    let old = model
        .groups
        .values()
        .find(|g| g.title == title)
        .map(|g| g.id);
    let id = match old {
        Some(id) => id,
        None => next_id(&model.groups)?,
    };
    model.groups.insert(
        id,
        Group {
            id,
            title,
            nodes,
            elements,
        },
    );
    Ok(id)
}

/// The elements with a face (or, for shells, all nodes) among `nodes`.
pub(crate) fn touching(model: &Model, elements: &[Id], nodes: &BTreeSet<Id>) -> BTreeSet<Id> {
    elements
        .iter()
        .copied()
        .filter(|id| {
            model.elements.get(id).is_some_and(|e| {
                e.kind.face_rings().iter().any(|ring| {
                    ring.iter()
                        .all(|&i| e.nodes.get(i).is_some_and(|n| nodes.contains(n)))
                })
            })
        })
        .collect()
}

fn warn_unsupported(report: &mut Report) {
    for (name, n) in &report.unsupported {
        report.warnings.push(format!(
            "{n} Gmsh element(s) of type \"{name}\" have no model element and were left out."
        ));
    }
}

/// Positions of nodes that are already in the model, for matching.
struct Held {
    cell: f64,
    cells: BTreeMap<[i64; 3], Vec<(Id, V3)>>,
}

impl Held {
    fn key(&self, p: V3) -> [i64; 3] {
        p.map(|v| (v / self.cell).floor() as i64)
    }
    fn add(&mut self, id: Id, p: V3) {
        let k = self.key(p);
        self.cells.entry(k).or_default().push((id, p));
    }
    fn find(&self, p: V3) -> Option<Id> {
        let k = self.key(p);
        for d in 0..27 {
            let at = [k[0] + d % 3 - 1, k[1] + d / 3 % 3 - 1, k[2] + d / 9 - 1];
            for &(id, q) in self.cells.get(&at).into_iter().flatten() {
                if sf_geom::vec::dist(p, q) <= self.cell {
                    return Some(id);
                }
            }
        }
        None
    }
}

/// Puts the mesh of a prepared job into its model, with the geometry links.
/// `mesher` names the program and its version for the record.
pub fn apply(prepared: &Prepared, msh: &Msh, mesher: &str) -> Result<(Model, Report), Error> {
    let mut model = prepared.model.clone();
    let geo = &prepared.geo;
    let mut report = Report {
        warnings: geo.warnings.clone(),
        ..Report::default()
    };
    let solid = geo.dimension == 3;
    let mut nodes = Nodes::new(msh);

    // Nodes of neighbouring meshes on the same points and curves are shared.
    let extent = model.geometry.extent().max(f64::MIN_POSITIVE);
    let mut held = Held {
        cell: extent * 1e-6,
        cells: BTreeMap::new(),
    };
    let kept: Vec<Id> = geo
        .curves
        .iter()
        .filter_map(|c| model.geometry.mesh.curves.get(c))
        .flat_map(|c| c.nodes.iter().copied())
        .chain(
            geo.points
                .iter()
                .filter_map(|p| model.geometry.mesh.points.get(p).copied()),
        )
        .collect();
    for id in kept {
        if let Some(n) = model.nodes.get(&id) {
            held.add(id, n.xyz);
        }
    }

    // The msh nodes on each curve and point.
    let mut on_curve: BTreeMap<Id, BTreeSet<u64>> = BTreeMap::new();
    let mut on_point: BTreeMap<Id, u64> = BTreeMap::new();
    let used: BTreeSet<u64> = msh
        .elements
        .iter()
        .filter(|e| msh_dimension(e.kind) == geo.dimension)
        .flat_map(|e| e.nodes.iter().copied())
        .collect();
    for e in &msh.elements {
        let Ok(id) = Id::try_from(e.physical) else {
            continue;
        };
        match msh_dimension(e.kind) {
            1 if geo.curves.contains(&id) => {
                on_curve.entry(id).or_default().extend(&e.nodes);
            }
            0 if geo.points.contains(&id) => {
                if let Some(&n) = e.nodes.first() {
                    on_point.insert(id, n);
                }
            }
            _ => {}
        }
    }
    for &tag in &used {
        if let Some(id) = msh.nodes.get(&tag).and_then(|&p| held.find(p)) {
            nodes.ids.insert(tag, id);
        }
    }

    let normal = |s: Id| -> Option<V3> {
        matches!(
            prepared.model.geometry.surfaces.get(&s)?.kind,
            SurfaceKind::Plane { .. }
        )
        .then(|| prepared.model.geometry.surface_normal(s, 0.0, 0.0).ok())
        .flatten()
    };
    // Elements of the meshed dimension, by surface or solid.
    let mut made: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for e in &msh.elements {
        if msh_dimension(e.kind) != geo.dimension {
            continue;
        }
        let owner = Id::try_from(e.physical).unwrap_or(0);
        // Shells are turned to the plane's normal.
        let flip = !solid
            && normal(owner).is_some_and(|n| {
                let p: Vec<V3> = e
                    .nodes
                    .iter()
                    .filter_map(|t| msh.nodes.get(t).copied())
                    .take(3)
                    .collect();
                match p.as_slice() {
                    [a, b, c] => {
                        sf_geom::vec::dot(
                            sf_geom::vec::cross(
                                sf_geom::vec::sub(*b, *a),
                                sf_geom::vec::sub(*c, *a),
                            ),
                            n,
                        ) < 0.0
                    }
                    _ => false,
                }
            });
        if let Some(id) = add_element(
            &mut model,
            msh,
            &mut nodes,
            e,
            prepared.job.pid,
            flip,
            &mut report,
        )? {
            made.entry(owner).or_default().push(id);
        }
    }
    if report.elements.is_empty() {
        return invalid("Gmsh made no elements the model can hold; see the job log");
    }

    // Put curve and surface nodes exactly on the Stressfield geometry.
    let new: BTreeSet<Id> = report.nodes.iter().copied().collect();
    let mut placed: BTreeSet<Id> = BTreeSet::new();
    for (&curve, tags) in &on_curve {
        let shape = model.geometry.shape(curve)?;
        for id in tags.iter().filter_map(|t| nodes.ids.get(t)) {
            if new.contains(id) && placed.insert(*id) {
                if let Some(n) = model.nodes.get_mut(id) {
                    n.xyz = shape.closest(n.xyz).1;
                }
            }
        }
    }
    for (&surface, elements) in &made {
        if solid
            || matches!(
                model.geometry.surfaces.get(&surface).map(|s| &s.kind),
                Some(SurfaceKind::Plane { .. }) | None
            )
        {
            continue;
        }
        let ids: BTreeSet<Id> = elements
            .iter()
            .filter_map(|e| model.elements.get(e))
            .flat_map(|e| e.nodes.iter().copied())
            .filter(|n| new.contains(n) && !placed.contains(n))
            .collect();
        for id in ids {
            if let Some(n) = model.nodes.get(&id).map(|n| n.xyz) {
                let p = model.geometry.closest_on_surface(surface, n)?;
                if let Some(node) = model.nodes.get_mut(&id) {
                    node.xyz = p;
                }
                placed.insert(id);
            }
        }
    }

    // Links: points, then curves with their nodes in order.
    for (&point, tag) in &on_point {
        if let Some(&id) = nodes.ids.get(tag) {
            model.geometry.mesh.points.insert(point, id);
        }
    }
    for (&curve, tags) in &on_curve {
        if model.geometry.mesh.curves.contains_key(&curve) {
            continue;
        }
        let shape = model.geometry.shape(curve)?;
        let c = model.geometry.curve(curve)?;
        let closed = c.start == c.end;
        let start = model.geometry.mesh.points.get(&c.start).copied();
        let mut ordered: Vec<(f64, Id)> = tags
            .iter()
            .filter_map(|t| nodes.ids.get(t))
            .filter(|id| !(closed && Some(**id) == start))
            .filter_map(|id| Some((shape.closest(model.nodes.get(id)?.xyz).0, *id)))
            .collect();
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut list: Vec<Id> = ordered.into_iter().map(|x| x.1).collect();
        if closed {
            if let Some(s) = start {
                list.insert(0, s);
                list.push(s);
            }
        }
        if list.len() > 1 {
            model.geometry.mesh.curves.insert(
                curve,
                CurveMesh {
                    nodes: list,
                    elements: Vec::new(),
                },
            );
        }
    }

    if solid {
        let boundary: BTreeSet<Id> = geo
            .curves
            .iter()
            .filter_map(|c| model.geometry.mesh.curves.get(c))
            .flat_map(|c| c.nodes.iter().copied())
            .collect();
        // Faces of the solid elements on each surface, and groups of them.
        let mut claimed = boundary.clone();
        for &surface in &geo.surfaces {
            let face_nodes: BTreeSet<Id> = msh
                .elements
                .iter()
                .filter(|e| msh_dimension(e.kind) == 2 && e.physical == i64::from(surface))
                .flat_map(|e| e.nodes.iter().filter_map(|t| nodes.ids.get(t).copied()))
                .collect();
            if face_nodes.is_empty() {
                continue;
            }
            let elements = touching(&model, &report.elements, &face_nodes);
            let group = add_group(
                &mut model,
                format!("Gmsh surface {surface}"),
                face_nodes.clone(),
                elements,
            )?;
            let faces = group_faces(&model, group)
                .into_iter()
                .filter_map(|f| {
                    Some(SolidFace {
                        element: f.element,
                        face: u8::try_from(f.face).ok()?,
                    })
                })
                .collect();
            let inner = face_nodes
                .iter()
                .copied()
                .filter(|n| claimed.insert(*n))
                .collect();
            model.geometry.mesh.surfaces.insert(
                surface,
                SurfaceMesh {
                    nodes: inner,
                    elements: Vec::new(),
                    faces,
                },
            );
        }
        for (&volume, elements) in &made {
            let inner: Vec<Id> = elements
                .iter()
                .filter_map(|e| model.elements.get(e))
                .flat_map(|e| e.nodes.iter().copied())
                .filter(|n| claimed.insert(*n))
                .collect();
            if model.geometry.solids.contains_key(&volume) {
                model.geometry.mesh.solids.insert(
                    volume,
                    SolidMesh {
                        nodes: inner,
                        elements: elements.clone(),
                    },
                );
            }
            add_group(
                &mut model,
                format!("Gmsh solid {volume}"),
                BTreeSet::new(),
                elements.iter().copied().collect(),
            )?;
        }
    } else {
        let boundary: BTreeSet<Id> = geo
            .curves
            .iter()
            .filter_map(|c| model.geometry.mesh.curves.get(c))
            .flat_map(|c| c.nodes.iter().copied())
            .collect();
        let mut claimed = BTreeSet::new();
        for (&surface, elements) in &made {
            if !model.geometry.surfaces.contains_key(&surface) {
                report.warnings.push(format!(
                    "{} element(s) belong to no Stressfield surface (from extra .geo lines).",
                    elements.len()
                ));
                continue;
            }
            let inner: Vec<Id> = elements
                .iter()
                .filter_map(|e| model.elements.get(e))
                .flat_map(|e| e.nodes.iter().copied())
                .filter(|n| !boundary.contains(n) && claimed.insert(*n))
                .collect();
            model.geometry.mesh.surfaces.insert(
                surface,
                SurfaceMesh {
                    nodes: inner,
                    elements: elements.clone(),
                    faces: Vec::new(),
                },
            );
        }
        // Parabolic neighbours must share midside nodes along a kept curve.
        if prepared.options.parabolic
            && geo
                .curves
                .iter()
                .any(|c| prepared.model.geometry.mesh.curves.contains_key(c))
        {
            report.warnings.push(
                "A neighbouring mesh on a shared curve was kept; check that its midside nodes match (Modify > Convert)."
                    .into(),
            );
        }
    }
    let title = format!(
        "Mesh by {mesher} ({}, size {}, elements {}..{})",
        prepared.options.summary(),
        prepared.job.size,
        report.elements.first().copied().unwrap_or(0),
        report.elements.last().copied().unwrap_or(0),
    );
    add_group(
        &mut model,
        title,
        BTreeSet::new(),
        report.elements.iter().copied().collect(),
    )?;
    warn_unsupported(&mut report);
    if prepared.job.pid == 0 {
        report
            .warnings
            .push("The new elements have no property yet.".into());
    }
    report.measure(&model);
    Ok((model, report))
}

/// The dimension of a Gmsh element type.
pub(crate) fn msh_dimension(kind: u32) -> u8 {
    match kind {
        15 => 0,
        1 | 8 => 1,
        2 | 3 | 9 | 10 | 16 => 2,
        _ => 3,
    }
}

/// The whole job at once: script, run, result. The model changes only when
/// everything worked.
#[allow(clippy::too_many_arguments)]
pub fn mesh_model(
    model: &mut Model,
    job: &GeoJob,
    options: &Options,
    program: &Path,
    folder: &Path,
    mesher: &str,
    cancel: &AtomicBool,
    on_line: Line<'_>,
) -> Result<Report, Error> {
    let prepared = prepare(model, job, options)?;
    let (msh, warnings) = run_prepared(
        &prepared,
        program,
        folder,
        RunSettings::default(),
        cancel,
        on_line,
    )?;
    let (new, mut report) = apply(&prepared, &msh, mesher)?;
    report.warnings.extend(warnings);
    *model = new;
    Ok(report)
}
