# FEMOS application (`app`, binary `femos`)

The window, panes, commands, document, settings, and file import and export.
Analyses run through the `sf-solve` crate (see "Running analyses").

## Building

The gnullvm toolchain used here ships no import libraries for `opengl32`,
`gdi32`, `shell32` or `advapi32`. Generate them once after a fresh clone, from
the workspace root:

```powershell
powershell -File tools\make-importlibs.ps1
cargo build -p femos
cargo test -p femos
```

The script reads the export tables of the DLLs in `System32` and builds
`app\winlibs\lib<name>.a` with the librarian inside `rust-lld`; nothing is
downloaded and the output is git-ignored. `build.rs` adds that folder to the
linker search path and warns if the libraries are missing. If Windows refuses
to run scripts, allow it for that one command as your policy permits.

## Command line

```
femos [file.sfm|.bdf|.dat|.nas|.inp|.step|.stp|.iges|.igs|.brep|.brp]
            [--results <file>] [--demo]
            [--theme dark|light] [--settings <file>] [--data <dir>]
            [--show <spec>[,<spec>...]] [--shot <file.png>]
            [--solvers <dir>]... [--analyze <id|all>]...
            [--run <script> [--arg <name>=<value>]... [--allow <folder>]... [--json]]
            [--trust <program>=<sha256>]... [--version]
```

| Option | Meaning |
|---|---|
| `file.sfm` | Model to open, with the results saved beside it |
| `file.bdf`, `.dat`, `.nas`, `.inp` | Deck to import at start-up (a `.dat` holding CalculiX tables is read as results) |
| `file.step`, `.stp`, `.iges`, `.igs`, `.brep`, `.brp` | CAD geometry to import at start-up, as File > Import does (see `docs/guide/reference/command-line.md`) |
| `--results <file>` | MYSTRAN `.f06` or CalculiX `.frd` / `.dat` to load onto the model; may be repeated |
| `--demo` | Open the built-in stiffened panel |
| `--theme` | Theme for this run only |
| `--settings <file>` | Use this settings file instead of `%APPDATA%\FEMOS\settings.json` |
| `--show <specs>` | Put the window into a state (below) |
| `--data <dir>` | Folder for job scratch, logs, recovery and crash files in place of `%LOCALAPPDATA%\FEMOS` |
| `--shot <png>` | Open without taking the keyboard, save a picture of the window contents, exit |
| `--solvers <dir>` | Also look for solver executables in this folder (and its `mystran` / `calculix` subfolders); may be repeated. The environment variable `FEMOS_SOLVERS` does the same (`STRESSFIELD_SOLVERS`, its earlier name, is still honoured) |
| `--analyze <id|all>` | Run the analysis (may be repeated) before the picture is taken, or, without `--shot`, run without a window, print the messages and exit. Exit code non-zero if a job fails |
| `--run <script>` | Run a script without a window, print its output and exit (0 success, 1 failed, 2 bad command line, 3 refused, 4 solver failure, 5 limit); with `--shot`, run it and then take the picture. See `docs/SCRIPTING.md` |
| `--arg <name>=<value>`, `--allow <folder>` | For `--run`: a value the script reads from `args`; a further folder it may use |
| `--json`, `--trust <program>=<sha256>` | For `--run`: one JSON document on stdout; allow a solver or Gmsh executable by path and contents |
| `--help`, `-h` | Print the command line and exit |
| `--version` | Print the version and exit |
| `--crash-test <kind>` | For testing crash handling: makes the program fail on purpose |

With `--settings`, `--shot` or `--data`, job folders, logs, recovery and crash files never go to the user's own
folders or beside the model: they go to the `--data` folder, else beside the settings file, else (a picture) into a
folder of its own in the temporary directory. Folders set in the given settings file are honoured.

A `--shot` run writes nothing but the picture: no settings, log, crash report or
recovery copy. It reads settings only if `--settings` is
given. It exits non-zero if the picture could not be saved. The picture is the
window's client area (without the Windows title bar) in physical pixels.

`--show` specs (57 spec names; several take arguments):

