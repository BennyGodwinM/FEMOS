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

A `--shot` run never writes settings, and reads them only if `--settings` is
given. It exits non-zero if the picture could not be saved. The picture is the
window's client area (without the Windows title bar) in physical pixels.

`--show` specs:

| Spec | Effect |
|---|---|
| `prefs` or `prefs:<tab>` | Preferences dialog: `appearance`, `general`, `solvers`, `graphics` |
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

`tools\shots.sh` (Git Bash) regenerates the reference pictures in `dist\shots`.

## Files

* **Import** (File > Import): a Nastran or CalculiX deck replaces the document,
  after the unsaved-changes question. Messages lists the counts, every importer
  warning, the text kept unread (by card or keyword) and the model checks. The
  imported document is unsaved and untitled until it is saved as `.sfm`.
* **Results** (File > Import > Results): output sets are added to the document.
  A file with no node or element id in common with the model is refused.
* **Export** (File > Export): every writer option is in the dialog; the choices
  are remembered in the settings (`export`).
* **Native files**: `name.sfm` is the model (`sf_model::io`). Results are kept
  beside it in `name.sfm.results`; keep the two together. `.sfm` files written
  by early development builds are refused with a message.
* Dropping a file on the window opens, imports or loads it by its extension.
  Decks appear in the recent files. Reading runs on its own thread.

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
| `gfx/` | `config` (settings), `geometry` (vertex lists), `renderer` (OpenGL), `overlay` (legend, labels, axes), `panels`, `prefs` |
| `shot.rs` | `--show` and `--shot` |
| `log.rs` | Message log |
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
