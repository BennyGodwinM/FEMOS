//! CAD files through Gmsh and its OpenCASCADE kernel. Stressfield does not own
//! the B-rep: it keeps what Gmsh reports (entities, tags, boxes and a surface
//! triangulation for display), and meshing runs again on the file itself.
//! Faces, edges and solids are known by their Gmsh tags.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use sf_model::{Id, Load, Model};

use crate::mesh::{
    add_element, add_group, mesh_args, msh_dimension, read_result, touching, write_file, Nodes,
};
use crate::{
    invalid, run_gmsh, Error, HealOptions, Line, Msh, Options, Report, RunRequest, RunSettings,
};

/// File name extensions handed to Gmsh as CAD. Anything else is refused:
/// merging a `.geo` file would run it as a script.
pub const CAD_EXTENSIONS: [&str; 6] = ["step", "stp", "iges", "igs", "brep", "brp"];

pub fn is_cad_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| CAD_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// An edge or point of the shape.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct CadEntity {
    pub bbox: [[f64; 3]; 2],
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct CadCurve {
    pub bbox: [[f64; 3]; 2],
    /// Drawn segments.
    pub segments: Vec<[[f64; 3]; 2]>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct CadSurface {
    pub bbox: [[f64; 3]; 2],
    pub curves: Vec<i64>,
    /// Gmsh's triangulation, for display and picking.
    pub triangles: Vec<[[f64; 3]; 3]>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct CadVolume {
    pub bbox: [[f64; 3]; 2],
    pub surfaces: Vec<i64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct CadShape {
    /// The CAD file the shape was read from.
    pub source: PathBuf,
    pub heal: HealOptions,
    pub points: BTreeMap<i64, CadEntity>,
    pub curves: BTreeMap<i64, CadCurve>,
    pub surfaces: BTreeMap<i64, CadSurface>,
    pub volumes: BTreeMap<i64, CadVolume>,
}

impl CadShape {
    /// Minimum and maximum corner of the whole shape.
    pub fn bbox(&self) -> [[f64; 3]; 2] {
        let mut out = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        let boxes = self
            .surfaces
            .values()
            .map(|s| s.bbox)
            .chain(self.curves.values().map(|c| c.bbox));
        for [low, high] in boxes {
            for k in 0..3 {
                out[0][k] = out[0][k].min(low[k]);
                out[1][k] = out[1][k].max(high[k]);
            }
        }
        if out[0][0] > out[1][0] {
            return [[0.0; 3]; 2];
        }
        out
    }

    /// The diagonal of that box.
    pub fn extent(&self) -> f64 {
        let [a, b] = self.bbox();
        sf_geom::vec::dist(a, b)
    }

    pub fn summary(&self) -> String {
        format!(
            "{} solid(s), {} surface(s), {} curve(s)",
            self.volumes.len(),
            self.surfaces.len(),
            self.curves.len()
        )
    }
}

/// The name the CAD file gets inside the job folder, so that no path of the
/// user's is ever written into a script.
fn input_name(source: &Path) -> Result<String, Error> {
    if !is_cad_file(source) {
        return invalid(format!(
            "{}: Gmsh reads CAD from STEP, IGES and BREP files",
            source.display()
        ));
    }
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    Ok(format!("input.{ext}"))
}

fn place(source: &Path, folder: &Path) -> Result<String, Error> {
    let name = input_name(source)?;
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::copy(source, folder.join(&name)).map(|_| ()))
        .map_err(|e| Error::Io(format!("{}: {e}", source.display())))?;
    Ok(name)
}

fn load_lines(input: &str, heal: &HealOptions) -> String {
    let mut s = String::from("// Written by Stressfield for Gmsh.\nSetFactory(\"OpenCASCADE\");\n");
    heal.script(&mut s);
    s.push_str(&format!("Merge \"{input}\";\n"));
    s
}

/// The script that reads a CAD file and triangulates it for display.
pub fn import_script(input: &str, heal: &HealOptions) -> String {
    let mut s = load_lines(input, heal);
    s.push_str("Mesh.SaveAll = 1;\nMesh.MeshSizeFromCurvature = 24;\nMesh.ElementOrder = 1;\n");
    s
}

fn triple(msh: &Msh, nodes: &[u64]) -> Option<[[f64; 3]; 3]> {
    let p = |i: usize| nodes.get(i).and_then(|n| msh.nodes.get(n)).copied();
    Some([p(0)?, p(1)?, p(2)?])
}

/// The shape out of the display mesh of [`import_script`].
pub fn shape_from_msh(msh: &Msh, source: &Path, heal: &HealOptions) -> Result<CadShape, Error> {
    let [points, curves, surfaces, volumes] = &msh.entities;
    let mut shape = CadShape {
        source: source.to_path_buf(),
        heal: heal.clone(),
        points: points
            .iter()
            .map(|(&t, e)| (t, CadEntity { bbox: e.bbox }))
            .collect(),
        curves: curves
            .iter()
            .map(|(&t, e)| {
                (
                    t,
                    CadCurve {
                        bbox: e.bbox,
                        segments: Vec::new(),
                    },
                )
            })
            .collect(),
        surfaces: surfaces
            .iter()
            .map(|(&t, e)| {
                (
                    t,
                    CadSurface {
                        bbox: e.bbox,
                        curves: e.boundary.clone(),
                        triangles: Vec::new(),
                    },
                )
            })
            .collect(),
        volumes: volumes
            .iter()
            .map(|(&t, e)| {
                (
                    t,
                    CadVolume {
                        bbox: e.bbox,
                        surfaces: e.boundary.clone(),
                    },
                )
            })
            .collect(),
    };
    for e in &msh.elements {
        match e.kind {
            1 => {
                let p = |i: usize| e.nodes.get(i).and_then(|n| msh.nodes.get(n)).copied();
                if let (Some(c), Some(a), Some(b)) = (shape.curves.get_mut(&e.entity), p(0), p(1)) {
                    c.segments.push([a, b]);
                }
            }
            2 => {
                if let (Some(s), Some(t)) =
                    (shape.surfaces.get_mut(&e.entity), triple(msh, &e.nodes))
                {
                    s.triangles.push(t);
                }
            }
            _ => {}
        }
    }
    if shape.surfaces.is_empty() && shape.curves.is_empty() {
        return invalid(format!(
            "Gmsh found no surfaces or curves in {}; see the job log",
            source.display()
        ));
    }
    Ok(shape)
}

/// Reads a CAD file through Gmsh, in `folder`.
pub fn run_cad_import(
    program: &Path,
    source: &Path,
    heal: &HealOptions,
    folder: &Path,
    settings: RunSettings,
    cancel: &AtomicBool,
    on_line: Line<'_>,
) -> Result<CadShape, Error> {
    let input = place(source, folder)?;
    write_file(folder, "import.geo", &import_script(&input, heal))?;
    let request = RunRequest {
        program: program.to_path_buf(),
        folder: folder.to_path_buf(),
        args: mesh_args("import.geo", 2, &Options::default()),
        settings,
    };
    run_gmsh(&request, cancel, on_line)?;
    shape_from_msh(&read_result(folder, "mesh.msh")?, source, heal)
}

/// How an imported shape is meshed.
#[derive(Clone, PartialEq, Debug)]
pub struct CadMesh {
    /// Element size where an entity has none of its own.
    pub size: f64,
    /// Sizes by (dimension, Gmsh tag): 1 curve, 2 surface, 3 solid.
    pub sizes: BTreeMap<(u8, i64), f64>,
    /// 2 for shells on the surfaces, 3 for solid elements.
    pub dimension: u8,
    pub quads: bool,
    pub pid: Id,
}

impl Default for CadMesh {
    fn default() -> Self {
        CadMesh {
            size: 1.0,
            sizes: BTreeMap::new(),
            dimension: 3,
            quads: false,
            pid: 0,
        }
    }
}

/// The script that meshes the CAD file, with a Physical group on every entity.
pub fn cad_mesh_script(
    shape: &CadShape,
    input: &str,
    request: &CadMesh,
    options: &Options,
) -> Result<String, Error> {
    if !(request.size > 0.0 && request.size.is_finite()) {
        return invalid("the element size must be above zero");
    }
    if request.dimension == 3 && shape.volumes.is_empty() {
        return invalid(
            "the CAD shape has no solid; turn on \"sew faces\" and \"make solids\" when importing, \
             or mesh its surfaces",
        );
    }
    let mut s = load_lines(input, &shape.heal);
    let solid = request.dimension == 3;
    options.script(&mut s, request.quads && !solid);
    // The global size, unless the options set a maximum of their own.
    if options.size_max.is_none() {
        s.push_str(&format!("Mesh.MeshSizeMax = {};\n", request.size));
    }
    // Coarsest first, so that the smallest size asked for wins at shared points.
    let mut sizes: Vec<(&(u8, i64), &f64)> = request
        .sizes
        .iter()
        .filter(|(_, v)| **v > 0.0 && v.is_finite())
        .collect();
    sizes.sort_by(|a, b| b.1.total_cmp(a.1));
    for (&(dim, tag), size) in sizes {
        let what = match dim {
            1 => "Curve",
            2 => "Surface",
            3 => "Volume",
            _ => continue,
        };
        s.push_str(&format!(
            "MeshSize{{PointsOf{{{what}{{{tag}}};}}}} = {size};\n"
        ));
    }
    let tags: Vec<i64> = if solid {
        shape.volumes.keys().copied().collect()
    } else {
        shape.surfaces.keys().copied().collect()
    };
    options.growth_field(&mut s, request.dimension, &tags, request.size);
    for &t in shape.points.keys() {
        s.push_str(&format!("Physical Point({t}) = {{{t}}};\n"));
    }
    for &t in shape.curves.keys() {
        s.push_str(&format!("Physical Curve({t}) = {{{t}}};\n"));
    }
    for &t in shape.surfaces.keys() {
        s.push_str(&format!("Physical Surface({t}) = {{{t}}};\n"));
    }
    if solid {
        for &t in shape.volumes.keys() {
            s.push_str(&format!("Physical Volume({t}) = {{{t}}};\n"));
        }
    }
    options.extra(&mut s);
    Ok(s)
}

/// Meshes the shape's CAD file, in `folder`.
#[allow(clippy::too_many_arguments)]
pub fn run_cad_mesh(
    program: &Path,
    shape: &CadShape,
    request: &CadMesh,
    options: &Options,
    folder: &Path,
    settings: RunSettings,
    cancel: &AtomicBool,
    on_line: Line<'_>,
) -> Result<(Msh, Vec<String>), Error> {
    let input = place(&shape.source, folder)?;
    write_file(
        folder,
        "model.geo",
        &cad_mesh_script(shape, &input, request, options)?,
    )?;
    let run = RunRequest {
        program: program.to_path_buf(),
        folder: folder.to_path_buf(),
        args: mesh_args("model.geo", request.dimension, options),
        settings,
    };
    let result = run_gmsh(&run, cancel, on_line)?;
    Ok((read_result(folder, "mesh.msh")?, result.warnings))
}

/// What one CAD mesh put into the model.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct CadMade {
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
    /// Gmsh surface tag to the group of its face nodes and elements.
    pub surfaces: BTreeMap<i64, Id>,
    pub curves: BTreeMap<i64, Id>,
    pub volumes: BTreeMap<i64, Id>,
    /// The record of the mesh run.
    pub record: Option<Id>,
}

/// Puts a CAD mesh into the model, with a group per face, edge and solid.
pub fn apply_cad(
    model: &mut Model,
    shape: &CadShape,
    msh: &Msh,
    request: &CadMesh,
    options: &Options,
    mesher: &str,
) -> Result<(CadMade, Report), Error> {
    let mut m = model.clone();
    let mut report = Report::default();
    let mut nodes = Nodes::new(msh);
    let file = shape
        .source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut owners: BTreeMap<i64, Vec<Id>> = BTreeMap::new();
    for e in &msh.elements {
        if msh_dimension(e.kind) == request.dimension {
            if let Some(id) =
                add_element(&mut m, msh, &mut nodes, e, request.pid, false, &mut report)?
            {
                owners.entry(e.physical).or_default().push(id);
            }
        }
    }
    if report.elements.is_empty() {
        return invalid("Gmsh made no elements the model can hold; see the job log");
    }
    let tagged = |dim: u8, tag: i64, nodes: &Nodes<'_>| -> BTreeSet<Id> {
        msh.elements
            .iter()
            .filter(|e| msh_dimension(e.kind) == dim && e.physical == tag)
            .flat_map(|e| e.nodes.iter().filter_map(|t| nodes.ids.get(t).copied()))
            .collect()
    };
    let mut made = CadMade::default();
    for &tag in shape.surfaces.keys() {
        let face = tagged(2, tag, &nodes);
        if face.is_empty() {
            continue;
        }
        let elements = match owners.get(&tag) {
            Some(own) if request.dimension == 2 => own.iter().copied().collect(),
            _ => touching(&m, &report.elements, &face),
        };
        let id = add_group(
            &mut m,
            format!("CAD surface {tag} ({file})"),
            face,
            elements,
        )?;
        made.surfaces.insert(tag, id);
    }
    for &tag in shape.curves.keys() {
        let line = tagged(1, tag, &nodes);
        if !line.is_empty() {
            let id = add_group(
                &mut m,
                format!("CAD curve {tag} ({file})"),
                line,
                BTreeSet::new(),
            )?;
            made.curves.insert(tag, id);
        }
    }
    if request.dimension == 3 {
        for (&tag, elements) in &owners {
            let id = add_group(
                &mut m,
                format!("CAD solid {tag} ({file})"),
                BTreeSet::new(),
                elements.iter().copied().collect(),
            )?;
            made.volumes.insert(tag, id);
        }
    }
    let record = add_group(
        &mut m,
        format!(
            "Mesh by {mesher} of {file} ({}, size {})",
            options.summary(),
            request.size
        ),
        BTreeSet::new(),
        report.elements.iter().copied().collect(),
    )?;
    made.record = Some(record);
    for (name, n) in &report.unsupported {
        report.warnings.push(format!(
            "{n} Gmsh element(s) of type \"{name}\" have no model element and were left out."
        ));
    }
    if request.pid == 0 {
        report
            .warnings
            .push("The new elements have no property yet.".into());
    }
    report.measure(&m);
    made.nodes = report.nodes.clone();
    made.elements = report.elements.clone();
    *model = m;
    Ok((made, report))
}