| Spec | Effect |
|---|---|
| `prefs` or `prefs:<tab>` | Preferences dialog: `appearance`, `general`, `solvers`, `meshing`, `graphics`, `layout`, `safety` |
| `recovery` | Crash recovery dialog for the configured recovery folder (with `--shot` it needs `--settings`, and only looks) |
| `menu:<name>` | Hold a menu open: `file`, `tools`, `model`, ... |
| `select:<kind>:<id>` | Select and edit: `coordsys`, `node`, `element`, `material`, `property`, `loadset`, `loadcombination`, `load`, `constraintset`, `group`, `analysis`, `outputset`, `outputvector`, `point`, `curve`, `surface`, `solid`, `connection` |
| `pane:<name>` | Show and front: `model-info`, `entity-editor`, `meshing-toolbox`, `messages`, `data-table`, `post`, `strength`, `script` |
| `about` | About dialog |
| `tool:<name>` | A dialog of Connect, Tools, Modify, Output or Group, filled in and applied on a small lap-joint model: `connect-auto`, `connect-fastener`, `tools-measure`, `tools-mass-properties`, `modify-project`, `view-color-by-property`, `output-calculate`, `output-envelope`, `group-auto` |
| `toolbars` | The toolbar show/hide list, held open |
| `icons` | Every icon with its name at 16 and 20 points |
| `components` | Developer view: every styled component in every state |
| `view:<name>` | Standard view: `iso`, `top`, `bottom`, `front`, `back`, `left`, `right`, `dimetric`, `trimetric` |
| `mode:<style>` | `shaded-edges`, `shaded`, `wire`, `hidden` |
| `contour:<output set id>:<vector name>` | Contour that vector, with the legend |
| `deform:<scale>` or `deform:auto` | Deformed shape of the shown output set |
| `labels:nodes`, `labels:elements` | Entity numbers |
| `on:<item>`, `off:<item>` | `nodes`, `elements`, `node-labels`, `element-labels`, `loads`, `constraints`, `coord-systems`, `view-axes`, `legend`, `perspective`, `points`, `curves`, `surfaces` |
| `pick:<kind>` | What the mouse picks: `element`, `node`, `point`, `curve`, `surface`, `solid` |
| `add:<kind>:<id>` | Add to the selection (after `select`) |
| `hide:<kind>:<id>` | Hide an entity |
| `click:<x>:<y>`, `box:<x0>:<y0>:<x1>:<y1>` | Pick in the graphics window; fractions of it from the top left |
| `viewselect` | Open the View Select window |
| `export-nastran`, `export-calculix` | Export dialog (needs a model) |
| `bands:<n>` | `n` colour bands, `0` for continuous |
| `map:<key>` | `rainbow`, `femap`, `viridis`, `turbo`, `grey`, `coolwarm` |
| `convert:average`, `max`, `min`, `none` | How elemental values are shown |
| `corners` | Contour the corner values where the solver reports them |
| `markers:on`, `markers:off` | Minimum and maximum markers |
| `criteria`, `criteria:<limit>` | Criteria plot on the contoured vector, failing above the limit |
| `vectors:<kind>` | Vector plot: `displacement`, `reaction`, `applied` or `principal` |
| `freebody:<first>-<last>` | Freebody of the elements in that id range, summed at the cut |
| `range:<min>:<max>` | Manual contour range |
| `anim:<frame>`, `anim-sets:<frame>` | Animation paused at a frame (from 1): one set swinging, or across the output sets |
| `table:results`, `table:results:elements` | Data Table in results mode, all nodes or all elements |
| `summary` | Write the output summary to Messages |
| `analysis-manager` or `analysis-manager:<id>` | The Analysis Manager, on that analysis |
| `deck-text:<id>`, `preview:<id>` | Its extra deck text, or the deck as it will be written |
| `jobs` | The Jobs / Monitor tab with the last job's output |
| `csv:<path>` | Save the results table (relative path, no `:`) |
| `bottom:<points>` | Height of the bottom panes |
| `draft:<kind>` | New-entity form: `element`, `nodal-load`, `elemental-load`, `body-load`, `constraint`, `equation` |
| `checks:<file.checks>` | Read strength check definitions, replacing the list (relative path, no `:`) |
| `strength:run` | Run all checks |
| `strength:edit:<id>`, `strength:select:<id>` | Open a check in the pane; select its critical entity and contour its margin |
| `strength:calc:<key>` | A calculator with its worked example: `flexibility`, `bonded`, `crippling`, `column`, `ramberg`, `sandwich`, `notched`, `fatigue`, `growth` |
| `strength:report:<file.html>` | Write the strength report (and the summary CSV beside it) |
| `mesh:<scenario>` | A meshing tool on a new model built by the tools themselves: `toolbox`, `between`, `extrude`, `merge-preview`, `quality`, `free-edges` |
| `geom:<scenario>` | Geometry built with the Geometry commands: `curves`, `surface-hole`, `mesh-free`, `mesh-mapped`, `size-on-curve`, `solved-hole` (needs `--solvers`); solids and STEP: `step-bracket`, `step-options`, `solid-extrude`, `solid-tetmesh`, `solid-section`, `solid-solved` (needs `--solvers`) |
| `geom:form:<name>` | A geometry form, floating: `point`, `line`, `mesh-surface`, `load-on-geometry`, `geometry-options` and so on (the title in lower case with dashes) |
| `gmsh:<name>` | Gmsh (needs `--solvers`): `mesh-hole`, `import-step`, `tetmesh`, `solved`, `options`, `form` |
| `script:load:<file>`, `script:run`, `script:start` | Put a script in the editor; run it to the end, or run it while frames are drawn |
| `script:record`, `script:stop-recording`, `script:command:<name>` | Recording, and a command by its script name |
| `script:width:<points>`, `script:settings` | Width of the right-hand panes; the script settings |
| `script:type:<text>`, `script:browse:<words>` | Type at the end of the editor (completion, signature help); open the API browser with a search |
| `dock:<name>` | Window arrangement: `floating`, `autohide`, `guides`, `tiled`, `cascade`, `vertical`, `customize`, `layout:femap`, `layout:classic`, `native` (a floating pane as a window of the operating system) |
| `study:<name>` | A solved case of an analysis type and the chart or form that goes with it (needs `--solvers`): `types`, `nonlinear`, `function`, `transient`, `frequency`, `temperature`, `large`, `plastic` |
| `tool:<name>` | A Connect, Tools, Modify, Output or Group form on a model made for it: `connect-auto`, `connect-fastener`, `tools-measure`, `tools-mass-properties`, `modify-project`, `view-color-by-property`, `output-calculate`, `output-envelope`, `group-auto` |

