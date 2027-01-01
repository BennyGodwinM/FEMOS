//! Between script option maps and the application's operations. The same
//! tables serve both ways: `mesh.ruled(#{..})` builds `meshing::Op::Ruled`,
//! and recording writes a `meshing::Op::Ruled` as that call.

use crate::checks::{CheckDef, CheckType, Field, FieldKind, Selection};
use crate::meshing::{ops::Op as MeshOp, settings::MeshSettings, CheckKind};
use crate::post::calc::Envelope;
use crate::settings::{Pane, Settings};
use crate::state::AppState;
use crate::theme::ThemeChoice;
use serde_json::{json, Map, Value};
use sf_model::{Dofs, ResultSet};
use std::collections::BTreeMap;

/// `mesh.<function>` and the variant of `meshing::Op` it makes.
pub const MESH_OPS: [(&str, &str); 24] = [
    ("node", "Node"),
    ("nodes_on_line", "NodesOnLine"),
    ("nodes_between", "NodesBetween"),
    ("element", "Element"),
    ("ruled", "Ruled"),
    ("surface", "Surface"),
    ("block", "Block"),
    ("copy", "Copy"),
    ("move_by", "Move"),
    ("sweep", "Sweep"),
    ("merge", "Merge"),
    ("split", "Split"),
    ("combine", "Combine"),
    ("refine", "Refine"),
    ("quadratic", "Quadratic"),
    ("linear", "Linear"),
    ("reverse", "Reverse"),
    ("align", "Align"),
    ("set_property", "SetProperty"),
    ("set_material", "SetMaterial"),
    ("orient", "Orient"),
    ("renumber", "Renumber"),
    ("delete", "Delete"),
    ("", ""),
];

/// `geometry.<function>` and the variant of `geometry::Op` it makes.
pub const GEOMETRY_OPS: [(&str, &str); 36] = [
    ("point", "Point"),
    ("line", "Line"),
    ("arc", "Arc"),
    ("arc_center", "ArcCenter"),
    ("circle", "Circle"),
    ("spline", "Spline"),
    ("rectangle", "Rectangle"),
    ("fillet", "Fillet"),
    ("split", "Split"),
    ("intersect", "Intersect"),
    ("surface", "Surface"),
    ("ruled", "Ruled"),
    ("extrude", "Extrude"),
    ("revolve", "Revolve"),
    ("transform", "Transform"),
    ("delete", "Delete"),
    ("size_curve", "SizeCurve"),
    ("size_surface", "SizeSurface"),
    ("mesh_curve", "MeshCurve"),
    ("mesh_surface", "MeshSurface"),
    ("clear_mesh", "ClearMesh"),
    ("load", "Load"),
    ("constraint", "Constraint"),
    ("unload", "Unload"),
    ("solid_box", "SolidBox"),
    ("solid_cylinder", "SolidCylinder"),
    ("extrude_solid", "ExtrudeSolid"),
    ("revolve_solid", "RevolveSolid"),
    ("solid_from_surfaces", "SolidFromSurfaces"),
    ("mesh_solid", "MeshSolid"),
    ("", ""),
    ("", ""),
    ("", ""),
    ("", ""),
    ("", ""),
    ("", ""),
];

