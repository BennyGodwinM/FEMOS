// stressfield-api: 1.1
// Regression for your own CI: solves the benchmark decks named in a limits file
// and fails (exit code 1) when any number has moved beyond its limit.
//     stressfield --run regression.rhai --solvers <dir> --json
// The limits file has one line per number:
//     deck,solver,result vector,expected largest value,allowed difference %
// Arguments (optional): limits="decks/limits.csv"

let limits = if "limits" in args { args["limits"] } else { "decks/limits.csv" };
let folder = "decks";

let failed = [];
let numbers = [];
let lines = file.read_text(limits).split("\n");
for line in lines {
    let text = line;
    text.trim();
    if text == "" || text.starts_with("#") { continue; }
    let f = text.split(",");
    if f.len() != 5 { throw `a limits line needs 5 fields: ${text}`; }
    let deck = f[0];
    let solver = f[1];
    let vector = f[2];
    let expected = parse_float(f[3]);
    let allowed = parse_float(f[4]);

    model.clear();
    results.clear();
    io.import_deck(`${folder}/${deck}.bdf`);
    let a = analysis.list()[0].id;
    analysis.update(a, #{solver: solver});
    let status = solve.run(a, 600);
    if status.state != "done" { throw `${deck}: ${solver} ended ${status.state}`; }
    let now = results.max(results.sets()[0].id, vector).value;
    let moved = 100.0 * (now - expected).abs() / expected.abs();
    let good = moved <= allowed;
    numbers.push(#{deck: deck, solver: solver, vector: vector, expected: expected, value: now, moved: moved, passed: good});
    print(`${if good { "PASS" } else { "FAIL" }} ${deck} ${solver} ${vector}: ${now} (expected ${expected}, moved ${round(moved * 1000.0) / 1000.0} %)`);
    if !good { failed.push(`${deck} ${solver}`); }
}

if numbers.len() == 0 { throw `no numbers in ${limits}`; }
if failed.len() > 0 { throw `${failed.len()} of ${numbers.len()} moved beyond their limits: ${failed}`; }
print(`All ${numbers.len()} numbers within their limits`);
numbers