`tools\shots.sh` (Git Bash) regenerates the reference pictures in `dist\shots`.

## Testing the window with real input

`cargo test -p femos testing::` drives the whole application without a
window or a GPU (`src/testing/`). `Harness` feeds egui raw pointer, key, text,
wheel and accessibility events frame by frame and reads back the accessibility
tree, hit-tested by the code Windows uses. File choosers are answered by the
test (`filedialog::answers`). The tests import and solve the cantilever, run
every menu entry, press every toolbar button, move panes, type in fields and
audit every control for a role, a name and a hit test at its centre. Solver
tests print `SKIPPED` when `solvers/` is absent. A screen reader's view of the
tree, and drags that arrive in one frame, are corrected in `src/input.rs`.
## Running analyses

Model > Analysis, File > Analyze or the toolbar. Sources: `solve/` (queue,
executables, job record) and `panes/analysis_manager.rs`.

* Solvers are looked for at the path set in Preferences > Solvers, then in
  `--solvers` / `FEMOS_SOLVERS` folders, then in `solvers` beside the
  program. Parent folders and PATH only with "Also search parent folders and
  PATH". A development build does not see the repository's `solvers` folder
  without `--solvers solvers`.
* A program not seen before (path, size, modification time) is run only after
  the user says yes. An unattended `--analyze` accepts allowed programs and
  those in a folder named by `--solvers` or the environment variable.
* Job folders: `<model>.jobs/<analysis>-<time>`, or under the scratch folder.
  Each holds the deck, the solver's files and `job.json`.
* Cancelling a job, or closing FEMOS, ends the solver's process tree.
  Closing the window or replacing the model with jobs running asks first
  ("Cancel jobs and close" / "Keep waiting"; Preferences > Solvers).
* "Shell elements for CalculiX" (per analysis; the default for new ones is in
  Preferences > Solvers, on): linear shells are solved as S8R / S6 on a copy of
  the model and the results brought back to its own nodes. The output set says
  "solved as quadratic".
* Each output set records how it was computed (solver, version, deck, job
  folder, executable, options, times), shown in the PostProcessing pane, the
  Data Table header and the strength-check report.
* Preview deck, Export deck and File > Export (in the format of the analysis's
  own solver) write the text a job would run.

```powershell
femos wing.bdf --solvers solvers --analyze 1 --show "contour:1:T3 Translation,deform:auto" --shot out.png
```

## Files

* **Import** (File > Import): a Nastran or CalculiX deck replaces the document,
  after the unsaved-changes question. Messages lists the counts, every importer
  warning, the text kept unread (by card or keyword) and the model checks. The
  imported document is unsaved and untitled until it is saved as `.sfm`, and
  closing it asks to save even when nothing was edited (Preferences > General,
  "Ask to save imported models that were not edited", on by default).
