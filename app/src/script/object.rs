//! The application side of the script object model: each `object.function` of
//! `sf_script` is carried out with the same operations the menus use.

use super::ops;
use crate::checks::{self, CheckDef, CheckType, Progress};
use crate::commands::{self, Command};
use crate::entity::Kind;
use crate::gmsh::{self, cad, Engine};
use crate::meshing::{self, CheckKind};
use crate::post::Action as Post;
use crate::state::AppState;
use crate::tools::{self, Dialog};
use crate::{charting, geometry, solve};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sf_model::{Id, Model};
use std::path::Path;

type Answer = Result<Value, String>;

fn data<T: Serialize>(v: &T) -> Answer {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn typed<T: DeserializeOwned>(v: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("{what}: {e}"))
}

fn arg(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Null)
}

fn text(args: &[Value], i: usize) -> Result<&str, String> {
    arg(args, i)
        .as_str()
        .ok_or_else(|| format!("argument {} must be text", i + 1))
}

fn int(args: &[Value], i: usize) -> Result<u64, String> {
    arg(args, i)
        .as_u64()
        .ok_or_else(|| format!("argument {} must be a whole number of 0 or more", i + 1))
}

fn id(args: &[Value], i: usize) -> Result<Id, String> {
    Id::try_from(int(args, i)?).map_err(|_| format!("argument {} is not an id", i + 1))
}

fn set_index(args: &[Value], i: usize) -> Result<usize, String> {
    Ok(int(args, i)? as usize)
}

fn list<T: DeserializeOwned>(args: &[Value], i: usize, what: &str) -> Result<Vec<T>, String> {
    typed(arg(args, i), what)
}

/// Runs something that reports failure to the message log.
pub(super) fn logged<R>(s: &mut AppState, f: impl FnOnce(&mut AppState) -> R) -> Result<R, String> {
    let before = s.log.entries.len();
    let out = f(s);
    let errors: Vec<String> = s
        .log
        .entries
        .iter()
        .skip(before)
        .filter(|e| e.level == crate::log::Level::Error)
        .map(|e| e.text.trim().to_string())
        .collect();
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors.join(" "))
    }
}

/// Runs a command without the unsaved-changes question.
fn run_command(s: &mut AppState, cmd: Command, replaced: &mut bool) -> Answer {
    if !cmd.enabled(s) {
        return Err(format!("this cannot be done now: {}", cmd.disabled_note()));
    }
    *replaced |= matches!(cmd, Command::New | Command::OpenExample);
    logged(s, |s| commands::run(s, cmd))?;
    Ok(Value::Null)
}

/// A Gmsh program nobody has allowed is a refusal, not a question.
fn refuse_gmsh_question(s: &mut AppState) -> Result<(), String> {
    match s.gmsh.ask.take() {
        Some((found, _)) => Err(format!("refused: {}", solve::approve::refusal(&found.path))),
        None => Ok(()),
    }
}

fn mesh(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    match function {
        "check" => {
            let options = arg(args, 0);
            let kind: CheckKind = ops::check_kind(options)?;
            logged(s, |s| meshing::run(s, meshing::Action::Check(kind)))?;
            findings(s)
        }
        "quality" => {
            let options = ops::merged(
                &json!({"elements": null, "metric": "Aspect"}),
                arg(args, 0),
                "mesh.quality",
            )?;
            let action = meshing::Action::Quality {
                elements: typed(&options["elements"], "elements")?,
                metric: typed(&options["metric"], "metric")?,
            };
            logged(s, |s| meshing::run(s, action))?;
            findings(s)
        }
        _ => {
            if let Some(dialog) = match function {
                "hex" => Some(Dialog::HexMesh),
                "mid_surface" => Some(Dialog::MidSurface),
                "move_to" => Some(Dialog::MoveTo),
                "rotate_to" => Some(Dialog::RotateTo),
                "project" => Some(Dialog::Project),
                _ => None,
            } {
                return dialog_apply(s, dialog, args);
            }
            let op = ops::mesh(&s.settings.meshing, function, args.first())?;
            let report = op
                .apply_logged(s)
                .map_err(|e| format!("mesh.{function}: {e}"))?;
            Ok(report)
        }
    }
}

fn findings(s: &AppState) -> Answer {
    Ok(s.meshing.findings.as_ref().map_or(Value::Null, |f| {
        json!({
            "title": f.title,
            "lines": f.lines,
            "nodes": f.nodes,
            "elements": f.elements,
        })
    }))
}

impl meshing::ops::Op {
    /// Runs as from the menus; returns what was made.
    fn apply_logged(&self, s: &mut AppState) -> Result<Value, String> {
        let before = entities(&s.doc.model);
        let ran = logged(s, |s| meshing::ops::run(s, self).is_some())?;
        if !ran {
            return Err(s
                .meshing
                .message
                .clone()
                .unwrap_or_else(|| "the operation was refused".into()));
        }
        Ok(made(&before, &s.doc.model))
    }
}

/// (nodes, elements) that a model has.
fn entities(m: &Model) -> (Vec<Id>, Vec<Id>) {
    (
        m.nodes.keys().copied().collect(),
        m.elements.keys().copied().collect(),
    )
}

