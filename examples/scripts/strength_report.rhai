// stressfield-api: 1.1
// The full strength report of a solved model, as HTML: import a deck, solve it,
// define a strength check and write every margin with its calculation.
// Arguments (all optional): deck, solver, yield, ultimate, out

fn argument(args, name, otherwise) {
    if name in args { args[name] } else { otherwise }
}

let deck = argument(args, "deck", "decks/plate_cantilever_static.bdf");
let solver = argument(args, "solver", "mystran");
let out = argument(args, "out", "output/strength.html");

model.clear();
results.clear();
io.import_deck(deck);
let a = analysis.list()[0].id;
analysis.update(a, #{solver: solver});
let status = solve.run(a, 600);
if status.state != "done" { throw `the solver ended ${status.state}`; }
print(solve.equilibrium(results.sets()[0].id));

// The allowables are inputs: change them to those of your material.
let check = checks.add(#{
    kind: "isotropic",
    name: "Skin, 2024-T3",
    values: #{
        "yield": argument(args, "yield", "324"),
        ultimate: argument(args, "ultimate", "469"),
        fs_yield: "1.0",
        fs_ultimate: "1.5",
        fitting: "1.0",
        casting: "1.0",
    },
});
let answer = checks.run(check);
print(`Minimum margin ${answer.margin}`);
checks.report(out);
print(`Wrote ${out}`);
answer.margin
