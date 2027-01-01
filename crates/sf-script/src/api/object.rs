//! The application's object model: meshing, geometry, connections, analyses,
//! solving, post-processing, checks, layouts and preferences. Declared here so
//! that one reference documents everything; the application carries them out
//! through [`Host::app`] as `object.function`.
//!
//! A parameter called `path` is a file to read and one called `out` a file to
//! write; both are checked against the granted folders before the application
//! sees them.

use super::*;
use crate::convert::to_dynamic;
use crate::{SOLVER, SOLVER_TIME, STOPPED};
use rhai::{FnPtr, NativeCallContext};
use serde_json::json;
use std::time::{Duration, Instant};

/// The names of a signature's parameters.
fn parameters(signature: &str) -> Vec<String> {
    let inner = signature
        .split_once('(')
        .and_then(|(_, r)| r.split_once(')'))
        .map_or("", |(a, _)| a);
    inner
        .split(',')
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect()
}

fn forward<H: Host>(
    c: &Ctx<H>,
    function: &str,
    params: &[String],
    args: &[Dynamic],
) -> Fallible<Dynamic> {
    let mut out = Vec::with_capacity(args.len());
    for (name, value) in params.iter().zip(args) {
        if name == "path" || name == "out" {
            let text = value
                .clone()
                .into_string()
                .map_err(|_| fail(format!("{function}: {name} must be a file name")))?;
            let path = c.path(&text, name == "out")?;
            if name == "out" {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)
                        .map_err(|e| fail(format!("{}: {e}", dir.display())))?;
                }
            }
            out.push(json!(path.to_string_lossy()));
        } else {
            out.push(json(value).map_err(|e| fail(format!("{function}: {name}: {e}")))?);
        }
    }
    c.host(|h| h.app(function, &out)).map(|v| to_dynamic(&v))
}

/// Registers one forwarded function on the object `T`.
fn add<H: Host, T: Clone + 'static>(
    r: &mut Reg,
    c: &Ctx<H>,
    signature: &'static str,
    about: &'static str,
    example: &'static str,
) {
    let params = parameters(signature);
    let name = r.note(signature, about, example);
    let function = format!("{}.{name}", r.object);
    let c = c.clone();
    macro_rules! reg {
        ($($a:ident),*) => {{
            r.engine.register_fn(name, move |_: T $(, $a: Dynamic)*| -> Fallible<Dynamic> {
                forward(&c, &function, &params, &[$($a),*])
            });
        }};
    }
    match params.len() {
        0 => reg!(),
        1 => reg!(a),
        2 => reg!(a, b),
        3 => reg!(a, b, d),
        _ => reg!(a, b, d, e),
    }
}

