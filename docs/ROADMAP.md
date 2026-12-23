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
| A. Model logic | `crates/sf-model` | done, tests re-run (34 pass), coordinate code read |
| B. Nastran deck I/O | `crates/sf-nastran` | done, tests re-run (34 pass); rewritten fixtures re-solved in MYSTRAN by the worker |
| C. CalculiX deck I/O | `crates/sf-calculix` | done, tests re-run (17 pass, 4 of them run real ccx) |
| D. Solvers and fixtures | `solvers/`, `fixtures/`, `docs/SOLVERS.md` | done, checked |
| G. App shell | `app` | wave 1 |
| H. Scene logic | `crates/sf-scene` | done, tests re-run (18 pass); GPU side not yet seen on screen |
| E. F06 result reader | `crates/sf-f06` | done, tests re-run (15 pass) against real MYSTRAN output |
| F. FRD/DAT result reader | `crates/sf-frd` | done, tests re-run (14 pass) against real CalculiX output |
| I. GPU viewport and selection | `app` | wave 2 (needs G, H) |
| J1. Solver runner, solution methods, benchmark suite | `crates/sf-solve` | wave 2 |
| J2. Analysis Manager pane | `app` | wave 2 (needs G, J1) |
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

## Owner requirement: faster solution methods as options (2026-12-22)

"If there are methods that solve solution schemes SOL 101 to whatever Nastran
can do faster, implement them as options."

For every analysis type, the Analysis Manager must offer each faster method the
chosen solver really has, as an option the user picks (never forced), with the
solver default selectable too:

- Equation solver: sparse direct, banded, iterative, per solver (MYSTRAN
  `PARAM,SOLLIB` and related; CalculiX `SOLVER=SPOOLES | PARDISO | PASTIX |
  ITERATIVE SCALING | ITERATIVE CHOLESKY` on the procedure keyword, limited to
  what the installed executable was built with).
- Parallel threads (CalculiX `OMP_NUM_THREADS`, `CCX_NPROC_*`).
- Eigenvalue extraction method and range for modes and buckling (Lanczos,
  Givens, inverse power, ...; number of modes or frequency window).
- Modal instead of direct solution for dynamic response (Nastran SOL 111 vs
  108, SOL 112 vs 109; CalculiX `*MODAL DYNAMIC` / `*STEADY STATE DYNAMICS` vs
  `*DYNAMIC, DIRECT`), with the number of retained modes.
- Model-reduction and cost options where the solver has them (lumped vs
  coupled mass, reduced integration elements, output request trimming).

Implementation: a `solution: SolutionOptions` field on `Analysis` (added in
the Analysis Manager package, when no other package is mid-edit, fixing every
construction site), written by each deck writer, with the choices per solver
listed from the solver's own documentation and verified by running the
fixtures both ways and comparing results and run time.

## Owner requirement: strength checks (2026-12-22)

"Include fastener analysis, bond analysis, composite, ilt ils etc."

A strength-check toolbox that works on results from any solver:

- Composite: lamination theory (ABD), ply stresses and strains recovered from
  shell force resultants, failure indices, strength ratios and margins (max
  stress, max strain, Tsai-Hill, Tsai-Wu, Hoffman, Hashin), first-ply failure,
  envelopes over output sets. Crate `sf-laminate`.
- Interlaminar shear (ILS) through the thickness from transverse shear, and
  interlaminar tension (ILT) in curved laminates, with an interaction check.
  Crate `sf-laminate`.
- Fasteners: flexibility formulas (Huth, Swift, Tate-Rosenfeld, Boeing,
  Grumman) to size CBUSH stiffness; fastener loads from element forces;
  shear-tension interaction; bearing, bypass, net section, shear-out; bolt
  group load distribution. Crate `sf-joints`.
- Bonded joints: Volkersen, Goland-Reissner, Hart-Smith; adhesive shear and
  peel margins. Crate `sf-joints`.
- Later ("etc."): panel buckling, crippling, lugs, margin-of-safety summary
  report across all checks.

Every allowable, exponent and knock-down is user input; each check returns its
intermediate values so the report can show the working. Theory is written up
in `docs/theory/` for the user guide.

| Package | Crate | State |
|---|---|---|
| S1. Laminate, ILS, ILT calculations | `crates/sf-laminate` | done, tests re-run (42 pass) |
| S2. Fastener and bonded joint calculations | `crates/sf-joints` | done, tests re-run (28 pass); five flexibility values recomputed by hand |
| S3. Strength-check panes and contour output in the app | `app` | after stage 1 |

## Open fix list (small items found in review)