* **Results** (File > Import > Results): output sets are added to the document.
  A file with no node or element id in common with the model is refused.
* **Export** (File > Export): every writer option is in the dialog; the choices
  are remembered in the settings (`export`).
* **Native files**: `name.sfm` is the model (`sf_model::io`). Results are kept
  beside it in `name.sfm.results`; keep the two together. `.sfm` files written
  by early development builds are refused with a message.
* Dropping a file on the window opens, imports or loads it by its extension.
  Decks appear in the recent files. Reading runs on its own thread.

## Hand-built mesh

The Meshing Toolbox (and the Mesh, Modify and Tools menus) creates nodes and
elements, meshes between corners or lines of nodes, extrudes and revolves,
copies, moves, rotates, reflects and scales, merges coincident nodes, splits,
combines, refines and converts elements, changes properties and orientation,
renumbers, deletes, and checks the model and element quality
(`docs/theory/mesh-quality.md`). The operations are the `sf-mesh` crate.

* Pick boxes take typed ids (`1,5,10:20:2`; order matters for corners and
  curves) or, left empty, the current selection. **Pick** copies the selection
  into the box.
* Merge, delete, renumber, combine and quadratic-to-linear are previewed before
  Apply is enabled. Each operation is one undo step.
* Quality values are written to an output set called "Mesh Quality" and
  contoured; checks list their findings, which can be selected or grouped.
* Tolerances, first ids, the creation limit and quality limits are under
  Meshing Options, saved in the settings, with Restore Defaults.

## Solids and CAD import

Geometry > Solid makes solids (box, cylinder, extrude, revolve, from surfaces).
Meshing and CAD import go through Gmsh when it is installed (the default; see
"Gmsh" in `docs/GEOMETRY.md`), with the built-in mesher and reader as the
alternative. File > Import > Geometry - built-in reader reads STEP (options for units,
heal tolerance and what to import; in the background, with Cancel), and Mesh >
Geometry - Solid fills solids with 4 or 10 node tetrahedra. Pressure, force and
constraints on a solid's surfaces follow its mesh. Method, supported STEP
entities and limits: `docs/GEOMETRY.md`.

## Geometry and automatic meshing

The Geometry menu makes points, curves and surfaces; the Meshing Toolbox (and
the Mesh menu) sizes and meshes them; Model > Load / Constraint > On Geometry
applies loads and constraints that follow the mesh. Each operation is one undo
step. Surfaces and solids are meshed by Gmsh when installed, else built in.
Representation, meshers and limits: [`docs/GEOMETRY.md`](../docs/GEOMETRY.md).

## Strength checks

The Strength Checks pane (`src/panes/strength.rs`, logic in `src/checks/`, no
egui) runs checks on solver results through the `sf-laminate`, `sf-metallic`,
`sf-panels`, `sf-joints` and `sf-fatigue` crates.

| Check | Reads | Gives |
|---|---|---|
| Laminate ply failure | Shell force and moment resultants (MYSTRAN) | First ply failure, interlaminar shear, optional corner tension |
| Isotropic strength | Shell face or solid stresses (MYSTRAN or CalculiX) | Yield and ultimate margins |
| Panel buckling | Shell membrane forces (MYSTRAN) | Interaction margin of one flat rectangular panel |
| Fasteners | Bush, spring, bar, rod forces | Shear-tension, pull-through, bearing, rigid-plate group |

Calculators (no results needed): fastener flexibility (can write a bush or
spring stiffness, with undo), bonded joint, crippling, column, Ramberg-Osgood,
sandwich, notched laminate, S-N fatigue with rainflow, crack growth.

* Factors and allowables are never assumed; a blank required input blocks the
  run and is named. Units are the model's.
* A run adds (or replaces) an output set `Check <id>: <name>` with Margin of
  Safety, Strength Ratio, Failure Index, Governing Ply and Governing Output Set.
* Definitions are part of the document (undo covers them) and are saved beside
  the model as `<name>.sfm.checks` (versioned JSON): written with the same
  atomic replace and backups, and held in recovery copies. An exported report
  keeps the one it replaces as `.bak`.
* Prefilled constants (interaction exponents, coefficients, F12*, Huth a and b
  for the chosen joint type) are those of the calculation crates and can be
  edited.
* CalculiX results hold no shell resultants, so the laminate and buckling
  checks cannot use them and say so.
