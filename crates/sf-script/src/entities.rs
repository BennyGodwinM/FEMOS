//! Every entity of the model by kind name, as plain data.

use crate::convert;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use sf_model::{Id, Model};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    CoordSys,
    Node,
    Element,
    Material,
    Property,
    LoadSet,
    LoadCombination,
    ConstraintSet,
    Group,
    Analysis,
}

pub const KINDS: [Kind; 10] = [
    Kind::CoordSys,
    Kind::Node,
    Kind::Element,
    Kind::Material,
    Kind::Property,
    Kind::LoadSet,
    Kind::LoadCombination,
    Kind::ConstraintSet,
    Kind::Group,
    Kind::Analysis,
];

/// Runs `$body` with `$map` bound to the model's map of `$kind`.
macro_rules! with_map {
    ($model:expr, $kind:expr, $map:ident => $body:expr) => {
        match $kind {
            Kind::CoordSys => {
                let $map = &$model.coord_systems;
                $body
            }
            Kind::Node => {
                let $map = &$model.nodes;
                $body
            }
            Kind::Element => {
                let $map = &$model.elements;
                $body
            }
            Kind::Material => {
                let $map = &$model.materials;
                $body
            }
            Kind::Property => {
                let $map = &$model.properties;
                $body
            }
            Kind::LoadSet => {
                let $map = &$model.load_sets;
                $body
            }
            Kind::LoadCombination => {
                let $map = &$model.load_combinations;
                $body
            }
            Kind::ConstraintSet => {
                let $map = &$model.constraint_sets;
                $body
            }
            Kind::Group => {
                let $map = &$model.groups;
                $body
            }
            Kind::Analysis => {
                let $map = &$model.analyses;
                $body
            }
        }
    };
}

macro_rules! with_map_mut {
    ($model:expr, $kind:expr, $map:ident => $body:expr) => {
        match $kind {
            Kind::CoordSys => {
                let $map = &mut $model.coord_systems;
                $body
            }
            Kind::Node => {
                let $map = &mut $model.nodes;
                $body
            }
            Kind::Element => {
                let $map = &mut $model.elements;
                $body
            }
            Kind::Material => {
                let $map = &mut $model.materials;
                $body
            }
            Kind::Property => {
                let $map = &mut $model.properties;
                $body
            }
            Kind::LoadSet => {
                let $map = &mut $model.load_sets;
                $body
            }
            Kind::LoadCombination => {
                let $map = &mut $model.load_combinations;
                $body
            }
            Kind::ConstraintSet => {
                let $map = &mut $model.constraint_sets;
                $body
            }
            Kind::Group => {
                let $map = &mut $model.groups;
                $body
            }
            Kind::Analysis => {
                let $map = &mut $model.analyses;
                $body
            }
        }
    };
}

impl Kind {
    /// The name scripts use.
    pub fn name(self) -> &'static str {
        match self {
            Kind::CoordSys => "coordsys",
            Kind::Node => "node",
            Kind::Element => "element",
            Kind::Material => "material",
            Kind::Property => "property",
            Kind::LoadSet => "loadset",
            Kind::LoadCombination => "loadcombination",
            Kind::ConstraintSet => "constraintset",
            Kind::Group => "group",
            Kind::Analysis => "analysis",
        }
    }

    pub fn from_name(s: &str) -> Result<Kind, String> {
        KINDS.into_iter().find(|k| k.name() == s).ok_or_else(|| {
            format!(
                "there is no kind '{s}'; kinds are {}",
                KINDS.map(Kind::name).join(", ")
            )
        })
    }

    fn titled(self) -> bool {
        !matches!(self, Kind::Node | Kind::Element)
    }
}

pub fn ids(m: &Model, kind: Kind) -> Vec<Id> {
    with_map!(m, kind, map => map.keys().copied().collect())
}

pub fn count(m: &Model, kind: Kind) -> usize {
    with_map!(m, kind, map => map.len())
}

pub fn exists(m: &Model, kind: Kind, id: Id) -> bool {
    with_map!(m, kind, map => map.contains_key(&id))
}

fn show<T: Serialize>(entity: &T) -> Result<Value, String> {
    let mut v = serde_json::to_value(entity).map_err(|e| e.to_string())?;
    convert::readable(&mut v);
    Ok(v)
}

pub fn get(m: &Model, kind: Kind, id: Id) -> Result<Option<Value>, String> {
    with_map!(m, kind, map => map.get(&id).map(show).transpose())
}