/// The ids of the nodes and elements that are new.
fn made(before: &(Vec<Id>, Vec<Id>), m: &Model) -> Value {
    let new = |old: &[Id], now: Vec<Id>| -> Vec<Id> {
        now.into_iter()
            .filter(|i| old.binary_search(i).is_err())
            .collect()
    };
    let (nodes, elements) = entities(m);
    json!({"nodes": new(&before.0, nodes), "elements": new(&before.1, elements)})
}

fn geometry_call(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    match function {
        "mesher" if args.is_empty() => Ok(json!(if gmsh::in_use(s) { "gmsh" } else { "built-in" })),
        "mesher" => {
            s.settings.gmsh.engine = match text(args, 0)? {
                "gmsh" => {
                    gmsh::locate(&s.settings, &s.solve.solver_dirs)?;
                    Engine::Gmsh
                }
                "built-in" => Engine::BuiltIn,
                other => return Err(format!("there is no mesher '{other}': gmsh or built-in")),
            };
            Ok(Value::Null)
        }
        "data" => data(&s.doc.model.geometry),
        "import_file" => {
            let path = std::path::PathBuf::from(text(args, 0)?);
            let before = s.doc.model.geometry.clone();
            let background = std::mem::replace(&mut s.background, false);
            let out = logged(s, |s| {
                geometry::import::open(s, path);
                geometry::import::start(s);
                s.geometry.import.take().and_then(|d| d.message)
            });
            s.background = background;
            match out? {
                Some(message) if s.doc.model.geometry == before => Err(message),
                _ => Ok(Value::Null),
            }
        }
        _ => {
            let op = ops::geometry(&s.settings, function, args.first())?;
            let before = entities(&s.doc.model);
            s.geometry.message = None;
            logged(s, |s| {
                gmsh::geometry(s, geometry::Action::Run(Box::new(op)));
            })?;
            refuse_gmsh_question(s)?;
            if let Some(message) = s.geometry.message.clone() {
                return Err(format!("geometry.{function}: {message}"));
            }
            Ok(made(&before, &s.doc.model))
        }
    }
}

fn cad_call(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    let open = |s: &AppState| -> Result<(), String> {
        s.gmsh
            .cad
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "no CAD shape is open: cad.import_file(path)".into())
    };
    let gmsh_run = |s: &mut AppState, action: gmsh::Action| -> Result<(), String> {
        logged(s, |s| gmsh::run(s, action))?;
        refuse_gmsh_question(s)
    };
    match function {
        "import_file" => {
            let path = std::path::PathBuf::from(text(args, 0)?);
            s.gmsh.cad = None;
            gmsh_run(s, gmsh::Action::ImportFile(path))?;
            open(s)?;
            cad_info(s)
        }
        "info" => cad_info(s),
        "size" => {
            open(s)?;
            let dim = u8::try_from(int(args, 0)?).map_err(|_| "dim is 0 to 3")?;
            let tag = int(args, 1)? as i64;
            let size = arg(args, 2).as_f64().ok_or("size must be a number")?;
            if let Some(c) = &mut s.gmsh.cad {
                if size > 0.0 {
                    c.sizes.insert((dim, tag), size);
                } else {
                    c.sizes.remove(&(dim, tag));
                }
            }
            Ok(Value::Null)
        }
        "fix" | "force" | "pressure" => {
            open(s)?;
            let dim = u8::try_from(int(args, 0)?).map_err(|_| "dim is 0 to 3")?;
            let tags: Vec<i64> = list(args, 1, "tags")?;
            let what = match function {
                "fix" => cad::What::Fixed(ops::dof_bits(arg(args, 2))?),
                "force" => cad::What::Force(typed(arg(args, 2), "total")?),
                _ => cad::What::Pressure(typed(arg(args, 2), "pressure")?),
            };
            if let Some(c) = &mut s.gmsh.cad {
                c.selected = tags.iter().map(|&t| (dim, t)).collect();
            }
            logged(s, |s| cad::attach(s, what))?;
            Ok(Value::Null)
        }
        "mesh" => {
            open(s)?;
            let g = &s.settings.gmsh;
            let defaults = json!({
                "solid": g.cad_solid, "quads": g.cad_quads, "parabolic": g.cad_parabolic,
                "size": g.cad_size, "property": g.cad_property,
            });
            let o = ops::merged(&defaults, arg(args, 0), "cad.mesh")?;
            s.settings.gmsh.cad_solid = typed(&o["solid"], "solid")?;
            s.settings.gmsh.cad_quads = typed(&o["quads"], "quads")?;
            s.settings.gmsh.cad_parabolic = typed(&o["parabolic"], "parabolic")?;
            s.settings.gmsh.cad_size = typed(&o["size"], "size")?;
            s.settings.gmsh.cad_property = typed(&o["property"], "property")?;
            let before = entities(&s.doc.model);
            gmsh_run(s, gmsh::Action::MeshCad)?;
            Ok(made(&before, &s.doc.model))
        }
        "delete_mesh" => {
            gmsh_run(s, gmsh::Action::DeleteCadMesh)?;
            Ok(Value::Null)
        }
        "close" => {
            s.gmsh.cad = None;
            Ok(Value::Null)
        }
        other => Err(format!("cad.{other} is not available")),
    }
}

fn cad_info(s: &AppState) -> Answer {
    let c = s.gmsh.cad.as_ref().ok_or("no CAD shape is open")?;
    let tags = |it: Vec<i64>| Value::from(it);
    Ok(json!({
        "path": c.shape.source.display().to_string(),
        "points": tags(c.shape.points.keys().copied().collect()),
        "curves": tags(c.shape.curves.keys().copied().collect()),
        "surfaces": tags(c.shape.surfaces.keys().copied().collect()),
        "solids": tags(c.shape.volumes.keys().copied().collect()),
        "bbox": c.shape.bbox(),
    }))
}

