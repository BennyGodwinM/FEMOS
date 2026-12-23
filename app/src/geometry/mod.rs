//! Geometry: construction, sizing, automatic meshing and loads on geometry.
//! Every change is an [`Op`] applied to the model in one undo step; menus,
//! dialogs, the Meshing Toolbox and `--show` all go through [`run`].

pub mod form;
pub mod import;
pub mod settings;
pub mod shot;
pub mod view;

#[cfg(test)]
mod solid_tests;
#[cfg(test)]
mod tests;

use crate::entity::{EntityRef, Kind};
use crate::gfx::config::SelectMode;
use crate::state::AppState;
use settings::GeometrySettings;
use sf_automesh::{LineElement, Options, TetOptions};
use sf_model::sf_geom::build::Made;
use sf_model::sf_geom::transform::{Picked, Transform};
use sf_model::sf_geom::{GeoConstraint, GeoLoad, GeoLoadKind, Sizing, Target};
use sf_model::{Id, Model, V3};

pub use form::FormKind;

/// Which way geometry is picked for a list of ids.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum On {
    Point,
    Curve,
    Surface,
    Solid,
}

impl On {
    pub fn kind(self) -> Kind {
        match self {
            On::Point => Kind::Point,
            On::Curve => Kind::Curve,
            On::Surface => Kind::Surface,
            On::Solid => Kind::Solid,
        }
    }
    pub fn target(self, id: Id) -> Target {
        match self {
            On::Point => Target::Point(id),
            On::Curve => Target::Curve(id),
            // Loads go on surfaces; solids are refused before this.
            On::Surface | On::Solid => Target::Surface(id),
        }
    }
    pub fn label(self) -> &'static str {
        self.kind().label()
    }
}

/// One change to the model.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Op {
    /// Coordinates in coordinate system `cs`.
    Point {
        xyz: V3,
        cs: Id,
    },
    Line {
        a: Id,
        b: Id,
    },
    Arc {
        a: Id,
        mid: Id,
        b: Id,
    },
    ArcCenter {
        center: Id,
        a: Id,
        b: Id,
        normal: Option<V3>,
    },
    Circle {
        center: V3,
        normal: V3,
        radius: f64,
    },
    Spline(Vec<Id>),
    Rectangle {
        corner: V3,
        width: f64,
        height: f64,
        surface: bool,
    },
    Fillet {
        a: Id,
        b: Id,
        radius: f64,
    },
    Split {
        curve: Id,
        at: V3,
    },
    /// Points where two curves cross.
    Intersect {
        a: Id,
        b: Id,
    },
    Surface(Vec<Id>),
    Ruled {
        a: Id,
        b: Id,
    },
    Extrude {
        curve: Id,
        vector: V3,
    },
    Revolve {
        curve: Id,
        origin: V3,
        axis: V3,
        degrees: f64,
    },
    Transform {
        on: On,
        ids: Vec<Id>,
        transform: Transform,
        copy: bool,
    },
    Delete {
        on: On,
        ids: Vec<Id>,
    },
    SizeCurve {
        curves: Vec<Id>,
        sizing: Sizing,
    },
    SizeSurface {
        surfaces: Vec<Id>,
        size: Option<f64>,
    },
    MeshCurve {
        curves: Vec<Id>,
        element: LineElement,
        options: Options,
    },
    MeshSurface {
        surfaces: Vec<Id>,
        options: Options,
    },
    ClearMesh {
        on: On,
        ids: Vec<Id>,
    },
    Load {
        set: Id,
        on: On,
        ids: Vec<Id>,
        kind: GeoLoadKind,
    },
    Constraint {
        set: Id,
        on: On,
        ids: Vec<Id>,
        dofs: u8,
        value: f64,
    },
    /// Removes the loads and constraints on the geometry.
    Unload {
        on: On,
        ids: Vec<Id>,
    },
    SolidBox {
        corner: V3,
        size: V3,
    },
    SolidCylinder {
        base: V3,
        axis: V3,
        radius: f64,
        height: f64,
    },
    ExtrudeSolid {
        surface: Id,
        vector: V3,
    },
    RevolveSolid {
        surface: Id,
        origin: V3,
        axis: V3,
        degrees: f64,
    },
    SolidFromSurfaces(Vec<Id>),
    MeshSolid {
        solids: Vec<Id>,
        options: TetOptions,
        smoothing: u32,
    },
}

