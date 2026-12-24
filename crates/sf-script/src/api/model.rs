//! `model`: the finite element model.

use super::*;
use crate::convert::to_dynamic;
use crate::entities::{self, Kind};
use rhai::{ImmutableString, Map};
use serde_json::json;
use sf_model::validate::Severity;
use sf_model::{edit, Function, FunctionDomain, Load, Model, Passthrough};

fn kind(name: &str) -> Fallible<Kind> {
    Kind::from_name(name).map_err(fail)
}

/// Reads the model.
fn read<H: Host, R>(c: &Ctx<H>, f: impl FnOnce(&Model) -> Result<R, String>) -> Fallible<R> {
    c.host(|h| f(h.model()))
}

/// Changes the model.
fn change<H: Host, R>(c: &Ctx<H>, f: impl FnOnce(&mut Model) -> Result<R, String>) -> Fallible<R> {
    c.host(|h| f(h.model_mut()))
}

/// Puts a new entity under the next free id.
fn create(m: &mut Model, k: Kind, mut data: Value) -> Result<i64, String> {
    let id = match entities::id_of(&data)?.filter(|i| *i > 0) {
        Some(i) if entities::exists(m, k, i) => {
            return Err(format!("{} {i} already exists", k.name()))
        }
        Some(i) => i,
        None => entities::next_id(m, k)?,
    };
    match data.as_object_mut() {
        Some(o) => {
            o.insert("id".into(), json!(id));
        }
        None => return Err(format!("{}: a map of fields is needed", k.name())),
    }
    entities::put(m, k, &data).map(i64::from)
}

fn must_get(m: &Model, k: Kind, i: u32) -> Result<Value, String> {
    entities::get(m, k, i)?.ok_or_else(|| format!("there is no {} {i}", k.name()))
}

/// Deletes, refusing when something else would be left pointing at nothing.
fn delete(m: &mut Model, k: Kind, i: u32) -> Result<(), String> {
    if !entities::exists(m, k, i) {
        return Err(format!("there is no {} {i}", k.name()));
    }
    match k {
        Kind::Node => edit::delete_nodes(m, &[i], false).map_err(|e| e.to_string()),
        Kind::Element => edit::delete_elements(m, &[i], false).map_err(|e| e.to_string()),
        Kind::Property => edit::delete_property(m, i, false).map_err(|e| e.to_string()),
        Kind::Material => edit::delete_material(m, i, false).map_err(|e| e.to_string()),
        _ => {
            let users = users_of(m, k, i);
            if users.is_empty() {
                entities::remove(m, k, i);
                Ok(())
            } else {
                Err(format!("{} {i} is used by {}", k.name(), users.join(", ")))
            }
        }
    }
}

fn set_section(m: &mut Model, name: &str, value: Value) -> Result<(), String> {
    if !crate::record::SECTIONS.contains(&name) {
        return Err(format!(
            "there is no part '{name}'; the parts are {}",
            crate::record::SECTIONS.join(", ")
        ));
    }
    let mut whole = serde_json::to_value(&*m).map_err(|e| e.to_string())?;
    if let Some(o) = whole.as_object_mut() {
        if value.is_null() {
            o.remove(name);
        } else {
            o.insert(name.to_string(), value);
        }
    }
    *m = serde_json::from_value(whole).map_err(|e| format!("{name}: {e}"))?;
    Ok(())
}

/// What refers to a set or a coordinate system.
fn users_of(m: &Model, k: Kind, i: u32) -> Vec<String> {
    let mut out = Vec::new();
    match k {
        Kind::LoadSet | Kind::LoadCombination => {
            out.extend(
                m.load_combinations
                    .values()
                    .filter(|c| c.terms.iter().any(|t| t.1 == i))
                    .map(|c| format!("combination {}", c.id)),
            );
            for a in m.analyses.values() {
                if a.subcases
                    .iter()
                    .any(|s| s.load_set == Some(i) || s.temperature_set == Some(i))
                {
                    out.push(format!("analysis {}", a.id));
                }
            }
        }
        Kind::ConstraintSet => {
            for a in m.analyses.values() {
                if a.subcases
                    .iter()
                    .any(|s| s.constraint_set == Some(i) || s.mpc_set == Some(i))
                {
                    out.push(format!("analysis {}", a.id));
                }
            }
        }
        Kind::CoordSys => {
            let nodes = m
                .nodes
                .values()
                .filter(|n| n.cs == i || n.out_cs == i)
                .count();
            if nodes > 0 {
                out.push(format!("{nodes} node(s)"));
            }
            out.extend(
                m.coord_systems
                    .values()
                    .filter(|c| c.ref_cs == i)
                    .map(|c| format!("coordsys {}", c.id)),
            );
        }
        _ => {}
    }
    out
}