/// Removes a CAD mesh again, with the loads and constraints on its nodes and
/// elements and its groups.
pub fn remove_mesh(model: &mut Model, made: &CadMade) {
    let elements: BTreeSet<Id> = made.elements.iter().copied().collect();
    let mut nodes: BTreeSet<Id> = made.nodes.iter().copied().collect();
    for id in &elements {
        model.elements.remove(id);
    }
    // A node other elements have taken up since stays.
    for e in model.elements.values() {
        for n in &e.nodes {
            nodes.remove(n);
        }
    }
    for n in &nodes {
        model.nodes.remove(n);
    }
    for set in model.load_sets.values_mut() {
        set.loads.retain(|l| match l {
            Load::Pressure { element, .. } => !elements.contains(element),
            Load::Force { node, .. }
            | Load::Moment { node, .. }
            | Load::NodalTemperature { node, .. }
            | Load::EnforcedDisplacement { node, .. }
            | Load::RotationalVelocity { node, .. } => !nodes.contains(node),
            _ => true,
        });
    }
    for set in model.constraint_sets.values_mut() {
        set.spcs.retain(|s| !nodes.contains(&s.node));
    }
    let groups = made
        .surfaces
        .values()
        .chain(made.curves.values())
        .chain(made.volumes.values())
        .chain(&made.record);
    for id in groups {
        model.groups.remove(id);
    }
    for g in model.groups.values_mut() {
        g.nodes.retain(|n| !nodes.contains(n));
        g.elements.retain(|e| !elements.contains(e));
    }
}
