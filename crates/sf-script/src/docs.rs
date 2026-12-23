//! `docs/scripting-api.md`, generated from the registrations themselves.

use crate::{api_version_text, documented, FnDoc};

const OBJECTS: [(&str, &str, &str); 8] = [
    ("", "Plain functions", "Built into the script itself. The language's own functions (strings, arrays, maps, maths) are in the Rhai book, https://rhai.rs/book/."),
    ("model", "model", "The finite element model. Entities are plain maps with the fields of the model file; degrees of freedom are digit strings."),
    ("results", "results", "Output sets, numbered from 1."),
    ("io", "io", "Models and decks. Every path goes through the sandbox."),
    ("file", "file", "Text files, inside the sandbox."),
    ("log", "log", "Messages. `print(x)` writes plain output."),
    ("strength", "strength", "Hand-calculation functions. Nothing is factored and no allowable is assumed."),
    ("app", "app", "The running application. These need Stressfield; `capture` also needs its window."),
];

/// What the application's commands are and what the API leaves out.
const NOTES: &str = "## Not available yet

* Running a solver (`app.run_analysis` is reserved and reports that).
* Meshing tools, geometry and CAD import.
* Strength calculators of the Strength Checks pane beyond the `strength` object:
  bonded joints, crippling, Ramberg-Osgood curves, sandwich failure modes,
  notched laminate strength, S-N and strain-life fatigue, crack growth,
  interlaminar shear and tension, plasticity reductions, beam-columns,
  curved panels and cylinders, fastener flexibility and bush stiffness.
* Writing strength check definitions field by field (load a `.checks` file).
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
