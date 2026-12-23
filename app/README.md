# Stressfield application (`app`, binary `stressfield`)

The window, panes, commands, document, settings, and file import and export.
The solver runner is another package.

## Building

The gnullvm toolchain used here ships no import libraries for `opengl32`,
`gdi32`, `shell32` or `advapi32`. Generate them once after a fresh clone, from
the workspace root:

```powershell
powershell -File tools\make-importlibs.ps1
cargo build -p stressfield
cargo test -p stressfield
```

The script reads the export tables of the DLLs in `System32` and builds
`app\winlibs\lib<name>.a` with the librarian inside `rust-lld`; nothing is
downloaded and the output is git-ignored. `build.rs` adds that folder to the
linker search path and warns if the libraries are missing. If Windows refuses
to run scripts, allow it for that one command as your policy permits.

## Command line

```
stressfield [file.sfm|.bdf|.dat|.nas|.inp] [--results <file>] [--demo]
            [--theme dark|light] [--settings <file>]
            [--show <spec>[,<spec>...]] [--shot <file.png>]
```

| Option | Meaning |
|---|---|
| `file.sfm` | Model to open, with the results saved beside it |
| `file.bdf`, `.dat`, `.nas`, `.inp` | Deck to import at start-up (a `.dat` holding CalculiX tables is read as results) |
| `--results <file>` | MYSTRAN `.f06` or CalculiX `.frd` / `.dat` to load onto the model; may be repeated |
| `--demo` | Open the built-in stiffened panel |
| `--theme` | Theme for this run only |
| `--settings <file>` | Use this settings file instead of `%APPDATA%\Stressfield\settings.json` |
| `--show <specs>` | Put the window into a state (below) |
| `--shot <png>` | Open without taking the keyboard, save a picture of the window contents, exit |

A `--shot` run writes nothing but the picture: no settings, log, crash report or
recovery copy. It reads settings only if `--settings` is
given. It exits non-zero if the picture could not be saved. The picture is the
window's client area (without the Windows title bar) in physical pixels.

`--show` specs:

| Spec | Effect |
|---|---|
| `prefs` or `prefs:<tab>` | Preferences dialog: `appearance`, `general`, `solvers`, `graphics`, `layout`, `safety` |
| `recovery` | Crash recovery dialog for the configured recovery folder (with `--shot` it needs `--settings`, and only looks) |
| `menu:<name>` | Hold a menu open: `file`, `tools`, `model`, ... |
| `select:<kind>:<id>` | Select and edit: `coordsys`, `node`, `element`, `material`, `property`, `loadset`, `constraintset`, `group`, `analysis`, `outputset` |
| `pane:<name>` | Show and front: `model-info`, `entity-editor`, `meshing-toolbox`, `messages`, `data-table` |
| `about` | About dialog |
| `toolbars` | The toolbar show/hide list, held open |
| `icons` | Every icon with its name at 16 and 20 points |
| `view:<name>` | Standard view: `iso`, `top`, `bottom`, `front`, `back`, `left`, `right`, `dimetric`, `trimetric` |
| `mode:<style>` | `shaded-edges`, `shaded`, `wire`, `hidden` |
| `contour:<output set id>:<vector name>` | Contour that vector, with the legend |
| `deform:<scale>` or `deform:auto` | Deformed shape of the shown output set |
| `labels:nodes`, `labels:elements` | Entity numbers |
| `on:<item>`, `off:<item>` | `nodes`, `elements`, `node-labels`, `element-labels`, `loads`, `constraints`, `coord-systems`, `view-axes`, `legend`, `perspective` |
| `pick:element` or `pick:node` | What the mouse picks |
| `add:<kind>:<id>` | Add to the selection (after `select`) |
| `hide:<kind>:<id>` | Hide an entity |
| `click:<x>:<y>`, `box:<x0>:<y0>:<x1>:<y1>` | Pick in the graphics window; fractions of it from the top left |
| `viewselect` | Open the View Select window |
| `export-nastran`, `export-calculix` | Export dialog (needs a model) |
| `pane:post` | Front the PostProcessing pane |
| `bands:<n>` | `n` colour bands, `0` for continuous |
| `map:<key>` | `rainbow`, `femap`, `viridis`, `turbo`, `grey`, `coolwarm` |
| `convert:average`, `max`, `min`, `none` | How elemental values are shown |
| `markers:on`, `markers:off` | Minimum and maximum markers |
| `range:<min>:<max>` | Manual contour range |
| `anim:<frame>`, `anim-sets:<frame>` | Animation paused at a frame (from 1): one set swinging, or across the output sets |
| `table:results`, `table:results:elements` | Data Table in results mode, all nodes or all elements |
| `summary` | Write the output summary to Messages |
| `csv:<path>` | Save the results table (relative path, no `:`) |
| `bottom:<points>` | Height of the bottom panes |
| `draft:<kind>` | New-entity form: `element`, `nodal-load`, `elemental-load`, `body-load`, `constraint`, `equation` |
| `checks:<file.checks>` | Read strength check definitions, replacing the list (relative path, no `:`) |
| `strength:run` | Run all checks |
| `strength:edit:<id>`, `strength:select:<id>` | Open a check in the pane; select its critical entity and contour its margin |
| `strength:calc:<key>` | A calculator with its worked example: `flexibility`, `bonded`, `crippling`, `column`, `ramberg`, `sandwich`, `notched`, `fatigue`, `growth` |
| `strength:report:<file.html>` | Write the strength report (and the summary CSV beside it) |