fn data<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The starting values of `mesh.<function>`, from the meshing settings.
pub fn mesh_template(cfg: &MeshSettings, function: &str) -> Option<Value> {
    let mv = json!({"Translate": {"cs": 0, "vector": [0.0, 0.0, 0.0]}});
    let zero = [0.0; 3];
    Some(match function {
        "node" => json!({"cs": 0, "xyz": zero, "out_cs": 0}),
        "nodes_on_line" => {
            json!({"cs": 0, "start": zero, "end": zero, "count": 2, "bias": 1.0, "out_cs": 0})
        }
        "nodes_between" => json!({"a": 0, "b": 0, "divisions": 2, "bias": 1.0}),
        "element" => data(&sf_mesh::create::NewElement::default()),
        "ruled" => {
            json!({"a": [], "b": [], "across": 1, "bias": 1.0, "opts": data(&cfg.between())})
        }
        "surface" => json!({"corners": [0, 0, 0, 0], "m": 1, "n": 1, "bias": [1.0, 1.0],
                            "opts": data(&cfg.between())}),
        "block" => json!({"corners": [0, 0, 0, 0, 0, 0, 0, 0], "divisions": [1, 1, 1],
                          "bias": [1.0, 1.0, 1.0], "opts": data(&cfg.between())}),
        "copy" => json!({"sel": {"nodes": [], "elements": []}, "t": mv, "opts": data(&cfg.copy())}),
        "move_by" => json!({"sel": {"nodes": [], "elements": []}, "t": mv, "loads": true}),
        "sweep" => json!({"source": {"Elements": []},
                          "path": {"Vector": {"cs": 0, "vector": [0.0, 0.0, 1.0]}},
                          "opts": data(&cfg.sweep())}),
        "merge" => data(&cfg.merge()),
        "split" => {
            json!({"elements": null, "diagonal": data(&sf_mesh::refine::Diagonal::default())})
        }
        "combine" => json!({"elements": null, "opts": data(&cfg.combine())}),
        "refine" | "quadratic" | "linear" | "reverse" => json!({"elements": null}),
        "align" => json!({"seed": null}),
        "set_property" => json!({"elements": [], "pid": 0}),
        "set_material" => json!({"elements": [], "mid": 0}),
        "orient" => json!({"elements": [], "orientation": {"Theta": 0.0}}),
        "renumber" => json!({"what": "Nodes", "subset": null,
                             "method": {"Compress": {"start": 1, "step": 1}}}),
        "delete" => json!({"nodes": [], "elements": [],
                           "opts": data(&sf_mesh::delete::DeleteOptions::default())}),
        _ => return None,
    })
}

/// The starting values of `geometry.<function>`. Operations that take one list
/// have a list here.
pub fn geometry_template(settings: &Settings, function: &str) -> Option<Value> {
    let zero = [0.0; 3];
    let up = [0.0, 0.0, 1.0];
    let mesh = data(&settings.geometry.mesh);
    Some(match function {
        "point" => json!({"xyz": zero, "cs": 0}),
        "line" | "intersect" | "ruled" => json!({"a": 0, "b": 0}),
        "arc" => json!({"a": 0, "mid": 0, "b": 0}),
        "arc_center" => json!({"center": 0, "a": 0, "b": 0, "normal": null}),
        "circle" => json!({"center": zero, "normal": up, "radius": 1.0}),
        "spline" | "surface" | "solid_from_surfaces" => json!([]),
        "rectangle" => json!({"corner": zero, "width": 1.0, "height": 1.0, "surface": true}),
        "fillet" => json!({"a": 0, "b": 0, "radius": 1.0}),
        "split" => json!({"curve": 0, "at": zero}),
        "extrude" => json!({"curve": 0, "vector": up}),
        "revolve" => json!({"curve": 0, "origin": zero, "axis": up, "degrees": 360.0}),
        "transform" => json!({"on": "Surface", "ids": [], "transform": {"Move": zero},
                              "copy": false}),
        "delete" | "clear_mesh" | "unload" => json!({"on": "Surface", "ids": []}),
        "size_curve" => {
            json!({"curves": [], "sizing": data(&sf_model::sf_geom::Sizing::default())})
        }
        "size_surface" => json!({"surfaces": [], "size": null}),
        "mesh_curve" => json!({"curves": [], "element": "Bar", "options": mesh}),
        "mesh_surface" => json!({"surfaces": [], "options": mesh}),
        "load" => json!({"set": 1, "on": "Curve", "ids": [], "kind": {"ForceTotal": zero}}),
        "constraint" => json!({"set": 1, "on": "Curve", "ids": [], "dofs": 63, "value": 0.0}),
        "solid_box" => json!({"corner": zero, "size": [1.0, 1.0, 1.0]}),
        "solid_cylinder" => json!({"base": zero, "axis": up, "radius": 1.0, "height": 1.0}),
        "extrude_solid" => json!({"surface": 0, "vector": up}),
        "revolve_solid" => json!({"surface": 0, "origin": zero, "axis": up, "degrees": 360.0}),
        "mesh_solid" => json!({"solids": [], "options": data(&settings.geometry.tet),
                               "smoothing": settings.geometry.mesh.smoothing}),
        _ => return None,
    })
}