* MYSTRAN prints shell moments with the +z face in compression for a positive
  value; the laminate check takes this from the results and shows it, and it
  can be overridden.

## Keeping work safe

* **Saving.** Every file the program writes (model, results, settings, decks,
  messages, pictures; logs and crash reports apart) goes to a temporary file in
  the same folder, is flushed, and is renamed over the target. A failure leaves
  the old file as it was and says why. A read-only target is refused. Saving a
  model keeps the previous version as `name.sfm.bak` (results:
  `name.sfm.bak.results`; strength checks: `name.sfm.bak.checks`), then `.bak2`
  ... as set by the backup count.
* **Autosave.** Unsaved work is copied to the recovery folder
  (`%LOCALAPPDATA%\FEMOS\recovery`) after the set interval, when the
  window loses the focus, and before a file is imported or results are read.
  The copy is written on its own thread. Saving, discarding or closing removes it.
* **Recovery.** After a crash, power cut or forced end, the next start lists the
  copies: open, keep for later or discard. An opened copy is unsaved and has no
  file name, so Save asks for one. File > Recover Unsaved Work shows the list
  again. Windows that are running are never offered each other's work. Windows
  limitation: at Windows log-off or shutdown the window library (winit) passes on
  neither the question nor the notice, so there is no save prompt and no final
  copy. Only the last autosave copy is offered afterwards (at most the autosave
  interval old, or newer if the window lost the focus since).
* **Crashes.** An internal error writes a report (versions, system, message,
  backtrace, last log lines, path of the open file, never model contents) to
  `%LOCALAPPDATA%\FEMOS\crashes`, saves a recovery copy and names both in
  a message box. An error on a background task only stops that task and is shown
  in Messages. Set `FEMOS_NO_CRASH_DIALOG` to leave out the box in
  unattended runs.
* **Log.** Messages are appended to `%LOCALAPPDATA%\FEMOS\logs\femos.log`
  with date, level and session id, rotating by size. Lines that quote the model
  (List, kept deck lines) are left out. Help > Open Log Folder shows it; Help >
  Collect Diagnostics writes a zip of system information, settings (without
  recent files and solver arguments), solver paths, logs and crash reports.
* **Deck includes.** Before import, `INCLUDE` / `*INCLUDE` targets are checked.
  Network shares and anything outside the deck's folder tree are refused unless
  Preferences > Safety allows them. `..` is allowed when the path still ends
  inside that tree; this is worked out from the text of the path.

## Settings