impl Op {
    pub fn label(&self) -> String {
        match self {
            Op::Point { .. } => "Create Point".into(),
            Op::Line { .. } => "Create Line".into(),
            Op::Arc { .. } | Op::ArcCenter { .. } => "Create Arc".into(),
            Op::Circle { .. } => "Create Circle".into(),
            Op::Spline(_) => "Create Spline".into(),
            Op::Rectangle { .. } => "Create Rectangle".into(),
            Op::Fillet { .. } => "Fillet Lines".into(),
            Op::Split { .. } => "Split Curve".into(),
            Op::Intersect { .. } => "Intersect Curves".into(),
            Op::Surface(_) => "Create Surface".into(),
            Op::Ruled { .. } => "Create Ruled Surface".into(),
            Op::Extrude { .. } => "Extrude Curve".into(),
            Op::Revolve { .. } => "Revolve Curve".into(),
            Op::Transform { on, copy, .. } => {
                format!("{} {}(s)", if *copy { "Copy" } else { "Move" }, on.label())
            }
            Op::Delete { on, .. } => format!("Delete {}(s)", on.label()),
            Op::SizeCurve { .. } => "Size on Curve".into(),
            Op::SizeSurface { .. } => "Size on Surface".into(),
            Op::MeshCurve { .. } => "Mesh Curve".into(),
            Op::MeshSurface { .. } => "Mesh Surface".into(),
            Op::ClearMesh { .. } => "Delete Mesh on Geometry".into(),
            Op::Load { on, .. } => format!("Load on {}", on.label()),
            Op::Constraint { on, .. } => format!("Constraint on {}", on.label()),
            Op::Unload { on, .. } => format!("Remove Loads on {}", on.label()),
            Op::SolidBox { .. } => "Create Box".into(),
            Op::SolidCylinder { .. } => "Create Cylinder".into(),
            Op::ExtrudeSolid { .. } => "Extrude Surface".into(),
            Op::RevolveSolid { .. } => "Revolve Surface".into(),
            Op::SolidFromSurfaces(_) => "Create Solid".into(),
            Op::MeshSolid { .. } => "Mesh Solid".into(),
        }
    }
}

/// What an operation did.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Outcome {
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    /// Geometry to leave selected.
    pub made: Vec<EntityRef>,
}

impl Outcome {
    fn say(text: impl Into<String>) -> Self {
        Outcome {
            lines: vec![text.into()],
            ..Outcome::default()
        }
    }

    fn created(made: &[(Kind, &[Id])]) -> Self {
        let mut out = Outcome::default();
        for (kind, ids) in made {
            if !ids.is_empty() {
                out.lines.push(format!(
                    "{} {} created.",
                    kind.label(),
                    crate::meshing::select::format(ids)
                ));
                out.made
                    .extend(ids.iter().map(|&i| EntityRef::new(*kind, i)));
            }
        }
        out
    }

    fn made(m: &Made) -> Self {
        Outcome::created(&[
            (Kind::Point, &m.points),
            (Kind::Curve, &m.curves),
            (Kind::Surface, &m.surfaces),
        ])
    }
}

fn picked(on: On, ids: &[Id]) -> Picked {
    let mut p = Picked::default();
    match on {
        On::Point => p.points = ids.to_vec(),
        On::Curve => p.curves = ids.to_vec(),
        On::Surface => p.surfaces = ids.to_vec(),
        On::Solid => p.solids = ids.to_vec(),
    }
    p
}

fn some(ids: &[Id], on: On) -> Result<(), String> {
    if ids.is_empty() {
        Err(format!("pick at least one {}", on.label().to_lowercase()))
    } else {
        Ok(())
    }
}