- `sf-model` validate: an isotropic material with only E is reported as an
  Error; Nastran accepts E alone for rods. Make it a Warning.
- `sf-scene`: bar/shell offsets not drawn; no glyphs for temperature, enforced
  displacement and rotation loads; beam cross-section display draws as a line;
  annotations ignore deformation and hidden elements.
- `sf-f06`: strain tables, grid point force balance, composite ply tables and
  element corner values are not parsed yet (warned). Solid stresses are in the
  material system, not rotated to basic. `Results` has no place for
  generalised mass/stiffness or the grid point weight table.
- `sf-frd`: expanded-mesh results are mapped back to the user's nodes (2D FRD
  directly, else the `.12d` log, else geometry). No fixtures yet for B32 or
  S6-only meshes; beam section-force component order is partly unverified.
  `names` lacks strain and nodal-force names (readers invented consistent
  ones; fold them into `names` when the contract is next opened).
- `sf-joints`: the fastener flexibility formulas (Huth, Swift, Tate-Rosenfeld,
  Boeing, Grumman) are implemented as quoted from memory and checked for
  dimensions, magnitude and by hand recomputation, but NOT yet compared with
  the printed sources. Do that before the guide presents them as verified.
  Only Huth covers double shear. No prying or contact. Thermal mismatch is in
  Volkersen only.

## Owner requirement: all forms of materials analysis (2026-12-22)

"All forms of composite, metallic, aerospace materials analysis."

Scope taken from that, as calculation crates the app then exposes as checks on
solver results (each with margins, intermediate values and a theory page):

| Package | Crate | Covers | State |
|---|---|---|---|
| S1 | `sf-laminate` | lamination theory, ply failure, ILS, ILT | done, tests re-run (42 pass) |
| S2 | `sf-joints` | fasteners, bolt groups, bearing/bypass, bonded joints | done |
| M1 | `sf-metallic` | Ramberg-Osgood curves, static margins, plastic bending, columns, plate and curved-panel buckling, crippling, inter-rivet buckling, effective width, beam-columns | wave 1c |
| M2 | `sf-fatigue` | rainflow counting, S-N with mean-stress corrections, Miner, notch factors, strain-life, stress intensity solutions, crack growth laws, residual strength | wave 1c |
| M3 | `sf-panels` | orthotropic and laminate panel buckling, sandwich wrinkling/dimpling/crimping/core shear, notched laminates (point and average stress), | wave 1c |
| later | — | lugs, diagonal tension, Puck and LaRC criteria, progressive failure, thermal stress, creep, margin summary report | open |

Limits to keep honest:
- Design allowables (MMPDS, CMH-17 and similar) are licensed data and are not
  bundled. The material library ships editable entries with typical values
  marked as typical, not for design; the user supplies allowables.
- Methods that rest on published charts are implemented only where a source
  equation can be stated; otherwise the coefficient is a user input.
- **Shell moment sign differs by solver.** MYSTRAN prints shell moments with
  the opposite sign to "positive moment = +z face in tension" (fixture
  plate_cantilever: Mxx = -47.5 with +z stress +71.25). `sf-laminate` requires
  the caller to state the sign (`BridgeOptions::MomentSign`); the app must set
  it per solver, and CalculiX's convention and moment reference plane still
  need checking before ply recovery is wired to its results.
- `sf-laminate`: Hashin and Hoffman definitions and the S23 = Yc/2 default are
  from memory (only the Kaw textbook example was checked against a source).
- `Load::Pressure.face` on solids: tetra = (face corner, the off-face node),
  wedge triangle face = (corner, 0). `sf-calculix` and `sf-scene` use this;
  confirm `sf-nastran` does too.
- `sf-calculix`: CalculiX `OFFSET` has the opposite sign to `z_offset`
  (handled). Not supported, kept as passthrough: face-based coupling surfaces,
  `*MPC`, `*AMPLITUDE`, dynamics, heat flux, line loads, anisotropic
  elasticity. `Beam` reads back as `Bar`.
- App logo (owner: "Don't forget app logo"): window icon, About box, title
  bar, installer, repo readme.
- `sf-nastran`: kept as passthrough: CBUSH with CID/location, RBE3 UM/ALPHA,
  general MAT9, tapered unknown-shape PBEAML. Contract has no place for CBUSH
  CID, PSOLID IN/ISOP, or a second SectionShape for tapered beams.
- MYSTRAN 19 cannot run CBEAM or CTRIA6 and rejects grounded springs (writer
  warns). NASTRAN-95 flavour is untested; its solids and rigid elements are
  not translated yet.
