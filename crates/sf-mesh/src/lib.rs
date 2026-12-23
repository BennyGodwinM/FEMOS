//! Hand-built mesh operations on a [`sf_model::Model`], modelled on FEMAP's
//! Mesh, Modify and Tools menus. No user interface.
//!
//! Every operation takes the model and an options struct and returns a
//! [`Report`] of what it created, changed and deleted. An operation that
//! returns `Err` leaves the model as it was. Numbers carry no units.

pub mod between;
pub mod check;
pub mod connect;
pub mod copy;
pub mod create;
pub mod delete;
pub mod measure;
pub mod merge;
pub mod modify;
pub mod near;
pub mod place;
pub mod quality;
pub mod refine;
pub mod sweep;
pub mod topo;
pub mod transform;
pub mod vec;

#[cfg(test)]
mod tests;

use sf_model::coords::Frames;
use sf_model::{Id, Model, V3};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

/// Why an operation could not be done. The model is unchanged.
#[derive(Clone, PartialEq, Debug)]
pub enum MeshError {
    /// An option or input is not usable.
    Invalid(String),
    /// Something referred to does not exist.
    Missing(&'static str, Id),
    /// Geometry that cannot be meshed (zero length, collinear, inside out).
    Degenerate(String),
    /// The new ids would not fit.
    Ids(String),
    /// More new entities than the configured limit.
    TooLarge { wanted: u64, limit: u64 },
}

impl fmt::Display for MeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MeshError::Invalid(s) | MeshError::Degenerate(s) | MeshError::Ids(s) => f.write_str(s),
            MeshError::Missing(what, id) => write!(f, "{what} {id} does not exist"),
            MeshError::TooLarge { wanted, limit } => {
                write!(
                    f,
                    "that would make {wanted} new entities; the limit is {limit}"
                )
            }
        }
    }
}

impl std::error::Error for MeshError {}

pub type Result<T> = std::result::Result<T, MeshError>;

pub(crate) fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(MeshError::Invalid(text.into()))
}

/// What an operation did.
#[derive(Clone, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub created_nodes: Vec<Id>,
    pub created_elements: Vec<Id>,
    pub created_properties: Vec<Id>,
    pub changed_nodes: Vec<Id>,
    pub changed_elements: Vec<Id>,
    pub deleted_nodes: Vec<Id>,
    pub deleted_elements: Vec<Id>,
    pub warnings: Vec<String>,
}

impl Report {
    pub fn warn(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.warnings.contains(&text) {
            self.warnings.push(text);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.created_nodes.is_empty()
            && self.created_elements.is_empty()
            && self.created_properties.is_empty()
            && self.changed_nodes.is_empty()
            && self.changed_elements.is_empty()
            && self.deleted_nodes.is_empty()
            && self.deleted_elements.is_empty()
    }

    /// "created 4 nodes, 1 element" and so on.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        for (verb, n, what) in [
            ("created", self.created_nodes.len(), "node"),
            ("created", self.created_elements.len(), "element"),
            ("created", self.created_properties.len(), "propert"),
            ("changed", self.changed_nodes.len(), "node"),
            ("changed", self.changed_elements.len(), "element"),
            ("deleted", self.deleted_nodes.len(), "node"),
            ("deleted", self.deleted_elements.len(), "element"),
        ] {
            if n > 0 {
                let ending = match (what == "propert", n == 1) {
                    (true, true) => "y",
                    (true, false) => "ies",
                    (false, true) => "",
                    (false, false) => "s",
                };
                parts.push(format!("{verb} {n} {what}{ending}"));
            }
        }
        if parts.is_empty() {
            "nothing changed".into()
        } else {
            parts.join(", ")
        }
    }
}

/// Where new ids come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct IdRule {
    /// 0: one past the largest id in use. Otherwise the first free id at or
    /// above this one.
    pub start: Id,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct IdRules {
    pub node: IdRule,
    pub element: IdRule,
    pub property: IdRule,
    pub group: IdRule,
}

/// Hands out ids that are free in one of the model's maps.
pub(crate) struct Alloc {
    next: u64,
    what: &'static str,
}

impl Alloc {
    pub(crate) fn new<T>(map: &BTreeMap<Id, T>, rule: IdRule, what: &'static str) -> Alloc {
        let next = match rule.start {
            0 => map.keys().next_back().map_or(1, |&id| u64::from(id) + 1),
            n => u64::from(n),
        };
        Alloc { next, what }
    }