fn issues(m: &Model) -> Value {
    let list = sf_model::validate::validate(m);
    Value::Array(
        list.iter()
            .map(|i| {
                let severity = match i.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                };
                json!({"severity": severity, "entity": i.entity.to_string(), "message": i.message})
            })
            .collect(),
    )
}

fn mass(m: &Model) -> Value {
    let s = sf_model::mass::mass_summary(m);
    let by: serde_json::Map<String, Value> = s
        .by_property
        .iter()
        .map(|(k, v)| (k.to_string(), json!(v)))
        .collect();
    json!({"mass": s.mass, "cg": s.cg, "inertia_cg": s.inertia_cg, "by_property": by, "skipped": s.skipped})
}

/// Appends to a list held by an entity (loads, constraints).
fn push_load(m: &mut Model, set: u32, load: Value) -> Result<i64, String> {
    let mut data = must_get(m, Kind::LoadSet, set)?;
    let list = data
        .get_mut("loads")
        .and_then(Value::as_array_mut)
        .ok_or("the load set has no load list")?;
    list.push(load);
    let n = list.len();
    entities::put(m, Kind::LoadSet, &data)?;
    Ok(n as i64 - 1)
}

/// The face of a heat load: two nodes of a solid, or a surface of a shell.
fn heat_face(face: &Dynamic) -> Fallible<(Option<(u32, u32)>, bool)> {
    let value = json(face)?;
    match value.as_str() {
        Some("top") => return Ok((None, false)),
        Some("bottom") => return Ok((None, true)),
        _ => {}
    }
    let pair: (u32, u32) = serde_json::from_value(value)
        .map_err(|_| fail("a face is [node, node], \"top\" or \"bottom\""))?;
    Ok((Some(pair), false))
}

fn push_heat(m: &mut Model, set: u32, load: Load) -> Result<i64, String> {
    let element = match &load {
        Load::HeatFlux { element, .. }
        | Load::Convection { element, .. }
        | Load::Radiation { element, .. } => Some(*element),
        _ => None,
    };
    if let Some(e) = element.filter(|e| !m.elements.contains_key(e)) {
        return Err(format!("there is no element {e}"));
    }
    push_load(
        m,
        set,
        serde_json::to_value(load).map_err(|e| e.to_string())?,
    )
}