/// Applies `op` to `m`. On an error `m` may be part changed; [`run`] works on a
/// copy.
pub fn apply(m: &mut Model, op: &Op, cfg: &GeometrySettings) -> Result<Outcome, String> {
    let tol = cfg.tolerance;
    let text = |e: sf_automesh::Error| e.to_string();
    let frames = sf_model::coords::Frames::new(m).0;
    let g = &mut m.geometry;
    let curve = |id: Id| Outcome::created(&[(Kind::Curve, &[id])]);
    Ok(match op {
        Op::Point { xyz, cs } => {
            let at = if *cs == 0 {
                *xyz
            } else {
                frames
                    .point_to_basic(*cs, *xyz)
                    .ok_or_else(|| format!("coordinate system {cs} cannot be used"))?
            };
            let id = g.add_point(at).map_err(text)?;
            Outcome::created(&[(Kind::Point, &[id])])
        }
        Op::Line { a, b } => curve(g.add_line(*a, *b).map_err(text)?),
        Op::Arc { a, mid, b } => {
            let mid = g.point(*mid).map_err(text)?;
            curve(g.add_arc_3(*a, mid, *b).map_err(text)?)
        }
        Op::ArcCenter {
            center,
            a,
            b,
            normal,
        } => {
            let center = g.point(*center).map_err(text)?;
            curve(g.add_arc_center(center, *a, *b, *normal).map_err(text)?)
        }
        Op::Circle {
            center,
            normal,
            radius,
        } => curve(g.add_circle(*center, *normal, *radius).map_err(text)?),
        Op::Spline(points) => curve(g.add_spline(points).map_err(text)?),
        Op::Rectangle {
            corner,
            width,
            height,
            surface,
        } => Outcome::made(
            &g.add_rectangle(
                *corner,
                [*width, 0.0, 0.0],
                [0.0, *height, 0.0],
                *surface,
                tol,
            )
            .map_err(text)?,
        ),
        Op::Fillet { a, b, radius } => curve(g.fillet(*a, *b, *radius, tol).map_err(text)?),
        Op::Split { curve: c, at } => {
            let (new, point) = g.split_curve(*c, *at, tol).map_err(text)?;
            Outcome::created(&[(Kind::Point, &[point]), (Kind::Curve, &[new])])
        }
        Op::Intersect { a, b } => {
            let found = g.intersections(*a, *b, tol).map_err(text)?;
            if found.is_empty() {
                return Err("the curves do not cross".into());
            }
            let ids = found
                .into_iter()
                .map(|p| g.point_at(p, tol).map_err(text))
                .collect::<Result<Vec<_>, _>>()?;
            Outcome::created(&[(Kind::Point, &ids)])
        }
        Op::Surface(curves) => {
            some(curves, On::Curve)?;
            let id = g.add_planar_surface(curves, tol).map_err(text)?;
            Outcome::created(&[(Kind::Surface, &[id])])
        }
        Op::Ruled { a, b } => Outcome::made(&g.add_ruled(*a, *b, tol).map_err(text)?),
        Op::Extrude { curve: c, vector } => {
            Outcome::made(&g.extrude_curve(*c, *vector, tol).map_err(text)?)
        }
        Op::Revolve {
            curve: c,
            origin,
            axis,
            degrees,
        } => Outcome::made(
            &g.revolve_curve(*c, *origin, *axis, *degrees, tol)
                .map_err(text)?,
        ),
        Op::Transform {
            on,
            ids,
            transform,
            copy,
        } => {
            some(ids, *on)?;
            let what = picked(*on, ids);
            if *copy {
                let made = g.copy(&what, transform).map_err(text)?;
                Outcome::created(&[
                    (Kind::Point, &made.points),
                    (Kind::Curve, &made.curves),
                    (Kind::Surface, &made.surfaces),
                    (Kind::Solid, &made.solids),
                ])
            } else {
                let before = g.clone();
                g.transform(&what, transform).map_err(text)?;
                let moved = move_mesh(m, &before, transform);
                Outcome::say(format!("Moved; {moved} mesh node(s) moved with it."))
            }
        }
        Op::Delete { on, ids } => {
            some(ids, *on)?;
            if *on == On::Solid {
                delete_solids(m, ids)?;
                return Ok(Outcome::say(format!("{} solid(s) deleted.", ids.len())));
            }
            for &id in ids {
                match on {
                    On::Surface => sf_automesh::clear_surface(m, id),
                    On::Curve => sf_automesh::clear_curve(m, id),
                    On::Point | On::Solid => {}
                }
            }
            let what = picked(*on, ids);
            m.geometry
                .delete(&what.points, &what.curves, &what.surfaces, false)
                .map_err(text)?;
            Outcome::say(format!("{} {}(s) deleted.", ids.len(), on.label()))
        }
        Op::SizeCurve { curves, sizing } => {
            some(curves, On::Curve)?;
            if sizing.divisions == Some(0) {
                return Err("the divisions must be at least 1".into());
            }
            if sizing.size.is_some_and(|s| !(s > 0.0 && s.is_finite())) {
                return Err("the element size must be above zero".into());
            }
            if !(sizing.bias > 0.0 && sizing.bias.is_finite()) {
                return Err("the bias must be above zero".into());
            }
            for id in curves {
                g.curves
                    .get_mut(id)
                    .ok_or_else(|| format!("curve {id} does not exist"))?
                    .sizing = *sizing;
            }
            Outcome::say(format!("Sizing set on {} curve(s).", curves.len()))
        }
        Op::SizeSurface { surfaces, size } => {
            some(surfaces, On::Surface)?;
            if size.is_some_and(|s| !(s > 0.0 && s.is_finite())) {
                return Err("the element size must be above zero".into());
            }
            for id in surfaces {
                g.surfaces
                    .get_mut(id)
                    .ok_or_else(|| format!("surface {id} does not exist"))?
                    .mesh_size = *size;
            }
            Outcome::say(format!("Size set on {} surface(s).", surfaces.len()))
        }
        Op::MeshCurve {
            curves,
            element,
            options,
        } => {
            some(curves, On::Curve)?;
            let mut out = Outcome::default();
            for &c in curves {
                let r = sf_automesh::mesh_curve(m, c, *element, options).map_err(text)?;
                out.lines.push(format!("Curve {c}: {}.", r.summary()));
                out.warnings.extend(r.warnings);
            }
            out
        }
        Op::MeshSurface { surfaces, options } => {
            let r = sf_automesh::mesh_surfaces(m, surfaces, options).map_err(text)?;
            let mut out = Outcome::say(format!("Meshed: {}.", r.summary()));
            if !r.quality.is_empty() {
                out.lines
                    .push(format!("Worst quality: {}.", r.quality_text()));
            }
            out.warnings = r.warnings;
            out
        }
        Op::ClearMesh { on, ids } => {
            some(ids, *on)?;
            for &id in ids {
                match on {
                    On::Surface => sf_automesh::clear_surface(m, id),
                    On::Curve => sf_automesh::clear_curve(m, id),
                    On::Point => return Err("points have no mesh of their own".into()),
                    On::Solid => sf_automesh::clear_solid(m, id),
                }
            }
            Outcome::say("Mesh deleted.")
        }
        Op::Load { set, on, ids, kind } => {
            some(ids, *on)?;
            if *on == On::Solid {
                return Err("apply loads to surfaces of the solid".into());
            }
            let set = if m.load_sets.contains_key(set) {
                *set
            } else {
                new_load_set(m, *set)
            };
            for &id in ids {
                let target = on.target(id);
                if !m.geometry.exists(target) {
                    return Err(format!("{target} does not exist"));
                }
                match (kind, on) {
                    (GeoLoadKind::Pressure(_), On::Point | On::Curve | On::Solid) => {
                        return Err("pressure is applied to surfaces".into())
                    }
                    (GeoLoadKind::ForcePerLength(_), On::Point | On::Surface) => {
                        return Err("force per length is applied to curves".into())
                    }
                    _ => {}
                }
                let load = GeoLoad {
                    id: m.geometry.next_load_id(),
                    set,
                    target,
                    kind: *kind,
                };
                m.geometry.loads.push(load);
            }
            Outcome::say(format!(
                "Load set {set}: load applied on {} {}(s).",
                ids.len(),
                on.label().to_lowercase()
            ))
        }
        Op::Constraint {
            set,
            on,
            ids,
            dofs,
            value,
        } => {
            some(ids, *on)?;
            if *on == On::Solid {
                return Err("apply constraints to surfaces of the solid".into());
            }
            if *dofs & 0b11_1111 == 0 {
                return Err("tick at least one degree of freedom".into());
            }
            if !value.is_finite() {
                return Err("the value is not a number".into());
            }
            let set = if m.constraint_sets.contains_key(set) {
                *set
            } else {
                new_constraint_set(m, *set)
            };
            for &id in ids {
                let target = on.target(id);
                if !m.geometry.exists(target) {
                    return Err(format!("{target} does not exist"));
                }
                let c = GeoConstraint {
                    id: m.geometry.next_constraint_id(),
                    set,
                    target,
                    dofs: *dofs,
                    value: *value,
                };
                m.geometry.constraints.push(c);
            }
            Outcome::say(format!(
                "Constraint set {set}: applied on {} {}(s).",
                ids.len(),
                on.label().to_lowercase()
            ))
        }
        Op::Unload { on, ids } => {
            some(ids, *on)?;
            let gone: Vec<Target> = ids.iter().map(|&i| on.target(i)).collect();
            let before = g.loads.len() + g.constraints.len();
            g.loads.retain(|l| !gone.contains(&l.target));
            g.constraints.retain(|c| !gone.contains(&c.target));
            let n = before - g.loads.len() - g.constraints.len();
            Outcome::say(format!("{n} load(s) and constraint(s) removed."))
        }
        Op::SolidBox { corner, size } => {
            let id = g.add_box(*corner, *size, tol).map_err(text)?;
            Outcome::created(&[(Kind::Solid, &[id])])
        }
        Op::SolidCylinder {
            base,
            axis,
            radius,
            height,
        } => {
            let id = g
                .add_cylinder(*base, *axis, *radius, *height, tol)
                .map_err(text)?;
            Outcome::created(&[(Kind::Solid, &[id])])
        }
        Op::ExtrudeSolid { surface, vector } => {
            let id = g.extrude_solid(*surface, *vector, tol).map_err(text)?;
            Outcome::created(&[(Kind::Solid, &[id])])
        }
        Op::RevolveSolid {
            surface,
            origin,
            axis,
            degrees,
        } => {
            let id = g
                .revolve_solid(*surface, *origin, *axis, *degrees, tol)
                .map_err(text)?;
            Outcome::created(&[(Kind::Solid, &[id])])
        }
        Op::SolidFromSurfaces(surfaces) => {
            some(surfaces, On::Surface)?;
            let id = g.add_solid(surfaces, "").map_err(text)?;
            Outcome::created(&[(Kind::Solid, &[id])])
        }
        Op::MeshSolid {
            solids,
            options,
            smoothing,
        } => {
            some(solids, On::Solid)?;
            let r = sf_automesh::mesh_solids(m, solids, options, *smoothing, &|_, _| true)
                .map_err(text)?;
            let mut out = Outcome::say(format!("Meshed: {}.", r.summary()));
            out.warnings = r.base.warnings;
            out
        }
    })
}

