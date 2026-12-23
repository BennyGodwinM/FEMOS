---
title: Installation and first run
parent: Getting started
nav_order: 2
---

# Installation and first run

## Build the program

There is no installer yet. You build from source with `rustup` (the toolchain
version is pinned in the repository):

```powershell
git clone https://github.com/BennyGodwinM/stressfield
cd stressfield
powershell -File tools\make-importlibs.ps1
cargo build --release -p femos
```

The program is then `target\release\femos.exe`.

## The solvers folder

The solvers and Gmsh are separate programs, not part of the repository. Put them
in a folder of this shape:

```
solvers\
  mystran\    mystran-19.0.0-windows-x86_64.exe
  calculix\   ccx_i4_static.exe
  gmsh\       gmsh.exe
```

| Program | Version | Licence | Where it comes from |
|---|---|---|---|
| MYSTRAN | 19.0.0 | MIT | Release 19.0.0 of `github.com/MystranSolver/MYSTRANSolver` |
| CalculiX (ccx) | 2.24 | GPL-2.0 | `http://www.dhondt.de/calculix_2.24_4win.zip` |
| Gmsh | 5.0.0 | GPL v2 or later, with an exception | `https://gmsh.info/bin/Windows/gmsh-5.0.0-Windows64.zip` |

The CalculiX download is plain HTTP with no published checksum. Check what you
downloaded against these SHA-256 values, which are those of the files the project
was tested with:

| File | SHA-256 |
|---|---|
| MYSTRAN executable | `0180714701e387a735682cdcc7c90c2d9c76a199769440f36052672fd8722e68` |
| CalculiX zip | `8c22c627a2e134b988121a9028a4b0c20fa9aa834448c94040c5cefadee49905` |
| CalculiX executable | `169fd8aa08231db949e8e68ab7cbf84c3b6d477638bf154593ab085936270f71` |
| Gmsh zip | `4e6736340f574497f443704a580425a03613108f22ed5ad2649decb360d9044c` |

FEMOS finds them beside its own executable, in a folder given in
*Preferences > Solvers*, in a folder given with `--solvers <dir>`, or in the
folder named by the environment variable `FEMOS_SOLVERS`. A development
build does **not** find the repository's `solvers\` folder by itself:

```powershell
cargo run --release -p femos -- --solvers solvers
```

Searching parent folders and `PATH` is off by default. Before a solver found for
the first time runs, you are asked to allow it.

## First run

Start the program. It opens empty (change this under *Preferences > General*).
*Help > Open Example* loads a built-in stiffened panel. Its sample results are
labelled "Sample data (not solved)": they are there to show the display, not as
an answer.

Settings are kept in `%APPDATA%\FEMOS\settings.json`; logs, recovery copies
and crash reports under `%LOCALAPPDATA%\FEMOS`.

## Coming from Stressfield

FEMOS was called Stressfield until 2026-12-23. On the first start, if there is
no `FEMOS` folder yet and there is a `Stressfield` one:

* everything in `%APPDATA%\Stressfield` (settings, scripts) is copied to
  `%APPDATA%\FEMOS`;
* recovery copies of unsaved work in `%LOCALAPPDATA%\Stressfield\recovery` are
  copied to `%LOCALAPPDATA%\FEMOS\recovery`, except those of a Stressfield that
  is still running. Logs and crash reports are not copied.

The old folders are not changed or deleted, and the message log says what was
copied. A run with `--settings` or `--shot` copies nothing, and with `--data`
the recovery copies are not copied.

Also still read: `.sfm` model, results and checks files, decks and job folders
written under the old name; the environment variables `STRESSFIELD_SOLVERS`
(when `FEMOS_SOLVERS` is not set) and `STRESSFIELD_NO_CRASH_DIALOG`; the script
header `// stressfield-api:`; and `stressfield.defaults.json` beside the program
(when there is no `femos.defaults.json`). The program is now `femos.exe`: update
shortcuts and scripts that call it. The installer registers FEMOS as a new
program, so remove the earlier one separately.

Continue with [the window](window.md).
