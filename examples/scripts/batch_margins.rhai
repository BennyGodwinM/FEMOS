// stressfield-api: 1.0
// A margin report over every F06 file in a folder, all from the same model:
// the highest von Mises stress of each output set against an allowable.
// Arguments (optional): deck, folder, allowable, factor, out

let deck = if "deck" in args { args["deck"] } else { "data/plate_cantilever_static.bdf" };
let folder = if "folder" in args { args["folder"] } else { "data/results" };
let allowable = if "allowable" in args { parse_float(args["allowable"]) } else { 324.0 };
let factor = if "factor" in args { parse_float(args["factor"]) } else { 1.5 };
let out = if "out" in args { args["out"] } else { "output/margins.csv" };

io.import_deck(deck);
let rows = [["file", "output set", "element", "von Mises", "margin"]];
let lowest = ();

for path in file.list(folder, "f06") {
    results.clear();
    results.load(path);
    for set in 1..=results.count() {
        let worst = ();
        for name in results.vectors(set) {
            if !name.contains("VonMises") && !name.contains("von Mises") {
                continue;
            }
            let found = results.max(set, name);
            if found != () && (worst == () || found.value > worst.value) {
                worst = found;
            }
        }
        // A set of mode shapes has no stresses.
        if worst == () {
            continue;
        }
        let margin = strength.margin(worst.value, allowable, factor);
        if margin == () {
            continue;
        }
        rows.push([file.stem(path), set, worst.id, worst.value, margin]);
        if lowest == () || margin < lowest.margin {
            lowest = #{ file: file.stem(path), set: set, margin: margin };
        }
    }
}

if lowest == () {
    throw `no stresses found in ${folder}`;
}
file.write_csv(out, rows);
print(`${rows.len() - 1} margins written to ${out}`);
print(`Lowest margin ${lowest.margin} in ${lowest.file}, output set ${lowest.set}`);
