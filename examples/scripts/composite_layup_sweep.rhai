// stressfield-api: 1.1
// Composite plate: sweeps the off-axis angle of a [0/+a/-a/90]s layup under
// in-plane loads and checks first-ply failure with the laminate library.
// Writes output/layup_sweep.csv.
// Arguments (all optional): nx, ny, nxy (load per width, N/mm), out

fn argument(args, name, otherwise) {
    if name in args { parse_float(args[name]) } else { otherwise }
}

let n = [argument(args, "nx", 200.0), argument(args, "ny", 100.0), argument(args, "nxy", 50.0)];
let out = if "out" in args { args["out"] } else { "output/layup_sweep.csv" };

// Carbon/epoxy unidirectional tape, N, mm. Example values, not allowables.
let lamina = #{e1: 140000.0, e2: 10000.0, nu12: 0.3, g12: 5000.0, g13: 5000.0, g23: 3500.0,
               alpha: [0.0, 0.0]};
let strengths = #{xt: 1500.0, xc: 1200.0, yt: 50.0, yc: 200.0, s: 70.0, s23: (), strain: ()};
let thickness = 0.125;
let settings = #{criterion: "TsaiWu", f12: (), f12_star: -0.5, hashin_alpha: 1.0,
                 knockdown: 1.0, factor_of_safety: 1.5};

fn ply(lamina, strengths, thickness, angle) {
    #{lamina: lamina, strengths: strengths, thickness: thickness, angle: angle}
}

let rows = [["angle", "margin", "strength ratio", "critical ply"]];
let best = #{angle: 0, margin: -1.0};
for angle in range(0, 91, 15) {
    let half = [0.0, angle.to_float(), -angle.to_float(), 90.0];
    let plies = [];
    for a in half { plies.push(ply(lamina, strengths, thickness, a)); }
    for i in range(half.len() - 1, -1, -1) { plies.push(ply(lamina, strengths, thickness, half[i])); }
    let r = laminate.check_laminate(#{
        plies: plies,
        "case": #{id: 1, n: n, m: [0.0, 0.0, 0.0], delta_t: 0.0},
        settings: settings,
    });
    rows.push([angle, r.margin, r.strength_ratio, r.critical_ply]);
    print(`[0/±${angle}/90]s: margin ${round(r.margin * 1000.0) / 1000.0}`);
    if r.margin > best.margin { best = #{angle: angle, margin: r.margin}; }
}

file.write_csv(out, rows);
print(`Best angle ${best.angle}, margin ${round(best.margin * 1000.0) / 1000.0}. Wrote ${out}`);
best