Settings are read in three layers: built-in defaults, then
`femos.defaults.json` beside `femos.exe` (a company's defaults), then
the user's file (`%APPDATA%\FEMOS\settings.json` or `--settings`). Each
file holds only the entries it wants to set, in the same shape as the saved
settings, for example:

```json
{ "safety": { "autosave_seconds": 60, "backups": 3, "log_dir": "D:\\logs" } }
```

"Restore defaults" in Preferences > Safety returns to the company's values.
Unknown entries are ignored. An entry of the wrong type is left at its default;
that, or a file that is not JSON, is reported and the file is copied to
`.json.bad`. `safety` entries: `autosave`, `autosave_seconds`, `recovery_dir`,
`crash_dir`, `log_dir` (empty = default folder), `backups`, `log_max_kb`,
`log_files`, `crash_log_lines`, `allow_outside_includes`.

`update` entries: `check` (off), `include_prereleases`, `url` (empty = the
project's release list; `https` only). The check is the only network connection
FEMOS makes itself. All keys are listed in the guide's Preferences page.

## Windows, views and toolbars

* Drag a pane by its caption or tab onto a guide to dock or tab it; anywhere
  else inside the window floats it. Esc cancels. A double click floats or docks
  back. The pin hides it to an edge strip.
* Window > New View, Tile, Cascade; a view tab dragged to a side splits the
  graphics area. Selection is shared; camera, display options and hidden
  entities belong to each view.
* Drag a toolbar by its grip to another row or edge, or float it. Tools >
  Toolbars > Customize sets their commands and makes new ones.
* Window > Save Layout As and Load Layout; "FEMAP default" and the earlier
  "Classic" arrangement are built in. An unreadable layout falls back to the
  default with a message.
* Keys: Ctrl+Tab next view, F6 next pane, Shift+F6 View Options.

## Modules (`src`)

| Module | Holds |
|---|---|
| `main.rs` | Command line, start-up state, window options |
| `app.rs` | Window layout, shortcuts, close handling |
| `dock/` | Docking panes, tiled and tabbed graphics views, toolbar movement, named layouts; `model` and `geom` are pure and tested without a window |
| `state.rs` | Everything shown, independent of the window |
| `commands.rs` | The `Command` enum and the one dispatcher; roadmap stage of unbuilt commands |
| `menus.rs`, `toolbars.rs` | Menu bar and FEMAP-style toolbars, both as data; edge, row, order, contents and visibility are settings |
| `meshing/` | Hand-built mesh: tool forms, operations as undo steps, checks, meshing settings |
| `gmsh/` | Gmsh: finding and running it, CAD shape window and drawing, Meshing preferences |
| `geometry/` | Geometry forms, operations, drawing and picking, settings |
| `script/`, `panes/script.rs` | Scripting: the object model of `crates/sf-script` on the open document, recording, `--run`, settings, script toolbar (`docs/SCRIPTING.md`) |
| `document.rs` | Model, results, path, selection, snapshot undo, `.sfm` read/write |
| `interop.rs` | Deck import and export, result loading, background reading |
| `entity.rs` | Naming any entity as kind + id |
| `model_ops.rs` | New, copy, delete, dangling-reference check |
| `settings.rs` | Preferences and pane layout, JSON |
| `theme.rs`, `theme/` | Design tokens (`tokens.rs`), palettes, fonts, shared widgets (`widgets.rs`); see `docs/DESIGN.md` |
| `icons/` | Vector icons drawn with the egui painter, one per entity kind and command; the logo |
| `panes/chrome.rs` | Caption bars, tabs, edge strips, status bar |
| `viewport.rs` | Graphics window: camera, mouse, picking, rebuild triggers |
| `gfx/` | `config` (settings), `geometry` (vertex lists), `renderer` (OpenGL), `overlay` (legend, labels, axes, min/max markers), `panels`, `prefs` |
| `solve/`, `panes/analysis_manager.rs` | Job queue, executables, analysis forms, attaching results |
| `tools/` | Connect, Measure, Mass Properties, Move/Rotate/Project/Color, output and group forms, hex mesh, mid-surface, F1 help |
| `charting/`, `panes/charting.rs` | Result charts |
| `checks/`, `panes/strength.rs` | Strength checks and calculators |
| `update.rs` | The opt-in check for a newer release |
| `post/` | Post-processing logic, testable without a window: vector groups, animation frames, results table, summary, query, settings |
| `panes/postprocessing.rs` | The PostProcessing pane and its commands |
| `panes/entity_editor/` | Property grids for every entity; `ops` holds each change with its checks, `draft` the creation forms |
| `shot.rs` | `--show` and `--shot` |
| `log.rs` | Message log and rotating log file |
| `safeio.rs`, `recovery.rs`, `crash.rs`, `diagnostics.rs`, `includes.rs` | Atomic saves and backups; autosave and recovery; crash reports; diagnostics zip; deck include check |
| `demo.rs` | The example model |
| `panes/` | The panes and windows: Model Info, Messages, Data Table and those listed above |
| `dialogs/` | Preferences, About, unsaved-changes question, export, recovery |

## Graphics window

Defaults: click picks, drag boxes (Ctrl adds or removes), middle drag rotates,
Shift+middle or right drag pans, Ctrl+middle or Shift+right drag zooms, Alt+left
also rotates, the wheel zooms about the pointer. All are editable in Preferences >
Graphics, with every colour, size and default (`settings.graphics`).

A post-processing pane drives the result display through `Viewport::display`
(output set, vector, deformation and scale, contour, colour range).

## Where the next packages plug in

* Model I/O: `document::read_model` and `document::write_document`.
* A command that is now built: replace its `Command::Planned` entry with a
  variant and handle it in `commands::run`.

## Post-processing

The PostProcessing pane drives the active graphics window: output set, deformed
shape (translation or any component triple; percent of model size or a factor),
contour (vector, conversion of elemental values, bands, range, colour map,
legend, markers) and animation. Animation uploads each shape once and moves the
vertices in the shader. Load and constraint symbols move with the shape (their
value labels are left out while it runs).
A click on a contoured node or element reports its value. The Data Table's
"Results" mode lists values with minimum, maximum, sum and average, and copies
or saves them. List > Output > Summary writes extremes and load and reaction
totals to Messages. Legend and value number formats, marker label, animation
timing and CSV separator are in `settings.post`; "Restore defaults" in the pane
resets them and the contour settings.

Limits: results hold one value per node or element, so there are no corner or
centroid choices; averaging does not rotate values between differing element
axes.