/// Every key the caller wrote must be one the entity has, so that a spelling
/// mistake is an error and not silently dropped.
fn unknown_field(given: &Value, kept: &Value, at: &str) -> Option<String> {
    match (given, kept) {
        (Value::Object(g), Value::Object(k)) => g.iter().find_map(|(name, v)| {
            let path = if at.is_empty() {
                name.clone()
            } else {
                format!("{at}.{name}")
            };
            match k.get(name) {
                Some(other) => unknown_field(v, other, &path),
                None => Some(path),
            }
        }),
        (Value::Array(g), Value::Array(k)) => {
            g.iter().zip(k).find_map(|(a, b)| unknown_field(a, b, at))
        }
        _ => None,
    }
}

fn read<T: DeserializeOwned + Serialize>(kind: Kind, data: &Value) -> Result<T, String> {
    let mut raw = data.clone();
    convert::stored(&mut raw)?;
    let entity: T =
        serde_json::from_value(raw.clone()).map_err(|e| format!("{}: {e}", kind.name()))?;
    let kept = serde_json::to_value(&entity).map_err(|e| e.to_string())?;
    match unknown_field(&raw, &kept, "") {
        Some(field) => Err(format!("{}: there is no field '{field}'", kind.name())),
        None => Ok(entity),
    }
}

fn insert<T: DeserializeOwned + Serialize>(
    map: &mut BTreeMap<Id, T>,
    kind: Kind,
    id: Id,
    data: &Value,
) -> Result<(), String> {
    let entity = read(kind, data)?;
    map.insert(id, entity);
    Ok(())
}

/// The id written in the data, if any.
pub fn id_of(data: &Value) -> Result<Option<Id>, String> {
    match data.get("id") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|i| Id::try_from(i).ok())
            .map(Some)
            .ok_or_else(|| format!("'{v}' is not an id")),
    }
}

/// Creates or replaces the entity with the id in `data`.
pub fn put(m: &mut Model, kind: Kind, data: &Value) -> Result<Id, String> {
    let id = id_of(data)?
        .filter(|i| *i > 0)
        .ok_or_else(|| format!("{}: an id above 0 is needed", kind.name()))?;
    // Load sets and combinations share their ids.
    let clash = match kind {
        Kind::LoadSet => m.load_combinations.contains_key(&id),
        Kind::LoadCombination => m.load_sets.contains_key(&id),
        _ => false,
    };
    if clash {
        return Err(format!(
            "id {id} is already used (load sets and combinations share their ids)"
        ));
    }
    with_map_mut!(m, kind, map => insert(map, kind, id, data))?;
    Ok(id)
}

/// Removes without looking for references.
pub fn remove(m: &mut Model, kind: Kind, id: Id) -> bool {
    with_map_mut!(m, kind, map => map.remove(&id).is_some())
}

pub fn next_id(m: &Model, kind: Kind) -> Result<Id, String> {
    let last = match kind {
        Kind::LoadSet | Kind::LoadCombination => m
            .load_sets
            .keys()
            .next_back()
            .copied()
            .max(m.load_combinations.keys().next_back().copied()),
        _ => with_map!(m, kind, map => map.keys().next_back().copied()),
    };
    last.unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| "no id is left above the highest one".into())
}

/// First entity of the kind with exactly this title.
pub fn find(m: &Model, kind: Kind, title: &str) -> Result<Option<Id>, String> {
    if !kind.titled() {
        return Err(format!("{}s have no title", kind.name()));
    }
    for id in ids(m, kind) {
        if get(m, kind, id)?
            .and_then(|v| v.get("title").and_then(Value::as_str).map(|t| t == title))
            == Some(true)
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Lays `patch` over `base`: maps merge field by field, anything else
/// replaces. Changing an enum variant ("Shell" to "Laminate") replaces.
pub fn merge(base: &mut Value, patch: &Value) {
    let variant = |o: &serde_json::Map<String, Value>| {
        (o.len() == 1)
            .then(|| o.keys().next().cloned())
            .flatten()
            .filter(|k| k.starts_with(|c: char| c.is_ascii_uppercase()))
    };
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            if let (Some(a), Some(c)) = (variant(b), variant(p)) {
                if a != c {
                    *b = p.clone();
                    return;
                }
            }
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(slot) => merge(slot, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}
