// stressfield-api: 1.1
// Parametric study: a plate with a central hole in tension. Each diameter is
// built, meshed with Gmsh, solved and compared with the closed-form
// stress-concentration factor of a finite-width plate (Peterson/Heywood,
// on the net section):
//     Kt = 3 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3
// Writes output/plate_hole.csv and stops with an error when a result differs
// from the formula by more than `limit` percent.
// Arguments (all optional): diameters="20,30,40", solver, limit, out

fn argument(args, name, otherwise) {
    if name in args { args[name] } else { otherwise }
}

let diameters = argument(args, "diameters", "20,30,40").split(",");
let solver = argument(args, "solver", "calculix");
let limit = parse_float(argument(args, "limit", "8"));
let out = argument(args, "out", "output/plate_hole.csv");

let length = 300.0;
let width = 100.0;
let thickness = 2.0;
let load = 10000.0; // N

let rows = [["diameter", "d/W", "elements", "peak stress", "net stress", "Kt model", "Kt formula", "difference %"]];
let worst = 0.0;

for text in diameters {
    let d = parse_float(text);
    if d <= 0.0 || d >= width { throw `a diameter must be between 0 and ${width}, not ${text}`; }

    model.clear();
    results.clear();
    model.set_units("N, mm, t, s");
    let al = model.add_isotropic("Aluminium 2024-T3", 73100.0, 0.33, 2.78e-9);
    let skin = model.add_shell_property("Skin", al, thickness);
    let fix = model.add_constraint_set("Symmetric end");
    let pull = model.add_load_set("Tension");

    geometry.mesher("gmsh");
    geometry.rectangle(#{width: length, height: width, surface: false});
    geometry.circle(#{center: [length / 2.0, width / 2.0, 0.0], radius: d / 2.0});
    geometry.surface([1, 2, 3, 4, 5]);
    geometry.size_curve(#{curves: [5], sizing: #{divisions: 64}});
    geometry.mesh_surface(#{surfaces: [1], options: #{size: 6.0, quads: true, pid: skin}});

    // The left edge holds the plate in x, one corner stops it sliding in y.
    geometry.constraint(#{set: fix, on: "Curve", ids: [4], dofs: "13456"});
    geometry.constraint(#{set: fix, on: "Point", ids: [1], dofs: "2"});
    geometry.load(#{set: pull, on: "Curve", ids: [2], kind: #{ForceTotal: [load, 0.0, 0.0]}});

    let a = analysis.add("static", #{title: `Hole ${d}`, solver: solver});
    let status = solve.run(a, 600);
    if status.state != "done" { throw `the solver ended ${status.state}`; }

    let set = results.sets()[-1].id;
    let peak = results.max(set, "Plate Top MajorPrn Stress").value;
    let ratio = d / width;
    let net = load / ((width - d) * thickness);
    let formula = 3.0 - 3.14 * ratio + 3.667 * ratio * ratio - 1.527 * ratio * ratio * ratio;
    let model_kt = peak / net;
    let difference = 100.0 * (model_kt - formula) / formula;
    if difference.abs() > worst { worst = difference.abs(); }
    rows.push([d, ratio, model.count("element"), peak, net, model_kt, formula, difference]);
    print(`d = ${d}: peak ${round(peak * 100.0) / 100.0} MPa, Kt ${round(model_kt * 1000.0) / 1000.0} against ${round(formula * 1000.0) / 1000.0} (${round(difference * 10.0) / 10.0} %)`);
}

file.write_csv(out, rows);
print(`Wrote ${out}; largest difference ${round(worst * 10.0) / 10.0} %`);
if worst > limit { throw `the largest difference, ${worst} %, is over the limit of ${limit} %`; }
rows
