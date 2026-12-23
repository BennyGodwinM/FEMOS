// stressfield-api: 1.0
// Builds a cantilever plate from nothing and saves it.
// Arguments (all optional): nx, ny, length, width, thickness, load, out

fn argument(args, name, otherwise) {
    if name in args { parse_float(args[name]) } else { otherwise }
}

let nx = argument(args, "nx", 10.0).to_int();
let ny = argument(args, "ny", 4.0).to_int();
let length = argument(args, "length", 200.0);
let width = argument(args, "width", 80.0);
let thickness = argument(args, "thickness", 2.0);
let load = argument(args, "load", 100.0);
let out = if "out" in args { args["out"] } else { "output/plate.sfm" };

if nx < 1 || ny < 1 || length <= 0.0 || width <= 0.0 || thickness <= 0.0 {
    throw "nx, ny, length, width and thickness must be positive";
}


model.clear();
model.set_title("Cantilever plate built by script");
model.set_units("N, mm, t, s");

// Units: N, mm, t, s.
let aluminium = model.add_isotropic("Aluminium 2024-T3", 73100.0, 0.33, 2.78e-9);
let skin = model.add_shell_property("Skin", aluminium, thickness);

// Node ids, row by row.
let grid = [];
for j in 0..=ny {
    let row = [];
    for i in 0..=nx {
        row.push(model.add_node(length * i / nx, width * j / ny, 0.0));
    }
    grid.push(row);
}
for j in 0..ny {
    for i in 0..nx {
        model.add_element("Quad4", skin, [grid[j][i], grid[j][i + 1], grid[j + 1][i + 1], grid[j + 1][i]]);
    }
}

let fixed = model.add_constraint_set("Clamped root");
let tip = model.add_load_set("Tip load");
for j in 0..=ny {
    model.add_spc(fixed, grid[j][0], "123456");
    model.add_force(tip, grid[j][nx], [0.0, 0.0, -load / (ny + 1)]);
}
model.add_static_analysis("Static", "mystran", tip, fixed);

for issue in model.validate() {
    print(`${issue.severity}: ${issue.message}`);
}
let mass = model.mass_summary();
print(`${model.count("node")} nodes, ${model.count("element")} elements, mass ${mass.mass * 1000.0} kg`);

io.save(out);
print(`Saved to ${out}`);