/// Carries out a tool dialog with the given fields over the defaults.
fn dialog_apply(s: &mut AppState, dialog: Dialog, args: &[Value]) -> Answer {
    let form = ops::form(args.first())?;
    let said = logged(s, |s| tools::ops::apply(s, dialog, &form))??;
    Ok(json!(said))
}

fn connect(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    let dialog = match function {
        "auto" => Dialog::AutoConnect,
        "connector" => Dialog::Connector,
        "fastener" => Dialog::Fastener,
        "property" => Dialog::ConnectionProperty,
        "region" => Dialog::ConnectionRegion,
        "delete" => {
            let which = id(args, 0)?;
            return logged(s, |s| tools::ops::delete_connection(s, which))?.map(Value::from);
        }
        "list" => {
            let all: Vec<&sf_model::assembly::Connection> =
                s.doc.model.connections.values().collect();
            return data(&all);
        }
        "fields" => return ops::form_fields(),
        other => return Err(format!("connect.{other} is not available")),
    };
    dialog_apply(s, dialog, args)
}

fn groups(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    match function {
        "operation" => dialog_apply(s, Dialog::GroupOperations, args),
        "auto" => dialog_apply(s, Dialog::AutoGroup, args),
        "color" => dialog_apply(s, Dialog::Color, args),
        "clear_color" => {
            let form = ops::form(args.first())?;
            logged(s, |s| tools::ops::color(s, &form, true))?.map(Value::from)
        }
        "add_rule" | "remove_rule" => {
            let group = id(args, 0)?;
            let rule = typed(arg(args, 1), "rule")?;
            logged(s, |s| {
                tools::ops::group_rule(s, group, rule, function == "add_rule")
            })??;
            Ok(Value::Null)
        }
        "apply_rules" => {
            s.doc.edit("Apply Group Rules", None, |m| {
                sf_model::assembly::apply_group_rules(m);
            });
            Ok(Value::Null)
        }
        other => Err(format!("groups.{other} is not available")),
    }
}

fn analysis_types() -> Value {
    Value::Array(
        sf_solve::AnalysisType::ALL
            .iter()
            .map(|t| json!({"key": ops::type_key(*t), "label": t.label()}))
            .collect(),
    )
}

fn found_analysis(m: &Model, i: Id) -> Result<&sf_model::Analysis, String> {
    m.analyses
        .get(&i)
        .ok_or_else(|| format!("there is no analysis {i}"))
}

fn update_analysis(s: &mut AppState, i: Id, fields: &Value) -> Result<(), String> {
    let mut whole = data(found_analysis(&s.doc.model, i)?)?;
    ops::overlay(&mut whole, fields, "analysis")?;
    whole["id"] = json!(i);
    let changed: sf_model::Analysis = typed(&whole, "analysis")?;
    s.doc.edit("Edit Analysis", None, |m| {
        m.analyses.insert(i, changed);
    });
    Ok(())
}

fn set_type(s: &mut AppState, i: Id, key: &str) -> Result<(), String> {
    let kind = ops::type_from(key)?;
    let mut a = found_analysis(&s.doc.model, i)?.clone();
    if !kind.apply(&mut a) {
        return Err(format!("analysis {i} cannot be made a {}", kind.label()));
    }
    s.doc.edit("Analysis Type", None, |m| {
        m.analyses.insert(i, a);
    });
    Ok(())
}

fn analysis(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    match function {
        "types" => Ok(analysis_types()),
        "solvers" => Ok(Value::Array(
            s.solve.registry.iter().map(|x| json!(x.key)).collect(),
        )),
        "solver_list" => Ok(Value::Array(
            s.solve
                .registry
                .iter()
                .map(|x| {
                    json!({
                        "key": x.key,
                        "name": x.name,
                        "experimental": x.maturity.badge().is_some(),
                        "reason": x.maturity.reason().unwrap_or_default(),
                    })
                })
                .collect(),
        )),
        "add" => {
            let key = text(args, 0)?;
            ops::type_from(key)?;
            let made = solve::new_analysis(s);
            set_type(s, made, key)?;
            if let Some(fields) = args.get(1) {
                update_analysis(s, made, fields)?;
            }
            Ok(json!(made))
        }
        "set_type" => {
            set_type(s, id(args, 0)?, text(args, 1)?)?;
            Ok(Value::Null)
        }
        "update" => {
            update_analysis(s, id(args, 0)?, arg(args, 1))?;
            Ok(Value::Null)
        }
        "get" => {
            let a = found_analysis(&s.doc.model, id(args, 0)?)?;
            let mut v = data(a)?;
            v["type"] = json!(ops::type_key(sf_solve::AnalysisType::of(a)));
            Ok(v)
        }
        "list" => Ok(Value::Array(
            s.doc
                .model
                .analyses
                .values()
                .map(|a| {
                    json!({
                        "id": a.id, "title": a.title, "solver": a.solver,
                        "type": ops::type_key(sf_solve::AnalysisType::of(a)),
                    })
                })
                .collect(),
        )),
        "copy" => {
            let from = id(args, 0)?;
            found_analysis(&s.doc.model, from)?;
            solve::copy_analysis(s, from);
            Ok(json!(s.solve.pane.selected))
        }
        "delete" => {
            let which = id(args, 0)?;
            found_analysis(&s.doc.model, which)?;
            solve::delete_analysis(s, which);
            Ok(Value::Null)
        }
        "preflight" => {
            let a = found_analysis(&s.doc.model, id(args, 0)?)?;
            let issues = solve::setup::check(
                &s.solve.registry,
                &s.doc.model,
                a,
                &s.settings,
                &s.solve.solver_dirs,
            );
            Ok(Value::Array(
                issues
                    .iter()
                    .map(|i| {
                        json!({
                            "severity": if i.severity == sf_solve::Severity::Error { "error" } else { "warning" },
                            "message": i.message,
                            "text": i.to_string(),
                        })
                    })
                    .collect(),
            ))
        }
        "deck" => {
            let a = found_analysis(&s.doc.model, id(args, 0)?)?;
            let deck = solve::setup::deck(&s.solve.registry, &s.doc.model, a, &s.settings)?;
            Ok(json!(deck.text))
        }
        "formulations" => {
            let a = found_analysis(&s.doc.model, id(args, 0)?)?;
            Ok(Value::Array(
                sf_solve::formulations(&a.solver)
                    .map(ops::formulation)
                    .collect(),
            ))
        }
        other => Err(format!("analysis.{other} is not available")),
    }
}