/// A map with one key that begins with a capital is a choice between kinds.
fn choice(v: &Value) -> Option<(&String, &Value)> {
    let o = v.as_object().filter(|o| o.len() == 1)?;
    o.iter()
        .next()
        .filter(|(k, _)| k.starts_with(char::is_uppercase))
}

fn merge_into(base: &mut Value, over: &Value, path: &str) -> Result<(), String> {
    if let (Some((a, inner)), Some((b, given))) = (choice(base), choice(over)) {
        if a == b && inner.is_object() {
            let key = a.clone();
            return merge_into(&mut base[&key], given, &format!("{path}.{key}"));
        }
        *base = over.clone();
        return Ok(());
    }
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            for (k, v) in over {
                let names = base.keys().cloned().collect::<Vec<_>>().join(", ");
                let slot = base
                    .get_mut(k)
                    .ok_or_else(|| format!("{path} has no key '{k}'; its keys are {names}"))?;
                merge_into(slot, v, &format!("{path}.{k}"))?;
            }
        }
        (base, over) => *base = over.clone(),
    }
    Ok(())
}

/// The script's options over the starting values; unknown keys are refused.
pub fn merged(template: &Value, given: &Value, what: &str) -> Result<Value, String> {
    let mut out = template.clone();
    if !given.is_null() {
        if out.is_object() && !given.is_object() {
            return Err(format!("{what} takes a map of options"));
        }
        merge_into(&mut out, given, what)?;
    }
    Ok(out)
}