    pub(crate) fn take<T>(&mut self, map: &BTreeMap<Id, T>) -> Result<Id> {
        loop {
            let Ok(id) = Id::try_from(self.next) else {
                return Err(MeshError::Ids(format!(
                    "no {} id is left below {}; renumber or choose a lower start id",
                    self.what,
                    Id::MAX
                )));
            };
            self.next += 1;
            if id != 0 && !map.contains_key(&id) {
                return Ok(id);
            }
        }
    }

    /// Fails unless `count` more ids can certainly be handed out.
    pub(crate) fn room<T>(&self, map: &BTreeMap<Id, T>, count: u64) -> Result<()> {
        let used_above = map
            .range(Id::try_from(self.next).unwrap_or(Id::MAX)..)
            .count() as u64;
        let free = (u64::from(Id::MAX) + 1)
            .saturating_sub(self.next)
            .saturating_sub(used_above);
        if count > free {
            return Err(MeshError::Ids(format!(
                "there are not {count} free {} ids left",
                self.what
            )));
        }
        Ok(())
    }
}

/// Coordinate systems and node positions, in basic.
pub(crate) struct Geo {
    pub frames: Frames,
}

impl Geo {
    pub(crate) fn new(model: &Model) -> Geo {
        Geo {
            frames: Frames::new(model).0,
        }
    }

    pub(crate) fn pos(&self, model: &Model, node: Id) -> Result<V3> {
        let n = model
            .nodes
            .get(&node)
            .ok_or(MeshError::Missing("node", node))?;
        let p = self
            .frames
            .point_to_basic(n.cs, n.xyz)
            .ok_or(MeshError::Missing("coordinate system", n.cs))?;
        if p.iter().all(|v| v.is_finite()) {
            Ok(p)
        } else {
            Err(MeshError::Degenerate(format!(
                "node {node} has a position that is not a number"
            )))
        }
    }

    pub(crate) fn points(&self, model: &Model, nodes: &[Id]) -> Result<Vec<V3>> {
        nodes.iter().map(|&n| self.pos(model, n)).collect()
    }

    pub(crate) fn has_cs(&self, cs: Id) -> Result<()> {
        self.frames
            .get(cs)
            .map(|_| ())
            .ok_or(MeshError::Missing("coordinate system", cs))
    }

    pub(crate) fn local_of(&self, cs: Id, p: V3) -> Result<V3> {
        self.frames
            .point_from_basic(cs, p)
            .ok_or(MeshError::Missing("coordinate system", cs))
    }

    pub(crate) fn to_basic(&self, cs: Id, p: V3) -> Result<V3> {
        self.frames
            .point_to_basic(cs, p)
            .ok_or(MeshError::Missing("coordinate system", cs))
    }
}

/// Every element id in `ids` that exists, without repeats, in id order; or all
/// elements when `ids` is `None`. A missing id is an error.
pub(crate) fn elements_in(model: &Model, ids: Option<&[Id]>) -> Result<Vec<Id>> {
    match ids {
        None => Ok(model.elements.keys().copied().collect()),
        Some(list) => {
            let mut out = Vec::with_capacity(list.len());
            let mut seen = HashSet::with_capacity(list.len());
            for &id in list {
                if !model.elements.contains_key(&id) {
                    return Err(MeshError::Missing("element", id));
                }
                if seen.insert(id) {
                    out.push(id);
                }
            }
            out.sort_unstable();
            Ok(out)
        }
    }
}

/// Stations 0..=1 for `n` divisions whose last one is `bias` times as long as
/// the first, the lengths growing geometrically.
pub fn stations(n: u32, bias: f64) -> Result<Vec<f64>> {
    if n == 0 {
        return invalid("the number of divisions must be at least 1");
    }
    if !(bias.is_finite() && bias > 0.0) {
        return invalid("the bias must be a number above zero");
    }
    if n > 10_000_000 {
        return Err(MeshError::TooLarge {
            wanted: u64::from(n),
            limit: 10_000_000,
        });
    }
    let ratio = if n > 1 {
        bias.powf(1.0 / f64::from(n - 1))
    } else {
        1.0
    };
    let mut at = Vec::with_capacity(n as usize + 1);
    at.push(0.0);
    let (mut length, mut total) = (1.0, 0.0);
    for _ in 0..n {
        total += length;
        at.push(total);
        length *= ratio;
    }
    if !(total.is_finite() && total > 0.0) {
        return invalid("the bias is too strong for this many divisions");
    }
    for v in &mut at {
        *v /= total;
    }
    if let Some(last) = at.last_mut() {
        *last = 1.0;
    }
    Ok(at)
}
