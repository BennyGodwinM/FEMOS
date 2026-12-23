//! Stressfield geometry: points, curves and surfaces with stable ids, their
//! evaluation, constructions, transforms and planar meshing. The representation
//! and why it was chosen: `docs/GEOMETRY.md`.
//!
//! Coordinates are in the basic system and carry no units.

// `!(a > b)` is used on purpose: it also refuses NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod build;
pub mod curve;
pub mod intersect;
pub mod mesh2d;
pub mod nurbs;
pub mod param;
pub mod solid;
pub mod surface;
pub mod transform;
pub mod vec;

#[cfg(test)]
mod solid_tests;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use curve::{Curve, CurveKind, Sizing};
pub use surface::{CurveUse, Surface, SurfaceKind};

pub type Id = u32;
pub type V3 = [f64; 3];

/// Why an operation could not be done. The geometry is unchanged.
#[derive(Clone, PartialEq, Debug)]
pub enum GeomError {
    Invalid(String),
    Missing(&'static str, Id),
    Degenerate(String),
    InUse(String),
}

impl fmt::Display for GeomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GeomError::Invalid(s) | GeomError::Degenerate(s) | GeomError::InUse(s) => {
                f.write_str(s)
            }
            GeomError::Missing(what, id) => write!(f, "{what} {id} does not exist"),
        }
    }
}

impl std::error::Error for GeomError {}

pub type Result<T> = std::result::Result<T, GeomError>;

pub(crate) fn degenerate<T>(text: impl Into<String>) -> Result<T> {
    Err(GeomError::Degenerate(text.into()))
}
pub(crate) fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(GeomError::Invalid(text.into()))
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Point {
    pub id: Id,
    pub xyz: V3,
}

/// A solid: a closed shell of surfaces sharing their edges.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Solid {
    pub id: Id,
    pub surfaces: Vec<Id>,
    /// A name, such as the product name of an imported file.
    #[serde(default)]
    pub title: String,
    /// Element size for this solid; `None` takes the global size.
    #[serde(default)]
    pub mesh_size: Option<f64>,
}

/// The nodes and line elements a curve was meshed into, in order along it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CurveMesh {
    /// Both end nodes included. A closed curve repeats its first node.
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
}

/// What a surface was meshed into. `nodes` holds the interior nodes only;
/// boundary nodes belong to the curves.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceMesh {
    pub nodes: Vec<Id>,
    /// Shell elements on the surface.
    pub elements: Vec<Id>,
    /// Faces of solid elements lying on the surface, when a solid was meshed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<SolidFace>,
}

/// One face of a solid element.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct SolidFace {
    pub element: Id,
    /// Index into the element kind's faces.
    pub face: u8,
}

/// The volume mesh of a solid. `nodes` holds the nodes inside it only.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SolidMesh {
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
}

/// Which nodes and elements came from which geometry.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshLinks {
    pub points: BTreeMap<Id, Id>,
    pub curves: BTreeMap<Id, CurveMesh>,
    pub surfaces: BTreeMap<Id, SurfaceMesh>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub solids: BTreeMap<Id, SolidMesh>,
}

impl MeshLinks {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
            && self.curves.is_empty()
            && self.surfaces.is_empty()
            && self.solids.is_empty()
    }

    /// Follows a renumbering or merge of nodes.
    pub fn remap_nodes(&mut self, map: impl Fn(Id) -> Id) {
        self.points.values_mut().for_each(|n| *n = map(*n));
        for c in self.curves.values_mut() {
            c.nodes.iter_mut().for_each(|n| *n = map(*n));
        }
        for s in self.surfaces.values_mut() {
            s.nodes.iter_mut().for_each(|n| *n = map(*n));
        }
        for s in self.solids.values_mut() {
            s.nodes.iter_mut().for_each(|n| *n = map(*n));
        }
    }

    pub fn remap_elements(&mut self, map: impl Fn(Id) -> Id) {
        for c in self.curves.values_mut() {
            c.elements.iter_mut().for_each(|n| *n = map(*n));
        }
        for s in self.surfaces.values_mut() {
            s.elements.iter_mut().for_each(|n| *n = map(*n));
            s.faces.iter_mut().for_each(|f| f.element = map(f.element));
        }
        for s in self.solids.values_mut() {
            s.elements.iter_mut().for_each(|n| *n = map(*n));
        }
    }
}

/// What a load or constraint is attached to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Target {
    Point(Id),
    Curve(Id),
    Surface(Id),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Target::Point(i) => write!(f, "Point {i}"),
            Target::Curve(i) => write!(f, "Curve {i}"),
            Target::Surface(i) => write!(f, "Surface {i}"),
        }
    }
}