/// Deep merge without refusing new keys; the caller checks the result.
pub fn overlay(base: &mut Value, over: &Value, what: &str) -> Result<(), String> {
    let Value::Object(over) = over else {
        return Err(format!("{what}: a map of fields is needed"));
    };
    let Value::Object(base) = base else {
        return Err(format!("{what} is not a map"));
    };
    let known: Vec<&str> = [
        "title",
        "solver",
        "kind",
        "subcases",
        "outputs",
        "params",
        "extra_lines",
        "solution",
        "settings",
        "id",
    ]
    .into();
    for (k, v) in over {
        if what == "analysis" && !known.contains(&k.as_str()) {
            return Err(format!(
                "an analysis has no field '{k}'; its fields are {}",
                known.join(", ")
            ));
        }
        match base.get_mut(k) {
            Some(slot) if slot.is_object() && v.is_object() && choice(v).is_none() => {
                overlay(slot, v, k)?
            }
            _ => {
                base.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(())
}

/// "123456" or a bit set.
pub fn dof_bits(v: &Value) -> Result<u8, String> {
    if let Some(text) = v.as_str() {
        return text.chars().try_fold(0u8, |bits, c| match c {
            '1'..='6' => Ok(bits | 1 << (c as u8 - b'1')),
            _ => Err(format!(
                "'{text}' is not a set of degrees of freedom 1 to 6"
            )),
        });
    }
    v.as_u64()
        .filter(|n| *n < 64)
        .map(|n| n as u8)
        .ok_or_else(|| "degrees of freedom are written as digits, such as \"123\"".into())
}

/// Turns every `dofs` written as digits into the bit set the operations use.
fn dofs_in(v: &mut Value) -> Result<(), String> {
    match v {
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if k == "dofs" && x.is_string() {
                    *x = json!(Dofs(dof_bits(x)?));
                } else {
                    dofs_in(x)?;
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                dofs_in(x)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn build<T: serde::de::DeserializeOwned>(
    template: Option<Value>,
    given: Option<&Value>,
    variant: &str,
    what: &str,
) -> Result<T, String> {
    let template = template.ok_or_else(|| format!("{what} is not available"))?;
    let given = given.unwrap_or(&Value::Null);
    let mut fields = merged(&template, given, what)?;
    dofs_in(&mut fields)?;
    let whole = json!({ variant: fields });
    serde_json::from_value(whole).map_err(|e| format!("{what}: {e}"))
}

fn variant_of<'a>(table: &[(&'a str, &'a str)], function: &str) -> Result<&'a str, String> {
    table
        .iter()
        .find(|t| t.0 == function)
        .map(|t| t.1)
        .ok_or_else(|| format!("there is no operation '{function}'"))
}

pub fn mesh(cfg: &MeshSettings, function: &str, given: Option<&Value>) -> Result<MeshOp, String> {
    let variant = variant_of(&MESH_OPS, function)?;
    let what = format!("mesh.{function}");
    build(mesh_template(cfg, function), given, variant, &what)
}

pub fn geometry(
    settings: &Settings,
    function: &str,
    given: Option<&Value>,
) -> Result<crate::geometry::Op, String> {
    let variant = variant_of(&GEOMETRY_OPS, function)?;
    let what = format!("geometry.{function}");
    build(geometry_template(settings, function), given, variant, &what)
}

/// An operation as `(function, options)`.
pub fn call_of<T: serde::Serialize>(
    table: &[(&'static str, &'static str)],
    op: &T,
) -> Option<(&'static str, Value)> {
    let v = serde_json::to_value(op).ok()?;
    let (variant, fields) = match v {
        Value::String(name) => (name, Value::Null),
        Value::Object(o) => o.into_iter().next()?,
        _ => return None,
    };
    let function = table.iter().find(|t| t.1 == variant)?.0;
    Some((function, fields))
}

fn form_template() -> Value {
    data(&crate::tools::ops::Form::default())
}

const PICK_FIELDS: [&str; 7] = [
    "nodes",
    "elements",
    "groups",
    "properties",
    "second",
    "sets",
    "vectors",
];

/// A tool dialog's fields: the given ones over the defaults. Pick boxes also
/// take a list of ids.
pub fn form(given: Option<&Value>) -> Result<crate::tools::ops::Form, String> {
    let mut given = given.cloned().unwrap_or(Value::Null);
    if let Some(o) = given.as_object_mut() {
        for key in PICK_FIELDS {
            if let Some(Value::Array(a)) = o.get(key) {
                let text = a
                    .iter()
                    .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string))
                    .collect::<Vec<_>>()
                    .join(",");
                o.insert(key.to_string(), Value::String(text));
            }
        }
    }
    let whole = merged(&form_template(), &given, "options")?;
    serde_json::from_value(whole).map_err(|e| format!("options: {e}"))
}

pub fn form_fields() -> Result<Value, String> {
    Ok(form_template())
}

/// The fields of a form that are not the defaults: what recording writes.
pub fn form_changes(form: &crate::tools::ops::Form) -> Value {
    let (now, start) = (data(form), form_template());
    let mut out = Map::new();
    if let Value::Object(now) = now {
        for (k, v) in now {
            if start.get(&k) != Some(&v) {
                out.insert(k, v);
            }
        }
    }
    Value::Object(out)
}

pub fn check_kind(options: &Value) -> Result<CheckKind, String> {
    let name = options
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("mesh.check takes #{kind: ..}")?;
    CheckKind::ALL
        .into_iter()
        .find(|k| check_kind_key(*k) == name)
        .ok_or_else(|| {
            format!(
                "there is no mesh check '{name}'; the checks are {}",
                CheckKind::ALL.map(check_kind_key).join(", ")
            )
        })
}

pub fn check_kind_key(k: CheckKind) -> &'static str {
    match k {
        CheckKind::FreeEdges => "free_edges",
        CheckKind::FreeFaces => "free_faces",
        CheckKind::Coincident => "coincident",
        CheckKind::Duplicates => "duplicates",
        CheckKind::Normals => "normals",
        CheckKind::Unreferenced => "unreferenced",
        CheckKind::Mass => "mass",
    }
}

pub fn type_key(t: sf_solve::AnalysisType) -> &'static str {
    use sf_solve::AnalysisType as A;
    match t {
        A::Static => "static",
        A::Modes => "modes",
        A::PrestressedModes => "prestressed_modes",
        A::Buckling => "buckling",
        A::NonlinearStatic => "nonlinear_static",
        A::SteadyHeat => "steady_heat",
        A::TransientHeat => "transient_heat",
        A::FrequencyModal => "frequency_modal",
        A::FrequencyDirect => "frequency_direct",
        A::TransientModal => "transient_modal",
        A::TransientDirect => "transient_direct",
        A::ResponseSpectrum => "response_spectrum",
        A::ComplexModes => "complex_modes",
    }
}

pub fn type_from(key: &str) -> Result<sf_solve::AnalysisType, String> {
    sf_solve::AnalysisType::ALL
        .into_iter()
        .find(|t| type_key(*t) == key)
        .ok_or_else(|| {
            format!(
                "there is no analysis type '{key}'; the types are {}",
                sf_solve::AnalysisType::ALL.map(type_key).join(", ")
            )
        })
}

pub fn formulation(f: &sf_solve::Formulation) -> Value {
    json!({
        "key": f.key(),
        "element": f.kind.name(),
        "value": f.default,
        "choices": f.choices.iter().map(|c| c.0).collect::<Vec<_>>(),
    })
}

pub fn envelope_kind(key: &str) -> Result<Envelope, String> {
    match key {
        "max" => Ok(Envelope::Max),
        "min" => Ok(Envelope::Min),
        "absmax" => Ok(Envelope::AbsMax),
        other => Err(format!(
            "there is no envelope '{other}': max, min or absmax"
        )),
    }
}

/// An output set as CSV: one column of ids, one per vector, per location.
pub fn set_csv(set: &ResultSet) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = String::from("vector,location,id,value\n");
    for v in &set.vectors {
        for (id, value) in v.ids.iter().zip(&v.values) {
            out.push_str(&format!(
                "{},{:?},{id},{value}\n",
                quote(&v.name),
                v.location
            ));
        }
    }
    out
}

pub const CHECK_TYPES: [(&str, CheckType); 4] = [
    ("laminate", CheckType::Laminate),
    ("isotropic", CheckType::Isotropic),
    ("buckling", CheckType::Buckling),
    ("fastener", CheckType::Fastener),
];

pub const CALCULATORS: [crate::checks::calc::Calculator; 9] = {
    use crate::checks::calc::Calculator as C;
    [
        C::Flexibility,
        C::Bonded,
        C::Crippling,
        C::Column,
        C::RambergOsgood,
        C::Sandwich,
        C::Notched,
        C::Fatigue,
        C::CrackGrowth,
    ]
};

/// Values as the check and calculator inputs hold them: text.
pub fn strings(v: &Value) -> Result<BTreeMap<String, String>, String> {
    let Some(o) = v.as_object() else {
        return Err("a map of inputs is needed".into());
    };
    o.iter()
        .map(|(k, v)| {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Null => String::new(),
                _ => return Err(format!("input '{k}' must be a number, text or true/false")),
            };
            Ok((k.clone(), text))
        })
        .collect()
}