fn new_load_set(m: &mut Model, wanted: Id) -> Id {
    let id = if wanted != 0 {
        wanted
    } else {
        sf_model::sf_geom::next_id(&m.load_sets)
    };
    m.load_sets.entry(id).or_insert_with(|| sf_model::LoadSet {
        id,
        title: "On geometry".into(),
        ..Default::default()
    });
    id
}

fn new_constraint_set(m: &mut Model, wanted: Id) -> Id {
    let id = if wanted != 0 {
        wanted
    } else {
        sf_model::sf_geom::next_id(&m.constraint_sets)
    };
    m.constraint_sets
        .entry(id)
        .or_insert_with(|| sf_model::ConstraintSet {
            id,
            title: "On geometry".into(),
            ..Default::default()
        });
    id
}

/// Moves the nodes of the mesh on geometry that a transformation moved: the
/// nodes of every point, curve and surface now placed differently.
fn move_mesh(m: &mut Model, before: &sf_model::sf_geom::Geometry, t: &Transform) -> usize {
    let after = &m.geometry;
    let moved_point = |id: &Id| before.points.get(id) != after.points.get(id);
    let moved_curve = |id: &Id| {
        before.curves.get(id) != after.curves.get(id)
            || after
                .curves
                .get(id)
                .is_some_and(|c| moved_point(&c.start) || moved_point(&c.end))
    };
    let links = &after.mesh;
    let mut nodes = std::collections::BTreeSet::new();
    for (p, n) in &links.points {
        if moved_point(p) {
            nodes.insert(*n);
        }
    }
    for (c, mesh) in &links.curves {
        if moved_curve(c) {
            nodes.extend(&mesh.nodes);
        }
    }
    let moved_surface = |s: &Id| after.curves_of_surface(*s).iter().any(&moved_curve);
    for (s, mesh) in &links.surfaces {
        if moved_surface(s) {
            nodes.extend(&mesh.nodes);
        }
    }
    for (s, mesh) in &links.solids {
        let surfaces = after.solids.get(s).map(|s| s.surfaces.as_slice());
        if surfaces.unwrap_or_default().iter().any(moved_surface) {
            nodes.extend(&mesh.nodes);
        }
    }
    let mut count = 0;
    for id in nodes {
        if let Some(n) = m.nodes.get_mut(&id) {
            if n.cs == 0 {
                n.xyz = t.point(n.xyz);
                count += 1;
            }
        }
    }
    count
}

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    /// Shows a form, floating or (from the Meshing Toolbox) docked.
    Open(FormKind, bool),
    Close,
    Run(Box<Op>),
    /// A form that cannot be used, and why.
    Problem(String),
    RestoreDefaults,
    /// Asks for a STEP file, then shows the import dialog.
    ImportPick,
    ImportOpen(std::path::PathBuf),
    ImportRun,
    ImportCancel,
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::Open(k, _) => format!("{}...", k.label()),
            Action::Close => "Close Geometry Form".into(),
            Action::Run(op) => op.label(),
            Action::Problem(_) => "Geometry Tool".into(),
            Action::RestoreDefaults => "Restore Geometry Defaults".into(),
            Action::ImportPick | Action::ImportOpen(_) => "Import STEP Geometry...".into(),
            Action::ImportRun => "Import STEP Geometry".into(),
            Action::ImportCancel => "Cancel STEP Import".into(),
        }
    }
}