pub(crate) fn register<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! f {
        ($signature:literal, $about:literal, $example:literal, |$c:ident $(, $a:ident : $t:ty)*| -> $out:ty $body:block) => {{
            let $c = ctx.clone();
            def!(r, $signature, $about, $example, move |_: ModelObj $(, $a: $t)*| -> Fallible<$out> { $body });
        }};
    }
    type S = ImmutableString;

    f!("count(kind) -> int", "Number of entities of a kind: node, element, material, property, coordsys, loadset, loadcombination, constraintset, group, analysis.", "let n = model.count(\"node\");", |c, k: S| -> i64 {
        let k = kind(&k)?;
        read(&c, |m| Ok(entities::count(m, k) as i64))
    });
    f!(
        "ids(kind) -> array",
        "All ids of a kind, ascending.",
        "for id in model.ids(\"element\") { print(id); }",
        |c, k: S| -> Array {
            let k = kind(&k)?;
            read(&c, |m| {
                Ok(entities::ids(m, k)
                    .into_iter()
                    .map(|i| Dynamic::from(i64::from(i)))
                    .collect())
            })
        }
    );
    f!(
        "exists(kind, id) -> bool",
        "Whether that entity exists.",
        "if model.exists(\"node\", 1) { print(\"yes\"); }",
        |c, k: S, i: i64| -> bool {
            let (k, i) = (kind(&k)?, id(i)?);
            read(&c, |m| Ok(entities::exists(m, k, i)))
        }
    );
    f!(
        "get(kind, id) -> map",
        "Every field of one entity. Degrees of freedom are digit strings.",
        "let n = model.get(\"node\", 1); print(n.xyz);",
        |c, k: S, i: i64| -> Dynamic {
            let (k, i) = (kind(&k)?, id(i)?);
            read(&c, |m| must_get(m, k, i).map(|v| to_dynamic(&v)))
        }
    );
    f!(
        "list(kind) -> array",
        "Every entity of a kind, as maps.",
        "for p in model.list(\"property\") { print(p.title); }",
        |c, k: S| -> Array {
            let k = kind(&k)?;
            read(&c, |m| {
                entities::ids(m, k)
                    .into_iter()
                    .map(|i| must_get(m, k, i).map(|v| to_dynamic(&v)))
                    .collect()
            })
        }
    );
    f!(
        "find(kind, title) -> id or ()",
        "Id of the first entity with that title.",
        "let al = model.find(\"material\", \"Aluminium\");",
        |c, k: S, title: S| -> Dynamic {
            let k = kind(&k)?;
            read(&c, |m| {
                Ok(entities::find(m, k, &title)?
                    .map_or(Dynamic::UNIT, |i| Dynamic::from(i64::from(i))))
            })
        }
    );
    f!(
        "next_id(kind) -> int",
        "The id a new entity of the kind would get.",
        "let id = model.next_id(\"node\");",
        |c, k: S| -> i64 {
            let k = kind(&k)?;
            read(&c, |m| entities::next_id(m, k).map(i64::from))
        }
    );
    f!("add(kind, fields) -> id", "Creates an entity from all its fields; the id is assigned unless given.", "model.add(\"coordsys\", #{title: \"c\", kind: \"Cylindrical\", ref_cs: 0, origin: [0,0,0], z_point: [0,0,1], xz_point: [1,0,0]});", |c, k: S, data: Map| -> i64 {
        let k = kind(&k)?;
        let data = json(&Dynamic::from_map(data))?;
        change(&c, |m| create(m, k, data))
    });
    f!("put(kind, fields) -> id", "Creates or replaces the entity whose id is in the fields.", "model.put(\"node\", #{id: 5, cs: 0, xyz: [1.0, 0.0, 0.0], out_cs: 0, permanent_spc: \"\"});", |c, k: S, data: Map| -> i64 {
        let k = kind(&k)?;
        let data = json(&Dynamic::from_map(data))?;
        change(&c, |m| entities::put(m, k, &data).map(i64::from))
    });
    f!(
        "update(kind, id, fields)",
        "Changes the given fields of one entity; maps inside are merged.",
        "model.update(\"property\", 1, #{data: #{Shell: #{thickness: 3.0}}});",
        |c, k: S, i: i64, patch: Map| -> () {
            let (k, i) = (kind(&k)?, id(i)?);
            let patch = json(&Dynamic::from_map(patch))?;
            change(&c, |m| {
                let mut data = must_get(m, k, i)?;
                entities::merge(&mut data, &patch);
                if entities::id_of(&data)? != Some(i) {
                    return Err("an update cannot change the id".into());
                }
                entities::put(m, k, &data).map(drop)
            })
        }
    );
    f!(
        "delete(kind, id)",
        "Deletes an entity; refused while something refers to it.",
        "model.delete(\"element\", 3);",
        |c, k: S, i: i64| -> () {
            let (k, i) = (kind(&k)?, id(i)?);
            change(&c, |m| delete(m, k, i))
        }
    );
    f!(
        "remove(kind, id)",
        "Removes an entity without looking for references (used by recorded scripts).",
        "model.remove(\"node\", 3);",
        |c, k: S, i: i64| -> () {
            let (k, i) = (kind(&k)?, id(i)?);
            change(&c, |m| {
                entities::remove(m, k, i)
                    .then_some(())
                    .ok_or_else(|| format!("there is no {} {i}", k.name()))
            })
        }
    );
    f!("clear()", "Empties the model.", "model.clear();", |c| -> (
    ) {
        change(&c, |m| {
            *m = Model::default();
            Ok(())
        })
    });
    f!(
        "title() -> string",
        "The model title.",
        "print(model.title());",
        |c| -> String { read(&c, |m| Ok(m.title.clone())) }
    );
    f!(
        "set_title(title)",
        "Sets the model title.",
        "model.set_title(\"Wing rib\");",
        |c, t: S| -> () {
            change(&c, |m| {
                m.title = t.to_string();
                Ok(())
            })
        }
    );
    f!(
        "units() -> string",
        "The units label. Never used in a calculation.",
        "print(model.units());",
        |c| -> String { read(&c, |m| Ok(m.units.clone())) }
    );
    f!(
        "set_units(label)",
        "Sets the units label.",
        "model.set_units(\"N, mm, t, s\");",
        |c, t: S| -> () {
            change(&c, |m| {
                m.units = t.to_string();
                Ok(())
            })
        }
    );
    f!(
        "passthrough() -> array",
        "Deck text kept unread by importers, as #{dialect, text}.",
        "print(model.passthrough().len());",
        |c| -> Dynamic {
            read(&c, |m| {
                serde_json::to_value(&m.passthrough)
                    .map(|v| to_dynamic(&v))
                    .map_err(|e| e.to_string())
            })
        }
    );
    f!(
        "set_passthrough(list)",
        "Replaces the kept deck text.",
        "model.set_passthrough([#{dialect: \"Nastran\", text: \"PARAM,AUTOSPC,YES\"}]);",
        |c, list: Array| -> () {
            let v = json(&Dynamic::from_array(list))?;
            let list: Vec<Passthrough> = serde_json::from_value(v).map_err(fail)?;
            change(&c, |m| {
                m.passthrough = list;
                Ok(())
            })
        }
    );

    f!(
        "set_section(name, data)",
        "Replaces a whole part of the model that is not a list of entities: functions, geometry, connections, group_rules, colors, solid_options or bush_data; () empties it. Recordings use it.",
        "model.set_section(\"colors\", ());",
        |c, name: ImmutableString, data: Dynamic| -> () {
            let value = json(&data)?;
            change(&c, |m| set_section(m, &name, value))
        }
    );

    // Short ways to make the common entities.
    for with_cs in [false, true] {
        let c = ctx.clone();
        let add = move |x: Dynamic, y: Dynamic, z: Dynamic, cs: i64| -> Fallible<i64> {
            let xyz = [number(&x, "x")?, number(&y, "y")?, number(&z, "z")?];
            let cs = id(cs)?;
            change(&c, |m| {
                create(
                    m,
                    Kind::Node,
                    json!({"cs": cs, "xyz": xyz, "out_cs": 0, "permanent_spc": ""}),
                )
            })
        };
        if with_cs {
            def!(
                r,
                "add_node(x, y, z, cs) -> id",
                "A node with coordinates in system `cs`.",
                "model.add_node(10.0, 90.0, 0.0, 1);",
                move |_: ModelObj, x: Dynamic, y: Dynamic, z: Dynamic, cs: i64| add(x, y, z, cs)
            );
        } else {
            def!(
                r,
                "add_node(x, y, z) -> id",
                "A node in the basic system.",
                "let n = model.add_node(0.0, 0.0, 0.0);",
                move |_: ModelObj, x: Dynamic, y: Dynamic, z: Dynamic| add(x, y, z, 0)
            );
        }
    }
    f!("add_element(kind, property, nodes) -> id", "An element of kind Rod, Bar, Beam, Tria3, Quad4, Tetra4, Hexa8, ... (node order as Nastran). Use property 0 where there is none.", "model.add_element(\"Quad4\", 1, [1, 2, 3, 4]);", |c, shape: S, pid: i64, nodes: Array| -> i64 {
        let pid = id(pid)?;
        let nodes = id_list(&nodes, "nodes")?;
        let element_kind: sf_model::ElementKind =
            serde_json::from_value(json!(shape.as_str())).map_err(|_| fail(format!("there is no element kind '{shape}'")))?;
        if element_kind.node_count().is_some_and(|n| n != nodes.len()) {
            return Err(fail(format!("{shape} has {} nodes, not {}", element_kind.node_count().unwrap_or(0), nodes.len())));
        }
        use sf_model::ElementKind as E;
        let extra = match element_kind {
            E::Tria3 | E::Quad4 | E::Tria6 | E::Quad8 => json!({"Shell": {"material_angle": {"Theta": 0.0}, "z_offset": 0.0, "corner_thickness": null}}),
            E::Bar | E::Beam | E::Bush => json!({"Line": {"orient": {"Vector": [0.0, 1.0, 0.0]}, "offset_a": [0.0, 0.0, 0.0], "offset_b": [0.0, 0.0, 0.0], "pins_a": "", "pins_b": ""}}),
            _ => json!("None"),
        };
        change(&c, |m| {
            if let Some(missing) = nodes.iter().find(|n| !m.nodes.contains_key(n)) {
                return Err(format!("there is no node {missing}"));
            }
            create(m, Kind::Element, json!({"kind": shape.as_str(), "pid": pid, "nodes": nodes, "extra": extra}))
        })
    });
    f!(
        "add_isotropic(title, e, nu, rho) -> id",
        "An isotropic material.",
        "let al = model.add_isotropic(\"Aluminium\", 72000.0, 0.33, 2.8e-9);",
        |c, title: S, e: Dynamic, nu: Dynamic, rho: Dynamic| -> i64 {
            let (e, nu, rho) = (number(&e, "E")?, number(&nu, "nu")?, number(&rho, "rho")?);
            change(&c, |m| {
                create(
                    m,
                    Kind::Material,
                    json!({"title": title.as_str(), "data": {"Isotropic": {"e": e, "g": null, "nu": nu, "rho": rho, "alpha": 0.0, "tref": 0.0, "ge": 0.0, "allowables": [0.0, 0.0, 0.0]}}, "thermal": null}),
                )
            })
        }
    );
    f!(
        "add_shell_property(title, material, thickness) -> id",
        "A homogeneous shell property.",
        "let p = model.add_shell_property(\"Skin\", al, 2.0);",
        |c, title: S, mid: i64, t: Dynamic| -> i64 {
            let (mid, t) = (id(mid)?, number(&t, "thickness")?);
            change(&c, |m| {
                if !m.materials.contains_key(&mid) {
                    return Err(format!("there is no material {mid}"));
                }
                create(
                    m,
                    Kind::Property,
                    json!({"title": title.as_str(), "data": {"Shell": {"mid": mid, "thickness": t, "mid_bend": mid, "bend_ratio": 1.0, "mid_shear": mid, "shear_ratio": 0.833333, "nsm": 0.0, "z1": null, "z2": null, "mid_coupling": null}}}),
                )
            })
        }
    );
    f!(
        "add_load_set(title) -> id",
        "An empty load set.",
        "let loads = model.add_load_set(\"Tip load\");",
        |c, title: S| -> i64 {
            change(&c, |m| {
                create(
                    m,
                    Kind::LoadSet,
                    json!({"title": title.as_str(), "loads": []}),
                )
            })
        }
    );
    f!(
        "add_function(title, domain, points) -> id",
        "A table of [x, factor] pairs against \"time\", \"frequency\" or \"temperature\".",
        "model.add_function(\"Ramp\", \"time\", [[0.0, 0.0], [1.0, 1.0]]);",
        |c, title: S, domain: S, points: Array| -> i64 {
            let domain = match domain.as_str() {
                "time" => FunctionDomain::Time,
                "frequency" => FunctionDomain::Frequency,
                "temperature" => FunctionDomain::Temperature,
                other => {
                    return Err(fail(format!(
                        "\"{other}\" is not time, frequency or temperature"
                    )))
                }
            };
            let points: Vec<[f64; 2]> =
                serde_json::from_value(json(&Dynamic::from_array(points))?).map_err(fail)?;
            if points.is_empty() || points.windows(2).any(|w| w[1][0] < w[0][0]) {
                return Err(fail("the first column must rise"));
            }
            change(&c, |m| {
                let id = m
                    .functions
                    .keys()
                    .next_back()
                    .map_or(1, |i| i.saturating_add(1));
                m.functions.insert(
                    id,
                    Function {
                        id,
                        title: title.to_string(),
                        domain,
                        points,
                        ..Function::default()
                    },
                );
                Ok(i64::from(id))
            })
        }
    );
    f!(
        "add_heat_source(set, node, power) -> index",
        "Heat put into a node.",
        "model.add_heat_source(1, 3, 20.0);",
        |c, set: i64, node: i64, p: Dynamic| -> i64 {
            let (set, node, power) = (id(set)?, id(node)?, number(&p, "power")?);
            change(&c, |m| {
                if !m.nodes.contains_key(&node) {
                    return Err(format!("there is no node {node}"));
                }
                push_load(
                    m,
                    set,
                    json!({"HeatSource": {"node": node, "power": power}}),
                )
            })
        }
    );
    f!(
        "add_heat_generation(set, element, power) -> index",
        "Heat generated in an element, per unit volume.",
        "model.add_heat_generation(1, 4, 0.2);",
        |c, set: i64, element: i64, p: Dynamic| -> i64 {
            let (set, element, power) = (id(set)?, id(element)?, number(&p, "power")?);
            change(&c, |m| {
                if !m.elements.contains_key(&element) {
                    return Err(format!("there is no element {element}"));
                }
                push_load(
                    m,
                    set,
                    json!({"HeatGeneration": {"element": element, "power": power}}),
                )
            })
        }
    );
    f!(
        "add_heat_flux(set, element, face, flux) -> index",
        "Heat flux into a face. face: [node, node] of a solid; \"top\" or \"bottom\" of a shell.",
        "model.add_heat_flux(1, 4, \"top\", 10.0);",
        |c, set: i64, element: i64, face: Dynamic, flux: Dynamic| -> i64 {
            let (set, element, flux) = (id(set)?, id(element)?, number(&flux, "flux")?);
            let (pair, bottom) = heat_face(&face)?;
            change(&c, |m| {
                push_heat(
                    m,
                    set,
                    Load::HeatFlux {
                        element,
                        face: pair,
                        flux,
                        bottom,
                    },
                )
            })
        }
    );
    f!(
        "add_convection(set, element, face, coefficient, ambient) -> index",
        "Convection from a face to an ambient temperature. face as in add_heat_flux.",
        "model.add_convection(1, 4, \"bottom\", 0.05, 20.0);",
        |c, set: i64, element: i64, face: Dynamic, h: Dynamic, t: Dynamic| -> i64 {
            let (set, element) = (id(set)?, id(element)?);
            let (coefficient, ambient) = (number(&h, "coefficient")?, number(&t, "ambient")?);
            let (pair, bottom) = heat_face(&face)?;
            change(&c, |m| {
                push_heat(
                    m,
                    set,
                    Load::Convection {
                        element,
                        face: pair,
                        coefficient,
                        ambient,
                        bottom,
                        function: None,
                    },
                )
            })
        }
    );
    f!(
        "add_convection_table(set, element, face, function, ambient) -> index",
        "Convection whose film coefficient is a function of the surface temperature.",
        "model.add_convection_table(1, 4, \"top\", 2, 20.0);",
        |c, set: i64, element: i64, face: Dynamic, function: i64, t: Dynamic| -> i64 {
            let (set, element, function) = (id(set)?, id(element)?, id(function)?);
            let ambient = number(&t, "ambient")?;
            let (pair, bottom) = heat_face(&face)?;
            change(&c, |m| {
                let Some(f) = m
                    .functions
                    .get(&function)
                    .filter(|f| f.domain == FunctionDomain::Temperature)
                else {
                    return Err(format!("function {function} is not one of temperature"));
                };
                let coefficient = f.value(ambient).ok_or("the function has no points")?;
                push_heat(
                    m,
                    set,
                    Load::Convection {
                        element,
                        face: pair,
                        coefficient,
                        ambient,
                        bottom,
                        function: Some(function),
                    },
                )
            })
        }
    );
    f!(
        "add_radiation(set, element, face, emissivity, ambient) -> index",
        "Radiation from a face to an ambient temperature. face as in add_heat_flux.",
        "model.add_radiation(1, 4, \"top\", 0.8, 20.0);",
        |c, set: i64, element: i64, face: Dynamic, e: Dynamic, t: Dynamic| -> i64 {
            let (set, element) = (id(set)?, id(element)?);
            let (emissivity, ambient) = (number(&e, "emissivity")?, number(&t, "ambient")?);
            let (pair, bottom) = heat_face(&face)?;
            change(&c, |m| {
                push_heat(
                    m,
                    set,
                    Load::Radiation {
                        element,
                        face: pair,
                        emissivity,
                        ambient,
                        bottom,
                    },
                )
            })
        }
    );
    f!(
        "add_constraint_set(title) -> id",
        "An empty constraint set.",
        "let fix = model.add_constraint_set(\"Root\");",
        |c, title: S| -> i64 {
            change(&c, |m| {
                create(
                    m,
                    Kind::ConstraintSet,
                    json!({"title": title.as_str(), "spcs": [], "equations": []}),
                )
            })
        }
    );
    for (sig, about, example, variant) in [
        (
            "add_force(set, node, vector) -> index",
            "A nodal force in the basic system.",
            "model.add_force(1, 22, [0.0, 0.0, -10.0]);",
            "Force",
        ),
        (
            "add_moment(set, node, vector) -> index",
            "A nodal moment in the basic system.",
            "model.add_moment(1, 22, [5.0, 0.0, 0.0]);",
            "Moment",
        ),
    ] {
        let c = ctx.clone();
        let name = r.note(sig, about, example);
        r.engine.register_fn(
            name,
            move |_: ModelObj, set: i64, node: i64, v: Array| -> Fallible<i64> {
                let (set, node, v) = (id(set)?, id(node)?, vector(&v, "vector")?);
                change(&c, |m| {
                    if !m.nodes.contains_key(&node) {
                        return Err(format!("there is no node {node}"));
                    }
                    push_load(
                        m,
                        set,
                        json!({variant: {"node": node, "cs": 0, "vector": v}}),
                    )
                })
            },
        );
    }
    f!(
        "add_pressure(set, element, pressure) -> index",
        "A normal pressure on a shell element.",
        "model.add_pressure(1, 4, 0.01);",
        |c, set: i64, element: i64, p: Dynamic| -> i64 {
            let (set, element, p) = (id(set)?, id(element)?, number(&p, "pressure")?);
            change(&c, |m| {
                if !m.elements.contains_key(&element) {
                    return Err(format!("there is no element {element}"));
                }
                push_load(
                    m,
                    set,
                    json!({"Pressure": {"element": element, "pressure": p, "face": null, "direction": null}}),
                )
            })
        }
    );
    f!(
        "add_gravity(set, acceleration) -> index",
        "An acceleration on the whole model, basic system.",
        "model.add_gravity(1, [0.0, 0.0, -9810.0]);",
        |c, set: i64, v: Array| -> i64 {
            let (set, v) = (id(set)?, vector(&v, "acceleration")?);
            change(&c, |m| {
                push_load(m, set, json!({"Gravity": {"cs": 0, "accel": v}}))
            })
        }
    );
    f!(
        "add_spc(set, node, dofs)",
        "Fixes the given degrees of freedom of a node.",
        "model.add_spc(1, 1, \"123456\");",
        |c, set: i64, node: i64, d: S| -> () {
            let (set, node) = (id(set)?, id(node)?);
            change(&c, |m| {
                if !m.nodes.contains_key(&node) {
                    return Err(format!("there is no node {node}"));
                }
                let mut data = must_get(m, Kind::ConstraintSet, set)?;
                let list = data
                    .get_mut("spcs")
                    .and_then(Value::as_array_mut)
                    .ok_or("the set has no constraint list")?;
                list.push(json!({"node": node, "dofs": d.as_str(), "value": 0.0}));
                entities::put(m, Kind::ConstraintSet, &data).map(drop)
            })
        }
    );
    f!(
        "add_combination(title, scale, terms) -> id",
        "A load combination: scale times the sum of [factor, load set] terms.",
        "model.add_combination(\"Ultimate\", 1.5, [[1.0, 1], [1.0, 2]]);",
        |c, title: S, scale: Dynamic, terms: Array| -> i64 {
            let scale = number(&scale, "scale")?;
            let terms = json(&Dynamic::from_array(terms))?;
            change(&c, |m| {
                create(
                    m,
                    Kind::LoadCombination,
                    json!({"title": title.as_str(), "scale": scale, "terms": terms}),
                )
            })
        }
    );
    f!(
        "add_group(title, nodes, elements) -> id",
        "A group of nodes and elements.",
        "model.add_group(\"root\", [1, 12], []);",
        |c, title: S, nodes: Array, elements: Array| -> i64 {
            let (nodes, elements) = (id_list(&nodes, "nodes")?, id_list(&elements, "elements")?);
            change(&c, |m| {
                create(
                    m,
                    Kind::Group,
                    json!({"title": title.as_str(), "nodes": nodes, "elements": elements}),
                )
            })
        }
    );
    f!(
        "add_static_analysis(title, solver, load_set, constraint_set) -> id",
        "A linear static analysis with one subcase. 0 means no set.",
        "model.add_static_analysis(\"Static\", \"mystran\", 1, 1);",
        |c, title: S, solver: S, load: i64, spc: i64| -> i64 {
            let set = |i: i64| -> Fallible<Value> {
                Ok(if i == 0 { Value::Null } else { json!(id(i)?) })
            };
            let (load, spc) = (set(load)?, set(spc)?);
            let outputs =
                serde_json::to_value(sf_model::OutputRequests::default()).map_err(fail)?;
            change(&c, |m| {
                create(
                    m,
                    Kind::Analysis,
                    json!({"title": title.as_str(), "solver": solver.as_str(), "kind": "Static",
                "subcases": [{"id": 1, "title": title.as_str(), "load_set": load, "constraint_set": spc, "mpc_set": null, "temperature_set": null}],
                "outputs": outputs, "params": {}, "extra_lines": []}),
                )
            })
        }
    );

    f!(
        "position(node) -> [x, y, z]",
        "Position of a node in the basic system.",
        "let p = model.position(5); print(p[0]);",
        |c, n: i64| -> Array {
            let n = id(n)?;
            read(&c, |m| {
                let node = m
                    .nodes
                    .get(&n)
                    .ok_or_else(|| format!("there is no node {n}"))?;
                let (frames, _) = sf_model::coords::Frames::new(m);
                let p = frames
                    .point_to_basic(node.cs, node.xyz)
                    .ok_or_else(|| format!("the coordinate system of node {n} cannot be used"))?;
                Ok(p.map(Dynamic::from).to_vec())
            })
        }
    );
    f!(
        "validate() -> array",
        "Model check findings as #{severity, entity, message}.",
        "for i in model.validate() { print(i.message); }",
        |c| -> Dynamic { read(&c, |m| Ok(to_dynamic(&issues(m)))) }
    );
    f!(
        "mass_summary() -> map",
        "Mass, centre of gravity and inertia: #{mass, cg, inertia_cg, by_property, skipped}.",
        "print(model.mass_summary().mass);",
        |c| -> Dynamic { read(&c, |m| Ok(to_dynamic(&mass(m)))) }
    );
    f!(
        "renumber_nodes(start, step)",
        "Renumbers every node and all references to them.",
        "model.renumber_nodes(1001, 1);",
        |c, start: i64, step: i64| -> () {
            let (start, step) = (id(start)?, id(step)?);
            change(&c, |m| {
                edit::renumber_nodes(m, start, step)
                    .map(drop)
                    .map_err(|e| e.to_string())
            })
        }
    );
    f!(
        "renumber_elements(start, step)",
        "Renumbers every element and all references to them.",
        "model.renumber_elements(1, 1);",
        |c, start: i64, step: i64| -> () {
            let (start, step) = (id(start)?, id(step)?);
            change(&c, |m| {
                edit::renumber_elements(m, start, step)
                    .map(drop)
                    .map_err(|e| e.to_string())
            })
        }
    );
    f!(
        "merge_coincident_nodes(tolerance) -> int",
        "Merges nodes closer than the tolerance, keeping the lower id. Returns how many went.",
        "let n = model.merge_coincident_nodes(0.001);",
        |c, tol: Dynamic| -> i64 {
            let tol = number(&tol, "tolerance")?;
            if tol < 0.0 {
                return Err(fail("the tolerance must not be negative"));
            }
            change(
                &c,
                |m| Ok(edit::merge_coincident_nodes(m, tol, true) as i64),
            )
        }
    );
}
