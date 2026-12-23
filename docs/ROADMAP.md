# Stressfield roadmap and working state

This file is the hand-over note between working sessions. Update it whenever
a package lands.

## Decisions (from the owner, 2026-12-22)

- FEMAP-style layout (menu bar, icon toolbars, Model Info tree, Entity Editor,
  Meshing Toolbox, Messages, 3D graphics window), Rust + egui, OLED dark theme
  (true black, blue accent) with a light option.
- Written from scratch: reuse nothing from Dustbench or other projects.
- Solvers: MYSTRAN, CalculiX, NASA NASTRAN-95, then Code_Aster, OpenRadioss,
  Elmer; adding one must be a single translator module.
- Core installer bundles MYSTRAN, CalculiX, NASTRAN-95, Gmsh. Code_Aster,
  OpenRadioss, Elmer are optional parts fetched at install time.
- Element focus first: aerospace thin-walled (shells, beams, rods, RBE2/RBE3,
  springs, masses, laminates).
- Publish as a public MIT GitHub repo with a Pages user guide (with theory).
  Every release needs the owner's explicit go-ahead.
- Checks per stage: closed-form benchmarks, cross-solver agreement, the
  solvers' own example decks, saved window pictures (`--shot`).
- Always verify and validate before reporting a stage done.
- Working method: the lead session plans and verifies, Sonnet workers at
  medium effort build (the owner's "effective use" method). Hand over to a new
  session when context nears 300K.

## Stages

1. **Import, solve, view** (in progress): BDF/INP import, edit materials,
   properties, loads, constraints, run MYSTRAN and CalculiX, deformed shape and
   contour plots.
2. Hand-built mesh: node and element creation, copy, extrude, mirror, renumber.
3. Geometry and auto-meshing with Gmsh.
4. CAD import (STEP/IGES) through Gmsh's OpenCASCADE kernel.
5. More analyses: buckling, nonlinear static, heat transfer, frequency and
   transient response, per solver capability.
6. More solvers: NASTRAN-95 (built from NASA source), then Code_Aster,
   OpenRadioss, Elmer.
7. User guide with theory, installer, GitHub repo, first release.

## Stage 1 packages

| Package | Crate / folder | State |
|---|---|---|
| 0. Contract and skeleton | workspace, `sf-model` types | done |
| A. Model logic | `crates/sf-model` | wave 1 |
| B. Nastran deck I/O | `crates/sf-nastran` | wave 1 |
| C. CalculiX deck I/O | `crates/sf-calculix` | wave 1 |
| D. Solvers and fixtures | `solvers/`, `fixtures/`, `docs/SOLVERS.md` | done, checked |
| G. App shell | `app` | wave 1 |
| H. Scene logic | `crates/sf-scene` | wave 1 |
| E. F06 result reader | `crates/sf-nastran` | wave 2 (needs D) |
| F. FRD/DAT result reader | `crates/sf-calculix` | wave 2 (needs D) |
| I. GPU viewport and selection | `app` | wave 2 (needs G, H) |
| J. Solver runner and Analysis Manager | `app` | wave 2 (needs B, C, D, G) |
| K. Entity editors and post-processing | `app` | wave 2 (needs G, I) |
| L. Benchmark test suite | `tests/` | wave 3 |

## Findings that shape later packages

- **CalculiX linear shells are too stiff in bending on coarse meshes** (S4/S3
  plate under pressure: -64% deflection; S8R/S6: -0.01%). The CalculiX writer
  needs an option to promote linear shells to quadratic (generate midside
  nodes, map results back to the original nodes). Cross-solver checks use
  S8R/S6 and C3D8I until then.
- CalculiX expands beams and shells to solids; the FRD file then uses expanded
  node numbers unless `*NODE FILE, OUTPUT=2D` is written. The `.dat` file
  always uses the deck's own numbers.
- CalculiX must run with the job folder as working directory and a bare job
  name (paths with spaces break its `.dat` naming). `spooles.out` has a fixed
  name, so each job needs its own folder.
- CalculiX reaction forces leave out distributed load applied at constrained
  nodes; do not check equilibrium with the raw RF total.
- MYSTRAN returns exit code 0 on fatal errors: success is the stdout text
  `MYSTRAN terminated normally.`. It prompts on stdin if given no file, so the
  runner must close stdin.
- MYSTRAN flavour rules for the BDF writer: `PSOLID` needs `IN` for CHEXA8 and
  must leave it blank for CTETRA10; a grounded `CELAS2` needs an explicit fully
  constrained grid instead of a blank G2.
- The `mixed` fixture is a format fixture only; the solvers disagree on it.
