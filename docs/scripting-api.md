<!-- Generated from crates/sf-script. Do not edit: run `cargo test -p sf-script` with SF_SCRIPT_BLESS=1. -->

# FEMOS scripting API 1.3

Overview, sandbox and command line: [SCRIPTING.md](SCRIPTING.md). Examples: `examples/scripts/`.

## Plain functions

Built into the script itself. The language's own functions (strings, arrays, maps, maths) are in the Rhai book, https://rhai.rs/book/.

### `api_version() -> string`

The scripting API version of this FEMOS.

    print(api_version());

### `require_api(version)`

Ends the script with a clear message if this FEMOS's API cannot run one written for `version`. The `// femos-api:` header does the same before anything runs.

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

### `model.set_section(name, data)`

Replaces a whole part of the model that is not a list of entities: functions, geometry, connections, group_rules, colors, solid_options or bush_data; () empties it. Recordings use it.

    model.set_section("colors", ());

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

### `model.add_function(title, domain, points) -> id`

A table of [x, factor] pairs against "time", "frequency" or "temperature".

    model.add_function("Ramp", "time", [[0.0, 0.0], [1.0, 1.0]]);

### `model.add_heat_source(set, node, power) -> index`

Heat put into a node.

    model.add_heat_source(1, 3, 20.0);

### `model.add_heat_generation(set, element, power) -> index`

Heat generated in an element, per unit volume.

    model.add_heat_generation(1, 4, 0.2);

### `model.add_heat_flux(set, element, face, flux) -> index`

Heat flux into a face. face: [node, node] of a solid; "top" or "bottom" of a shell.

    model.add_heat_flux(1, 4, "top", 10.0);

### `model.add_convection(set, element, face, coefficient, ambient) -> index`

Convection from a face to an ambient temperature. face as in add_heat_flux.

    model.add_convection(1, 4, "bottom", 0.05, 20.0);

### `model.add_convection_table(set, element, face, function, ambient) -> index`

Convection whose film coefficient is a function of the surface temperature.

    model.add_convection_table(1, 4, "top", 2, 20.0);

### `model.add_radiation(set, element, face, emissivity, ambient) -> index`

Radiation from a face to an ambient temperature. face as in add_heat_flux.

    model.add_radiation(1, 4, "top", 0.8, 20.0);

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

The running application. These need FEMOS; `capture` also needs its window.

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

### `app.run_analysis(analysis) -> status`

Runs an analysis and waits for it; the same as solve.run.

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

### `app.data_table(options)`