#[derive(Default)]
pub struct GeometryState {
    pub open: Option<FormKind>,
    /// The form is drawn in the Meshing Toolbox rather than floating.
    pub docked: bool,
    pub form: form::Form,
    /// Why the last form could not be used.
    pub message: Option<String>,
    /// The STEP import dialog, when open.
    pub import: Option<import::Dialog>,
}

pub fn run(s: &mut AppState, action: Action) {
    s.geometry.message = None;
    match action {
        Action::Open(kind, docked) => {
            s.geometry.open = Some(kind);
            s.geometry.docked = docked;
            form::opened(s, kind);
            if docked {
                s.settings
                    .layout
                    .activate(crate::settings::Pane::MeshingToolbox);
                s.meshing.tool = None;
                s.meshing.scroll = true;
            }
            if let Some(mode) = kind.picks() {
                s.settings.graphics.view.select_mode = match mode {
                    On::Point => SelectMode::Point,
                    On::Curve => SelectMode::Curve,
                    On::Surface => SelectMode::Surface,
                    On::Solid => SelectMode::Solid,
                };
            }
        }
        Action::Close => s.geometry.open = None,
        Action::ImportPick => import::pick(s),
        Action::ImportOpen(path) => import::open(s, path),
        Action::ImportRun => import::start(s),
        Action::ImportCancel => import::cancel(s),
        Action::Run(op) => {
            let label = op.label();
            let mut model = s.doc.model.clone();
            match apply(&mut model, &op, &s.settings.geometry) {
                Ok(done) => {
                    s.doc.edit(&label, None, |m| *m = model);
                    for line in done.lines {
                        s.log.info(format!("{label}: {line}"));
                    }
                    for line in done.warnings {
                        s.log.warn(format!("{label}: {line}"));
                    }
                    if !done.made.is_empty() {
                        s.doc.selection.set_many(done.made);
                    }
                }
                Err(e) => {
                    s.log.error(format!("{label}: {e}."));
                    s.geometry.message = Some(e);
                }
            }
        }
        Action::Problem(why) => {
            s.log.error(why.clone());
            s.geometry.message = Some(why);
        }
        Action::RestoreDefaults => {
            let company = crate::settings::Settings::company();
            s.settings.geometry = company.geometry;
            s.settings.graphics.view.geometry = company.graphics.view.geometry;
            s.save_settings();
        }
    }
}

