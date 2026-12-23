// stressfield-api: 1.1
// Batch: every .bdf deck in a folder solved with both solvers, and the largest
// displacements side by side. Writes output/comparison.csv and stops with an
// error when the solvers differ by more than `limit` percent.
// Arguments (all optional): folder="decks", limit, out

let folder = if "folder" in args { args["folder"] } else { "decks" };
let limit = if "limit" in args { parse_float(args["limit"]) } else { 10.0 };
let out = if "out" in args { args["out"] } else { "output/comparison.csv" };

let rows = [["deck", "analysis", "mystran", "calculix", "difference %"]];
let over = [];
let decks = file.list(folder, "bdf");
if decks.len() == 0 { throw `no .bdf decks in ${folder}`; }

for deck in decks {
    let name = file.stem(deck);
    model.clear();
    results.clear();
    io.import_deck(deck);
    for a in analysis.list() {
        let largest = [];
        for solver in ["mystran", "calculix"] {
            results.clear();
            analysis.update(a.id, #{solver: solver});
            let status = solve.run(a.id, 600);
            if status.state != "done" { throw `${name}: ${solver} ended ${status.state}`; }
            largest.push(results.max(results.sets()[0].id, "Total Translation").value);
        }
        let difference = 100.0 * (largest[1] - largest[0]) / largest[0];
        rows.push([name, a.title, largest[0], largest[1], difference]);
        print(`${name}: MYSTRAN ${largest[0]}, CalculiX ${largest[1]} (${round(difference * 100.0) / 100.0} %)`);
        if difference.abs() > limit { over.push(name); }
    }
}

file.write_csv(out, rows);
print(`Wrote ${out}`);
if over.len() > 0 { throw `over ${limit} % apart: ${over}`; }
rows
