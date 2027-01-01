# Changelog

All notable changes to FEMOS (formerly Stressfield) are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/). No version has been released yet.

## [Unreleased]

### Added

- OpenRadioss / OpenCourant as an optional solver for transient analysis by
  explicit integration: solids and 3- and 4-node shells, with displacements,
  velocities, rotations, reactions, stresses and strains read back.
- A "Plasticity" switch in the settings of a transient analysis: on, the
  materials follow their yield curves (OpenRadioss only; the other solvers
  refuse the analysis rather than run it as linear).
- Modal damping from a function of frequency (ratio, Q or G) for frequency
  response and modal transient (CalculiX).
- Radiation to ambient, film coefficient against temperature (steady), heat
  flux and heat generation on shells and solids.
- Dynamic and heat definitions are imported from Nastran and CalculiX decks and
  written back; the MSC export flavour writes them as Nastran cards.
- Script functions for heat loads, radiation and functions.
- Optional NASTRAN-95 build in the release workflow.
- Structural damping coefficient G for modal frequency response and transient
  runs (CalculiX), solved as the ratio G/2 of every mode.
- Functions can have logarithmic axes and can be read from a CSV file.
- A portable package and its zip are searched for folders of the machine that
  built them; the build fails if any are found. The bill of materials is in the
  package.
- Installer-definition check and a local dry run of the release workflow.
- `femos --version`.

### Fixed

- NASTRAN-95 runs when its `rf` folder is deeper than the 72 characters the
  program takes: the folder is copied into the job folder.
- The built NASTRAN-95 program, its provenance file and source archive no longer
  hold folders of the build machine.
- Solver tests take turns across processes and no longer fail on a busy machine
  (`FEMOS_TEST_SOLVER_TIMEOUT`, seconds, default 3600).

Everything so far. "Fixed" means fixed during development, before any release.

### Changed

- 2026-12-23: the repository is now <https://github.com/BennyGodwinM/FEMOS> and the
  user guide <https://bennygodwinm.github.io/FEMOS/>. The program, its update
  check and every link use the new addresses; a saved guide address that is the
  old default is moved to the new one.
- 2026-12-23: the product is renamed from Stressfield to **FEMOS** (Finite
  Element Modelling for Open Solvers). The program is `femos.exe`, packages are
  `FEMOS-x.y.z-*`, the installer has a new `AppId`, and the wordmark reads FEMOS.
  Model files keep the extension `.sfm`. On the first start, settings, scripts
  and recovery copies are copied from the `Stressfield` folders, which are left
  as they were. Files, decks, job folders, script headers, environment variables
  and the company defaults file written under the old name are still read.

### Fixed

- The default-solver list in Preferences offered optional solvers that are not
  installed; they are now greyed with the reason, as in the Analysis Manager.

### Added

Model, decks and results

- Neutral finite element model with coordinate systems, topology, validation,
  mass summary, edits, undo and a versioned JSON file format (`.sfm`).
- Nastran bulk data reader and writer (MYSTRAN, NASTRAN-95 and MSC flavours) and
  CalculiX input deck reader and writer. Text that is not understood is kept and
  written back to the same kind of deck.
- Result readers for MYSTRAN F06 and CalculiX FRD and DAT.

Solving

- Solver runner and Analysis Manager for MYSTRAN and CalculiX: subcases, output
  requests, solution-method options, deck preview, pre-flight checks, background
  jobs with live log and cancel, job folders, result provenance.
- Analysis types: linear static, normal modes, linear buckling, thermal stress on
  both; prestressed modes, nonlinear static (large displacement, plasticity),
  steady and transient heat transfer, modal frequency response and modal and
  direct transient response on CalculiX.
- Solving linear CalculiX shells as quadratic ones (S8R, S6), on by default.
- Checks for two solver weaknesses, each switchable: a warning for MYSTRAN
  buckling of solid elements, and CalculiX buckling asked for at least 6 modes
  with only the lowest asked ones kept.
- NASA NASTRAN-95 translator (deck writer and listing reader) and a build script.
  No executable has been built, so nothing of it has been run.

Geometry and meshing

- Hand-built mesh tools: create, between, extrude, revolve, copy, mirror, merge,
  split, refine, convert, renumber, quality measures and model checks.
- 2D geometry and simple solids, a built-in surface and tetrahedron mesher and a
  built-in STEP reader.
- Gmsh as the default mesher and CAD importer (STEP, IGES, BREP) when installed.

Interface

- FEMAP-style layout: menus, 12 toolbars, Model Info tree, Entity Editor, Meshing
  Toolbox, Messages, Data Table, dark and light themes, logo and icons.
- Own docking system: floating, tabbed and auto-hidden panes, several graphics
  views, named layouts, customisable toolbars.
- 3D graphics window with picking, contours, deformed shapes, animation,
  min/max markers and query; charting of results against time, load factor,
  frequency or mode.

Strength, scripting, quality

- Strength calculations with theory notes: composite laminates, interlaminar
  shear and tension, fasteners and bonded joints, metallic strength and
  stability, composite and sandwich panels, fatigue and damage tolerance; a
  Strength Checks pane with calculators and HTML and CSV reports.
- Sandboxed scripting (Rhai) with a script pane, command recording and headless
  `--run`.
- Autosave, crash recovery, atomic saves with backups, log file, crash reports,
  diagnostics zip; settings in three layers (built in, machine wide, user).
- Connections between parts (rigid, interpolation, spring, glued, fastener),
  measure and mass property tools, Move To, Rotate To, Project, Color, output
  vector and set tools, group operations, swept hex meshing and mid-surface.
- Element formulation choice per analysis.
- Opt-in check for a newer release (off by default) and F1 help.
- Packaging scripts for an installer and a portable zip, and a manually started
  release workflow that makes a draft only (no release has been made).
- Composite ply stress and strain tables read from MYSTRAN F06.
- Command line picture mode (`--show`, `--shot`), `--analyze`, `--data`.
- CI (build, tests, formatting, clippy, licence and advisory audit), benchmark
  suite against closed forms, large-model generator and performance budgets.
- User guide with tutorials and theory manual, published with GitHub Pages.
- Architecture notes, roadmap, quality policy, security policy, readme and MIT
  licence.

### Changed

- Model validation and free-face extraction are much faster for large models.
- An isotropic material with only E is a warning instead of an error.
- CalculiX 8-node hexahedra are written as C3D8I by default in analysis runs
  (was C3D8).

### Fixed

- Huth fastener flexibility for bolted metallic joints used an exponent of 0.4
  instead of 2/3 (stiffness too low by about 21 % in the worked case).
- Edge-crack stress intensity polynomial brought to the published rounding.

### Security

- Deck includes are confined to the deck's folder by default, and the deck
  readers cap include depth, file count, bytes and generated entries.
- Solvers are not searched for in parent folders or on `PATH` unless asked, and a
  program not seen before is confirmed before it runs.
- Result and deck readers are tested against truncated and corrupted input.