/// What the tree, table and editor say about a point, curve or surface.
pub fn describe(m: &Model, r: EntityRef) -> Vec<(&'static str, String)> {
    use crate::entity::num;
    let g = &m.geometry;
    let list = |ids: &[Id]| crate::meshing::select::format(ids);
    let mut out = Vec::new();
    match r.kind {
        Kind::Point => {
            if let Ok(p) = g.point(r.id) {
                for (name, v) in ["X", "Y", "Z"].into_iter().zip(p) {
                    out.push((name, num(v)));
                }
                out.push(("On curves", list(&g.curves_of_point(r.id))));
            }
        }
        Kind::Curve => {
            if let Ok(c) = g.curve(r.id) {
                out.push(("Type", c.type_name().to_string()));
                out.push(("Start point", c.start.to_string()));
                out.push(("End point", c.end.to_string()));
                if let Ok(l) = g.curve_length(r.id) {
                    out.push(("Length", num(l)));
                }
                let s = c.sizing;
                let size = match (s.divisions, s.size) {
                    (Some(n), _) => format!("{n} elements"),
                    (None, Some(h)) => format!("size {}", num(h)),
                    _ => "default".into(),
                };
                out.push(("Sizing", size));
                if s.bias != 1.0 {
                    let ends = if s.symmetric { ", both ends" } else { "" };
                    out.push(("Bias", format!("{}{ends}", num(s.bias))));
                }
                out.push(("On surfaces", list(&g.surfaces_of_curve(r.id))));
                if let Some(mesh) = g.mesh.curves.get(&r.id) {
                    out.push(("Mesh nodes", mesh.nodes.len().to_string()));
                }
            }
        }
        Kind::Surface => {
            if let Ok(s) = g.surface(r.id) {
                out.push(("Type", s.type_name().to_string()));
                out.push(("Curves", list(&g.curves_of_surface(r.id))));
                if let Ok(a) = g.surface_area(r.id) {
                    out.push(("Area", num(a)));
                }
                out.push((
                    "Element size",
                    s.mesh_size.map_or_else(|| "default".into(), num),
                ));
                if let Some(mesh) = g.mesh.surfaces.get(&r.id) {
                    out.push(("Mesh elements", mesh.elements.len().to_string()));
                }
            }
        }
        Kind::Solid => {
            if let Ok(s) = g.solid(r.id) {
                if !s.title.is_empty() {
                    out.push(("Title", s.title.clone()));
                }
                out.push(("Surfaces", list(&s.surfaces)));
                if let Ok(p) = g.solid_properties(r.id) {
                    out.push(("Volume", num(p.volume)));
                    out.push(("Area", num(p.area)));
                    let c = p.centroid.map(num).join(", ");
                    out.push(("Centroid", c));
                }
                out.push((
                    "Element size",
                    s.mesh_size.map_or_else(|| "default".into(), num),
                ));
                if let Some(mesh) = g.mesh.solids.get(&r.id) {
                    out.push(("Mesh elements", mesh.elements.len().to_string()));
                }
            }
        }
        _ => {}
    }
    out
}

