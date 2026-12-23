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
pub mod surface;
pub mod transform;
pub mod vec;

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

/// A solid: a closed shell of surfaces. A placeholder for the solid meshing
/// stage; nothing creates one yet.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Solid {
    pub id: Id,
    pub surfaces: Vec<Id>,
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
    pub elements: Vec<Id>,
}

/// Which nodes and elements came from which geometry.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshLinks {
    pub points: BTreeMap<Id, Id>,
    pub curves: BTreeMap<Id, CurveMesh>,
    pub surfaces: BTreeMap<Id, SurfaceMesh>,
}

impl MeshLinks {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty() && self.curves.is_empty() && self.surfaces.is_empty()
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
    }

    pub fn remap_elements(&mut self, map: impl Fn(Id) -> Id) {
        for c in self.curves.values_mut() {
            c.elements.iter_mut().for_each(|n| *n = map(*n));
        }
        for s in self.surfaces.values_mut() {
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
