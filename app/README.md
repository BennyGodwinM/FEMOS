# Stressfield application (`app`, binary `stressfield`)

The window, panes, commands, document and settings. The 3D viewport's GPU
drawing, the deck importers and the solver runner are later packages.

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
stressfield [file.sfm] [--demo] [--theme dark|light] [--settings <file>]
            [--show <spec>[,<spec>...]] [--shot <file.png>]
```

| Option | Meaning |
|---|---|
| `file.sfm` | Model to open (JSON) |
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

`tools\shots.sh` (Git Bash) regenerates the reference pictures in `dist\shots`.

## Modules (`src`)

| Module | Holds |
|---|---|
| `main.rs` | Command line, start-up state, window options |
| `app.rs` | Window layout, docks, status bar, shortcuts, close handling |
| `state.rs` | Everything shown, independent of the window |
| `commands.rs` | The `Command` enum and the one dispatcher; roadmap stage of unbuilt commands |
| `menus.rs`, `toolbars.rs` | Menu bar (as data) and icon toolbars |
| `document.rs` | Model, results, path, selection, snapshot undo, `.sfm` read/write |
| `entity.rs` | Naming any entity as kind + id |
| `model_ops.rs` | New, copy, delete, dangling-reference check |
| `settings.rs` | Preferences and pane layout, JSON |
| `theme.rs`, `icons.rs` | Colours, fonts, Windows icon glyphs |
| `viewport.rs` | Graphics window slot (`Viewport::ui`) |
| `shot.rs` | `--show` and `--shot` |
| `log.rs` | Message log |
| `demo.rs` | The example model |
| `panes/` | Model Info, Entity Editor, Meshing Toolbox, Messages, Data Table |
| `dialogs/` | Preferences, About, unsaved-changes question |

## Where the next packages plug in

* Viewport: replace the body of `Viewport::ui`; keep its state in `Viewport`.
  Selection is `doc.selection`, hidden entities `doc.hidden`, colours
  `settings.graphics`. The window already requests a 24-bit depth buffer and 4x
  multisampling.
* Model I/O: `document::read_model` and `document::write_model`.
* A command that is now built: replace its `Command::Planned` entry with a
  variant and handle it in `commands::run`.