/// A load on geometry. Vectors are in the basic system.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum GeoLoadKind {
    /// Shared over the nodes by the length or area each carries.
    ForceTotal(V3),
    /// The same force at every node.
    ForcePerNode(V3),
    /// Force per unit length (curves only).
    ForcePerLength(V3),
    MomentPerNode(V3),
    /// On a surface: pressure on every element of it.
    Pressure(f64),
    /// Temperature at every node.
    Temperature(f64),
}

/// A load on geometry, expanded to nodes and elements when a deck is written.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct GeoLoad {
    pub id: Id,
    /// The load set it belongs to.
    pub set: Id,
    pub target: Target,
    pub kind: GeoLoadKind,
}

/// A constraint on geometry, expanded to nodes when a deck is written.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct GeoConstraint {
    pub id: Id,
    pub set: Id,
    pub target: Target,
    /// Bit 0 is T1 ... bit 5 is R3.
    pub dofs: u8,
    pub value: f64,
}

/// Every geometry entity of a model.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Geometry {
    pub points: BTreeMap<Id, Point>,
    pub curves: BTreeMap<Id, Curve>,
    pub surfaces: BTreeMap<Id, Surface>,
    pub solids: BTreeMap<Id, Solid>,
    pub mesh: MeshLinks,
    pub loads: Vec<GeoLoad>,
    pub constraints: Vec<GeoConstraint>,
}

/// One past the largest id in use.
pub fn next_id<T>(map: &BTreeMap<Id, T>) -> Id {
    match map.keys().next_back() {
        Some(&k) if k < Id::MAX => k + 1,
        Some(_) => (1..Id::MAX)
            .find(|i| !map.contains_key(i))
            .unwrap_or(Id::MAX),
        None => 1,
    }
}