What the Data Table lists: results (bool), kind, sort and results_sort ([column, ascending] or ()), elements, all, vectors.

    app.data_table(#{results: true, elements: false, all: true});

### `app.save_data_table(out)`

Saves the Data Table's result listing as CSV, as Save as CSV does.

    app.save_data_table("listing.csv");

### `app.new_model()`

Starts an empty model.

    app.new_model();

### `app.open_example()`

Opens the built-in example model.

    app.open_example();

### `app.select_all(kind)`

Selects every entity of a kind.

    app.select_all("node");

### `app.show_all()`

Shows everything that was hidden.

    app.show_all();

### `app.delete_selected()`

Deletes the selected entities.

    app.delete_selected();

### `app.copy_selected()`

Copies the selected entities.

    app.copy_selected();

### `app.toggle_visibility()`

Hides or shows the selected entities.

    app.toggle_visibility();

### `app.theme(name)`

"dark" or "light".

    app.theme("dark");

## mesh

The mesh tools. `options` is a map with the keys named; keys left out take the value from the meshing settings, unknown keys are refused.

### `mesh.node(options)`

Creates a node. Keys: cs, xyz, out_cs.

    mesh.node(#{xyz: [1.0, 2.0, 0.0]});

### `mesh.nodes_on_line(options)`

Nodes along a line. Keys: cs, start, end, count, bias, out_cs.

    mesh.nodes_on_line(#{end: [10.0, 0.0, 0.0], count: 5});

### `mesh.nodes_between(options)`

Nodes between two nodes. Keys: a, b, divisions, bias.

    mesh.nodes_between(#{a: 1, b: 2, divisions: 4});

### `mesh.element(options)`

Creates one element. Keys: kind, nodes, pid, orientation.

    mesh.element(#{kind: "Quad4", nodes: [1, 2, 3, 4], pid: 1});

### `mesh.ruled(options)`

Mesh between two rows of nodes. Keys: a, b, across, bias, opts.

    mesh.ruled(#{a: [1, 2], b: [3, 4], across: 4});

### `mesh.surface(options)`

Mapped surface mesh from four corners. Keys: corners, m, n, bias, opts.

    mesh.surface(#{corners: [[0.0,0.0,0.0],[10.0,0.0,0.0],[10.0,5.0,0.0],[0.0,5.0,0.0]], m: 8, n: 4, opts: #{pid: 1}});

### `mesh.block(options)`

Mapped solid block from eight corners. Keys: corners, divisions, bias, opts.

    mesh.block(#{divisions: [4, 2, 2]});

### `mesh.copy(options)`

Copies nodes and elements by a transform. Keys: sel, t, opts.

    mesh.copy(#{sel: #{elements: [1]}, t: #{Translate: #{vector: [0.0, 0.0, 5.0]}}});

### `mesh.move_by(options)`

Moves nodes by a transform. Keys: sel, t, loads.

    mesh.move_by(#{sel: #{nodes: [1]}, t: #{Translate: #{vector: [1.0, 0.0, 0.0]}}});

### `mesh.sweep(options)`

Extrudes or revolves nodes or elements into a mesh. Keys: source, path, opts.

    mesh.sweep(#{source: #{Elements: [1]}, path: #{Vector: #{vector: [0.0, 0.0, 10.0]}}, opts: #{divisions: 2}});

### `mesh.merge(options)`

Merges coincident nodes. Keys: tolerance, nodes, keep (Lowest or Highest), same_output_cs, constraints, keep_equation_pairs, keep_element_pairs.

    mesh.merge(#{tolerance: 0.001});

### `mesh.split(options)`

Splits quads into triangles. Keys: elements, diagonal.

    mesh.split(#{elements: [1]});

### `mesh.combine(options)`

Combines triangles into quads. Keys: elements, opts.

    mesh.combine(#{elements: [1, 2]});

### `mesh.refine(options)`

Refines elements. Keys: elements.

    mesh.refine(#{elements: [1]});

### `mesh.quadratic()`

Makes every element quadratic.

    mesh.quadratic();

### `mesh.quadratic(options)`

Makes elements quadratic. Keys: elements.

    mesh.quadratic(#{elements: [1]});

### `mesh.linear()`

Makes every element linear.

    mesh.linear();

### `mesh.linear(options)`

Makes elements linear. Keys: elements.

    mesh.linear(#{elements: [1]});

### `mesh.reverse(options)`

Reverses element normals. Keys: elements.

    mesh.reverse(#{elements: [1]});

### `mesh.align(options)`

Aligns normals with a seed element. Keys: seed.

    mesh.align(#{seed: 1});

### `mesh.set_property(options)`

Gives elements a property. Keys: elements, pid.

    mesh.set_property(#{elements: [1], pid: 2});

### `mesh.set_material(options)`

Gives elements a material. Keys: elements, mid.

    mesh.set_material(#{elements: [1], mid: 2});

### `mesh.orient(options)`

Sets element orientation. Keys: elements, orientation.

    mesh.orient(#{elements: [1], orientation: #{Theta: 45.0}});

### `mesh.renumber(options)`

Renumbers entities. Keys: what, subset, method.

    mesh.renumber(#{what: "Nodes", method: #{Compress: #{start: 1, step: 1}}});

### `mesh.delete(options)`

Deletes nodes and elements. Keys: nodes, elements, opts.

    mesh.delete(#{elements: [1]});

### `mesh.check(options) -> map`

Runs a mesh check and returns its findings. Keys: kind.

    mesh.check(#{kind: "free_edges"});

### `mesh.quality(options) -> map`

Element quality for one measure. Keys: elements, metric.

    mesh.quality(#{metric: "Aspect"});

### `mesh.hex(options) -> text`

Hexahedral mesh of a simple solid (Hex Mesh dialog fields).

    mesh.hex(#{elements: "1"});

### `mesh.mid_surface(options) -> text`

Mid-surface mesh of thin solids (dialog fields).

    mesh.mid_surface(#{elements: "1"});

### `mesh.move_to(options) -> text`

Moves so that a picked point reaches a target (dialog fields).

    mesh.move_to(#{nodes: "1"});

### `mesh.rotate_to(options) -> text`

Rotates about an axis to a target (dialog fields).

    mesh.rotate_to(#{nodes: "1"});

### `mesh.project(options) -> text`

Projects nodes onto a target (dialog fields).

    mesh.project(#{nodes: "1"});

## geometry

Points, curves, surfaces and solids, their sizing and meshing, and loads and constraints on them.

### `geometry.point(options)`

Creates a point. Keys: xyz, cs.

    geometry.point(#{xyz: [0.0, 0.0, 0.0]});

### `geometry.line(options)`

Line between two points. Keys: a, b.

    geometry.line(#{a: 1, b: 2});

### `geometry.arc(options)`

Arc through three points. Keys: a, mid, b.

    geometry.arc(#{a: 1, mid: 2, b: 3});

### `geometry.arc_center(options)`

Arc about a centre point. Keys: center, a, b, normal.

    geometry.arc_center(#{center: 1, a: 2, b: 3});

### `geometry.circle(options)`

Circle about a point. Keys: center, normal, radius.

    geometry.circle(#{center: [0.0, 0.0, 0.0], radius: 5.0});

### `geometry.spline(points)`

Spline through points, in order.

    geometry.spline([1, 2, 3]);

### `geometry.rectangle(options)`

Rectangle, with its surface if asked. Keys: corner, width, height, surface.

    geometry.rectangle(#{width: 100.0, height: 50.0, surface: true});

### `geometry.fillet(options)`

Rounds the corner between two lines. Keys: a, b, radius.

    geometry.fillet(#{a: 1, b: 2, radius: 2.0});

### `geometry.split(options)`

Splits a curve. Keys: curve, at.

    geometry.split(#{curve: 1, at: [0.5, 0.0, 0.0]});

### `geometry.intersect(options)`

Splits two curves where they cross. Keys: a, b.

    geometry.intersect(#{a: 1, b: 2});

### `geometry.surface(curves)`

Surface bounded by curves; further loops become holes.

    geometry.surface([1, 2, 3, 4]);

### `geometry.ruled(options)`

Surface between two curves. Keys: a, b.

    geometry.ruled(#{a: 1, b: 2});

### `geometry.extrude(options)`

Surface swept from a curve. Keys: curve, vector.

    geometry.extrude(#{curve: 1, vector: [0.0, 0.0, 5.0]});

### `geometry.revolve(options)`

Surface revolved from a curve. Keys: curve, origin, axis, degrees.

    geometry.revolve(#{curve: 1, degrees: 90.0});

### `geometry.transform(options)`

Moves or copies geometry. Keys: on, ids, transform, copy.

    geometry.transform(#{on: "Surface", ids: [1], transform: #{Move: [1.0, 0.0, 0.0]}});

### `geometry.delete(options)`

Deletes geometry. Keys: on, ids.

    geometry.delete(#{on: "Curve", ids: [1]});

### `geometry.size_curve(options)`

Mesh sizing on curves. Keys: curves, sizing.

    geometry.size_curve(#{curves: [1], sizing: #{divisions: 8}});

### `geometry.size_surface(options)`

Mesh size on surfaces. Keys: surfaces, size.

    geometry.size_surface(#{surfaces: [1], size: 2.0});

### `geometry.mesh_curve(options)`

Meshes curves with line elements. Keys: curves, element, options.

    geometry.mesh_curve(#{curves: [1], options: #{size: 2.0}});

### `geometry.mesh_surface(options)`

Meshes surfaces with the chosen mesher. Keys: surfaces, options (size, quads, method, pid, ...).

    geometry.mesh_surface(#{surfaces: [1], options: #{size: 2.0, quads: true, pid: 1}});

### `geometry.clear_mesh(options)`

Removes the mesh of geometry. Keys: on, ids.

    geometry.clear_mesh(#{on: "Surface", ids: [1]});

### `geometry.load(options)`

Load on geometry, carried to its mesh. Keys: set, on, ids, kind.

    geometry.load(#{set: 1, on: "Curve", ids: [2], kind: #{ForcePerLength: [10.0, 0.0, 0.0]}});

### `geometry.constraint(options)`

Constraint on geometry. Keys: set, on, ids, dofs, value.

    geometry.constraint(#{set: 1, on: "Curve", ids: [4], dofs: "123456"});

### `geometry.unload(options)`

Removes loads and constraints from geometry. Keys: on, ids.

    geometry.unload(#{on: "Curve", ids: [2]});

### `geometry.solid_box(options)`

Box solid. Keys: corner, size.

    geometry.solid_box(#{size: [10.0, 10.0, 10.0]});

### `geometry.solid_cylinder(options)`

Cylinder solid. Keys: base, axis, radius, height.

    geometry.solid_cylinder(#{radius: 5.0, height: 10.0});

### `geometry.extrude_solid(options)`

Solid swept from a surface. Keys: surface, vector.

    geometry.extrude_solid(#{surface: 1, vector: [0.0, 0.0, 10.0]});

### `geometry.revolve_solid(options)`

Solid revolved from a surface. Keys: surface, origin, axis, degrees.

    geometry.revolve_solid(#{surface: 1, degrees: 180.0});

### `geometry.solid_from_surfaces(surfaces)`

Solid closed by surfaces.

    geometry.solid_from_surfaces([1, 2, 3, 4, 5, 6]);

### `geometry.mesh_solid(options)`

Meshes solids with tetrahedra. Keys: solids, options (size, quadratic, pid, ...), smoothing.

    geometry.mesh_solid(#{solids: [1], options: #{size: 2.0, pid: 1}});

### `geometry.import_file(path) -> map`

Reads a STEP or IGES file into the geometry with the built-in reader.

    geometry.import_file("bracket.step");

### `geometry.data() -> map`

The geometry of the model: points, curves, surfaces, solids.

    let g = geometry.data();

### `geometry.mesher(name)`

Chooses the mesher for surfaces, solids and CAD: "gmsh" or "built-in".

    geometry.mesher("gmsh");

### `geometry.mesher() -> text`

The mesher that will be used now.

    print(geometry.mesher());

## cad

STEP, IGES and BREP files through Gmsh. Gmsh starts only if the user has named or allowed it.

### `cad.import_file(path) -> map`

Opens a STEP, IGES or BREP file through Gmsh.

    cad.import_file("part.step");

### `cad.info() -> map`

The open CAD shape: solids, surfaces, curves and points with their tags.

    let c = cad.info();

### `cad.size(dim, tag, size)`

Mesh size at a point (0), curve (1), surface (2) or solid (3); 0 removes it.

    cad.size(2, 4, 1.0);

### `cad.fix(dim, tags, dofs)`

Fixes degrees of freedom on CAD entities.

    cad.fix(2, [1], "123");

### `cad.force(dim, tags, total)`

A total force on CAD entities.

    cad.force(2, [2], [100.0, 0.0, 0.0]);

### `cad.pressure(dim, tags, pressure)`

A pressure on CAD surfaces.

    cad.pressure(2, [3], 1.5);

### `cad.mesh(options) -> map`

Meshes the open shape. Keys: solid, quads, parabolic, size, property.

    cad.mesh(#{size: 3.0, solid: true});

### `cad.delete_mesh()`

Removes the mesh made from the CAD shape.

    cad.delete_mesh();

### `cad.close()`

Closes the CAD shape.

    cad.close();

## connect

Connections and fasteners. `options` takes the fields of the connection dialogs; `connect.fields()` lists them.

### `connect.auto(options) -> text`

Auto-Connect dialog: finds and connects touching parts.

    connect.auto(#{});

### `connect.connector(options) -> text`

A rigid, interpolation, spring or glued connection (dialog fields).

    connect.connector(#{});

### `connect.fastener(options) -> text`

Fasteners between plates (dialog fields).

    connect.fastener(#{});

### `connect.property(options) -> text`

A connection property (dialog fields).

    connect.property(#{});

### `connect.region(options) -> text`

A connection region (dialog fields).

    connect.region(#{});

### `connect.delete(connection)`

Deletes a connection.

    connect.delete(1);

### `connect.list() -> array`

The connections of the model.

    for c in connect.list() { print(c); }

### `connect.fields() -> map`

Every dialog field with its default, as the connect, measure and group functions take them.

    print(connect.fields());

## groups

Groups, group rules, automatic grouping and colours.

### `groups.operation(options) -> text`

Boolean operations on groups (dialog fields).

    groups.operation(#{});

### `groups.auto(options) -> text`

Groups by property, material or type (dialog fields).

    groups.auto(#{});

### `groups.add_rule(group, rule)`

Makes a group follow a rule.

    groups.add_rule(1, #{Property: 2});

### `groups.remove_rule(group, rule)`

Removes a group rule.

    groups.remove_rule(1, #{Property: 2});

### `groups.apply_rules()`

Brings every ruled group up to date.

    groups.apply_rules();

### `groups.color(options) -> text`

Colours elements or properties (dialog fields).

    groups.color(#{});

### `groups.clear_color(options) -> text`

Removes colours (dialog fields).

    groups.clear_color(#{});

## measure

Distances and mass properties.

### `measure.distance(options) -> text`

Measures between picked entities (Measure dialog fields).

    print(measure.distance(#{nodes: "1,2"}));

### `measure.mass(options) -> text`

Mass properties of the picked elements (dialog fields).

    print(measure.mass(#{}));

## analysis

Analysis definitions of every type in the catalogue, their settings, solution method, element formulation and the pre-flight check.

### `analysis.types() -> array`

Every analysis type, as #{key, label}.

    for t in analysis.types() { print(t.key); }

### `analysis.solvers() -> array`

The solvers an analysis can name.

    print(analysis.solvers());

### `analysis.solver_list() -> array`

The solvers as #{key, name, experimental, reason}.

    for s in analysis.solver_list() { if s.experimental { print(s.reason); } }

### `analysis.add(type) -> id`

A new analysis of a type with one subcase from the active sets.

    let a = analysis.add("modes");

### `analysis.add(type, fields) -> id`

As add(type), then sets fields: title, solver, subcases, settings, solution, outputs.

    let a = analysis.add("static", #{title: "Limit load", solver: "calculix"});

### `analysis.set_type(analysis, type)`

Changes the type of an analysis.

    analysis.set_type(1, "buckling");

### `analysis.update(analysis, fields)`

Changes fields of an analysis; maps are merged.

    analysis.update(1, #{settings: #{modes: 12}});

### `analysis.get(analysis) -> map`

One analysis as data, with its type.

    print(analysis.get(1));

### `analysis.list() -> array`

Every analysis, as #{id, title, type, solver}.

    for a in analysis.list() { print(a.title); }

### `analysis.copy(analysis) -> id`

A copy of an analysis.

    let b = analysis.copy(1);

### `analysis.delete(analysis)`

Deletes an analysis.

    analysis.delete(2);

### `analysis.preflight(analysis) -> array`

The check made before a run: #{severity, message} for each issue.

    for i in analysis.preflight(1) { print(i.message); }

### `analysis.deck(analysis) -> text`

The solver input deck that a run would write.

    print(analysis.deck(1));

### `analysis.formulations(analysis) -> array`

The element formulation choices of the analysis's solver.

    print(analysis.formulations(1));

## solve

Solver runs. A script waits for them or starts and polls them; jobs still running when the script ends are cancelled. The wait has its own limit, `max_solver_seconds`.

### `solve.start(analysis) -> job`

Checks an analysis and starts its solver; returns at once with the job number.

    let job = solve.start(1);

### `solve.status(job) -> map`

A job: state, finished, seconds, increment, message, errors, warnings, folder.

    print(solve.status(job).state);

### `solve.jobs() -> array`

The status of every job of this session.

    print(solve.jobs().len());

### `solve.log(job) -> array`

The solver output of a job, line by line.

    for l in solve.log(job) { print(l); }

### `solve.cancel(job)`

Cancels a job.

    solve.cancel(job);

### `solve.provenance(set) -> map`

Where an output set came from: solver, version, deck hash, time.

    print(solve.provenance(1));

### `solve.equilibrium(set) -> map`

The sum of applied loads against the reactions of an output set.

    print(solve.equilibrium(1));

### `solve.run(analysis) -> status`

Runs an analysis and waits for it; fails when the check refuses it or the solver does not finish well.

    solve.run(1);

### `solve.run(analysis, timeout) -> status`

As run(analysis), cancelling after timeout seconds (0: only the solver waiting limit).

    solve.run(1, 300);

### `solve.run(analysis, timeout, progress) -> status`

As run, calling progress(status) about 20 times a second; a result of false cancels.

    solve.run(1, 0, |s| print(s.seconds));

### `solve.wait(job) -> status`

Waits for a job that solve.start gave; the status says how it ended.

    let s = solve.wait(job);

### `solve.wait(job, timeout) -> status`

As wait(job), cancelling the job after timeout seconds.

    let s = solve.wait(job, 60);

### `solve.wait(job, timeout, progress) -> status`

As wait, calling progress(status) while the job runs; a result of false cancels.

    let s = solve.wait(job, 0, |s| s.seconds < 60);

## post

Output calculation, envelopes, combinations and the view of results.

### `post.display(options)`

What the current view shows of the results, as the PostProcessing pane sets it: output_set, vector, contour, deform, deform_vector, deform_scale (() = percent of model), range (() = automatic, or [low, high]), criteria, vectors, animation ("off", "single", "sets"), playing.

    post.display(#{deform: true, deform_scale: 50.0, range: [0.0, 200.0]});

### `post.output_vector(options) -> text`

Output vector operations (dialog fields).

    post.output_vector(#{});

### `post.output_set(options) -> text`

Output set operations (dialog fields).

    post.output_set(#{});

### `post.calculate(options) -> text`

Calculate from output (dialog fields).

    post.calculate(#{});

### `post.formula(sets, name, expression)`

A new vector in each set from an expression of other vectors.

    post.formula([1], "ratio", "[T3 Translation] / 2");

### `post.envelope(sets, vectors, kind, title) -> set`

Envelope over sets; kind is "max", "min" or "absmax".

    let e = post.envelope([1, 2], ["Solid Von Mises Stress"], "max", "worst");

### `post.combine(terms, title) -> set`

Linear combination of output sets; terms are [set, factor] pairs.

    let c = post.combine([[1, 1.5], [2, -1.0]], "ultimate");

### `post.rename_set(set, title)`

Renames an output set.

    post.rename_set(1, "limit");

### `post.copy_set(set) -> set`

Copies an output set.

    post.copy_set(1);

### `post.delete_set(set)`

Deletes an output set.

    post.delete_set(2);

### `post.rename_vector(set, vector, name)`

Renames a vector.

    post.rename_vector(1, "T3 Translation", "w");

### `post.copy_vector(set, vector, name)`

Copies a vector.

    post.copy_vector(1, "T3 Translation", "w");

### `post.delete_vector(set, vector)`

Deletes a vector.

    post.delete_vector(1, "w");

### `post.shown(set, vector, options) -> map`

The values as contoured, with corner and averaging options. Keys: corners, common.

    let v = post.shown(1, "Plate Top Von Mises Stress", #{corners: true});

### `post.save_csv(set, out)`

Writes an output set as CSV.

    post.save_csv(1, "set1.csv");

### `post.toggle_criteria()`

Criteria plot on or off: elements coloured pass or fail on the chosen vector. Limits: post.criteria_* preferences.

    post.toggle_criteria();

### `post.toggle_vectors()`

Vector plot on or off. What it shows: post.vector_* preferences.

    post.toggle_vectors();

### `post.toggle_freebody()`

Freebody of the selected elements or group on or off; selected nodes are the ones summed.

    post.toggle_freebody();

### `post.criteria() -> map`

The criteria plot shown. Keys: vector, set, elements, failing (element ids).

    let c = post.criteria();

### `post.freebody() -> map`

The freebody shown. Keys: force, moment, point, summed, grids.

    let f = post.freebody();

### `post.toggle_deform()`

Turns the deformed shape on or off.

    post.toggle_deform();

### `post.toggle_contour()`

Turns the contour on or off.

    post.toggle_contour();

### `post.toggle_markers()`

Turns the minimum and maximum markers on or off.

    post.toggle_markers();

### `post.toggle_animate()`

Starts or stops the animation.

    post.toggle_animate();

### `post.step_frame(n)`

Steps the animation by n frames.

    post.step_frame(1);

### `post.next_set()`

Shows the next output set.

    post.next_set();

### `post.previous_set()`

Shows the previous output set.

    post.previous_set();

### `post.summary()`

Writes the results summary to the messages.

    post.summary();

## chart

Charts as data.

### `chart.axes() -> array`

The horizontal axes a history can use.

    print(chart.axes());

### `chart.vectors() -> array`

The vector names that can be charted.

    print(chart.vectors());

### `chart.history(axis, vector, id) -> array`

[x, value] pairs of one node or element over the sets.

    for p in chart.history("time", "T3 Translation", 5) { print(p); }

### `chart.csv(axis, vector, id, out)`

Writes a history as CSV.

    chart.csv("frequency", "T3 Translation", 5, "frf.csv");

## checks

Strength checks: define, run, read margins per entity and write the report.

### `checks.types() -> array`

The check types.

    print(checks.types());

### `checks.list() -> array`

The check definitions of the document.

    for c in checks.list() { print(c.name); }

### `checks.add(definition) -> id`

Adds a check. Keys: name, kind, selection, sets, values.

    let c = checks.add(#{kind: "isotropic", name: "Skin"});

### `checks.put(definition)`

Adds or replaces a check with a given id.

    checks.put(#{id: 1, kind: "isotropic"});

### `checks.remove(check)`

Removes a check.

    checks.remove(1);

### `checks.fields(check) -> array`

The input fields of a check with defaults and meanings.

    for f in checks.fields(1) { print(f.key); }

### `checks.run(check) -> map`

Runs one check: critical margin and the margin of every entity.

    for m in checks.run(1).entities { print(m.margin); }

### `checks.run_all() -> array`

Runs every check of the document.

    for r in checks.run_all() { print(r.margin); }

### `checks.explain(check, entity) -> array`

The calculation trail of one entity.

    for s in checks.explain(1, 12) { print(s); }

### `checks.load(path)`

Reads check definitions (.checks), replacing the document's.

    checks.load("wing.checks");

### `checks.save(out)`

Writes the check definitions.

    checks.save("wing.checks");

### `checks.report(out)`

Runs every check and writes the HTML report.

    checks.report("strength.html");

### `checks.report_csv(out)`

Runs every check and writes the margins as CSV.

    checks.report_csv("margins.csv");

## calc

The calculators of the Strength Checks pane, by name with their fields.

### `calc.list() -> array`

The calculators of the Strength Checks pane.

    print(calc.list());

### `calc.fields(name) -> map`

Every input of a calculator, by name: value (the worked example's, else the default), default_value, unit, label, kind (number, text or choice) and choices.

    print(calc.fields("column"));

### `calc.run(name, values) -> map`

Runs a calculator: steps, warnings and stiffness. The values are plain (#{length: 600}) or the entries of calc.fields; an input left out takes its default. An unknown input name, a choice that is not allowed or a value of the wrong kind is an error that lists what is allowed.

    let r = calc.run("column", calc.fields("column"));

### `calc.write_stiffness(property, axis, stiffness)`

Writes a calculated stiffness to a spring or bush property.

    calc.write_stiffness(3, 0, 25000.0);

## layout

Panes, views and saved layouts.

### `layout.list() -> array`

The saved layouts.

    print(layout.list());

### `layout.save(name)`

Saves the window arrangement under a name.

    layout.save("post");

### `layout.load(name)`

Restores a saved layout.

    layout.load("post");

### `layout.delete(name)`

Deletes a saved layout.

    layout.delete("post");

### `layout.export_file(name, out)`

Writes a saved layout to a file.

    layout.export_file("post", "post.layout");

### `layout.import_file(path)`

Reads a layout file.

    layout.import_file("post.layout");

### `layout.reset()`

Restores the default arrangement.

    layout.reset();

### `layout.tile_horizontal()`

Tiles the graphics windows side by side.

    layout.tile_horizontal();

### `layout.tile_vertical()`

Tiles the graphics windows one above another.

    layout.tile_vertical();

### `layout.cascade()`

Cascades the graphics windows.

    layout.cascade();

### `layout.tab_views()`

Puts the graphics windows in tabs.

    layout.tab_views();

### `layout.activate_view(view)`

Makes a graphics window the current one.

    layout.activate_view(1);

### `layout.new_view()`

Opens a graphics window.

    layout.new_view();

### `layout.close_view()`

Closes the current graphics window.

    layout.close_view();

### `layout.pane(name, shown)`

Shows or hides a pane.

    layout.pane("model", true);

## prefs

Preferences. Settings that protect the user (approvals, folders, program paths) are refused.

### `prefs.get(key) -> value`

A preference by dotted name, as in the settings file.

    print(prefs.get("analysis.parallel_jobs"));

### `prefs.set(key, value)`

Changes a preference for this session and saves it in the window. Keys that decide what may run or be read are refused.

    prefs.set("analysis.parallel_jobs", 2);

## laminate

The laminate library. Each function takes a map of named inputs and gives its answer as data; no factor or allowable is assumed.

### `laminate.expand_layup(inputs) -> value`

Library calculation. Inputs: plies layup.

    laminate.expand_layup(#{});

### `laminate.stiffness(inputs) -> value`

Library calculation. Inputs: plies z0.

    laminate.stiffness(#{});

### `laminate.reduced_stiffness(inputs) -> value`

Library calculation. Inputs: lamina.

    laminate.reduced_stiffness(#{});

### `laminate.transformed_stiffness(inputs) -> value`

Library calculation. Inputs: q angle.

    laminate.transformed_stiffness(#{});

### `laminate.lamina_strain(inputs) -> value`

Library calculation. Inputs: lamina stress.

    laminate.lamina_strain(#{});

### `laminate.evaluate(inputs) -> value`

Library calculation. Inputs: lamina strengths settings load residual.

    laminate.evaluate(#{});

### `laminate.interlaminar_shear(inputs) -> value`

Library calculation. Inputs: plies z0 qx qy allowable factor_of_safety.

    laminate.interlaminar_shear(#{});

### `laminate.thin_section_ilt(inputs) -> value`

Library calculation. Inputs: ri ro moment.

    laminate.thin_section_ilt(#{});

### `laminate.curved_beam(inputs) -> value`

Library calculation. Inputs: input.

    laminate.curved_beam(#{});

### `laminate.interlaminar_interaction(inputs) -> value`

Library calculation. Inputs: sigma_r tau allow.

    laminate.interlaminar_interaction(#{});

### `laminate.check_corner(inputs) -> value`

Library calculation. Inputs: input allow.

    laminate.check_corner(#{});

### `laminate.shell_strain(inputs) -> value`

Library calculation. Inputs: corners.

    laminate.shell_strain(#{});

### `laminate.recover_from_resultants(inputs) -> value`

Library calculation. Inputs: plies z0 n m delta_t.

    laminate.recover_from_resultants(#{});

### `laminate.recover_from_strains(inputs) -> value`

Library calculation. Inputs: plies z0 eps0 kappa delta_t.

    laminate.recover_from_strains(#{});

### `laminate.check_ply_stresses(inputs) -> value`

Library calculation. Inputs: plies z0 stresses settings.

    laminate.check_ply_stresses(#{});

### `laminate.check_laminate(inputs) -> value`

Library calculation. Inputs: plies z0 case settings.

    laminate.check_laminate(#{});

### `laminate.envelope(inputs) -> value`

Library calculation. Inputs: plies z0 cases settings.

    laminate.envelope(#{});

## joints

The joints library, called the same way.

### `joints.solve_bolt_group(inputs) -> value`

Library calculation. Inputs: fasteners load.

    joints.solve_bolt_group(#{});

### `joints.volkersen(inputs) -> value`

Library calculation. Inputs: input.

    joints.volkersen(#{});

### `joints.goland_reissner(inputs) -> value`

Library calculation. Inputs: input.

    joints.goland_reissner(#{});

### `joints.hart_smith(inputs) -> value`

Library calculation. Inputs: input.

    joints.hart_smith(#{});

### `joints.check_bond(inputs) -> value`

Library calculation. Inputs: peak_shear peak_peel allow factors.

    joints.check_bond(#{});

### `joints.check_adherend(inputs) -> value`

Library calculation. Inputs: net_stress bending_stress allowable factors.

    joints.check_adherend(#{});

### `joints.check_fastener(inputs) -> value`

Library calculation. Inputs: loads allow factors.

    joints.check_fastener(#{});

### `joints.shear_flexibility(inputs) -> value`

Library calculation. Inputs: joint method.

    joints.shear_flexibility(#{});

### `joints.axial_stiffness(inputs) -> value`

Library calculation. Inputs: modulus diameter length.

    joints.axial_stiffness(#{});

### `joints.bush_stiffness(inputs) -> value`

Library calculation. Inputs: joint method axial rotation axis.

    joints.bush_stiffness(#{});

### `joints.bearing(inputs) -> value`

Library calculation. Inputs: load diameter thickness allowable factors.

    joints.bearing(#{});

### `joints.net_section(inputs) -> value`

Library calculation. Inputs: load width diameter holes thickness concentration allowable factors.

    joints.net_section(#{});

### `joints.shear_out(inputs) -> value`

Library calculation. Inputs: load edge_distance diameter thickness length allowable factors.

    joints.shear_out(#{});

### `joints.bypass_running_load(inputs) -> value`

Library calculation. Inputs: total_running_load fastener_load width.

    joints.bypass_running_load(#{});

### `joints.bearing_bypass(inputs) -> value`

Library calculation. Inputs: fastener_load diameter thickness bypass_running_load measure envelope factors.

    joints.bearing_bypass(#{});

### `joints.strength_ratio(inputs) -> value`

Library calculation. Inputs: r1 r2 m n.

    joints.strength_ratio(#{});

## metallic

The metallic strength library, called the same way.

### `metallic.cozzone(inputs) -> value`

Library calculation. Inputs: curve k extreme_strain.

    metallic.cozzone(#{});

### `metallic.bending_strength(inputs) -> value`

Library calculation. Inputs: curve section extreme_strain.

    metallic.bending_strength(#{});

### `metallic.johnson_euler(inputs) -> value`

Library calculation. Inputs: column e cutoff.

    metallic.johnson_euler(#{});

### `metallic.engesser(inputs) -> value`

Library calculation. Inputs: column curve.

    metallic.engesser(#{});

### `metallic.flexural_torsional(inputs) -> value`

Library calculation. Inputs: section e g.

    metallic.flexural_torsional(#{});

### `metallic.beam_column(inputs) -> value`

Library calculation. Inputs: data p load.

    metallic.beam_column(#{});

### `metallic.gerard(inputs) -> value`

Library calculation. Inputs: section coefficients e fcy cutoff_ratio.

    metallic.gerard(#{});

### `metallic.needham(inputs) -> value`

Library calculation. Inputs: elements coefficients e fcy cutoff_ratio.

    metallic.needham(#{});

### `metallic.inter_rivet(inputs) -> value`

Library calculation. Inputs: pitch thickness e nu fixity plasticity cutoff.

    metallic.inter_rivet(#{});

### `metallic.effective_width(inputs) -> value`

Library calculation. Inputs: method b t e sigma scr.

    metallic.effective_width(#{});

### `metallic.compression_coefficient(inputs) -> value`

Library calculation. Inputs: a b unloaded nu.

    metallic.compression_coefficient(#{});

### `metallic.buckling_stress(inputs) -> value`

Library calculation. Inputs: k b t material plasticity cutoff.

    metallic.buckling_stress(#{});

### `metallic.shear_buckling_stress(inputs) -> value`

Library calculation. Inputs: k b t material plasticity cutoff.

    metallic.shear_buckling_stress(#{});

### `metallic.combined(inputs) -> value`

Library calculation. Inputs: rc rb rs exponents.

    metallic.combined(#{});

### `metallic.cylinder_axial(inputs) -> value`

Library calculation. Inputs: e nu radius thickness knockdown plasticity.

    metallic.cylinder_axial(#{});

### `metallic.curved_compression(inputs) -> value`

Library calculation. Inputs: panel method.

    metallic.curved_compression(#{});

### `metallic.curved_shear(inputs) -> value`

Library calculation. Inputs: panel knockdown terms.

    metallic.curved_shear(#{});

### `metallic.invariants(inputs) -> value`

Library calculation. Inputs: state.

    metallic.invariants(#{});

### `metallic.check_static(inputs) -> value`

Library calculation. Inputs: state allow factors criterion.

    metallic.check_static(#{});

### `metallic.interaction(inputs) -> value`

Library calculation. Inputs: terms.

    metallic.interaction(#{});

### `metallic.axial_bending(inputs) -> value`

Library calculation. Inputs: ra rb.

    metallic.axial_bending(#{});

### `metallic.bending_shear(inputs) -> value`

Library calculation. Inputs: rb rs.

    metallic.bending_shear(#{});

### `metallic.tension_shear(inputs) -> value`

Library calculation. Inputs: rt rs.

    metallic.tension_shear(#{});

### `metallic.ramberg_from_yield_and_ultimate(inputs) -> value`

Library calculation. Inputs: e yield_stress offset ultimate_stress ultimate_strain.

    metallic.ramberg_from_yield_and_ultimate(#{});

### `metallic.ramberg_point(inputs) -> value`

Library calculation. Inputs: curve stress.

    metallic.ramberg_point(#{});

## fatigue

The fatigue library, called the same way.

### `fatigue.newman_coefficients(inputs) -> value`

Library calculation. Inputs: alpha smax_over_flow.

    fatigue.newman_coefficients(#{});

### `fatigue.grow(inputs) -> value`

Library calculation. Inputs: law geometry spectrum initial_length final_length options.

    fatigue.grow(#{});

### `fatigue.life_constant_amplitude(inputs) -> value`

Library calculation. Inputs: law geometry max_stress min_stress initial_length final_length tolerance.

    fatigue.life_constant_amplitude(#{});

### `fatigue.inspection_interval(inputs) -> value`

Library calculation. Inputs: result detectable critical factor.

    fatigue.inspection_interval(#{});

### `fatigue.fatigue_notch_factor(inputs) -> value`

Library calculation. Inputs: kt radius sensitivity.

    fatigue.fatigue_notch_factor(#{});

### `fatigue.circular_hole(inputs) -> value`

Library calculation. Inputs: s1 s2.

    fatigue.circular_hole(#{});

### `fatigue.elliptical_hole(inputs) -> value`

Library calculation. Inputs: a b.

    fatigue.elliptical_hole(#{});

### `fatigue.finite_width_hole(inputs) -> value`

Library calculation. Inputs: diameter width fit.

    fatigue.finite_width_hole(#{});

### `fatigue.residual_strength(inputs) -> value`

Library calculation. Inputs: geometry a toughness net.

    fatigue.residual_strength(#{});

### `fatigue.critical_length(inputs) -> value`

Library calculation. Inputs: geometry stress toughness net low high.

    fatigue.critical_length(#{});

### `fatigue.r_curve_instability(inputs) -> value`

Library calculation. Inputs: geometry a0 r_curve.

    fatigue.r_curve_instability(#{});

### `fatigue.centre_factor(inputs) -> value`

Library calculation. Inputs: a width formula.

    fatigue.centre_factor(#{});

### `fatigue.single_edge_factor(inputs) -> value`

Library calculation. Inputs: a width formula.

    fatigue.single_edge_factor(#{});

### `fatigue.double_edge_factor(inputs) -> value`

Library calculation. Inputs: a width formula.

    fatigue.double_edge_factor(#{});

### `fatigue.hole_factor(inputs) -> value`

Library calculation. Inputs: length radius cracks.

    fatigue.hole_factor(#{});

### `fatigue.table_factor(inputs) -> value`

Library calculation. Inputs: table a.

    fatigue.table_factor(#{});

### `fatigue.stress_intensity(inputs) -> value`

Library calculation. Inputs: geometry a stress.

    fatigue.stress_intensity(#{});

### `fatigue.turning_points(inputs) -> value`

Library calculation. Inputs: history.

    fatigue.turning_points(#{});

### `fatigue.gate_filter(inputs) -> value`

Library calculation. Inputs: history gate.

    fatigue.gate_filter(#{});

### `fatigue.rainflow(inputs) -> value`

Library calculation. Inputs: history method.

    fatigue.rainflow(#{});

### `fatigue.rearrange_repeating(inputs) -> value`

Library calculation. Inputs: history.

    fatigue.rearrange_repeating(#{});

### `fatigue.range_pair(inputs) -> value`

Library calculation. Inputs: history.

    fatigue.range_pair(#{});

### `fatigue.level_crossings(inputs) -> value`

Library calculation. Inputs: history levels reference rule.

    fatigue.level_crossings(#{});

### `fatigue.scale(inputs) -> value`

Library calculation. Inputs: spectrum factor offset.

    fatigue.scale(#{});

### `fatigue.truncate(inputs) -> value`

Library calculation. Inputs: spectrum min_range.

    fatigue.truncate(#{});

### `fatigue.clip(inputs) -> value`

Library calculation. Inputs: spectrum low high.

    fatigue.clip(#{});

### `fatigue.repeat(inputs) -> value`

Library calculation. Inputs: spectrum times.

    fatigue.repeat(#{});

### `fatigue.exceedance(inputs) -> value`

Library calculation. Inputs: spectrum of.

    fatigue.exceedance(#{});

### `fatigue.track(inputs) -> value`

Library calculation. Inputs: curve rule kt history.

    fatigue.track(#{});

### `fatigue.block_life(inputs) -> value`

Library calculation. Inputs: curve constants rule kt block form critical_damage scatter_factor.

    fatigue.block_life(#{});

### `fatigue.equivalent_amplitude(inputs) -> value`

Library calculation. Inputs: state model compressive.

    fatigue.equivalent_amplitude(#{});

### `fatigue.miner(inputs) -> value`

Library calculation. Inputs: pairs critical_damage scatter_factor.

    fatigue.miner(#{});

### `fatigue.spectrum_life(inputs) -> value`

Library calculation. Inputs: spectrum curve mean_stress compressive critical_damage scatter_factor.

    fatigue.spectrum_life(#{});

### `fatigue.sn_life(inputs) -> value`

Library calculation. Inputs: curve amplitude.

    fatigue.sn_life(#{});

### `fatigue.surface_crack(inputs) -> value`

Library calculation. Inputs: crack phi.

    fatigue.surface_crack(#{});

### `fatigue.corner_crack(inputs) -> value`

Library calculation. Inputs: crack phi.

    fatigue.corner_crack(#{});

## panels

The panels library, called the same way.

### `panels.kt_infinite(inputs) -> value`

Library calculation. Inputs: material.

    panels.kt_infinite(#{});

### `panels.net_section_stress(inputs) -> value`

Library calculation. Inputs: kt radius y.

    panels.net_section_stress(#{});

### `panels.heywood_width_factor(inputs) -> value`

Library calculation. Inputs: diameter width.

    panels.heywood_width_factor(#{});

### `panels.point_stress(inputs) -> value`

Library calculation. Inputs: kt radius d0 unnotched width.

    panels.point_stress(#{});

### `panels.average_stress(inputs) -> value`

Library calculation. Inputs: kt radius a0 unnotched width.

    panels.average_stress(#{});

### `panels.crack_point_stress(inputs) -> value`

Library calculation. Inputs: half_length d0 unnotched width.

    panels.crack_point_stress(#{});

### `panels.crack_average_stress(inputs) -> value`

Library calculation. Inputs: half_length a0 unnotched width.

    panels.crack_average_stress(#{});

### `panels.uniaxial_compression(inputs) -> value`

Library calculation. Inputs: plate.

    panels.uniaxial_compression(#{});

### `panels.biaxial_compression(inputs) -> value`

Library calculation. Inputs: plate nx ny max_half_waves.

    panels.biaxial_compression(#{});

### `panels.long_plate_compression(inputs) -> value`

Library calculation. Inputs: stiffness b.

    panels.long_plate_compression(#{});

### `panels.transverse_shear_correction(inputs) -> value`

Library calculation. Inputs: n_bending n_shear.

    panels.transverse_shear_correction(#{});

### `panels.anisotropy(inputs) -> value`

Library calculation. Inputs: stiffness threshold.

    panels.anisotropy(#{});

### `panels.buckling(inputs) -> value`

Library calculation. Inputs: plate edges loads options.

    panels.buckling(#{});

### `panels.sandwich_stiffness(inputs) -> value`

Library calculation. Inputs: panel behaviour.

    panels.sandwich_stiffness(#{});

### `panels.shear_flexible_buckling(inputs) -> value`

Library calculation. Inputs: plate sx sy nx ny max_half_waves.

    panels.shear_flexible_buckling(#{});

### `panels.wrinkling_solid(inputs) -> value`

Library calculation. Inputs: k face_modulus flatwise_modulus shear_modulus.

    panels.wrinkling_solid(#{});

### `panels.wrinkling_honeycomb(inputs) -> value`

Library calculation. Inputs: k face_modulus flatwise_modulus face_thickness core_thickness.

    panels.wrinkling_honeycomb(#{});

### `panels.dimpling(inputs) -> value`

Library calculation. Inputs: coefficient face_modulus nu face_thickness cell_size.

    panels.dimpling(#{});

### `panels.sandwich_check(inputs) -> value`

Library calculation. Inputs: panel loads options.

    panels.sandwich_check(#{});

## What the API leaves out

The coverage table in [SCRIPTING.md](SCRIPTING.md) lists every command of the
menus with its functions, or the reason it has none.