fn result_set(s: &AppState, n: usize) -> Result<&sf_model::ResultSet, String> {
    n.checked_sub(1)
        .and_then(|i| s.doc.results.sets.get(i))
        .ok_or_else(|| {
            format!(
                "there is no output set {n}; there are {}",
                s.doc.results.sets.len()
            )
        })
}

fn solve_call(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    match function {
        "start" => {
            let which = id(args, 0)?;
            solve::scripted::start(s, which).map(Value::from)
        }
        "status" => solve::scripted::status(s, int(args, 0)?),
        "jobs" => Ok(solve::scripted::all(s)),
        "log" => solve::scripted::log(s, int(args, 0)?),
        "cancel" => {
            solve::cancel(s, int(args, 0)?);
            Ok(Value::Null)
        }
        "provenance" => {
            let set = result_set(s, set_index(args, 0)?)?;
            data(&set.provenance)
        }
        "equilibrium" => {
            let set = result_set(s, set_index(args, 0)?)?;
            Ok(set
                .provenance
                .as_ref()
                .map_or(Value::Null, |p| json!(p.equilibrium)))
        }
        other => Err(format!("solve.{other} is not available")),
    }
}

/// Changes the results; the views take notice.
fn results_edit<R>(
    s: &mut AppState,
    f: impl FnOnce(&mut sf_model::Results) -> Result<R, String>,
) -> Result<R, String> {
    let out = f(&mut s.doc.results)?;
    s.doc.results_changed();
    Ok(out)
}