/// Deletes solids with their meshes, and the surfaces, curves and points that
/// nothing else uses.
fn delete_solids(m: &mut Model, ids: &[Id]) -> Result<(), String> {
    let text = |e: sf_model::sf_geom::GeomError| e.to_string();
    let mut surfaces = std::collections::BTreeSet::new();
    for &id in ids {
        surfaces.extend(m.geometry.solid(id).map_err(text)?.surfaces.iter().copied());
        sf_automesh::clear_solid(m, id);
    }
    // Shell and line meshes on what goes with the solids.
    for s in surfaces {
        if m.geometry
            .solids_of_surface(s)
            .iter()
            .all(|x| ids.contains(x))
        {
            let curves = m.geometry.curves_of_surface(s);
            sf_automesh::clear_surface(m, s);
            for c in curves {
                let shared = m
                    .geometry
                    .surfaces_of_curve(c)
                    .iter()
                    .flat_map(|&f| m.geometry.solids_of_surface(f))
                    .any(|x| !ids.contains(&x));
                if !shared {
                    sf_automesh::clear_curve(m, c);
                }
            }
        }
    }
    m.geometry.delete_solids(ids).map_err(text)
}

/// One line for each load and constraint on geometry.
pub fn attachment_lines(m: &Model) -> Vec<String> {
    use crate::entity::num;
    let vector = |v: &V3| format!("{}, {}, {}", num(v[0]), num(v[1]), num(v[2]));
    let g = &m.geometry;
    let loads = g.loads.iter().map(|l| {
        let what = match &l.kind {
            GeoLoadKind::ForceTotal(v) => format!("total force {}", vector(v)),
            GeoLoadKind::ForcePerNode(v) => format!("force per node {}", vector(v)),
            GeoLoadKind::ForcePerLength(v) => format!("force per length {}", vector(v)),
            GeoLoadKind::MomentPerNode(v) => format!("moment per node {}", vector(v)),
            GeoLoadKind::Pressure(p) => format!("pressure {}", num(*p)),
            GeoLoadKind::Temperature(t) => format!("temperature {}", num(*t)),
        };
        format!("Load set {}: {what} on {}", l.set, l.target)
    });
    let constraints = g.constraints.iter().map(|c| {
        let dofs: String = (1..=6)
            .filter(|n| sf_model::Dofs(c.dofs).has(*n))
            .map(|n| n.to_string())
            .collect();
        format!(
            "Constraint set {}: dof {dofs} = {} on {}",
            c.set,
            num(c.value),
            c.target
        )
    });
    loads.chain(constraints).collect()
}

