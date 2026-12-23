<!-- Generated from crates/sf-script. Do not edit: run `cargo test -p sf-script` with SF_SCRIPT_BLESS=1. -->

# Stressfield scripting API 1.0

Overview, sandbox and command line: [SCRIPTING.md](SCRIPTING.md). Examples: `examples/scripts/`.

## Plain functions

Built into the script itself. The language's own functions (strings, arrays, maps, maths) are in the Rhai book, https://rhai.rs/book/.

### `api_version() -> string`

The scripting API version of this Stressfield.

    print(api_version());

### `require_api(version)`

Ends the script with a clear message if this Stressfield's API cannot run one written for `version`. The `// stressfield-api:` header does the same before anything runs.

    require_api("1.0");

### `api_major() -> int`

Major API version number.

    if api_major() == 1 { print("v1"); }

### `dofs(digits) -> string`

Checks a set of degrees of freedom written as digits 1 to 6 and returns it in order.

    let d = dofs("321"); // "123"

### `sleep(seconds)`

Waits. Stop and the time limit still apply.

    sleep(0.5);

## model

The finite element model. Entities are plain maps with the fields of the model file; degrees of freedom are digit strings.

### `model.count(kind) -> int`

Number of entities of a kind: node, element, material, property, coordsys, loadset, loadcombination, constraintset, group, analysis.

    let n = model.count("node");

### `model.ids(kind) -> array`

All ids of a kind, ascending.

    for id in model.ids("element") { print(id); }

### `model.exists(kind, id) -> bool`

Whether that entity exists.

    if model.exists("node", 1) { print("yes"); }

### `model.get(kind, id) -> map`

Every field of one entity. Degrees of freedom are digit strings.

    let n = model.get("node", 1); print(n.xyz);

### `model.list(kind) -> array`

Every entity of a kind, as maps.

    for p in model.list("property") { print(p.title); }

### `model.find(kind, title) -> id or ()`

Id of the first entity with that title.

    let al = model.find("material", "Aluminium");

### `model.next_id(kind) -> int`

The id a new entity of the kind would get.

    let id = model.next_id("node");

### `model.add(kind, fields) -> id`