fn post(s: &mut AppState, function: &str, args: &[Value], replaced: &mut bool) -> Answer {
    use crate::post::calc;
    let action = |a: Post| Some(Command::Post(a));
    let command = match function {
        "toggle_deform" => action(Post::ToggleDeform),
        "toggle_contour" => action(Post::ToggleContour),
        "toggle_markers" => action(Post::ToggleMarkers),
        "toggle_animate" => action(Post::ToggleAnimate),
        "toggle_criteria" => action(Post::ToggleCriteria),
        "toggle_vectors" => action(Post::ToggleVectors),
        "toggle_freebody" => action(Post::ToggleFreebody),
        "step_frame" => action(Post::StepFrame(
            arg(args, 0).as_i64().ok_or("n must be a whole number")? as i32,
        )),
        "next_set" => action(Post::NextSet),
        "previous_set" => action(Post::PreviousSet),
        "summary" => action(Post::Summary),
        _ => None,
    };
    if let Some(command) = command {
        return run_command(s, command, replaced);
    }
    match function {
        "display" => display(s, arg(args, 0)),
        "output_vector" => dialog_apply(s, Dialog::OutputVector, args),
        "output_set" => dialog_apply(s, Dialog::OutputSet, args),
        "calculate" => dialog_apply(s, Dialog::Calculate, args),
        "formula" => {
            let sets: Vec<usize> = list(args, 0, "sets")?;
            let (name, expression) = (text(args, 1)?, text(args, 2)?);
            results_edit(s, |r| calc::calculate(r, &sets, name, expression)).map(Value::from)
        }
        "envelope" => {
            let sets: Vec<usize> = list(args, 0, "sets")?;
            let vectors: Vec<String> = list(args, 1, "vectors")?;
            let kind = ops::envelope_kind(text(args, 2)?)?;
            let title = text(args, 3)?;
            results_edit(s, |r| calc::envelope(r, &sets, &vectors, kind, title)).map(Value::from)
        }
        "combine" => {
            let terms: Vec<(usize, f64)> = list(args, 0, "terms")?;
            let title = text(args, 1)?;
            results_edit(s, |r| calc::combine(r, &terms, title)).map(Value::from)
        }
        "rename_set" => {
            let (set, title) = (set_index(args, 0)?, text(args, 1)?);
            results_edit(s, |r| calc::rename_set(r, set, title)).map(|()| Value::Null)
        }
        "copy_set" => {
            let set = set_index(args, 0)?;
            results_edit(s, |r| calc::copy_set(r, set)).map(Value::from)
        }
        "delete_set" => {
            let set = set_index(args, 0)?;
            results_edit(s, |r| calc::delete_set(r, set)).map(|()| Value::Null)
        }
        "rename_vector" => {
            let set = set_index(args, 0)?;
            let (from, to) = (text(args, 1)?, text(args, 2)?);
            results_edit(s, |r| calc::rename_vector(r, set, from, to)).map(|()| Value::Null)
        }
        "copy_vector" => {
            let set = set_index(args, 0)?;
            let (from, to) = (text(args, 1)?, text(args, 2)?);
            results_edit(s, |r| {
                calc::copy_vector(r, set, from)?;
                // The copy takes the default name; give it the one asked for.
                let made = r
                    .sets
                    .get(set - 1)
                    .and_then(|x| x.vectors.last())
                    .map(|v| v.name.clone())
                    .ok_or("the copy was not made")?;
                calc::rename_vector(r, set, &made, to)
            })
            .map(|()| Value::Null)
        }
        "delete_vector" => {
            let (set, name) = (set_index(args, 0)?, text(args, 1)?);
            results_edit(s, |r| calc::delete_vector(r, set, name)).map(|()| Value::Null)
        }
        "shown" => {
            let set = result_set(s, set_index(args, 0)?)?;
            let name = text(args, 1)?;
            let vector = set
                .vector(name)
                .ok_or_else(|| format!("the set has no vector '{name}'"))?;
            let o = ops::merged(
                &json!({"corners": false, "common": false}),
                arg(args, 2),
                "post.shown",
            )?;
            let shown = crate::post::averaging::shown(
                &s.doc.model,
                set,
                vector,
                o["corners"].as_bool().unwrap_or(false),
                o["common"].as_bool().unwrap_or(false),
            );
            let corners: Vec<Value> = shown
                .corners
                .iter()
                .map(|c| data(c.as_ref()))
                .collect::<Result<_, _>>()?;
            Ok(json!({
                "ids": shown.vector.ids,
                "values": shown.vector.values,
                "corners": corners,
                "notes": shown.notes,
            }))
        }
        "criteria" => {
            let (vector, set, verdicts) =
                crate::post::report::verdicts(s).ok_or("no criteria plot is shown")?;
            let failing: Vec<u32> = verdicts
                .iter()
                .filter(|v| v.fails)
                .map(|v| v.element)
                .collect();
            Ok(json!({
                "vector": vector,
                "set": set,
                "elements": verdicts.len(),
                "failing": failing,
            }))
        }
        "freebody" => {
            let b = crate::post::report::balance(s)?;
            let grids: Vec<Value> = b
                .forces
                .iter()
                .map(|f| json!({"node": f.node, "force": f.force, "moment": f.moment, "summed": f.summed}))
                .collect();
            Ok(json!({
                "force": b.force,
                "moment": b.moment,
                "point": b.point,
                "summed": b.summed,
                "grids": grids,
            }))
        }
        "save_csv" => {
            let set = result_set(s, set_index(args, 0)?)?;
            let csv = ops::set_csv(set);
            crate::safeio::write_atomic(Path::new(text(args, 1)?), csv.as_bytes())?;
            Ok(Value::Null)
        }
        other => Err(format!("post.{other} is not available")),
    }
}

/// The entries of an options map; a misspelt name is an error, not ignored.
fn options<'a>(
    value: &'a Value,
    known: &[&str],
    what: &str,
) -> Result<&'a serde_json::Map<String, Value>, String> {
    let map = value
        .as_object()
        .ok_or_else(|| format!("{what} takes a map of options"))?;
    match map.keys().find(|k| !known.contains(&k.as_str())) {
        Some(k) => Err(format!("{what} has no option '{k}': {}", known.join(", "))),
        None => Ok(map),
    }
}

/// `post.display`: the choices of the PostProcessing pane that belong to the
/// view and not to the settings.
fn display(s: &mut AppState, value: &Value) -> Answer {
    use crate::gfx::geometry::{DeformScale, Range};
    use crate::post::anim::Mode;
    let map = options(value, &crate::script::record::DISPLAY_KEYS, "post.display")?;
    let sets = s.doc.results.sets.len();
    let view = s.viewport_mut().ok_or("there is no graphics window")?;
    for key in crate::script::record::DISPLAY_KEYS {
        let Some(v) = map.get(key) else { continue };
        let flag = || v.as_bool().ok_or_else(|| format!("{key} is true or false"));
        let d = &mut view.display;
        match key {
            "output_set" => {
                d.output_set = match v.as_u64() {
                    None if v.is_null() => None,
                    Some(n) if n >= 1 && n <= sets as u64 => u32::try_from(n).ok(),
                    _ => return Err(format!("there is no output set {v}; there are {sets}")),
                }
            }
            "vector" => d.vector = typed(v, key)?,
            "contour" => d.contour = flag()?,
            "deform" => d.deform = flag()?,
            "deform_vector" => d.deform_vector = typed(v, key)?,
            "deform_scale" => {
                let factor: Option<f32> = typed(v, key)?;
                d.deform_scale = factor.map_or(DeformScale::Auto, DeformScale::Factor);
            }
            "range" => {
                let limits: Option<(f64, f64)> = typed(v, key)?;
                d.range = limits.map_or(Range::Auto, |(a, b)| Range::Manual(a, b));
            }
            "criteria" => d.criteria = flag()?,
            "vectors" => d.vectors = flag()?,
            "animation" => {
                let mode = match v.as_str() {
                    Some("off") => Mode::Off,
                    Some("single") => Mode::Single,
                    Some("sets") => Mode::Sets,
                    _ => return Err("animation is \"off\", \"single\" or \"sets\"".into()),
                };
                view.animate(mode);
            }
            _ => view.player.playing = flag()? && view.player.active(),
        }
    }
    Ok(Value::Null)
}

