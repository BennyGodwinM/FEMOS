//! A change to a model written as a script that makes the same change. Command
//! recording is built on this: whatever edited the model, the difference
//! between before and after is what has to be replayed.

use crate::convert;
use crate::entities::{self, Kind, KINDS};
use sf_model::Model;

/// The parts of a model that are not entities of a kind.
pub const SECTIONS: [&str; 7] = [
    "functions",
    "geometry",
    "connections",
    "group_rules",
    "colors",
    "solid_options",
    "bush_data",
];

fn same(old: &Model, new: &Model, kind: Kind, id: u32) -> bool {
    match kind {
        Kind::CoordSys => old.coord_systems.get(&id) == new.coord_systems.get(&id),
        Kind::Node => old.nodes.get(&id) == new.nodes.get(&id),
        Kind::Element => old.elements.get(&id) == new.elements.get(&id),
        Kind::Material => old.materials.get(&id) == new.materials.get(&id),
        Kind::Property => old.properties.get(&id) == new.properties.get(&id),
        Kind::LoadSet => old.load_sets.get(&id) == new.load_sets.get(&id),
        Kind::LoadCombination => old.load_combinations.get(&id) == new.load_combinations.get(&id),
        Kind::ConstraintSet => old.constraint_sets.get(&id) == new.constraint_sets.get(&id),
        Kind::Group => old.groups.get(&id) == new.groups.get(&id),
        Kind::Analysis => old.analyses.get(&id) == new.analyses.get(&id),
    }
}

/// Script lines that turn `old` into `new`; empty when they are equal.
pub fn changes(old: &Model, new: &Model) -> Vec<String> {
    let mut out = Vec::new();
    if old.title != new.title {
        out.push(format!("model.set_title({});", convert::quote(&new.title)));
    }
    if old.units != new.units {
        out.push(format!("model.set_units({});", convert::quote(&new.units)));
    }
    // Removals first: an id may move from a load set to a combination.
    for kind in KINDS {
        for id in entities::ids(old, kind) {
            if !entities::exists(new, kind, id) {
                out.push(format!(
                    "model.remove({}, {id});",
                    convert::quote(kind.name())
                ));
            }
        }
    }
    for kind in KINDS {
        for id in entities::ids(new, kind) {
            if same(old, new, kind, id) {
                continue;
            }
            if let Ok(Some(v)) = entities::get(new, kind, id) {
                out.push(format!(
                    "model.put({}, {});",
                    convert::quote(kind.name()),
                    convert::literal(&v)
                ));
            }
        }
    }
    if old.passthrough != new.passthrough {
        if let Ok(v) = serde_json::to_value(&new.passthrough) {
            out.push(format!("model.set_passthrough({});", convert::literal(&v)));
        }
    }
    // Everything else of the model, a section at a time.
    let whole = |m: &Model| serde_json::to_value(m).unwrap_or_default();
    let (a, b) = (whole(old), whole(new));
    for name in SECTIONS {
        if a.get(name) != b.get(name) {
            let value = b.get(name).cloned().unwrap_or_default();
            out.push(format!(
                "model.set_section({}, {});",
                convert::quote(name),
                convert::literal(&value)
            ));
        }
    }
    out
}