`tools\shots.sh` (Git Bash) regenerates the reference pictures in `dist\shots`.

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
  (`%LOCALAPPDATA%\Stressfield\recovery`) after the set interval, when the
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
  `%LOCALAPPDATA%\Stressfield\crashes`, saves a recovery copy and names both in
  a message box. An error on a background task only stops that task and is shown
  in Messages. Set `STRESSFIELD_NO_CRASH_DIALOG` to leave out the box in
  unattended runs.
* **Log.** Messages are appended to `%LOCALAPPDATA%\Stressfield\logs\stressfield.log`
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
`stressfield.defaults.json` beside `stressfield.exe` (a company's defaults), then
the user's file (`%APPDATA%\Stressfield\settings.json` or `--settings`). Each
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

## Modules (`src`)

| Module | Holds |
|---|---|
| `main.rs` | Command line, start-up state, window options |
| `app.rs` | Window layout, docks, status bar, shortcuts, close handling |
| `state.rs` | Everything shown, independent of the window |
| `commands.rs` | The `Command` enum and the one dispatcher; roadmap stage of unbuilt commands |
| `menus.rs`, `toolbars.rs` | Menu bar and FEMAP-style toolbars, both as data; rows, order and visibility are settings |
| `document.rs` | Model, results, path, selection, snapshot undo, `.sfm` read/write |
| `interop.rs` | Deck import and export, result loading, background reading |
| `entity.rs` | Naming any entity as kind + id |
| `model_ops.rs` | New, copy, delete, dangling-reference check |
| `settings.rs` | Preferences and pane layout, JSON |
| `theme.rs` | Colours (both themes, including icon colours) and fonts |
| `icons/` | Vector icons drawn with the egui painter, one per entity kind and command; the logo |
| `panes/chrome.rs` | Caption bars, bottom tabs, pinning, graphics view tabs, status bar |
| `viewport.rs` | Graphics window: camera, mouse, picking, rebuild triggers |
| `gfx/` | `config` (settings), `geometry` (vertex lists), `renderer` (OpenGL), `overlay` (legend, labels, axes, min/max markers), `panels`, `prefs` |
| `post/` | Post-processing logic, testable without a window: vector groups, animation frames, results table, summary, query, settings |
| `panes/postprocessing.rs` | The PostProcessing pane and its commands |
| `panes/entity_editor/` | Property grids for every entity; `ops` holds each change with its checks, `draft` the creation forms |
| `shot.rs` | `--show` and `--shot` |
| `log.rs` | Message log and rotating log file |
| `safeio.rs`, `recovery.rs`, `crash.rs`, `diagnostics.rs`, `includes.rs` | Atomic saves and backups; autosave and recovery; crash reports; diagnostics zip; deck include check |
| `demo.rs` | The example model |
| `panes/` | Model Info, Entity Editor, Meshing Toolbox, Messages, Data Table |
| `dialogs/` | Preferences, About, unsaved-changes question, export |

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