/// `app.data_table`: what the Data Table lists.
fn data_table(s: &mut AppState, value: &Value) -> Answer {
    let known = crate::script::record::TABLE_KEYS;
    let map = options(value, &known, "app.data_table")?;
    let t = &mut s.table;
    for key in known {
        let Some(v) = map.get(key) else { continue };
        let flag = || v.as_bool().ok_or_else(|| format!("{key} is true or false"));
        match key {
            "results" => t.results.on = flag()?,
            "kind" => {
                t.kind = match v.as_str() {
                    None => None,
                    Some(name) => Some(
                        Kind::from_key(name).ok_or_else(|| format!("there is no kind '{name}'"))?,
                    ),
                }
            }
            "sort" => t.sort = typed(v, key)?,
            "elements" => t.results.elements = flag()?,
            "all" => t.results.all = flag()?,
            "vectors" => t.results.chosen = typed(v, key)?,
            _ => t.results.sort = typed(v, key)?,
        }
    }
    Ok(Value::Null)
}

fn axis(name: &str) -> Result<charting::Axis, String> {
    use charting::Axis as A;
    Ok(match name {
        "time" => A::Time,
        "frequency" => A::Frequency,
        "mode_frequency" => A::ModeFrequency,
        "buckling_mode" => A::BucklingMode,
        "subcase" => A::Subcase,
        other => {
            return Err(format!(
            "there is no axis '{other}': time, frequency, mode_frequency, buckling_mode, subcase"
        ))
        }
    })
}

fn chart(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    let results = &s.doc.results;
    let history = |args: &[Value]| -> Result<Vec<[f64; 2]>, String> {
        let points =
            charting::history(results, axis(text(args, 0)?)?, text(args, 1)?, id(args, 2)?);
        if points.is_empty() {
            return Err("no output set has that vector at that id on that axis".into());
        }
        Ok(points)
    };
    match function {
        "axes" => Ok(json!([
            "time",
            "frequency",
            "mode_frequency",
            "buckling_mode",
            "subcase"
        ])),
        "vectors" => {
            let axis = charting::axis_of(results).ok_or("there are no results to chart")?;
            Ok(json!(charting::vector_names(results, axis)))
        }
        "history" => data(&history(args)?),
        "csv" => {
            let points = history(args)?;
            let mut out = format!("{},{}\n", text(args, 0)?, text(args, 1)?);
            for [x, y] in points {
                out.push_str(&format!("{x},{y}\n"));
            }
            crate::safeio::write_atomic(Path::new(text(args, 3)?), out.as_bytes())?;
            Ok(Value::Null)
        }
        other => Err(format!("chart.{other} is not available")),
    }
}

fn check_def(s: &AppState, i: u32) -> Result<CheckDef, String> {
    s.doc
        .checks
        .iter()
        .find(|c| c.id == i)
        .cloned()
        .ok_or_else(|| format!("there is no check {i}"))
}

fn run_one(s: &mut AppState, def: &CheckDef) -> Result<checks::CheckResult, String> {
    let result = checks::run(def, &s.doc.model, &s.doc.results, &Progress::default())?;
    checks::apply(&mut s.doc.results, &result);
    s.doc.results_changed();
    Ok(result)
}

fn margins(r: &checks::CheckResult) -> Value {
    let one = |o: &checks::Outcome| {
        json!({
            "entity": o.id, "margin": finite(o.eval.margin), "ratio": finite(o.eval.ratio),
            "index": finite(o.eval.index), "ply": o.eval.ply, "mode": o.eval.mode,
            "place": o.eval.place, "set": o.set,
        })
    };
    json!({
        "id": r.def.id,
        "name": r.def.name,
        "on": r.entity_word().to_ascii_lowercase(),
        "margin": r.critical().map(|c| finite(c.eval.margin)),
        "entity": r.critical().map(|c| c.id),
        "entities": r.outcomes.iter().map(one).collect::<Vec<_>>(),
        "skipped": r.skipped_count,
        "warnings": r.warnings,
        "error": null,
    })
}

/// An unloaded entity has an infinite margin; data holds no infinities.
fn finite(v: f64) -> f64 {
    v.clamp(f64::MIN, f64::MAX)
}

fn steps(trail: &checks::Trail) -> Value {
    Value::Array(
        trail
            .0
            .iter()
            .map(|step| {
                let value = match &step.value {
                    checks::Value::Num(v) => json!(finite(*v)),
                    checks::Value::Text(t) => json!(t),
                    checks::Value::Heading => Value::Null,
                };
                json!({"label": step.label, "value": value})
            })
            .collect(),
    )
}