/// A check definition from `#{id, name, kind, selection, sets, values}`.
/// `selection` is `"all"`, `#{group: 1}`, `#{elements: [..]}` or `#{nodes: [..]}`.
pub fn check_def(given: &Value, next: u32, fresh: bool) -> Result<CheckDef, String> {
    let Some(o) = given.as_object() else {
        return Err("a check is a map with at least kind".into());
    };
    let kind_key = o
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("a check needs kind: \"laminate\", \"isotropic\", \"buckling\" or \"fastener\"")?;
    let kind = super::object::check_type(&kind_key.to_ascii_lowercase())?;
    let mut def = CheckDef::new(next, kind);
    for (k, v) in o {
        match k.as_str() {
            "kind" => {}
            "id" if fresh => return Err("checks.add chooses the id; use checks.put".into()),
            "id" => {
                def.id = v
                    .as_u64()
                    .and_then(|i| u32::try_from(i).ok())
                    .filter(|i| *i > 0)
                    .ok_or("id must be 1 or more")?
            }
            "name" => def.name = v.as_str().ok_or("name must be text")?.to_string(),
            "selection" => def.selection = selection(v)?,
            "sets" => {
                def.sets =
                    serde_json::from_value(v.clone()).map_err(|e| format!("sets: {e}"))?
            }
            "values" => def.values = strings(v)?,
            other => {
                return Err(format!(
                    "a check has no key '{other}'; its keys are id, name, kind, selection, sets, values"
                ))
            }
        }
    }
    Ok(def)
}

