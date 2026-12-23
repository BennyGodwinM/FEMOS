# Scripting

Stressfield runs scripts that build and edit models, import and export decks,
read results, run the hand calculations and drive the window. The functions are
listed in [scripting-api.md](scripting-api.md), which is generated from the code.

## The language

Scripts are written in [Rhai](https://rhai.rs) and saved as `.rhai` files. It
was chosen because:

- It is written entirely in Rust, so it builds with the project's toolchain,
  which has no C compiler. Lua, Python and JavaScript engines in common use all
  need one.
- It is licensed MIT or Apache-2.0.
- It is safe to embed: a script can reach only the functions the program gives
  it. `eval` and `import` are removed.
- The host can count operations and stop a run.
- It reads like the C-family languages engineers already know.

`Cargo.toml` replaces one crate Rhai lists but does not use (`smartstring`,
MPL-2.0) with an empty stand-in, `crates/sf-script/smartstring-shim`.

## A first script

```rhai
// stressfield-api: 1.0
let al = model.add_isotropic("Aluminium", 72000.0, 0.33, 2.8e-9);
let skin = model.add_shell_property("Skin", al, 2.0);
let n = [];
for p in [[0, 0], [100, 0], [100, 50], [0, 50]] {
    n.push(model.add_node(p[0], p[1], 0));
}
model.add_element("Quad4", skin, n);
print(`Mass: ${model.mass_summary().mass}`);
```

`examples/scripts/` holds four complete ones; the tests run each of them.

| Script | What it does |
| --- | --- |
| `build_plate.rhai` | Builds a cantilever plate from nothing and saves it |
| `max_displacement.rhai` | Imports a deck and results, reports the largest displacement |
| `batch_margins.rhai` | A margin table over every F06 in a folder |
| `panel_study.rhai` | Panel buckling over thickness and stiffener pitch, to CSV |

## In the application

**Tools > Script > Editor** opens the Script pane: a program-file style editor
with line numbers, **Run**, **Stop**, **Record**, the output of the last run,
and open and save. Files in the scripts folder are listed under *My scripts*.
The pin button puts the open file on the script toolbar, one button per script.
The gear button shows the script settings, with **Restore defaults**.

A run is **one Undo step**. The script works on a copy of the document, which
replaces the document only if the run succeeds: after an error, **Stop** or a
limit, nothing has changed. The line of an error is marked in the margin.
Files a script has already written stay written.

Two things are outside Undo, as they are for the menus: output sets (removing
them in a script gives a warning, and a recovery copy is written before the
run), and the view settings.

While a script runs, the window shows its output and a **Stop** button and takes
no other input. Scripts run off the drawing thread.

## Safety

A script has no network access and cannot start programs. It reads and writes
files only in these folders:

- the folder of the open model,
- the scripts folder,
- the folder of the script file being run,
- folders added in the script settings, or with `--allow` on the command line.

Each of the first three can be switched off. Paths are resolved before use, so
`..`, links and junctions cannot lead outside; network (UNC) paths are refused
unless allowed in the settings. Deck `INCLUDE` files are checked too. Scripts
cannot write programs or command files (the list is a setting), and cannot
write the settings or the company defaults file. No function changes a setting
that widens what a script may do. Files are written atomically.

Limits, all settings: operations (default 500 million), wall time (600 s), lines
of output kept (5000). A company can set them, and the folders, in
`stressfield.defaults.json` beside the program.

A script can change or delete anything in the open model and overwrite files in
the granted folders. Read a script from someone else before running it.

## Versions

The first line states the version of the script functions the file needs:

```rhai
// stressfield-api: 1.0
```

A program that offers an older version refuses to run it and says which version
it has. A new function raises the minor number; a change that would break
existing scripts raises the major number. `require_api("1.0")`,
`api_version()` and `api_major()` are also available.

## Recording

**Record** writes down what you do as a script; **Stop recording** leaves it in
the Script pane, ready to save and run.

- Model changes are recorded as what changed (`model.put`, `model.remove`),
  whether they came from an entity editor, a meshing tool, a command or
  Undo/Redo. Replaying onto the model you started from gives the same model.
  The entities keep their ids, so replaying onto a different model can
  overwrite entities there.
- New, open and import, result loading and saving are recorded as the matching
  `app`, `io` and `results` calls, with full file paths. The folders of those
  files must be granted when the script is run.
- View commands are recorded as `app` calls: view direction, display style,
  what is shown, autoscale, visibility, the active entity, output set and
  contour from the menus, selecting all of a kind.

Not recorded: rotating, panning, zooming and picking with the mouse; choices
made directly in the PostProcessing and Strength Checks panes and in the Data
Table; editing strength check definitions; export through the export dialog;
preferences and layout.

## Without a window

```
stressfield --run <script.rhai> [--arg name=value]... [--allow <folder>]... [model file]
```

No window is opened. Output goes to standard output. `args` in the script holds
the `--arg` values. The exit code is 0 on success, 1 when the model cannot be
read or the script fails (the message gives the line), and 2 for a bad command
line. Settings are read and never written.

Adding `--shot picture.png` opens the window after the script and saves a
picture. `app.capture` and `app.capture_window` need a window, so they work from
the Script pane only; `app.selection`, `app.select`, `app.activate` and
`app.run_checks` work everywhere.

`sf_script` without the application (used by its tests) has no `app` functions.

## Not available yet

Running a solver (`app.run_analysis` says so), meshing tools, geometry and CAD,
and editing strength check definitions field by field. Some hand calculators of
the strength libraries are not exposed yet; the end of
[scripting-api.md](scripting-api.md) lists them.
