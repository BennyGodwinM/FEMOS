# Scripting

FEMOS runs scripts that do what the menus do: build geometry and meshes,
connect and load them, define analyses, run the solvers, read and calculate
results, run the strength checks and write reports. The functions are listed in
[scripting-api.md](scripting-api.md), which is generated from the code. This is
scripting API **1.3**.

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
// femos-api: 1.1
let al = model.add_isotropic("Aluminium", 72000.0, 0.33, 2.8e-9);
let skin = model.add_shell_property("Skin", al, 2.0);
geometry.rectangle(#{width: 100.0, height: 50.0});
geometry.mesh_surface(#{surfaces: [1], options: #{size: 10.0, pid: skin}});
print(`Mass: ${model.mass_summary().mass}`);
```

## The objects

| Object | What it covers |
| --- | --- |
| `model`, `groups`, `measure` | Entities, groups and rules, distances and mass properties |
| `geometry`, `cad`, `mesh` | Geometry and its meshing (Gmsh or built-in), CAD through Gmsh, mesh tools |
| `connect` | Connections and fasteners |
| `analysis`, `solve` | Every analysis type, pre-flight, runs, job status, log, provenance, equilibrium |
| `results`, `post`, `chart` | Values, calculation, envelopes, averaging, charts as data |
| `checks`, `calc` | Strength checks, margins and report; the calculators of the pane |
| `laminate`, `joints`, `metallic`, `fatigue`, `panels` | The calculation libraries |
| `io`, `file`, `log` | Models, decks, text and CSV files, messages |
| `app`, `layout`, `prefs` | View, selection, panes, saved layouts, preferences |

Where a function takes a map of options, keys left out take the value the
matching dialog would start with, and an unknown key is an error.

## Examples

The tests run every one of them.

| Script in `examples/scripts/` | What it does |
| --- | --- |
| `build_plate.rhai` | Builds a cantilever plate from nothing and saves it |
| `max_displacement.rhai` | Imports a deck and results, reports the largest displacement |
| `batch_margins.rhai` | A margin table over every F06 in a folder |
| `panel_study.rhai` | Panel buckling over thickness and stiffener pitch, to CSV |
| `plate_hole_study.rhai` | Sweeps a hole diameter: geometry, Gmsh, solve, CSV of peak stress against the closed-form factor |
| `solver_comparison.rhai` | Every `.bdf` in a folder on both solvers, with a comparison table |
| `strength_report.rhai` | Solves a deck, defines a check and writes the HTML strength report |
| `composite_layup_sweep.rhai` | Layup angle sweep with the laminate first-ply check |
| `regression.rhai` | Solves benchmark decks and fails when a number moves beyond its limit |

## In the application

**Tools > Script > Editor** opens the Script pane: an editor with line numbers,
**Run**, **Stop**, **Record**, the output of the last run, and open and save.
While you type it lists the functions that fit (Tab or Enter takes one, Escape
closes the list) and shows the signature of the call you are in. The **?** button
opens the API browser: search, and click a function to insert it at the cursor.
The line of an error is marked. Files in the scripts folder are listed under *My
scripts*; the pin button puts the open file on the script toolbar; the gear
button shows the script settings.

A run is **one Undo step**. The script works on a copy of the document, which
replaces the document only if the run succeeds: after an error, **Stop** or a
limit, nothing has changed. Files a script has already written stay written.
Output sets and view settings are outside Undo, as they are for the menus.

While a script runs, the window shows its output and a **Stop** button and takes
no other input.

## Safety

A script has no network access. The only programs it can cause to run are the
solvers and Gmsh, under the same rules as the menus: a program the user has not
named (by the settings, `--solvers` or `FEMOS_SOLVERS`) must have been
allowed before. A run without a window cannot ask, so an unallowed program is an
error that names how to allow it, by path **and** contents:

```
femos --run job.rhai --trust "C:\solvers\ccx.exe=<sha256 of that file>"
```

or the setting `analysis.approved`. A changed file no longer matches.

A script reads and writes files only in these folders:

- the folder of the open model,
- the scripts folder,
- the folder of the script file being run,
- folders added in the script settings, or with `--allow` on the command line.

Each of the first three can be switched off. Paths are resolved before use, so
`..`, links and junctions cannot lead outside; network (UNC) paths are refused
unless allowed in the settings. Deck `INCLUDE` files are checked too. Scripts
cannot write programs or command files (the list is a setting). Files are
written atomically.

`prefs.set` refuses every setting that widens what a script may do or says which
programs run: the script settings, trusted and approved programs, program paths
and search, extra Gmsh lines, the scratch folder, safety, update and the recent
files.

Limits, all settings: operations (default 500 million), script time (600 s), time
spent waiting for solvers (`max_solver_seconds`, 3600 s, counted separately),
lines of output kept (5000). A company can set them, and the folders, in
`femos.defaults.json` beside the program. Solver jobs still running when a
script ends are cancelled.

A script can change or delete anything in the open model and overwrite files in
the granted folders. Read a script from someone else before running it.

## Versions, compatibility and deprecation

The first line states the version of the script functions the file needs:

```rhai
// femos-api: 1.1
```

- The header written before the product was renamed, `// stressfield-api: x.y`,
  is still accepted and means the same. The recorder writes `// femos-api:`.
  Function and object names did not change.
- A script that declares `1.x` runs in every later `1.y`. Scripts written for
  1.0 run unchanged in 1.1, which only adds; 1.2 adds the recording of
  post-processing, data table and preferences.
- One exception, in 1.3: `calc.run` now refuses an input name it does not
  know, a choice that is not allowed and a value of the wrong kind, where it
  used to pass them over, and each entry of `calc.fields` is a map (`value`,
  `default_value`, `unit`, `label`, `kind`, `choices`) where it was a text.
  `calc.run(name, calc.fields(name))` works as before. A script that relied on
  a misspelt name being ignored was getting an answer for inputs it did not
  mean.
- A program that offers an older version than a script needs refuses to run it
  and says which version it has.
- A new function or a new optional key raises the minor number. Removing or
  changing the meaning of one raises the major number.
- A function to be removed is first marked deprecated in the reference and
  warns when called, for at least one minor version; it is removed only with a
  new major number.

`require_api("1.1")`, `api_version()` and `api_major()` are also available.

## Recording

**Record** writes down what you do as a script; **Stop recording** leaves it in
the Script pane, ready to save and run.

- Geometry and meshing operations, CAD import and meshing, connections and other
  tool dialogs, solver runs and strength checks are recorded as the calls above.
- Edits made in the entity editors, and Undo and Redo, are recorded as what
  changed (`model.put`, `model.remove`, `model.set_section`). The entities keep
  their ids, so replaying onto a different model can overwrite entities there.
- New, open and import, result loading and saving are recorded as `app`, `io`
  and `results` calls with full paths; those folders must be granted on replay.
- View commands are recorded as `app`, `post` and `layout` calls.
- Choices in the PostProcessing pane are recorded as `post.display` (what the
  view shows) and `prefs.set` (the pane's settings); those of the Data Table as
  `app.data_table`, `app.select` and `app.save_data_table`.
- An export from the export dialog is recorded as the writer options it changed
  (`prefs.set("export...")`) and `io.export_deck`.
- Preferences applied are recorded as `prefs.set`. A preference scripts may not
  change is left as a comment saying so.

Not recorded: rotating, panning, zooming and picking with the mouse, and copying
to the clipboard.

## Without a window

```
femos [model file] --run <script.rhai> [--arg name=value]... [--json]
            [--allow <folder>]... [--solvers <dir>]... [--trust <program>=<sha256>]...
```

No window is opened, no display settings are needed and settings are never
written. `args` in the script holds the `--arg` values.

| Exit code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | The script failed, or the model or results named could not be read |
| 2 | Bad command line |
| 3 | The sandbox refused something: a path, a setting or a program |
| 4 | A solver failed, or did not finish in time |
| 5 | A script limit was reached |

With `--json`, standard output holds one JSON document and nothing else:

```json
{"ok": true, "exit_code": 0, "api": "1.1",
 "messages": [{"level": "output", "text": "..."}],
 "result": null,
 "error": null}
```

`result` is the value of the script's last expression; `error` is
`{kind, message, line, column}` on failure.

Adding `--shot picture.png` opens the window after the script and saves a
picture. `app.capture` and `app.capture_window` need a window, so they work from
the Script pane only.

## Coverage

Every command of the menus and toolbars and the script functions that do the same. Generated from `app/src/script/coverage.rs`; a test fails when a command has no row.

<!-- coverage:begin -->
| Command | In a script |
|---|---|
| `Command::New` | `app.new_model`, `model.clear` |
| `Command::Open` | `io.load` |
| `Command::OpenPath` | `io.load` |
| `Command::OpenExample` | `app.open_example` |
| `Command::Save` | `io.save` |
| `Command::SaveAs` | `io.save` |
| `Command::SaveAsPath` | `io.save` |
| `Command::ClearRecent` | excluded: the recent files list is the user's own history |
| `Command::Import` | `io.import_deck` |
| `Command::ImportDeck` | `io.import_deck` |
| `Command::ImportResults` | `results.load` |
| `Command::LoadResults` | `results.load` |
| `Command::Export` | `io.export_deck` |
| `Command::Preferences` | `prefs.get`, `prefs.set` |
| `Command::Exit` | excluded: a script ends itself, never the program |
| `Command::RecoverWork` | excluded: asks the user a question a script must not answer |
| `Command::OpenRecovery` | excluded: asks the user a question a script must not answer |
| `Command::OpenLogFolder` | excluded: starts the file manager; a script starts no programs |
| `Command::CollectDiagnostics` | excluded: bundles logs for support; the user decides what leaves |
| `Command::CollectDiagnosticsTo` | excluded: bundles logs for support; the user decides what leaves |
| `Command::Undo` | excluded: a whole run is one undo step, so undo inside it has no meaning |
| `Command::Redo` | excluded: a whole run is one undo step, so redo inside it has no meaning |
| `Command::TogglePane` | `layout.pane` |
| `Command::ResetLayout` | `layout.reset` |
| `Command::SwitchTheme` | `app.theme` |
| `Command::ToggleToolbar` | `prefs.set` |
| `Command::ResetToolbars` | `layout.reset` |
| `Command::SetVisible` | `app.set_visible` |
| `Command::Create` | `model.add`, `model.put` |
| `Command::NewProperty` | `model.add`, `model.add_shell_property` |
| `Command::Edit` | `model.get`, `model.update` |
| `Command::EditSelected` | `app.selection`, `model.update` |
| `Command::CopySelected` | `app.copy_selected` |
| `Command::DeleteSelected` | `app.delete_selected`, `model.remove` |
| `Command::DeleteKind` | `model.remove`, `model.ids` |
| `Command::ToggleVisibility` | `app.toggle_visibility`, `app.set_visible` |
| `Command::ShowAll` | `app.show_all` |
| `Command::Activate` | `app.activate` |
| `Command::ActivateSelected` | `app.activate` |
| `Command::SelectKind` | `app.select_all` |
| `Command::ClearSelection` | `app.clear_selection` |
| `Command::List` | `model.list` |
| `Command::NewView` | `layout.new_view` |
| `Command::CloseView` | `layout.close_view` |
| `Command::CopyTable` | excluded: writes the clipboard; use file.write_csv |
| `Command::CopyMessages` | excluded: writes the clipboard; a script has its own output |
| `Command::SaveMessages` | excluded: the message log is the session's; a script writes its own with file.write_text |
| `Command::ClearMessages` | `app.command` |
| `Command::About` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `Command::Redraw` | `app.command` |
| `Command::Autoscale` | `app.fit` |
| `Command::RotateView` | `app.view` |
| `Command::ViewSelect` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `Command::ViewOptions` | `app.show`, `app.style`, `prefs.set` |
| `Command::Orient` | `app.view` |
| `Command::RenderStyle` | `app.style` |
| `Command::ToggleView` | `app.show` |
| `Command::PickKind` | `app.command` |
| `Command::UseTool` | excluded: a mouse tool: picking with the pointer is app.select |
| `Command::NewDraft` | `model.add_element`, `model.add_force`, `model.add_pressure`, `model.add_heat_source`, `model.add_heat_flux`, `model.add_heat_generation`, `model.add_convection`, `model.add_convection_table`, `model.add_radiation`, `model.add_function`, `model.add_spc` |
| `Command::Post` | see its actions below |
| `Command::Geometry` | see its actions below |
| `Command::Gmsh` | see its actions below |
| `Command::Mesh` | see its actions below |
| `Command::Analysis` | see its actions below |
| `Command::Script` | see its actions below |
| `Command::Window` | see its actions below |
| `Command::Planned` | excluded: a menu entry for something not built yet |
| `Command::Tool` | see its actions below |
| `post::Action::OpenPane` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `post::Action::ToggleDeform` | `post.toggle_deform`, `app.deform` |
| `post::Action::ToggleContour` | `post.toggle_contour`, `app.contour` |
| `post::Action::ToggleMarkers` | `post.toggle_markers` |
| `post::Action::ToggleAnimate` | `post.toggle_animate` |
| `post::Action::ToggleCriteria` | `post.toggle_criteria`, `post.criteria` |
| `post::Action::ToggleVectors` | `post.toggle_vectors` |
| `post::Action::ToggleFreebody` | `post.toggle_freebody`, `post.freebody` |
| `post::Action::StepFrame` | `post.step_frame` |
| `post::Action::NextSet` | `post.next_set`, `app.output_set` |
| `post::Action::PreviousSet` | `post.previous_set`, `app.output_set` |
| `post::Action::ShowSet` | `app.output_set` |
| `post::Action::ShowVector` | `app.contour` |
| `post::Action::Summary` | `post.summary` |
| `post::Action::CopyResults` | excluded: writes the clipboard; use app.save_data_table |
| `post::Action::SaveResultsCsv` | `app.save_data_table` |
| `post::Action::SaveResultsCsvPath` | `app.save_data_table` |
| `geometry::Action::Open` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `geometry::Action::Close` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `geometry::Action::Run` | `geometry.point`, `geometry.mesh_surface` |
| `geometry::Action::Problem` | excluded: shows why a form cannot run; a script gets the error |
| `geometry::Action::RestoreDefaults` | `prefs.set` |
| `geometry::Action::ImportPick` | excluded: opens a file chooser; the function takes the path instead |
| `geometry::Action::ImportOpen` | `geometry.import_file` |
| `geometry::Action::ImportRun` | `geometry.import_file` |
| `geometry::Action::ImportCancel` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `gmsh::Action::ImportPick` | excluded: opens a file chooser; the function takes the path instead |
| `gmsh::Action::ImportFile` | `cad.import_file` |
| `gmsh::Action::MeshCad` | `cad.mesh`, `cad.size`, `cad.fix`, `cad.force`, `cad.pressure` |
| `gmsh::Action::DeleteCadMesh` | `cad.delete_mesh` |
| `gmsh::Action::CloseCad` | `cad.close` |
| `gmsh::Action::Cancel` | excluded: a script's mesher run ends before the next line; Stop ends the script |
| `gmsh::Action::Allow` | excluded: allowing a program to run is the user's decision (--trust for runs without one) |
| `meshing::Action::Open` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `meshing::Action::Run` | `mesh.node`, `mesh.element` |
| `meshing::Action::Preview` | excluded: draws a preview in the window |
| `meshing::Action::Check` | `mesh.check` |
| `meshing::Action::Quality` | `mesh.quality` |
| `meshing::Action::Problem` | excluded: shows why a form cannot run; a script gets the error |
| `meshing::Action::SelectFindings` | `mesh.check`, `app.select_add` |
| `meshing::Action::GroupFindings` | `mesh.check`, `model.add_group` |
| `meshing::Action::RestoreDefaults` | `prefs.set` |
| `solve::Action::Manager` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `solve::Action::Chart` | `chart.history`, `chart.csv` |
| `solve::Action::New` | `analysis.add` |
| `solve::Action::Analyze` | `solve.run`, `solve.start` |
| `script::Action::OpenPane` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `script::Action::Run` | excluded: a script does not start scripts |
| `script::Action::RunFile` | excluded: a script does not start scripts |
| `script::Action::RunChosen` | excluded: a script does not start scripts |
| `script::Action::Stop` | excluded: a script ends itself with exit() |
| `script::Action::ToggleRecord` | excluded: recording records the user, not scripts |
| `dock::Action::TileHorizontal` | `layout.tile_horizontal` |
| `dock::Action::TileVertical` | `layout.tile_vertical` |
| `dock::Action::Cascade` | `layout.cascade` |
| `dock::Action::TabViews` | `layout.tab_views` |
| `dock::Action::NextView` | `layout.activate_view` |
| `dock::Action::NextPane` | excluded: moves the keyboard focus |
| `dock::Action::ActivateView` | `layout.activate_view` |
| `dock::Action::SaveLayoutAs` | `layout.save` |
| `dock::Action::SaveLayout` | `layout.save` |
| `dock::Action::LoadLayout` | `layout.load` |
| `dock::Action::DeleteLayout` | `layout.delete` |
| `dock::Action::ExportLayout` | `layout.export_file` |
| `dock::Action::ExportLayoutTo` | `layout.export_file` |
| `dock::Action::ImportLayout` | `layout.import_file` |
| `dock::Action::ImportLayoutFrom` | `layout.import_file` |
| `dock::Action::Customize` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `tools::Action::Open` | see its actions below |
| `tools::Action::Close` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `tools::Action::Help` | excluded: only opens, closes or moves within the window; there is nothing to script |
| `tools::Dialog::AutoConnect` | `connect.auto` |
| `tools::Dialog::ConnectionProperty` | `connect.property` |
| `tools::Dialog::ConnectionRegion` | `connect.region` |
| `tools::Dialog::Connector` | `connect.connector` |
| `tools::Dialog::Fastener` | `connect.fastener` |
| `tools::Dialog::Measure` | `measure.distance` |
| `tools::Dialog::MassProperties` | `measure.mass`, `model.mass_summary` |
| `tools::Dialog::MoveTo` | `mesh.move_to` |
| `tools::Dialog::RotateTo` | `mesh.rotate_to` |
| `tools::Dialog::Project` | `mesh.project` |
| `tools::Dialog::Color` | `groups.color`, `groups.clear_color` |
| `tools::Dialog::OutputVector` | `post.output_vector` |
| `tools::Dialog::OutputSet` | `post.output_set` |
| `tools::Dialog::Calculate` | `post.calculate`, `post.envelope`, `post.combine` |
| `tools::Dialog::GroupOperations` | `groups.operation` |
| `tools::Dialog::AutoGroup` | `groups.auto` |
| `tools::Dialog::HexMesh` | `mesh.hex` |
| `tools::Dialog::MidSurface` | `mesh.mid_surface` |

| Feature of a pane or editor | In a script |
|---|---|
| Materials, including plasticity and thermal data | `model.add`, `model.update` |
| Time and frequency functions | `model.set_section`, `model.get` |
| Every load and constraint type | `model.add`, `model.update`, `geometry.load`, `geometry.constraint` |
| Analyses of every type, solution and element formulation options | `analysis.add`, `analysis.update`, `analysis.set_type`, `analysis.formulations` |
| Pre-flight check | `analysis.preflight`, `analysis.deck` |
| Job status, log, provenance and equilibrium | `solve.status`, `solve.log`, `solve.provenance`, `solve.equilibrium` |
| Steps, complex results and output sets | `results.sets`, `results.values`, `post.shown` |
| Charts | `chart.history`, `chart.vectors`, `chart.axes` |
| Output calculation and envelopes | `post.formula`, `post.envelope`, `post.combine` |
| Corner and averaging options | `post.shown` |
| Strength checks and report | `checks.add`, `checks.run`, `checks.explain`, `checks.report` |
| Strength calculators | `calc.run`, `laminate.check_laminate`, `joints.volkersen`, `metallic.cozzone`, `fatigue.rainflow`, `panels.buckling` |
| Connections and fasteners | `connect.auto`, `connect.fastener`, `connect.list`, `connect.delete` |
| Group rules | `groups.add_rule`, `groups.remove_rule`, `groups.apply_rules` |
| Choice of mesher and its options | `geometry.mesher`, `prefs.set` |
| Pictures | `app.capture`, `app.capture_window` |
<!-- coverage:end -->
