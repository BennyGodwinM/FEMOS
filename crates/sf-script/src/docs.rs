//! `docs/scripting-api.md`, generated from the registrations themselves.

use crate::{api_version_text, documented, FnDoc};

const OBJECTS: [(&str, &str, &str); 27] = [
    ("", "Plain functions", "Built into the script itself. The language's own functions (strings, arrays, maps, maths) are in the Rhai book, https://rhai.rs/book/."),
    ("model", "model", "The finite element model. Entities are plain maps with the fields of the model file; degrees of freedom are digit strings."),
    ("results", "results", "Output sets, numbered from 1."),
    ("io", "io", "Models and decks. Every path goes through the sandbox."),
    ("file", "file", "Text files, inside the sandbox."),
    ("log", "log", "Messages. `print(x)` writes plain output."),
    ("strength", "strength", "Hand-calculation functions. Nothing is factored and no allowable is assumed."),
    ("app", "app", "The running application. These need Stressfield; `capture` also needs its window."),
    ("mesh", "mesh", "The mesh tools. `options` is a map with the keys named; keys left out take the value from the meshing settings, unknown keys are refused."),
    ("geometry", "geometry", "Points, curves, surfaces and solids, their sizing and meshing, and loads and constraints on them."),
    ("cad", "cad", "STEP, IGES and BREP files through Gmsh. Gmsh starts only if the user has named or allowed it."),
    ("connect", "connect", "Connections and fasteners. `options` takes the fields of the connection dialogs; `connect.fields()` lists them."),
    ("groups", "groups", "Groups, group rules, automatic grouping and colours."),
    ("measure", "measure", "Distances and mass properties."),
    ("analysis", "analysis", "Analysis definitions of every type in the catalogue, their settings, solution method, element formulation and the pre-flight check."),
    ("solve", "solve", "Solver runs. A script waits for them or starts and polls them; jobs still running when the script ends are cancelled. The wait has its own limit, `max_solver_seconds`."),
    ("post", "post", "Output calculation, envelopes, combinations and the view of results."),
    ("chart", "chart", "Charts as data."),
    ("checks", "checks", "Strength checks: define, run, read margins per entity and write the report."),
    ("calc", "calc", "The calculators of the Strength Checks pane, by name with their fields."),
    ("layout", "layout", "Panes, views and saved layouts."),
    ("prefs", "prefs", "Preferences. Settings that protect the user (approvals, folders, program paths) are refused."),
    ("laminate", "laminate", "The laminate library. Each function takes a map of named inputs and gives its answer as data; no factor or allowable is assumed."),
    ("joints", "joints", "The joints library, called the same way."),
    ("metallic", "metallic", "The metallic strength library, called the same way."),
    ("fatigue", "fatigue", "The fatigue library, called the same way."),
    ("panels", "panels", "The panels library, called the same way."),
];

/// What the application's commands are and what the API leaves out.
const NOTES: &str = "## What the API leaves out

The coverage table in [SCRIPTING.md](SCRIPTING.md) lists every command of the
menus with its functions, or the reason it has none.
";

/// The whole reference.
pub fn markdown() -> String {
    let docs = documented();
    let mut out = format!(
        "<!-- Generated from crates/sf-script. Do not edit: run `cargo test -p sf-script` with SF_SCRIPT_BLESS=1. -->\n\n# Stressfield scripting API {}\n\nOverview, sandbox and command line: [SCRIPTING.md](SCRIPTING.md). Examples: `examples/scripts/`.\n",
        api_version_text()
    );
    for (object, title, about) in OBJECTS {
        out.push_str(&format!("\n## {title}\n\n{about}\n"));
        let mine: Vec<&FnDoc> = docs.iter().filter(|d| d.object == object).collect();
        for d in mine {
            let prefix = if object.is_empty() {
                String::new()
            } else {
                format!("{object}.")
            };
            out.push_str(&format!(
                "\n### `{prefix}{}`\n\n{}\n\n    {}\n",
                d.signature, d.about, d.example
            ));
        }
    }
    out.push('\n');
    out.push_str(NOTES);
    out
}