Creates an entity from all its fields; the id is assigned unless given.

    model.add("coordsys", #{title: "c", kind: "Cylindrical", ref_cs: 0, origin: [0,0,0], z_point: [0,0,1], xz_point: [1,0,0]});

### `model.put(kind, fields) -> id`

Creates or replaces the entity whose id is in the fields.

    model.put("node", #{id: 5, cs: 0, xyz: [1.0, 0.0, 0.0], out_cs: 0, permanent_spc: ""});

### `model.update(kind, id, fields)`

Changes the given fields of one entity; maps inside are merged.

    model.update("property", 1, #{data: #{Shell: #{thickness: 3.0}}});

### `model.delete(kind, id)`

Deletes an entity; refused while something refers to it.

    model.delete("element", 3);

### `model.remove(kind, id)`

Removes an entity without looking for references (used by recorded scripts).

    model.remove("node", 3);

### `model.clear()`

Empties the model.

    model.clear();

### `model.title() -> string`

The model title.

    print(model.title());

### `model.set_title(title)`

Sets the model title.

    model.set_title("Wing rib");

### `model.units() -> string`

The units label. Never used in a calculation.

    print(model.units());

### `model.set_units(label)`

Sets the units label.

    model.set_units("N, mm, t, s");

### `model.passthrough() -> array`

Deck text kept unread by importers, as #{dialect, text}.

    print(model.passthrough().len());

### `model.set_passthrough(list)`

Replaces the kept deck text.

    model.set_passthrough([#{dialect: "Nastran", text: "PARAM,AUTOSPC,YES"}]);

### `model.add_node(x, y, z) -> id`

A node in the basic system.

    let n = model.add_node(0.0, 0.0, 0.0);

### `model.add_node(x, y, z, cs) -> id`

A node with coordinates in system `cs`.

    model.add_node(10.0, 90.0, 0.0, 1);

### `model.add_element(kind, property, nodes) -> id`

An element of kind Rod, Bar, Beam, Tria3, Quad4, Tetra4, Hexa8, ... (node order as Nastran). Use property 0 where there is none.

    model.add_element("Quad4", 1, [1, 2, 3, 4]);

### `model.add_isotropic(title, e, nu, rho) -> id`

An isotropic material.

    let al = model.add_isotropic("Aluminium", 72000.0, 0.33, 2.8e-9);

### `model.add_shell_property(title, material, thickness) -> id`

A homogeneous shell property.

    let p = model.add_shell_property("Skin", al, 2.0);

### `model.add_load_set(title) -> id`

An empty load set.

    let loads = model.add_load_set("Tip load");

### `model.add_constraint_set(title) -> id`

An empty constraint set.

    let fix = model.add_constraint_set("Root");

### `model.add_force(set, node, vector) -> index`

A nodal force in the basic system.

    model.add_force(1, 22, [0.0, 0.0, -10.0]);

### `model.add_moment(set, node, vector) -> index`

A nodal moment in the basic system.

    model.add_moment(1, 22, [5.0, 0.0, 0.0]);

### `model.add_pressure(set, element, pressure) -> index`

A normal pressure on a shell element.

    model.add_pressure(1, 4, 0.01);

### `model.add_gravity(set, acceleration) -> index`

An acceleration on the whole model, basic system.

    model.add_gravity(1, [0.0, 0.0, -9810.0]);

### `model.add_spc(set, node, dofs)`

Fixes the given degrees of freedom of a node.

    model.add_spc(1, 1, "123456");

### `model.add_combination(title, scale, terms) -> id`

A load combination: scale times the sum of [factor, load set] terms.

    model.add_combination("Ultimate", 1.5, [[1.0, 1], [1.0, 2]]);

### `model.add_group(title, nodes, elements) -> id`

A group of nodes and elements.

    model.add_group("root", [1, 12], []);

### `model.add_static_analysis(title, solver, load_set, constraint_set) -> id`

A linear static analysis with one subcase. 0 means no set.

    model.add_static_analysis("Static", "mystran", 1, 1);

### `model.position(node) -> [x, y, z]`

Position of a node in the basic system.

    let p = model.position(5); print(p[0]);

### `model.validate() -> array`

Model check findings as #{severity, entity, message}.

    for i in model.validate() { print(i.message); }

### `model.mass_summary() -> map`

Mass, centre of gravity and inertia: #{mass, cg, inertia_cg, by_property, skipped}.

    print(model.mass_summary().mass);

### `model.renumber_nodes(start, step)`

Renumbers every node and all references to them.

    model.renumber_nodes(1001, 1);

### `model.renumber_elements(start, step)`

Renumbers every element and all references to them.

    model.renumber_elements(1, 1);

### `model.merge_coincident_nodes(tolerance) -> int`

Merges nodes closer than the tolerance, keeping the lower id. Returns how many went.

    let n = model.merge_coincident_nodes(0.001);

## results

Output sets, numbered from 1.

### `results.load(path) -> first set`

Reads an F06, FRD or DAT file onto the model and returns the number of the first new output set.

    let first = results.load("plate.f06");

### `results.count() -> int`

Number of output sets.

    print(results.count());

### `results.clear()`

Discards every output set.

    results.clear();

### `results.sets() -> array`

All output sets as #{id, title, subcase, kind, vectors}.

    for s in results.sets() { print(s.title); }

### `results.vectors(set) -> array`

Names of the vectors of a set.

    print(results.vectors(1));

### `results.has(set, vector) -> bool`

Whether the set has that vector.

    if results.has(1, "T3 Translation") { print("ok"); }

### `results.location(set, vector) -> string`

"node" or "element".

    print(results.location(1, "T3 Translation"));

### `results.ids(set, vector) -> array`

Node or element ids of a vector, ascending.

    let ids = results.ids(1, "T3 Translation");

### `results.values(set, vector) -> array`

Values of a vector, in the order of `ids`.

    let t3 = results.values(1, "T3 Translation");

### `results.value(set, vector, id) -> float or ()`

The value at one node or element.

    let uz = results.value(1, "T3 Translation", 22);

### `results.max(set, vector) -> #{id, value}`

Largest value and where it is, or () if there is none.

    let m = results.max(1, "Total Translation"); print(m.value);

### `results.min(set, vector) -> #{id, value}`

Smallest value and where it is, or () if there is none.

    print(results.min(1, "T3 Translation").value);

### `results.translation(set, node) -> [x, y, z] or ()`

Displacement of a node in the basic system.

    let u = results.translation(1, 22);

### `results.add_set(title) -> set`

A new, empty output set for values the script works out.

    let s = results.add_set("Margins");

### `results.add_vector(set, name, location, ids, values)`

Adds a vector over "node" or "element" ids to a set, so that it can be contoured.

    results.add_vector(s, "Margin", "element", [1, 2], [0.4, 0.1]);

## io

Models and decks. Every path goes through the sandbox.

### `io.load(path)`

Replaces the model (and its results) with a native .sfm file.

    io.load("wing.sfm");

### `io.save(path)`

Saves model and results in the native format. The previous file is kept as a backup by the application.

    io.save("wing.sfm");

### `io.import_deck(path) -> warnings`

Replaces the model with a Nastran (.bdf .dat .nas) or CalculiX (.inp) deck. Returns the importer's warnings.

    for w in io.import_deck("plate.bdf") { print(w); }

### `io.export_deck(path) -> warnings`

Writes the model data as a deck; the extension picks Nastran or CalculiX (.inp). Writer options are the ones in the settings.

    io.export_deck("model.bdf");

### `io.export_deck(path, analysis) -> warnings`

Writes a deck with the case control or step of an analysis.

    io.export_deck("run.inp", 1);

## file

Text files, inside the sandbox.

### `file.read_text(path) -> string`

The whole content of a text file.

    let t = file.read_text("loads.csv");

### `file.write_text(path, text)`

Writes a text file, all or nothing. Folders are made as needed.

    file.write_text("out/note.txt", "done");

### `file.append_text(path, text)`

Adds to the end of a text file.

    file.append_text("out/log.txt", "next\n");

### `file.write_csv(path, rows)`

Writes rows (arrays of cells) as comma-separated values.

    file.write_csv("out/m.csv", [["id", "ms"], [1, 0.25]]);

### `file.exists(path) -> bool`

Whether a file or folder exists.

    if file.exists("a.sfm") { io.load("a.sfm"); }

### `file.list(folder) -> paths`

Files in a folder, sorted.

    print(file.list("."));

### `file.list(folder, extension) -> paths`

Files of one extension in a folder, sorted.

    for f in file.list("runs", "f06") { print(f); }

### `file.stem(path) -> string`

File name without folder and extension. No file is touched.

    print(file.stem("runs/wing.f06")); // wing

## log

Messages. `print(x)` writes plain output.

### `log.info(text)`

Writes an information line to the output.

    log.info("mesh built");

### `log.warn(text)`

Writes a warning line.

    log.warn("no loads");

### `log.error(text)`

Writes an error line. The script goes on; use `throw` to stop it.

    log.error("bad input");

## strength

Hand-calculation functions. Nothing is factored and no allowable is assumed.

### `strength.von_mises(sx, sy, sxy) -> float`

Von Mises stress of a plane stress state.

    let s = strength.von_mises(100.0, 0.0, 20.0);

### `strength.margin(stress, allowable, factor) -> float`

Margin of safety allowable / (factor * stress) - 1, or () when the stress is not positive.

    let ms = strength.margin(180.0, 324.0, 1.5);

### `strength.static_check(stress, yield, ultimate, factors) -> map`

Von Mises yield and ultimate margins. stress: #{xx, yy, zz, xy, yz, zx}; factors: #{yield_factor, ultimate_factor, fitting, casting} (left out means 1).

    let m = strength.static_check(#{xx: 200.0, xy: 40.0}, 324.0, 469.0, #{ultimate_factor: 1.5}).ultimate_margin;

### `strength.column(length, radius_of_gyration, fixity, modulus, cutoff) -> map`

Johnson-Euler column allowable; cutoff is the short-column stress.

    print(strength.column(500.0, 8.0, 1.0, 72000.0, 270.0).stress);

### `strength.plate_buckling(a, b, t, modulus, nu) -> map`

Critical compression running load of a simply supported isotropic plate loaded along a (nx_cr, half-waves m).

    print(strength.plate_buckling(400.0, 150.0, 2.0, 72000.0, 0.33).nx_cr);

### `strength.orthotropic_buckling(a, b, d11, d12, d22, d66) -> map`

As plate_buckling from the bending stiffnesses of an orthotropic or laminated plate.

    print(strength.orthotropic_buckling(400.0, 150.0, 90000.0, 30000.0, 60000.0, 32000.0).nx_cr);

### `strength.fastener(shear_x, shear_y, tension, shear_allowable, tension_allowable) -> map`

Shear-tension interaction of one fastener with exponents 2 and 2.

    print(strength.fastener(3000.0, 0.0, 1000.0, 9000.0, 7000.0).margin);

### `strength.bolt_group(positions, force, moment, point) -> map`

Fastener loads of a rigid-plate group with equal stiffnesses. positions: [[x, y], ...].

    let g = strength.bolt_group([[0,0],[40,0],[0,40],[40,40]], [1000,0,0], [0,0,0], [20,100,0]); print(g.shares[0].shear_resultant);

### `strength.laminate_constants(property) -> map`

Equivalent in-plane and flexural constants (ex, ey, gxy, nu_xy, ...) of a laminate property.

    print(strength.laminate_constants(2).ex);

### `strength.laminate_check(property, n, m, criterion) -> map`

First ply failure under force and moment resultants [x, y, xy]. criterion: MaxStress, TsaiWu, TsaiHill, Hoffman, Hashin, ...

    print(strength.laminate_check(2, [100,0,0], [0,0,0], "TsaiWu").margin);

### `strength.rainflow(history) -> map`

ASTM three-point rainflow count: #{turning_points, cycles}.

    for k in strength.rainflow([0, 5, -3, 4, -5, 2]).cycles { print(k); }

### `strength.stress_intensity(crack_length, stress, beta) -> float`

K = beta * stress * sqrt(pi * a).

    let k = strength.stress_intensity(5.0, 100.0, 1.12);

## app

The running application. These need Stressfield; `capture` also needs its window.

### `app.command(name)`

Runs a menu or toolbar command by name; app.commands() lists them.

    app.command("autoscale");

### `app.commands() -> array`

The names app.command accepts.

    print(app.commands());

### `app.selection() -> array`

The selected entities as #{kind, id}.

    for e in app.selection() { print(e.id); }

### `app.select(kind, id)`

Selects one entity.

    app.select("node", 5);

### `app.select_add(kind, id)`

Adds an entity to the selection.

    app.select_add("node", 6);

### `app.clear_selection()`

Empties the selection.

    app.clear_selection();

### `app.activate(kind, id)`

Makes a set, material, property, group or output set the active one.

    app.activate("loadset", 1);

### `app.set_visible(kind, id, shown)`

Shows or hides one entity.

    app.set_visible("node", 3, false);

### `app.view(name)`

Standard view: iso, top, bottom, front, back, left, right, dimetric, trimetric.

    app.view("top");

### `app.style(name)`

Render style: shaded-edges, shaded, wire, hidden.

    app.style("wire");

### `app.show(item, on)`

Turns part of the display on or off: nodes, elements, node-labels, element-labels, loads, constraints, coord-systems, view-axes, legend, perspective.

    app.show("node-labels", true);

### `app.fit()`

Fits the model to the graphics window.

    app.fit();

### `app.output_set(set)`

Makes an output set the one shown.

    app.output_set(1);

### `app.contour(set, vector)`

Contours a vector of an output set.

    app.contour(1, "T3 Translation");

### `app.contour_off()`

Turns the contour off.

    app.contour_off();

### `app.deform_off()`

Draws the undeformed shape.

    app.deform_off();

### `app.run_checks() -> array`

Runs every strength check of the document and returns #{id, name, margin, entity, error}.

    for c in app.run_checks() { print(c.name); }

### `app.run_analysis(analysis)`

Reserved: running a solver from a script is not available yet.

    app.run_analysis(1);

### `app.deform(scale)`

Draws the deformed shape; scale 0 picks one automatically.

    app.deform(50.0);

### `app.capture(path)`

Saves a picture (PNG) of the graphics window. Needs the window.

    app.capture("view.png");

### `app.capture_window(path)`

Saves a picture (PNG) of the whole window. Needs the window.

    app.capture_window("window.png");

### `app.load_checks(path)`

Reads strength check definitions (.checks), replacing the document's.

    app.load_checks("wing.checks");

## Not available yet

* Running a solver (`app.run_analysis` is reserved and reports that).
* Meshing tools, geometry and CAD import.
* Strength calculators of the Strength Checks pane beyond the `strength` object:
  bonded joints, crippling, Ramberg-Osgood curves, sandwich failure modes,
  notched laminate strength, S-N and strain-life fatigue, crack growth,
  interlaminar shear and tension, plasticity reductions, beam-columns,
  curved panels and cylinders, fastener flexibility and bush stiffness.
* Writing strength check definitions field by field (load a `.checks` file).