/// Waits for a solver job. `seconds` 0 waits as long as the run limit for
/// solvers allows. The time spent here does not count towards the script's own
/// time limit.
fn wait<H: Host>(
    c: &Ctx<H>,
    ncc: &NativeCallContext,
    job: i64,
    seconds: f64,
    progress: Option<&FnPtr>,
) -> Fallible<Dynamic> {
    let started = Instant::now();
    let before = c.waited.get();
    let cancel = || {
        // The answer does not matter: the run is ending anyway.
        let _ = c.host(|h| h.app("solve.cancel", &[json!(job)]));
    };
    let outcome = loop {
        let status = c.host(|h| h.app("solve.status", &[json!(job)]));
        let status = match status {
            Ok(s) => s,
            Err(e) => {
                cancel();
                break Err(e);
            }
        };
        if status.get("finished").and_then(Value::as_bool) != Some(false) {
            break Ok(status);
        }
        if let Some(callback) = progress {
            match callback.call_within_context::<Dynamic>(ncc, (to_dynamic(&status),)) {
                Ok(keep) if keep.as_bool() == Ok(false) => cancel(),
                Ok(_) => {}
                Err(e) => {
                    cancel();
                    break Err(e);
                }
            }
        }
        if c.stop.load(std::sync::atomic::Ordering::Relaxed) {
            cancel();
            break Err(Box::new(EvalAltResult::ErrorTerminated(
                STOPPED.into(),
                Position::NONE,
            )));
        }
        let spent = started.elapsed();
        let most = c.limits.max_solver_seconds;
        if most > 0 && before + spent > Duration::from_secs(most) {
            cancel();
            break Err(Box::new(EvalAltResult::ErrorTerminated(
                SOLVER_TIME.into(),
                Position::NONE,
            )));
        }
        if seconds > 0.0 && spent.as_secs_f64() > seconds {
            cancel();
            break Err(c.failure(format!(
                "{SOLVER} job {job} did not finish within {seconds} s and was cancelled"
            )));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let spent = started.elapsed();
    c.waited.set(before + spent);
    c.deadline
        .set(c.deadline.get().and_then(|d| d.checked_add(spent)));
    outcome.map(|v| to_dynamic(&v))
}

/// Starts an analysis, waits for it and fails when it did not finish well.
pub(super) fn run_analysis<H: Host>(
    c: &Ctx<H>,
    ncc: &NativeCallContext,
    analysis: i64,
    seconds: f64,
    progress: Option<&FnPtr>,
) -> Fallible<Dynamic> {
    let job = c
        .host(|h| h.app("solve.start", &[json!(analysis)]))?
        .as_i64()
        .ok_or_else(|| fail("the solver job has no number"))?;
    let status = wait(c, ncc, job, seconds, progress)?;
    let map = status.read_lock::<rhai::Map>();
    let text = |key: &str| {
        map.as_ref()
            .and_then(|m| m.get(key))
            .map(ToString::to_string)
            .unwrap_or_default()
    };
    if text("state") != "done" {
        let message = format!(
            "{SOLVER} analysis {analysis} {}: {}",
            text("state"),
            text("message")
        );
        return Err(c.failure(message));
    }
    drop(map);
    Ok(status)
}

fn waiting<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! w {
        ($signature:literal, $about:literal, $example:literal, |$c:ident, $ncc:ident $(, $a:ident : $t:ty)*| $body:expr) => {{
            let $c = ctx.clone();
            let name = r.note($signature, $about, $example);
            r.engine.register_fn(
                name,
                move |$ncc: NativeCallContext, _: SolveObj $(, $a: $t)*| -> Fallible<Dynamic> { $body },
            );
        }};
    }
    w!(
        "run(analysis) -> status",
        "Runs an analysis and waits for it; fails when the check refuses it or the solver does not finish well.",
        "solve.run(1);",
        |c, ncc, n: i64| run_analysis(&c, &ncc, n, 0.0, None)
    );
    w!(
        "run(analysis, timeout) -> status",
        "As run(analysis), cancelling after timeout seconds (0: only the solver waiting limit).",
        "solve.run(1, 300);",
        |c, ncc, n: i64, t: Dynamic| run_analysis(&c, &ncc, n, number(&t, "timeout")?, None)
    );
    w!(
        "run(analysis, timeout, progress) -> status",
        "As run, calling progress(status) about 20 times a second; a result of false cancels.",
        "solve.run(1, 0, |s| print(s.seconds));",
        |c, ncc, n: i64, t: Dynamic, f: FnPtr| run_analysis(
            &c,
            &ncc,
            n,
            number(&t, "timeout")?,
            Some(&f)
        )
    );
    w!(
        "wait(job) -> status",
        "Waits for a job that solve.start gave; the status says how it ended.",
        "let s = solve.wait(job);",
        |c, ncc, n: i64| wait(&c, &ncc, n, 0.0, None)
    );
    w!(
        "wait(job, timeout) -> status",
        "As wait(job), cancelling the job after timeout seconds.",
        "let s = solve.wait(job, 60);",
        |c, ncc, n: i64, t: Dynamic| wait(&c, &ncc, n, number(&t, "timeout")?, None)
    );
    w!(
        "wait(job, timeout, progress) -> status",
        "As wait, calling progress(status) while the job runs; a result of false cancels.",
        "let s = solve.wait(job, 0, |s| s.seconds < 60);",
        |c, ncc, n: i64, t: Dynamic, f: FnPtr| wait(&c, &ncc, n, number(&t, "timeout")?, Some(&f))
    );
}

pub(crate) fn register<H: Host>(engine: &mut Engine, docs: &mut Vec<FnDoc>, ctx: &Ctx<H>) {
    macro_rules! object {
        ($t:ty, $name:literal, $(($signature:literal, $about:literal, $example:literal),)*) => {{
            let mut r = Reg { engine: &mut *engine, docs: &mut *docs, object: $name };
            $(add::<H, $t>(&mut r, ctx, $signature, $about, $example);)*
        }};
    }
    object!(MeshObj, "mesh",
        ("node(options)", "Creates a node. Keys: cs, xyz, out_cs.", "mesh.node(#{xyz: [1.0, 2.0, 0.0]});"),
        ("nodes_on_line(options)", "Nodes along a line. Keys: cs, start, end, count, bias, out_cs.", "mesh.nodes_on_line(#{end: [10.0, 0.0, 0.0], count: 5});"),
        ("nodes_between(options)", "Nodes between two nodes. Keys: a, b, divisions, bias.", "mesh.nodes_between(#{a: 1, b: 2, divisions: 4});"),
        ("element(options)", "Creates one element. Keys: kind, nodes, pid, orientation.", "mesh.element(#{kind: \"Quad4\", nodes: [1, 2, 3, 4], pid: 1});"),
        ("ruled(options)", "Mesh between two rows of nodes. Keys: a, b, across, bias, opts.", "mesh.ruled(#{a: [1, 2], b: [3, 4], across: 4});"),
        ("surface(options)", "Mapped surface mesh from four corners. Keys: corners, m, n, bias, opts.", "mesh.surface(#{corners: [[0.0,0.0,0.0],[10.0,0.0,0.0],[10.0,5.0,0.0],[0.0,5.0,0.0]], m: 8, n: 4, opts: #{pid: 1}});"),
        ("block(options)", "Mapped solid block from eight corners. Keys: corners, divisions, bias, opts.", "mesh.block(#{divisions: [4, 2, 2]});"),
        ("copy(options)", "Copies nodes and elements by a transform. Keys: sel, t, opts.", "mesh.copy(#{sel: #{elements: [1]}, t: #{Translate: #{vector: [0.0, 0.0, 5.0]}}});"),
        ("move_by(options)", "Moves nodes by a transform. Keys: sel, t, loads.", "mesh.move_by(#{sel: #{nodes: [1]}, t: #{Translate: #{vector: [1.0, 0.0, 0.0]}}});"),
        ("sweep(options)", "Extrudes or revolves nodes or elements into a mesh. Keys: source, path, opts.", "mesh.sweep(#{source: #{Elements: [1]}, path: #{Vector: #{vector: [0.0, 0.0, 10.0]}}, opts: #{divisions: 2}});"),
        ("merge(options)", "Merges coincident nodes. Keys: tolerance, nodes, keep (Lowest or Highest), same_output_cs, constraints, keep_equation_pairs, keep_element_pairs.", "mesh.merge(#{tolerance: 0.001});"),
        ("split(options)", "Splits quads into triangles. Keys: elements, diagonal.", "mesh.split(#{elements: [1]});"),
        ("combine(options)", "Combines triangles into quads. Keys: elements, opts.", "mesh.combine(#{elements: [1, 2]});"),
        ("refine(options)", "Refines elements. Keys: elements.", "mesh.refine(#{elements: [1]});"),
        ("quadratic()", "Makes every element quadratic.", "mesh.quadratic();"),
        ("quadratic(options)", "Makes elements quadratic. Keys: elements.", "mesh.quadratic(#{elements: [1]});"),
        ("linear()", "Makes every element linear.", "mesh.linear();"),
        ("linear(options)", "Makes elements linear. Keys: elements.", "mesh.linear(#{elements: [1]});"),
        ("reverse(options)", "Reverses element normals. Keys: elements.", "mesh.reverse(#{elements: [1]});"),
        ("align(options)", "Aligns normals with a seed element. Keys: seed.", "mesh.align(#{seed: 1});"),
        ("set_property(options)", "Gives elements a property. Keys: elements, pid.", "mesh.set_property(#{elements: [1], pid: 2});"),
        ("set_material(options)", "Gives elements a material. Keys: elements, mid.", "mesh.set_material(#{elements: [1], mid: 2});"),
        ("orient(options)", "Sets element orientation. Keys: elements, orientation.", "mesh.orient(#{elements: [1], orientation: #{Theta: 45.0}});"),
        ("renumber(options)", "Renumbers entities. Keys: what, subset, method.", "mesh.renumber(#{what: \"Nodes\", method: #{Compress: #{start: 1, step: 1}}});"),
        ("delete(options)", "Deletes nodes and elements. Keys: nodes, elements, opts.", "mesh.delete(#{elements: [1]});"),
        ("check(options) -> map", "Runs a mesh check and returns its findings. Keys: kind.", "mesh.check(#{kind: \"free_edges\"});"),
        ("quality(options) -> map", "Element quality for one measure. Keys: elements, metric.", "mesh.quality(#{metric: \"Aspect\"});"),
        ("hex(options) -> text", "Hexahedral mesh of a simple solid (Hex Mesh dialog fields).", "mesh.hex(#{elements: \"1\"});"),
        ("mid_surface(options) -> text", "Mid-surface mesh of thin solids (dialog fields).", "mesh.mid_surface(#{elements: \"1\"});"),
        ("move_to(options) -> text", "Moves so that a picked point reaches a target (dialog fields).", "mesh.move_to(#{nodes: \"1\"});"),
        ("rotate_to(options) -> text", "Rotates about an axis to a target (dialog fields).", "mesh.rotate_to(#{nodes: \"1\"});"),
        ("project(options) -> text", "Projects nodes onto a target (dialog fields).", "mesh.project(#{nodes: \"1\"});"),
    );
    object!(GeometryObj, "geometry",
        ("point(options)", "Creates a point. Keys: xyz, cs.", "geometry.point(#{xyz: [0.0, 0.0, 0.0]});"),
        ("line(options)", "Line between two points. Keys: a, b.", "geometry.line(#{a: 1, b: 2});"),
        ("arc(options)", "Arc through three points. Keys: a, mid, b.", "geometry.arc(#{a: 1, mid: 2, b: 3});"),
        ("arc_center(options)", "Arc about a centre point. Keys: center, a, b, normal.", "geometry.arc_center(#{center: 1, a: 2, b: 3});"),
        ("circle(options)", "Circle about a point. Keys: center, normal, radius.", "geometry.circle(#{center: [0.0, 0.0, 0.0], radius: 5.0});"),
        ("spline(points)", "Spline through points, in order.", "geometry.spline([1, 2, 3]);"),
        ("rectangle(options)", "Rectangle, with its surface if asked. Keys: corner, width, height, surface.", "geometry.rectangle(#{width: 100.0, height: 50.0, surface: true});"),
        ("fillet(options)", "Rounds the corner between two lines. Keys: a, b, radius.", "geometry.fillet(#{a: 1, b: 2, radius: 2.0});"),
        ("split(options)", "Splits a curve. Keys: curve, at.", "geometry.split(#{curve: 1, at: [0.5, 0.0, 0.0]});"),
        ("intersect(options)", "Splits two curves where they cross. Keys: a, b.", "geometry.intersect(#{a: 1, b: 2});"),
        ("surface(curves)", "Surface bounded by curves; further loops become holes.", "geometry.surface([1, 2, 3, 4]);"),
        ("ruled(options)", "Surface between two curves. Keys: a, b.", "geometry.ruled(#{a: 1, b: 2});"),
        ("extrude(options)", "Surface swept from a curve. Keys: curve, vector.", "geometry.extrude(#{curve: 1, vector: [0.0, 0.0, 5.0]});"),
        ("revolve(options)", "Surface revolved from a curve. Keys: curve, origin, axis, degrees.", "geometry.revolve(#{curve: 1, degrees: 90.0});"),
        ("transform(options)", "Moves or copies geometry. Keys: on, ids, transform, copy.", "geometry.transform(#{on: \"Surface\", ids: [1], transform: #{Move: [1.0, 0.0, 0.0]}});"),
        ("delete(options)", "Deletes geometry. Keys: on, ids.", "geometry.delete(#{on: \"Curve\", ids: [1]});"),
        ("size_curve(options)", "Mesh sizing on curves. Keys: curves, sizing.", "geometry.size_curve(#{curves: [1], sizing: #{divisions: 8}});"),
        ("size_surface(options)", "Mesh size on surfaces. Keys: surfaces, size.", "geometry.size_surface(#{surfaces: [1], size: 2.0});"),
        ("mesh_curve(options)", "Meshes curves with line elements. Keys: curves, element, options.", "geometry.mesh_curve(#{curves: [1], options: #{size: 2.0}});"),
        ("mesh_surface(options)", "Meshes surfaces with the chosen mesher. Keys: surfaces, options (size, quads, method, pid, ...).", "geometry.mesh_surface(#{surfaces: [1], options: #{size: 2.0, quads: true, pid: 1}});"),
        ("clear_mesh(options)", "Removes the mesh of geometry. Keys: on, ids.", "geometry.clear_mesh(#{on: \"Surface\", ids: [1]});"),
        ("load(options)", "Load on geometry, carried to its mesh. Keys: set, on, ids, kind.", "geometry.load(#{set: 1, on: \"Curve\", ids: [2], kind: #{ForcePerLength: [10.0, 0.0, 0.0]}});"),
        ("constraint(options)", "Constraint on geometry. Keys: set, on, ids, dofs, value.", "geometry.constraint(#{set: 1, on: \"Curve\", ids: [4], dofs: \"123456\"});"),
        ("unload(options)", "Removes loads and constraints from geometry. Keys: on, ids.", "geometry.unload(#{on: \"Curve\", ids: [2]});"),
        ("solid_box(options)", "Box solid. Keys: corner, size.", "geometry.solid_box(#{size: [10.0, 10.0, 10.0]});"),
        ("solid_cylinder(options)", "Cylinder solid. Keys: base, axis, radius, height.", "geometry.solid_cylinder(#{radius: 5.0, height: 10.0});"),
        ("extrude_solid(options)", "Solid swept from a surface. Keys: surface, vector.", "geometry.extrude_solid(#{surface: 1, vector: [0.0, 0.0, 10.0]});"),
        ("revolve_solid(options)", "Solid revolved from a surface. Keys: surface, origin, axis, degrees.", "geometry.revolve_solid(#{surface: 1, degrees: 180.0});"),
        ("solid_from_surfaces(surfaces)", "Solid closed by surfaces.", "geometry.solid_from_surfaces([1, 2, 3, 4, 5, 6]);"),
        ("mesh_solid(options)", "Meshes solids with tetrahedra. Keys: solids, options (size, quadratic, pid, ...), smoothing.", "geometry.mesh_solid(#{solids: [1], options: #{size: 2.0, pid: 1}});"),
        ("import_file(path) -> map", "Reads a STEP or IGES file into the geometry with the built-in reader.", "geometry.import_file(\"bracket.step\");"),
        ("data() -> map", "The geometry of the model: points, curves, surfaces, solids.", "let g = geometry.data();"),
        ("mesher(name)", "Chooses the mesher for surfaces, solids and CAD: \"gmsh\" or \"built-in\".", "geometry.mesher(\"gmsh\");"),
        ("mesher() -> text", "The mesher that will be used now.", "print(geometry.mesher());"),
    );
    object!(
        CadObj,
        "cad",
        (
            "import_file(path) -> map",
            "Opens a STEP, IGES or BREP file through Gmsh.",
            "cad.import_file(\"part.step\");"
        ),
        (
            "info() -> map",
            "The open CAD shape: solids, surfaces, curves and points with their tags.",
            "let c = cad.info();"
        ),
        (
            "size(dim, tag, size)",
            "Mesh size at a point (0), curve (1), surface (2) or solid (3); 0 removes it.",
            "cad.size(2, 4, 1.0);"
        ),
        (
            "fix(dim, tags, dofs)",
            "Fixes degrees of freedom on CAD entities.",
            "cad.fix(2, [1], \"123\");"
        ),
        (
            "force(dim, tags, total)",
            "A total force on CAD entities.",
            "cad.force(2, [2], [100.0, 0.0, 0.0]);"
        ),
        (
            "pressure(dim, tags, pressure)",
            "A pressure on CAD surfaces.",
            "cad.pressure(2, [3], 1.5);"
        ),
        (
            "mesh(options) -> map",
            "Meshes the open shape. Keys: solid, quads, parabolic, size, property.",
            "cad.mesh(#{size: 3.0, solid: true});"
        ),
        (
            "delete_mesh()",
            "Removes the mesh made from the CAD shape.",
            "cad.delete_mesh();"
        ),
        ("close()", "Closes the CAD shape.", "cad.close();"),
    );
    object!(ConnectObj, "connect",
        ("auto(options) -> text", "Auto-Connect dialog: finds and connects touching parts.", "connect.auto(#{});"),
        ("connector(options) -> text", "A rigid, interpolation, spring or glued connection (dialog fields).", "connect.connector(#{});"),
        ("fastener(options) -> text", "Fasteners between plates (dialog fields).", "connect.fastener(#{});"),
        ("property(options) -> text", "A connection property (dialog fields).", "connect.property(#{});"),
        ("region(options) -> text", "A connection region (dialog fields).", "connect.region(#{});"),
        ("delete(connection)", "Deletes a connection.", "connect.delete(1);"),
        ("list() -> array", "The connections of the model.", "for c in connect.list() { print(c); }"),
        ("fields() -> map", "Every dialog field with its default, as the connect, measure and group functions take them.", "print(connect.fields());"),
    );
    object!(
        GroupObj,
        "groups",
        (
            "operation(options) -> text",
            "Boolean operations on groups (dialog fields).",
            "groups.operation(#{});"
        ),
        (
            "auto(options) -> text",
            "Groups by property, material or type (dialog fields).",
            "groups.auto(#{});"
        ),
        (
            "add_rule(group, rule)",
            "Makes a group follow a rule.",
            "groups.add_rule(1, #{Property: 2});"
        ),
        (
            "remove_rule(group, rule)",
            "Removes a group rule.",
            "groups.remove_rule(1, #{Property: 2});"
        ),
        (
            "apply_rules()",
            "Brings every ruled group up to date.",
            "groups.apply_rules();"
        ),
        (
            "color(options) -> text",
            "Colours elements or properties (dialog fields).",
            "groups.color(#{});"
        ),
        (
            "clear_color(options) -> text",
            "Removes colours (dialog fields).",
            "groups.clear_color(#{});"
        ),
    );
    object!(
        MeasureObj,
        "measure",
        (
            "distance(options) -> text",
            "Measures between picked entities (Measure dialog fields).",
            "print(measure.distance(#{nodes: \"1,2\"}));"
        ),
        (
            "mass(options) -> text",
            "Mass properties of the picked elements (dialog fields).",
            "print(measure.mass(#{}));"
        ),
    );
    object!(
        AnalysisObj,
        "analysis",
        (
            "types() -> array",
            "Every analysis type, as #{key, label}.",
            "for t in analysis.types() { print(t.key); }"
        ),
        (
            "solvers() -> array",
            "The solvers an analysis can name.",
            "print(analysis.solvers());"
        ),
        (
            "solver_list() -> array",
            "The solvers as #{key, name, experimental, reason}.",
            "for s in analysis.solver_list() { if s.experimental { print(s.reason); } }"
        ),
        (
            "add(type) -> id",
            "A new analysis of a type with one subcase from the active sets.",
            "let a = analysis.add(\"modes\");"
        ),
        (
            "add(type, fields) -> id",
            "As add(type), then sets fields: title, solver, subcases, settings, solution, outputs.",
            "let a = analysis.add(\"static\", #{title: \"Limit load\", solver: \"calculix\"});"
        ),
        (
            "set_type(analysis, type)",
            "Changes the type of an analysis.",
            "analysis.set_type(1, \"buckling\");"
        ),
        (
            "update(analysis, fields)",
            "Changes fields of an analysis; maps are merged.",
            "analysis.update(1, #{settings: #{modes: 12}});"
        ),
        (
            "get(analysis) -> map",
            "One analysis as data, with its type.",
            "print(analysis.get(1));"
        ),
        (
            "list() -> array",
            "Every analysis, as #{id, title, type, solver}.",
            "for a in analysis.list() { print(a.title); }"
        ),
        (
            "copy(analysis) -> id",
            "A copy of an analysis.",
            "let b = analysis.copy(1);"
        ),
        (
            "delete(analysis)",
            "Deletes an analysis.",
            "analysis.delete(2);"
        ),
        (
            "preflight(analysis) -> array",
            "The check made before a run: #{severity, message} for each issue.",
            "for i in analysis.preflight(1) { print(i.message); }"
        ),
        (
            "deck(analysis) -> text",
            "The solver input deck that a run would write.",
            "print(analysis.deck(1));"
        ),
        (
            "formulations(analysis) -> array",
            "The element formulation choices of the analysis's solver.",
            "print(analysis.formulations(1));"
        ),
    );
    object!(
        SolveObj,
        "solve",
        (
            "start(analysis) -> job",
            "Checks an analysis and starts its solver; returns at once with the job number.",
            "let job = solve.start(1);"
        ),
        (
            "status(job) -> map",
            "A job: state, finished, seconds, increment, message, errors, warnings, folder.",
            "print(solve.status(job).state);"
        ),
        (
            "jobs() -> array",
            "The status of every job of this session.",
            "print(solve.jobs().len());"
        ),
        (
            "log(job) -> array",
            "The solver output of a job, line by line.",
            "for l in solve.log(job) { print(l); }"
        ),
        ("cancel(job)", "Cancels a job.", "solve.cancel(job);"),
        (
            "provenance(set) -> map",
            "Where an output set came from: solver, version, deck hash, time.",
            "print(solve.provenance(1));"
        ),
        (
            "equilibrium(set) -> map",
            "The sum of applied loads against the reactions of an output set.",
            "print(solve.equilibrium(1));"
        ),
    );
    waiting(
        &mut Reg {
            engine: &mut *engine,
            docs: &mut *docs,
            object: "solve",
        },
        ctx,
    );
    object!(
        PostObj,
        "post",
        (
            "display(options)",
            "What the current view shows of the results, as the PostProcessing pane sets it: output_set, vector, contour, deform, deform_vector, deform_scale (() = percent of model), range (() = automatic, or [low, high]), criteria, vectors, animation (\"off\", \"single\", \"sets\"), playing.",
            "post.display(#{deform: true, deform_scale: 50.0, range: [0.0, 200.0]});"
        ),
        (
            "output_vector(options) -> text",
            "Output vector operations (dialog fields).",
            "post.output_vector(#{});"
        ),
        (
            "output_set(options) -> text",
            "Output set operations (dialog fields).",
            "post.output_set(#{});"
        ),
        (
            "calculate(options) -> text",
            "Calculate from output (dialog fields).",
            "post.calculate(#{});"
        ),
        (
            "formula(sets, name, expression)",
            "A new vector in each set from an expression of other vectors.",
            "post.formula([1], \"ratio\", \"[T3 Translation] / 2\");"
        ),
        (
            "envelope(sets, vectors, kind, title) -> set",
            "Envelope over sets; kind is \"max\", \"min\" or \"absmax\".",
            "let e = post.envelope([1, 2], [\"Solid Von Mises Stress\"], \"max\", \"worst\");"
        ),
        (
            "combine(terms, title) -> set",
            "Linear combination of output sets; terms are [set, factor] pairs.",
            "let c = post.combine([[1, 1.5], [2, -1.0]], \"ultimate\");"
        ),
        (
            "rename_set(set, title)",
            "Renames an output set.",
            "post.rename_set(1, \"limit\");"
        ),
        (
            "copy_set(set) -> set",
            "Copies an output set.",
            "post.copy_set(1);"
        ),
        (
            "delete_set(set)",
            "Deletes an output set.",
            "post.delete_set(2);"
        ),
        (
            "rename_vector(set, vector, name)",
            "Renames a vector.",
            "post.rename_vector(1, \"T3 Translation\", \"w\");"
        ),
        (
            "copy_vector(set, vector, name)",
            "Copies a vector.",
            "post.copy_vector(1, \"T3 Translation\", \"w\");"
        ),
        (
            "delete_vector(set, vector)",
            "Deletes a vector.",
            "post.delete_vector(1, \"w\");"
        ),
        (
            "shown(set, vector, options) -> map",
            "The values as contoured, with corner and averaging options. Keys: corners, common.",
            "let v = post.shown(1, \"Plate Top Von Mises Stress\", #{corners: true});"
        ),
        (
            "save_csv(set, out)",
            "Writes an output set as CSV.",
            "post.save_csv(1, \"set1.csv\");"
        ),
        (
            "toggle_criteria()",
            "Criteria plot on or off: elements coloured pass or fail on the chosen vector. Limits: post.criteria_* preferences.",
            "post.toggle_criteria();"
        ),
        (
            "toggle_vectors()",
            "Vector plot on or off. What it shows: post.vector_* preferences.",
            "post.toggle_vectors();"
        ),
        (
            "toggle_freebody()",
            "Freebody of the selected elements or group on or off; selected nodes are the ones summed.",
            "post.toggle_freebody();"
        ),
        (
            "criteria() -> map",
            "The criteria plot shown. Keys: vector, set, elements, failing (element ids).",
            "let c = post.criteria();"
        ),
        (
            "freebody() -> map",
            "The freebody shown. Keys: force, moment, point, summed, grids.",
            "let f = post.freebody();"
        ),
        (
            "toggle_deform()",
            "Turns the deformed shape on or off.",
            "post.toggle_deform();"
        ),
        (
            "toggle_contour()",
            "Turns the contour on or off.",
            "post.toggle_contour();"
        ),
        (
            "toggle_markers()",
            "Turns the minimum and maximum markers on or off.",
            "post.toggle_markers();"
        ),
        (
            "toggle_animate()",
            "Starts or stops the animation.",
            "post.toggle_animate();"
        ),
        (
            "step_frame(n)",
            "Steps the animation by n frames.",
            "post.step_frame(1);"
        ),
        (
            "next_set()",
            "Shows the next output set.",
            "post.next_set();"
        ),
        (
            "previous_set()",
            "Shows the previous output set.",
            "post.previous_set();"
        ),
        (
            "summary()",
            "Writes the results summary to the messages.",
            "post.summary();"
        ),
    );
    object!(
        ChartObj,
        "chart",
        (
            "axes() -> array",
            "The horizontal axes a history can use.",
            "print(chart.axes());"
        ),
        (
            "vectors() -> array",
            "The vector names that can be charted.",
            "print(chart.vectors());"
        ),
        (
            "history(axis, vector, id) -> array",
            "[x, value] pairs of one node or element over the sets.",
            "for p in chart.history(\"time\", \"T3 Translation\", 5) { print(p); }"
        ),
        (
            "csv(axis, vector, id, out)",
            "Writes a history as CSV.",
            "chart.csv(\"frequency\", \"T3 Translation\", 5, \"frf.csv\");"
        ),
    );
    object!(
        ChecksObj,
        "checks",
        (
            "types() -> array",
            "The check types.",
            "print(checks.types());"
        ),
        (
            "list() -> array",
            "The check definitions of the document.",
            "for c in checks.list() { print(c.name); }"
        ),
        (
            "add(definition) -> id",
            "Adds a check. Keys: name, kind, selection, sets, values.",
            "let c = checks.add(#{kind: \"isotropic\", name: \"Skin\"});"
        ),
        (
            "put(definition)",
            "Adds or replaces a check with a given id.",
            "checks.put(#{id: 1, kind: \"isotropic\"});"
        ),
        ("remove(check)", "Removes a check.", "checks.remove(1);"),
        (
            "fields(check) -> array",
            "The input fields of a check with defaults and meanings.",
            "for f in checks.fields(1) { print(f.key); }"
        ),
        (
            "run(check) -> map",
            "Runs one check: critical margin and the margin of every entity.",
            "for m in checks.run(1).entities { print(m.margin); }"
        ),
        (
            "run_all() -> array",
            "Runs every check of the document.",
            "for r in checks.run_all() { print(r.margin); }"
        ),
        (
            "explain(check, entity) -> array",
            "The calculation trail of one entity.",
            "for s in checks.explain(1, 12) { print(s); }"
        ),
        (
            "load(path)",
            "Reads check definitions (.checks), replacing the document's.",
            "checks.load(\"wing.checks\");"
        ),
        (
            "save(out)",
            "Writes the check definitions.",
            "checks.save(\"wing.checks\");"
        ),
        (
            "report(out)",
            "Runs every check and writes the HTML report.",
            "checks.report(\"strength.html\");"
        ),
        (
            "report_csv(out)",
            "Runs every check and writes the margins as CSV.",
            "checks.report_csv(\"margins.csv\");"
        ),
    );
    object!(
        CalcObj,
        "calc",
        (
            "list() -> array",
            "The calculators of the Strength Checks pane.",
            "print(calc.list());"
        ),
        (
            "fields(name) -> map",
            "Every input of a calculator, by name: value (the worked example's, else the default), default_value, unit, label, kind (number, text or choice) and choices.",
            "print(calc.fields(\"column\"));"
        ),
        (
            "run(name, values) -> map",
            "Runs a calculator: steps, warnings and stiffness. The values are plain (#{length: 600}) or the entries of calc.fields; an input left out takes its default. An unknown input name, a choice that is not allowed or a value of the wrong kind is an error that lists what is allowed.",
            "let r = calc.run(\"column\", calc.fields(\"column\"));"
        ),
        (
            "write_stiffness(property, axis, stiffness)",
            "Writes a calculated stiffness to a spring or bush property.",
            "calc.write_stiffness(3, 0, 25000.0);"
        ),
    );
    object!(
        LayoutObj,
        "layout",
        (
            "list() -> array",
            "The saved layouts.",
            "print(layout.list());"
        ),
        (
            "save(name)",
            "Saves the window arrangement under a name.",
            "layout.save(\"post\");"
        ),
        (
            "load(name)",
            "Restores a saved layout.",
            "layout.load(\"post\");"
        ),
        (
            "delete(name)",
            "Deletes a saved layout.",
            "layout.delete(\"post\");"
        ),
        (
            "export_file(name, out)",
            "Writes a saved layout to a file.",
            "layout.export_file(\"post\", \"post.layout\");"
        ),
        (
            "import_file(path)",
            "Reads a layout file.",
            "layout.import_file(\"post.layout\");"
        ),
        (
            "reset()",
            "Restores the default arrangement.",
            "layout.reset();"
        ),
        (
            "tile_horizontal()",
            "Tiles the graphics windows side by side.",
            "layout.tile_horizontal();"
        ),
        (
            "tile_vertical()",
            "Tiles the graphics windows one above another.",
            "layout.tile_vertical();"
        ),
        (
            "cascade()",
            "Cascades the graphics windows.",
            "layout.cascade();"
        ),
        (
            "tab_views()",
            "Puts the graphics windows in tabs.",
            "layout.tab_views();"
        ),
        (
            "activate_view(view)",
            "Makes a graphics window the current one.",
            "layout.activate_view(1);"
        ),
        (
            "new_view()",
            "Opens a graphics window.",
            "layout.new_view();"
        ),
        (
            "close_view()",
            "Closes the current graphics window.",
            "layout.close_view();"
        ),
        (
            "pane(name, shown)",
            "Shows or hides a pane.",
            "layout.pane(\"model\", true);"
        ),
    );
    object!(PrefsObj, "prefs",
        ("get(key) -> value", "A preference by dotted name, as in the settings file.", "print(prefs.get(\"analysis.parallel_jobs\"));"),
        ("set(key, value)", "Changes a preference for this session and saves it in the window. Keys that decide what may run or be read are refused.", "prefs.set(\"analysis.parallel_jobs\", 2);"),
    );
    object!(
        AppObj,
        "app",
        (
            "data_table(options)",
            "What the Data Table lists: results (bool), kind, sort and results_sort ([column, ascending] or ()), elements, all, vectors.",
            "app.data_table(#{results: true, elements: false, all: true});"
        ),
        (
            "save_data_table(out)",
            "Saves the Data Table's result listing as CSV, as Save as CSV does.",
            "app.save_data_table(\"listing.csv\");"
        ),
        ("new_model()", "Starts an empty model.", "app.new_model();"),
        (
            "open_example()",
            "Opens the built-in example model.",
            "app.open_example();"
        ),
        (
            "select_all(kind)",
            "Selects every entity of a kind.",
            "app.select_all(\"node\");"
        ),
        (
            "show_all()",
            "Shows everything that was hidden.",
            "app.show_all();"
        ),
        (
            "delete_selected()",
            "Deletes the selected entities.",
            "app.delete_selected();"
        ),
        (
            "copy_selected()",
            "Copies the selected entities.",
            "app.copy_selected();"
        ),
        (
            "toggle_visibility()",
            "Hides or shows the selected entities.",
            "app.toggle_visibility();"
        ),
        (
            "theme(name)",
            "\"dark\" or \"light\".",
            "app.theme(\"dark\");"
        ),
    );
}