fn checks_call(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    match function {
        "types" => Ok(Value::Array(
            ops::CHECK_TYPES.iter().map(|t| json!(t.0)).collect(),
        )),
        "list" => data(&s.doc.checks),
        "add" | "put" => {
            let next = s.doc.checks.iter().map(|c| c.id).max().unwrap_or(0) + 1;
            let def = ops::check_def(arg(args, 0), next, function == "add")?;
            let i = def.id;
            s.doc.edit_checks("Strength check", None, |list| {
                match list.iter_mut().find(|c| c.id == def.id) {
                    Some(old) => *old = def,
                    None => list.push(def),
                }
            });
            Ok(json!(i))
        }
        "remove" => {
            let which = id(args, 0)?;
            check_def(s, which)?;
            s.doc.edit_checks("Delete strength check", None, |c| {
                c.retain(|x| x.id != which)
            });
            Ok(Value::Null)
        }
        "fields" => {
            let def = check_def(s, id(args, 0)?)?;
            Ok(Value::Array(
                checks::fields(&def, &s.doc.model)
                    .iter()
                    .map(ops::field)
                    .collect(),
            ))
        }
        "run" => {
            let def = check_def(s, id(args, 0)?)?;
            let result = run_one(s, &def)?;
            Ok(margins(&result))
        }
        "run_all" => {
            let mut out = Vec::new();
            for def in s.doc.checks.clone() {
                out.push(match run_one(s, &def) {
                    Ok(r) => margins(&r),
                    Err(e) => json!({"id": def.id, "name": def.name, "margin": null, "entity": null, "entities": [], "error": e}),
                });
            }
            Ok(Value::Array(out))
        }
        "explain" => {
            let def = check_def(s, id(args, 0)?)?;
            let entity = id(args, 1)?;
            let result = run_one(s, &def)?;
            let trail = checks::explain(&result, &s.doc.model, &s.doc.results, entity)?;
            Ok(steps(&trail))
        }
        "load" => {
            let loaded = checks::store::load(Path::new(text(args, 0)?))?;
            s.doc
                .edit_checks("Load strength checks", None, |c| *c = loaded);
            Ok(Value::Null)
        }
        "save" => {
            let out = checks::store::text(&s.doc.checks)?;
            crate::safeio::write_atomic(Path::new(text(args, 0)?), out.as_bytes())?;
            Ok(Value::Null)
        }
        "report" | "report_csv" => {
            if s.doc.checks.is_empty() {
                return Err("the model has no strength checks".into());
            }
            let defs = s.doc.checks.clone();
            let ran: Vec<Result<checks::CheckResult, String>> =
                defs.iter().map(|d| run_one(s, d)).collect();
            let entries: Vec<checks::report::Entry> = defs
                .iter()
                .zip(&ran)
                .map(|(def, r)| checks::report::Entry {
                    def,
                    result: r.as_ref().map_err(String::as_str),
                })
                .collect();
            let file = s
                .doc
                .path
                .as_ref()
                .or(s.doc.source.as_ref())
                .map_or_else(|| "(not saved)".into(), |p| p.display().to_string());
            let out = if function == "report" {
                checks::report::html(
                    &s.doc.model.title,
                    &file,
                    &s.doc.model,
                    &s.doc.results,
                    &entries,
                )
            } else {
                checks::report::csv(&entries)
            };
            crate::safeio::write_atomic(Path::new(text(args, 0)?), out.as_bytes())?;
            Ok(Value::Null)
        }
        other => Err(format!("checks.{other} is not available")),
    }
}

fn calculator(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    use checks::calc::Calculator;
    let named = |args: &[Value]| -> Result<Calculator, String> {
        let name = text(args, 0)?;
        Calculator::from_key(name)
            .ok_or_else(|| format!("there is no calculator '{name}' (calc.list() lists them)"))
    };
    match function {
        "list" => Ok(Value::Array(
            ops::CALCULATORS.iter().map(|c| json!(c.key())).collect(),
        )),
        "fields" => {
            let out: Map<String, Value> = named(args)?
                .example()
                .iter()
                .map(|(k, v)| (k.to_string(), json!(v)))
                .collect();
            Ok(Value::Object(out))
        }
        "run" => {
            let c = named(args)?;
            let values = ops::strings(arg(args, 1))?;
            let out = c.run(&values)?;
            Ok(json!({
                "steps": steps(&out.steps),
                "warnings": out.warnings,
                "stiffness": out.stiffness,
            }))
        }
        "write_stiffness" => {
            let pid = id(args, 0)?;
            let which = set_index(args, 1)?;
            let k = arg(args, 2).as_f64().ok_or("stiffness must be a number")?;
            let mut outcome = Ok(());
            s.doc.edit("Write Stiffness", None, |m| {
                outcome = checks::calc::write_stiffness(m, pid, which, k);
            });
            outcome.map(|()| Value::Null)
        }
        other => Err(format!("calc.{other} is not available")),
    }
}