/// Deletes geometry with its mesh; refused while something else uses it.
pub fn delete(m: &mut Model, items: &[EntityRef]) -> Result<usize, String> {
    let of = |kind: Kind| -> Vec<Id> {
        items
            .iter()
            .filter(|r| r.kind == kind)
            .map(|r| r.id)
            .collect()
    };
    let (points, curves, surfaces) = (of(Kind::Point), of(Kind::Curve), of(Kind::Surface));
    let solids = of(Kind::Solid);
    let n = points.len() + curves.len() + surfaces.len() + solids.len();
    if n == 0 {
        return Ok(0);
    }
    // A solid takes its own faces with it.
    if !solids.is_empty() {
        delete_solids(m, &solids)?;
    }
    let surfaces: Vec<Id> = surfaces
        .into_iter()
        .filter(|s| m.geometry.surfaces.contains_key(s))
        .collect();
    let curves: Vec<Id> = curves
        .into_iter()
        .filter(|c| m.geometry.curves.contains_key(c))
        .collect();
    let points: Vec<Id> = points
        .into_iter()
        .filter(|p| m.geometry.points.contains_key(p))
        .collect();
    for &s in &surfaces {
        sf_automesh::clear_surface(m, s);
    }
    for &c in &curves {
        sf_automesh::clear_curve(m, c);
    }
    m.geometry
        .delete(&points, &curves, &surfaces, false)
        .map_err(|e| e.to_string())?;
    Ok(n)
}
