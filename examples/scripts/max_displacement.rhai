// stressfield-api: 1.0
// Imports a solver deck and its results and reports the largest displacement.
// Arguments (optional): deck, results

let deck = if "deck" in args { args["deck"] } else { "data/plate_cantilever_static.bdf" };
let file = if "results" in args { args["results"] } else { "data/plate_cantilever_static.F06" };

io.import_deck(deck);
let first = results.load(file);

for set in first..=results.count() {
    if !results.has(set, "Total Translation") {
        continue;
    }
    let worst = results.max(set, "Total Translation");
    let u = results.translation(set, worst.id);
    print(`Output set ${set}: maximum displacement ${worst.value} at node ${worst.id} (T1 ${u[0]}, T2 ${u[1]}, T3 ${u[2]})`);
}