fn selection(v: &Value) -> Result<Selection, String> {
    let bad = || "selection is \"all\", #{group: n}, #{elements: [..]} or #{nodes: [..]}".into();
    if let Some(text) = v.as_str() {
        return if text.eq_ignore_ascii_case("all") {
            Ok(Selection::All)
        } else {
            Err(bad())
        };
    }
    let (key, value) = v
        .as_object()
        .filter(|o| o.len() == 1)
        .and_then(|o| o.iter().next())
        .ok_or_else(bad)?;
    let name = match key.to_ascii_lowercase().as_str() {
        "group" => "Group",
        "elements" => "Elements",
        "nodes" => "Nodes",
        _ => return Err(bad()),
    };
    serde_json::from_value(json!({ name: value })).map_err(|e| format!("selection: {e}"))
}

/// The definition as `checks.put` takes it.
pub fn check_literal(def: &CheckDef) -> Value {
    let kind = CHECK_TYPES
        .iter()
        .find(|t| t.1 == def.kind())
        .map_or("isotropic", |t| t.0);
    let selection = match &def.selection {
        Selection::All => json!("all"),
        Selection::Group(g) => json!({ "group": g }),
        Selection::Elements(e) => json!({ "elements": e }),
        Selection::Nodes(n) => json!({ "nodes": n }),
    };
    json!({
        "id": def.id, "name": def.name, "kind": kind, "selection": selection,
        "sets": def.sets, "values": def.values,
    })
}

pub fn field(f: &Field) -> Value {
    let (kind, choices) = match f.kind {
        FieldKind::Number => ("number", Vec::new()),
        FieldKind::Text => ("text", Vec::new()),
        FieldKind::Choice(c) => ("choice", c.to_vec()),
        FieldKind::Flag => ("flag", Vec::new()),
    };
    json!({
        "key": f.key, "label": f.label, "group": f.group, "kind": kind,
        "choices": choices, "value": f.default.to_string(),
    })
}

pub fn show_pane(s: &mut AppState, name: &str, shown: bool) -> Result<(), String> {
    let pane = Pane::from_key(name).ok_or_else(|| format!("there is no pane '{name}'"))?;
    if shown {
        s.settings.layout.activate(pane);
    } else {
        s.settings.layout.set_shown(pane, false);
    }
    s.save_settings();
    Ok(())
}

pub fn set_theme(s: &mut AppState, dark: bool) {
    s.settings.theme = if dark {
        ThemeChoice::Dark
    } else {
        ThemeChoice::Light
    };
    s.settings.appearance.follow_system = false;
    s.theme_override = None;
    s.save_settings();
}