fn layout(s: &mut AppState, function: &str, args: &[Value], replaced: &mut bool) -> Answer {
    use crate::dock::Action as W;
    let window = match function {
        "tile_horizontal" => Some(W::TileHorizontal),
        "tile_vertical" => Some(W::TileVertical),
        "cascade" => Some(W::Cascade),
        "tab_views" => Some(W::TabViews),
        "activate_view" => Some(W::ActivateView(id(args, 0)?)),
        "save" => Some(W::SaveLayout(text(args, 0)?.to_string())),
        "load" => Some(W::LoadLayout(text(args, 0)?.to_string())),
        "delete" => Some(W::DeleteLayout(text(args, 0)?.to_string())),
        "import_file" => Some(W::ImportLayoutFrom(text(args, 0)?.into())),
        _ => None,
    };
    if let Some(action) = window {
        return run_command(s, Command::Window(action), replaced);
    }
    match function {
        "list" => Ok(json!(s.settings.layout.named.keys().collect::<Vec<_>>())),
        "export_file" => {
            let name = text(args, 0)?;
            let stored = s
                .settings
                .layout
                .named
                .get(name)
                .ok_or_else(|| format!("there is no layout called '{name}'"))?;
            let json = stored.to_json()?;
            crate::safeio::write_atomic(Path::new(text(args, 1)?), json.as_bytes())?;
            Ok(Value::Null)
        }
        "reset" => run_command(s, Command::ResetLayout, replaced),
        "new_view" => run_command(s, Command::NewView, replaced),
        "close_view" => run_command(s, Command::CloseView, replaced),
        "pane" => {
            let name = text(args, 0)?;
            let shown = arg(args, 1).as_bool().ok_or("shown is true or false")?;
            ops::show_pane(s, name, shown)?;
            Ok(Value::Null)
        }
        other => Err(format!("layout.{other} is not available")),
    }
}

/// Preferences a script may not touch: they decide what may run or be read,
/// where files go, or reach the network.
pub const PROTECTED_PREFERENCES: [&str; 11] = [
    "script",
    "analysis.trusted",
    "analysis.approved",
    "analysis.search_elsewhere",
    "analysis.scratch_folder",
    "solvers",
    "gmsh.executable",
    "gmsh.options.extra_lines",
    "safety",
    "update",
    "recent",
];

fn prefs(s: &mut AppState, function: &str, args: &[Value]) -> Answer {
    let key = text(args, 0)?;
    let mut whole = data(&s.settings)?;
    let path = format!("/{}", key.replace('.', "/"));
    let slot = whole
        .pointer_mut(&path)
        .ok_or_else(|| format!("there is no preference '{key}'"))?;
    match function {
        "get" => Ok(slot.clone()),
        "set" => {
            let under = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}."));
            if PROTECTED_PREFERENCES
                .iter()
                .any(|p| under(key, p) || under(p, key))
            {
                return Err(format!(
                    "refused: a script may not change the preference '{key}'"
                ));
            }
            *slot = arg(args, 1).clone();
            let changed: crate::settings::Settings = typed(&whole, key)?;
            s.settings = changed;
            s.settings.sanitise();
            s.save_settings();
            Ok(Value::Null)
        }
        other => Err(format!("prefs.{other} is not available")),
    }
}

fn app(s: &mut AppState, function: &str, args: &[Value], replaced: &mut bool) -> Answer {
    match function {
        "new_model" => run_command(s, Command::New, replaced),
        "open_example" => run_command(s, Command::OpenExample, replaced),
        "select_all" => {
            let name = text(args, 0)?;
            let kind = Kind::from_key(name).ok_or_else(|| format!("there is no kind '{name}'"))?;
            run_command(s, Command::SelectKind(kind), replaced)
        }
        "show_all" => run_command(s, Command::ShowAll, replaced),
        "delete_selected" => run_command(s, Command::DeleteSelected, replaced),
        "copy_selected" => run_command(s, Command::CopySelected, replaced),
        "toggle_visibility" => run_command(s, Command::ToggleVisibility, replaced),
        "theme" => {
            let dark = match text(args, 0)? {
                "dark" => true,
                "light" => false,
                other => return Err(format!("there is no theme '{other}': dark or light")),
            };
            ops::set_theme(s, dark);
            Ok(Value::Null)
        }
        "data_table" => data_table(s, arg(args, 0)),
        "save_data_table" => {
            let separator = s.settings.post.csv_separator.char();
            let listing = crate::panes::data_table::results_text(s, separator)
                .ok_or("there are no results to save")?;
            crate::safeio::write_atomic(Path::new(text(args, 0)?), listing.as_bytes())?;
            Ok(Value::Null)
        }
        other => Err(format!("app.{other} is not available")),
    }
}

/// Carries out `object.function`.
pub fn call(s: &mut AppState, name: &str, args: &[Value], replaced: &mut bool) -> Answer {
    let (object, function) = name.split_once('.').unwrap_or(("app", name));
    match object {
        "mesh" => mesh(s, function, args),
        "geometry" => geometry_call(s, function, args),
        "cad" => cad_call(s, function, args),
        "connect" => connect(s, function, args),
        "groups" => groups(s, function, args),
        "measure" => match function {
            "distance" => dialog_apply(s, Dialog::Measure, args),
            "mass" => dialog_apply(s, Dialog::MassProperties, args),
            other => Err(format!("measure.{other} is not available")),
        },
        "analysis" => analysis(s, function, args),
        "solve" => solve_call(s, function, args),
        "post" => post(s, function, args, replaced),
        "chart" => chart(s, function, args),
        "checks" => checks_call(s, function, args),
        "calc" => calculator(s, function, args),
        "layout" => layout(s, function, args, replaced),
        "prefs" => prefs(s, function, args),
        "app" => app(s, function, args, replaced),
        other => Err(format!("there is no object '{other}'")),
    }
}

/// The check type a key names.
pub(super) fn check_type(key: &str) -> Result<CheckType, String> {
    ops::CHECK_TYPES
        .iter()
        .find(|t| t.0 == key)
        .map(|t| t.1)
        .ok_or_else(|| format!("there is no check type '{key}'"))
}