impl Geometry {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
            && self.curves.is_empty()
            && self.surfaces.is_empty()
            && self.solids.is_empty()
            && self.loads.is_empty()
            && self.constraints.is_empty()
            && self.mesh.is_empty()
    }

    pub fn point(&self, id: Id) -> Result<V3> {
        self.points
            .get(&id)
            .map(|p| p.xyz)
            .ok_or(GeomError::Missing("point", id))
    }

    pub fn curve(&self, id: Id) -> Result<&Curve> {
        self.curves.get(&id).ok_or(GeomError::Missing("curve", id))
    }

    pub fn surface(&self, id: Id) -> Result<&Surface> {
        self.surfaces
            .get(&id)
            .ok_or(GeomError::Missing("surface", id))
    }

    pub fn exists(&self, t: Target) -> bool {
        match t {
            Target::Point(i) => self.points.contains_key(&i),
            Target::Curve(i) => self.curves.contains_key(&i),
            Target::Surface(i) => self.surfaces.contains_key(&i),
        }
    }

    /// Curves that start or end at (or pass through) a point.
    pub fn curves_of_point(&self, point: Id) -> Vec<Id> {
        self.curves
            .values()
            .filter(|c| c.start == point || c.end == point)
            .map(|c| c.id)
            .collect()
    }

    /// Surfaces bounded or generated by a curve.
    pub fn surfaces_of_curve(&self, curve: Id) -> Vec<Id> {
        self.surfaces
            .values()
            .filter(|s| s.uses(curve))
            .map(|s| s.id)
            .collect()
    }

    /// The curves of a surface, each once.
    pub fn curves_of_surface(&self, surface: Id) -> Vec<Id> {
        let mut seen = BTreeSet::new();
        self.surfaces
            .get(&surface)
            .map(|s| {
                s.loops
                    .iter()
                    .flatten()
                    .map(|u| u.curve)
                    .filter(|c| seen.insert(*c))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Deletes entities. A point used by a curve, or a curve used by a surface,
    /// stays unless that curve or surface is deleted too. Points left unused by
    /// deleted curves go with `orphan_points`.
    pub fn delete(
        &mut self,
        points: &[Id],
        curves: &[Id],
        surfaces: &[Id],
        orphan_points: bool,
    ) -> Result<()> {
        for &id in surfaces {
            self.surface(id)?;
            if let Some(s) = self.solids_of_surface(id).first() {
                return Err(GeomError::InUse(format!(
                    "surface {id} is a face of solid {s}; delete the solid first or with it"
                )));
            }
        }
        for &id in curves {
            self.curve(id)?;
            if let Some(s) = self
                .surfaces_of_curve(id)
                .into_iter()
                .find(|s| !surfaces.contains(s))
            {
                return Err(GeomError::InUse(format!(
                    "curve {id} bounds surface {s}; delete the surface first or with it"
                )));
            }
        }
        for &id in points {
            self.point(id)?;
            if let Some(c) = self
                .curves_of_point(id)
                .into_iter()
                .find(|c| !curves.contains(c))
            {
                return Err(GeomError::InUse(format!(
                    "point {id} is used by curve {c}; delete the curve first or with it"
                )));
            }
        }
        let mut orphans: BTreeSet<Id> = BTreeSet::new();
        for id in surfaces {
            self.surfaces.remove(id);
            self.mesh.surfaces.remove(id);
        }
        for id in curves {
            if let Some(c) = self.curves.remove(id) {
                orphans.extend([c.start, c.end]);
            }
            self.mesh.curves.remove(id);
        }
        let mut gone: BTreeSet<Id> = points.iter().copied().collect();
        if orphan_points {
            gone.extend(
                orphans
                    .into_iter()
                    .filter(|p| self.curves_of_point(*p).is_empty()),
            );
        }
        for id in &gone {
            self.points.remove(id);
            self.mesh.points.remove(id);
        }
        self.prune_attachments();
        Ok(())
    }

    /// Deletes solids with the surfaces no other solid uses, their curves and
    /// their points. Mesh links go; the caller removes the mesh first.
    pub fn delete_solids(&mut self, solids: &[Id]) -> Result<()> {
        let mut surfaces = BTreeSet::new();
        for &id in solids {
            surfaces.extend(self.solid(id)?.surfaces.iter().copied());
        }
        for id in solids {
            self.solids.remove(id);
            self.mesh.solids.remove(id);
        }
        surfaces
            .retain(|&s| self.surfaces.contains_key(&s) && self.solids_of_surface(s).is_empty());
        let surfaces: Vec<Id> = surfaces.into_iter().collect();
        let mut curves = BTreeSet::new();
        for &s in &surfaces {
            curves.extend(self.curves_of_surface(s));
        }
        for &s in &surfaces {
            self.surfaces.remove(&s);
            self.mesh.surfaces.remove(&s);
        }
        curves.retain(|&c| self.surfaces_of_curve(c).is_empty());
        let curves: Vec<Id> = curves.into_iter().collect();
        self.delete(&[], &curves, &[], true)
    }

    /// Adds the entities of `other` under new ids and returns what was added.
    pub fn absorb(&mut self, other: &Geometry) -> Result<transform::Picked> {
        let mut made = transform::Picked::default();
        let mut points = BTreeMap::new();
        for (&old, p) in &other.points {
            let id = self.add_point(p.xyz)?;
            points.insert(old, id);
            made.points.push(id);
        }
        let mut curves = BTreeMap::new();
        for (&old, c) in &other.curves {
            let id = next_id(&self.curves);
            let mut c = c.clone();
            c.id = id;
            c.start = points.get(&c.start).copied().unwrap_or(0);
            c.end = points.get(&c.end).copied().unwrap_or(0);
            self.curves.insert(id, c);
            curves.insert(old, id);
            made.curves.push(id);
        }
        let mut surfaces = BTreeMap::new();
        for (&old, s) in &other.surfaces {
            let id = next_id(&self.surfaces);
            let mut s = s.clone();
            s.id = id;
            s.remap_curves(|c| curves.get(&c).copied().unwrap_or(c));
            self.surfaces.insert(id, s);
            surfaces.insert(old, id);
            made.surfaces.push(id);
        }
        for s in other.solids.values() {
            let id = next_id(&self.solids);
            let mut s = s.clone();
            s.id = id;
            s.surfaces
                .iter_mut()
                .for_each(|f| *f = surfaces.get(f).copied().unwrap_or(0));
            self.solids.insert(id, s);
            made.solids.push(id);
        }
        Ok(made)
    }

    /// Drops loads and constraints whose geometry no longer exists.
    pub fn prune_attachments(&mut self) {
        let mut loads = std::mem::take(&mut self.loads);
        loads.retain(|l| self.exists(l.target));
        self.loads = loads;
        let mut constraints = std::mem::take(&mut self.constraints);
        constraints.retain(|c| self.exists(c.target));
        self.constraints = constraints;
    }

    pub fn next_load_id(&self) -> Id {
        self.loads
            .iter()
            .map(|l| l.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    pub fn next_constraint_id(&self) -> Id {
        self.constraints
            .iter()
            .map(|l| l.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
}
