// stressfield-api: 1.0
// Buckling of a simply supported aluminium skin panel in compression, over
// thickness and stiffener pitch, written as CSV.
// Arguments (optional): length, applied, out

let length = if "length" in args { parse_float(args["length"]) } else { 500.0 };
let applied = if "applied" in args { parse_float(args["applied"]) } else { 60.0 };
let out = if "out" in args { args["out"] } else { "output/panel_study.csv" };

// Units: N, mm.
let modulus = 72000.0;
let nu = 0.33;

let rows = [["thickness", "pitch", "critical N/mm", "half-waves", "margin"]];
let lightest = ();

for thickness in [1.2, 1.6, 2.0, 2.5, 3.0] {
    for pitch in [100.0, 125.0, 150.0, 200.0] {
        let critical = strength.plate_buckling(length, pitch, thickness, modulus, nu);
        let margin = critical.nx_cr / applied - 1.0;
        rows.push([thickness, pitch, critical.nx_cr, critical.m, margin]);
        // Skin mass goes with thickness; the widest pitch needs fewest stiffeners.
        let cost = thickness + 20.0 / pitch;
        if margin >= 0.0 && (lightest == () || cost < lightest.cost) {
            lightest = #{ thickness: thickness, pitch: pitch, margin: margin, cost: cost };
        }
    }
}

file.write_csv(out, rows);
print(`${rows.len() - 1} cases written to ${out}`);
if lightest == () {
    print(`No case carries ${applied} N/mm`);
} else {
    print(`Lightest passing: t = ${lightest.thickness} mm at ${lightest.pitch} mm pitch, margin ${lightest.margin}`);
}
