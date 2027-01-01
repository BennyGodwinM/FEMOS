# External solvers: MYSTRAN and CalculiX (ccx)

Everything below was observed on this Windows 11 PC on 2026-12-22 unless marked *(not tested)*.
Binaries live under `solvers\` and are not committed (`solvers\.gitignore`). Units in all decks: N, mm, t, s.

## Summary

| | MYSTRAN | CalculiX CrunchiX |
|---|---|---|
| Version | 19.0.0 (banner: `MYSTRAN Version 19.0.0   JUN 28 2026`) | 2.24 (`ccx -v` prints `This is Version 2.24`, built Nov 15 2026) |
| Executable | `solvers\mystran\mystran-19.0.0-windows-x86_64.exe` | `solvers\calculix\ccx_i4_static.exe` |
| Executable size | 24,497,050 bytes | 40,709,655 bytes |
| Executable SHA256 | `0180714701e387a735682cdcc7c90c2d9c76a199769440f36052672fd8722e68` | `169fd8aa08231db949e8e68ab7cbf84c3b6d477638bf154593ab085936270f71` |
| Licence | MIT (`solvers\mystran\LICENSE.txt`) | GPL-2.0 (`solvers\calculix\gpl-2.0.txt`) |
| Installer? | No, it is the solver itself. No install, admin rights or extra DLLs needed. | No. Static build, no extra DLLs needed. |

## Downloads

| File | URL | Bytes | SHA256 |
|---|---|---|---|
| `mystran-19.0.0-windows-x86_64.exe` | https://github.com/MystranSolver/MYSTRANSolver/releases/download/19.0.0/mystran-19.0.0-windows-x86_64.exe | 24,497,050 | `0180714701e387a735682cdcc7c90c2d9c76a199769440f36052672fd8722e68` (matches the digest GitHub publishes) |
| `LICENSE.txt` | https://raw.githubusercontent.com/MystranSolver/MYSTRANSolver/19.0.0/LICENSE.txt | 1,066 | `e27071fd9045bb593efd6897e0aeb2ffce55fa5a97131d67e4f87ee47310524b` |
| `calculix_2.24_4win.zip` | http://www.dhondt.de/calculix_2.24_4win.zip (linked from the official CalculiX page; plain HTTP, no published checksum) | 46,507,937 | `8c22c627a2e134b988121a9028a4b0c20fa9aa834448c94040c5cefadee49905` |
| `gpl-2.0.txt` | http://www.dhondt.de/gpl-2.0.txt | 18,092 | `8177f97513213526df2cf6184d8ff986c675afb514d4e68a404010521b880643` |

The zip's `README_Install` (copied next to the exe) says the binaries were provided to the official site by a third-party
builder, Rafal Brzegowy. Of the zip's three ccx builds only `ccx_i4_static.exe` is used; `ccx_i4.exe` and `ccx_i8.exe` need Intel MKL.
(A first request for `.../19.0.0/LICENSE` returned a 14-byte "404: Not Found"; the file is `LICENSE.txt`.)

---

## MYSTRAN

### Invocation

```powershell
# working directory = the folder that holds the deck
& ".\solvers\mystran\mystran-19.0.0-windows-x86_64.exe" case.bdf > case.stdout.txt
```

* Pass the deck name with its extension. Without an extension it assumes `.DAT`. There are no option switches (`--help` is read as a file name).
* Outputs are written beside the deck, named after its stem. A full path to the deck also works, including a path with spaces.
* **Always pass a file name.** With none (or a missing file) it prompts on stdin; with stdin closed it dies with a Fortran `End of file` backtrace, exit 2. From a GUI, close or null stdin so it cannot hang.
* Optional `MYSTRAN.INI` settings file: its absence is reported on stdout and is harmless. We used none.
* Environment variables: none needed, none found.

### Output files

| File | When | Contents |
|---|---|---|
| `.F06` | always | Text results: bulk echo, grid point weight (`PARAM,GRDPNT,0`), eigenvalue table, displacements, applied / SPC forces, element stresses and forces, grid point force balance, run log. Exact zeros print as `0.0`, other values as `1.488095E+00`. |
| `.ERR` | always | Warnings, information messages, and a lot of `DEBUG` chatter from the OP2 writer. |
| `.OP2` | always (also without `PARAM,POST`) | Nastran-style binary (Fortran records with 4-byte length markers; header contains `NASTRAN FORT TAPE ID CODE`). A fatal run can leave a 144-byte stub. |
| `.NEU` | only with `PARAM,POST,0` or negative (`-1` used here) | FEMAP neutral text file. |
| `.L1A`...`.L1Z` | only after a fatal error | Internal scratch files. Their presence is a sign of failure. |
| stdout | | Progress log; also ends with the success or failure text below. |

Not produced by these runs: `.ANS` (no such file in the 19.0.0 source that I saw), `.PCH` (extension exists, but none was written even with `(PUNCH)` requested).
The source (`IOUNT1.f90`) also names `.BUG`, `.SEQ`, `.SPC`, `.F21`, `.F25`, `.OU1`-`.OU9`, `.OT1`-`.OT9` for debug / restart / matrix output *(not tested)*.

### Success vs failure

**The exit code is 0 even for a fatal deck error.** Do not rely on it.

* Success: stdout contains `MYSTRAN terminated normally.`, and the F06 ends with `>> MYSTRAN END` / `* * * END OF JOB * * *`.
* Failure: stdout contains `Processing terminated. Check for error messages in output file:` (preceded by `CHECK F06 OUTPUT FILE FOR ... FATAL MESSAGE(S)`); the F06 has lines starting ` *ERROR  nnnn:`.
* Warnings: ` *WARNING    :` in F06 / ERR. Do not search case-insensitively for "error": good runs print `EPSILON ERROR ESTIMATE`.
* Exit 2: input file problem (see above).

### Deck notes and quirks

* Case control used: `SOL 101` / `103` / `105`, `DISPLACEMENT`, `SPCFORCES`, `STRESS`, `ELFORCE`, each `(PRINT,PUNCH,PLOT) = ALL`, plus `OLOAD`, `GPFORCE` for statics. `SOL 105` takes `SUBCASE 1` (LOAD) and `SUBCASE 2` (METHOD). `EIGRL` worked.
* `PSOLID` for `CHEXA` 8-node: field `IN` is **required** (`*ERROR  1964` if blank). `IN=2` (reduced, used here), `IN=3`; `ISOP=FULL` gives results identical to CalculiX C3D8.
* `PSOLID` for `CTETRA` 10-node: `IN=2` is **rejected** (`*ERROR  1965`); leave `IN` blank. So hex and tet need different `PSOLID` cards.
* `CELAS2` to ground with `G2` blank fails: `C2` blank gives `*ERROR  1133`, `C2` given gives `*ERROR  1900: GRID 0 ... NOT  DEFINED`. Use an explicit fully constrained grid as `G2` (see `mixed`).
* `CBAR`, `PBAR`, `CROD`, `PROD`, `CQUAD4`, `CTRIA3`, `PSHELL`, `RBE2`, `RBE3`, `CONM2`, `PLOAD4`, `GRAV`, `FORCE`, `SPC1` all ran.
* `AUTOSPC` removes unattached DOFs and lists them in the F06.
* Mass is lumped, with no rotary inertia in the shells, which lowers torsion frequencies on coarse strips (see fixtures README).
* `*WARNING    : ACCELERATION REQUESTS ONLY PROGRAMMED IN CB MODEL SOLUTION` appears although no acceleration was requested; harmless.

### Run time
0.1-0.5 s per case; the TET10 block (525 nodes, much more output) about 2 s.

---

## CalculiX (ccx)

### Invocation

```powershell
# working directory = the folder that holds case.inp
& ".\solvers\calculix\ccx_i4_static.exe" -i case > case.stdout.txt
```

* `-i` takes the job name **without** `.inp`. `-v` prints the version (and exits 201).
* **Set the working directory and pass a bare job name.** With a job path containing spaces, `.dat`, `.sta` and `.cvg` were written to a truncated name (path cut at the first space) while `.frd` went to the right place. The project path contains spaces. CalculiX also has a fixed job-name length limit (132 characters) *(not tested separately)*.
* Environment variables: none set. `OMP_NUM_THREADS` / `CCX_NPROC_EQUATION_SOLVER` control threading per the CalculiX manual *(not tested; runs used 1 CPU)*.

### Output files

| File | Contents |
|---|---|
| `<job>.dat` | Text from `*NODE PRINT` / `*EL PRINT`: displacements, reaction forces and their total, stresses per element and integration point; eigenvalues, participation factors and effective mass (`*FREQUENCY`); buckling factors (`*BUCKLE`). Node and element numbers are those of the input deck. |
| `<job>.frd` | ASCII fixed-width results for cgx: nodes, elements, then blocks `DISP`, `STRESS`, `TOSTRAIN`, `FORC` (from `RF`), `ERROR` (stress error estimate). One set per step or mode. |
| `<job>.sta` | Step / increment summary. |
| `<job>.cvg` | Convergence summary (header only for these linear runs). |
| `<job>.12d` | Log of how beam, shell and truss elements were expanded to solids; empty for pure solid models. |
| `spooles.out` | Empty solver log; fixed name, so parallel jobs need separate folders. |
| stdout | Progress and all errors and warnings. |

**Expansion:** `B31`, `S4`, `S3`, `S8R`, `S6`, `T3D2` are expanded to 3D solids. In the default FRD the node and element numbering is that of the expanded mesh (the 11-node beam has 44 nodes).
`*NODE FILE, OUTPUT=2D` gives the original nodes (see `plate_cantilever_static_2d`); `.dat` displacements always use original numbers.

### Success vs failure

* Success: exit code **0** and stdout contains `Job finished`.
* Fatal: exit code **201**, stdout has ` *ERROR ...` lines, e.g. ` *ERROR in calinput: at least one fatal` / `CalculiX stops.`; a missing deck gives ` *ERROR in readinput: cannot open file <name>.inp`. A `.sta`/`.cvg`/empty `.dat` may still exist.
* An unknown keyword is only a warning (`*WARNING in calinput. Card image cannot be interpreted:`), so the run can succeed while ignoring input. Always show warnings.

### Keyword notes and quirks

| MYSTRAN card | CalculiX equivalent used | Note |
|---|---|---|
| `CBAR`/`PBAR` | `B31` + `*BEAM SECTION, SECTION=RECT` (thickness 1, thickness 2, direction of axis 1) | section given by dimensions, not A/I/J |
| `CROD` | `T3D2` + `*SOLID SECTION` (area) | expansion adds local lateral modes that `CROD` does not have |
| `CQUAD4` / `CTRIA3` | `S4` / `S3`, solved as `S8R` / `S6` by default (see "Quadratic shells") | as modelled: very stiff in plate bending and twist on coarse meshes |
| `CHEXA` / `CTETRA` 10 | `C3D8` (locks in bending; `C3D8I` better) / `C3D10` | |
| `RBE2` | `*RIGID BODY, NSET=, REF NODE=, ROT NODE=` | ties all dependent DOFs; no per-component choice |
| `RBE3` | `DCOUP3D` element + `*DISTRIBUTING COUPLING` | translational, weighted nodes |
| `CONM2` | `*ELEMENT, TYPE=MASS` + `*MASS` | prints a harmless `no elastic constants were assigned to material MASS` warning |
| `CELAS2` | `SPRING1` + `*SPRING` (dof line, then stiffness) | grounded directly |
| `GRAV` / `PLOAD4` | `*DLOAD` `GRAV` / `P` | on these shells a negative `P` pushes toward -Z for counter-clockwise (+Z normal) elements |

Every card in the `mixed` case had an equivalent that ran.

* `*EL FILE, SECTION FORCES` (beams) is fatal unless `OUTPUT=2D` is set on `*NODE FILE` (see `beam_cantilever_secforc`). CalculiX has no general element force output like Nastran `ELFORCE`; rods and springs give no force table.
* **Reaction forces (`RF`) leave out distributed load applied to the constrained nodes themselves.** `mixed_static`: reactions 104.60 N + spring 0.67 N + 13.09 N of self-weight at the clamped nodes = 118.36 N, the model weight. Same effect in `plate_pressure` (306.25 N reported of 400 N applied). Do not compare the RF total with the applied load without correcting.
* `mixed_modes.dat` reports a total effective mass (19-87 t) far above the model mass (0.012 t). Cause unknown; do not use it as a check.

### Run time
0.05-0.2 s per case.

---

## Finding the executables

`sf-solve` looks at `SolverConfig::executable`, then `search_dirs`, then (`search_standard`, on)
`FEMOS_SOLVERS` (or, when that is not set, its earlier name `STRESSFIELD_SOLVERS`) and
`solvers` beside the running executable. `solvers` folders in parent folders
(`search_parents`) and `PATH` (`search_path`) are off unless asked for.

## Quadratic shells (CalculiX)

With `SolutionOptions::quadratic_shells` (unset means on; evidence in `BENCHMARKS.md`) the job solves a copy of
the model in which every 3- and 4-node shell has midside nodes (`sf_mesh::refine::to_quadratic`), written as
`S6` / `S8R`. Pressures stay per element, nodal loads on the corner nodes, and a degree of freedom held at both
ends of an edge is held at its midside too. Results come back on the original nodes: corner values, except that
midside reaction forces and moments go half to each end of their edge so that totals still balance. Lines
(`CBAR`, `CBEAM`, `CROD`) along a promoted edge join its corner nodes only; the job warns about them.

## Solution methods

What `crates/sf-solve` offers as options, and what was found out about the rest. Sources: the MYSTRAN 19.0.0 source
(github.com/MystranSolver/MYSTRANSolver, tag `19.0.0`: `PARAMS.f90`, `BD_PARAM.F90`, `BD_EIGR.f90`, `LINK3.f90`,
`LINK4.f90`) and the CalculiX 2.24 manual (https://www.dhondt.de/ccx_2.24.pdf, section 2 and `*STATIC`, `*FREQUENCY`,
`*BUCKLE`). Every "runs" below was run with the executables in `solvers\`. With nothing chosen the deck and the run are
as before, except that CalculiX is given `CCX_NPROC_EQUATION_SOLVER=1` (see "threads").

### MYSTRAN 19.0.0

| Choice (`SolutionOptions`) | Written as | Verdict |
|---|---|---|
| `equation_solver = "sparse"` | `PARAM,SOLLIB,SPARSE` (SuperLU, the default) | runs |
| `equation_solver = "banded"` | `PARAM,SOLLIB,BANDED` (LAPACK) | runs: static, modes, buckling; same results |
| `eigen_method = "LANCZOS"` | `EIGRL` (default) | runs: modes, buckling |
| `eigen_method = "MGIV"` | `EIGR,id,MGIV` | runs: modes, buckling (buckling factor 0.3% from Lanczos on the plate). Dense matrices: small models only |
| `eigen_method = "GIV"` | `EIGR,id,GIV` | runs for modes only when every free DOF has mass (solids). Shell and bar models stop with `*ERROR 989 ... MLL`, buckling likewise |
| `eigen_method = "INV"` | `EIGR,id,INV` | runs: modes, buckling; finds only the lowest root |
| `extra: SPARSTOR = SYM` | `PARAM,SPARSTOR,SYM` | **not offered**: stops the sparse solver ("Code not written for sparse SuperLU decomp"), crashes modes and fails buckling even with banded; banded statics runs but was slower (21 s against 14 s) |
| `threads` | `PARAM,SLU_NTHR` | **needs another build**: the parameter is inside `#ifdef USE_SUPERLU_MT` and is not in the released executable |
| `mass = Coupled` | none | **not in MYSTRAN**: no coupled-mass parameter in 19.0.0 |
| `extra` | any other `PARAM,name,value` | written as given; a `PARAM` on the analysis wins |

`EIGR` is used for buckling through `sf_nastran::write_bdf_solution`.

### CalculiX 2.24 (`ccx_i4_static.exe`)

| Choice | Written as / set as | Verdict |
|---|---|---|
| `equation_solver = "spooles"` | `SOLVER=SPOOLES` (the default) | runs |
| `equation_solver = "iterative-scaling"` | `SOLVER=ITERATIVE SCALING` | runs: static, nonlinear static, heat. On `*FREQUENCY` CalculiX warns and uses SPOOLES |
| `equation_solver = "iterative-cholesky"` | `SOLVER=ITERATIVE CHOLESKY` | as above; on the solid block it was slower than the other two |
| `equation_solver = "pardiso"` | `SOLVER=PARDISO` | **needs another build**: `*ERROR in linstatic: the PARDISO library is not linked` |
| `equation_solver = "pastix"` | `SOLVER=PASTIX` | **needs another build**: `the PASTIX library is not linked` |
| `threads = n` | `OMP_NUM_THREADS`, `CCX_NPROC_STIFFNESS`, `CCX_NPROC_RESULTS` = n | runs (assembly and stress recovery) |
| more than one SPOOLES thread | `CCX_NPROC_EQUATION_SOLVER` | **do not use with this build**, see below |
| eigenvalue method | none | Lanczos (ARPACK) only |
| `mass = Lumped` | none | not available in frequency steps |
| `extra` | environment variables | set as given, except that `CCX_NPROC_EQUATION_SOLVER` stays 1 (below) |
| `quadratic_shells` | a converted copy of the model | runs; default on |
| `allow_multithreaded_spooles` | `CCX_NPROC_EQUATION_SOLVER` | off by default; known to give wrong results |

**Multithreaded SPOOLES returns wrong results in this build.** With `CCX_NPROC_EQUATION_SOLVER=4` (which
`OMP_NUM_THREADS` alone also implies) a 208-node static block gave wrong displacements, some of the wrong sign, in several
of 251 runs, each of them ending with exit code 0 and `Job finished`. With `CCX_NPROC_EQUATION_SOLVER=1` and 8 threads elsewhere,
600 of 600 runs agreed; `CCX_NPROC_STIFFNESS=4` or `CCX_NPROC_RESULTS=4` alone gave 250 of 250 runs that agreed. The
runner therefore sets `CCX_NPROC_EQUATION_SOLVER=1` after the user's configuration and `extra`, so that it wins.
Only the named option "Allow multithreaded SPOOLES (known to give wrong results on the bundled build)"
(`SolutionOptions::allow_multithreaded_spooles`) lifts it: then the value the user gave is used, else the chosen
thread count. Without the option, pre-flight reports an **error** when `extra` or the solver configuration sets
another value. `job.json` records the environment the run was given. It is the only multithreaded part that shortens the solve (measured before this was
found, 45 600-node block: statics 36 s at 1 thread, 20 s at 4, 29 s at 8, 36 s at 16; six modes 49, 33, 24, 57 s).

Also seen once or twice and not reproduced: a run with `SOLVER=ITERATIVE SCALING` and several threads that stopped
making progress when started from Git Bash with output redirected to a file (9 runs through the job runner all finished).
A time limit (`SolverConfig::timeout_seconds`) covers this.

### Measured run times

Solid block 100 x 20 x 20, refined to 100 x 16 x 16 `CHEXA` / `C3D8I`: 29 189 nodes, about 86 000 DOF. Whole job
(deck written, solver run, results read), one run each, on a PC that was also compiling, so read differences under about
20% as noise. "Difference" is the largest deviation of any displacement or frequency from the default run, relative to
the largest value. To repeat: `cargo test -p sf-solve --test solution -- --ignored --nocapture`.

| Solver | Analysis | Method | Seconds | Difference |
|---|---|---|---|---|
| CalculiX | static | default (SPOOLES) | 20.9 | - |
| CalculiX | static | iterative, scaling | 19.9 | 8e-8 |
| CalculiX | static | iterative, Cholesky | 34.6 | 3e-6 |
| CalculiX | static | 2 / 4 / 8 / 16 threads | 19.9 / 20.1 / 31.1 / 27.4 | < 1e-10 |
| CalculiX | 6 modes | default | 46.5 | - |
| CalculiX | 6 modes | 2 / 4 / 8 / 16 threads | 43.7 / 45.0 / 44.7 / 44.2 | 0 |
| MYSTRAN | static | default (SuperLU) | 145.7 | - |
| MYSTRAN | static | sparse | 149.7 | 0 |
| MYSTRAN | static | banded | 130.6 | 8e-11 |
| MYSTRAN | 6 modes | default (SuperLU, Lanczos) | 163.5 | - |
| MYSTRAN | 6 modes | sparse | 154.7 | 0 |
| MYSTRAN | 6 modes | banded | 150.1 | 0 |
| MYSTRAN | 6 modes | inverse power (lowest mode only) | 164.6 | 0 |

No option gave a large gain on these builds: threads do little while the factorisation stays on one thread, and the
iterative solver with diagonal scaling takes about as long as SPOOLES on this mesh. On MYSTRAN, banded was about 10%
faster than sparse, within the noise; most of its time is in assembly and output, not in the solver.

## Analysis types: what each bundled solver runs

Established by running minimal decks with the bundled builds (2026-12-23), not from memory. "ran" means the deck
solved and the result was checked; "refused" quotes the program.

| Analysis | MYSTRAN 19.0.0 | CalculiX 2.24 | Offered |
|---|---|---|---|
| Linear static | ran (SOL 101) | ran (`*STATIC`) | both |
| Normal modes | ran (SOL 103) | ran (`*FREQUENCY`) | both |
| Linear buckling | ran (SOL 105; solids disagree, see BENCHMARKS) | ran (`*BUCKLE`) | both |
| Prestressed modes | accepted `STATSUB` and ignored it: frequencies unchanged by the preload | ran (`*STATIC`, then `*STEP, PERTURBATION` / `*FREQUENCY`) | CalculiX |
| Thermal stress (temperatures as load) | ran (`TEMPD`, SOL 101) | ran | both |
| Nonlinear static, geometric | refused: SOL 106, "Processing terminated", 1 error | ran (`*STEP, NLGEOM`) | CalculiX |
| Nonlinear static, plasticity | refused as above | ran (`*PLASTIC`) | CalculiX |
| Contact | not attempted: no nonlinear solution | ran (`*CONTACT PAIR`, surface to surface) | not modelled; extra deck lines only |
| Heat transfer, steady | refused: `*ERROR 999: INCORRECT SOLUTION IN EXEC CONTROL. SHOULD BE 1, 3 or 31` (SOL 153) | ran (`*HEAT TRANSFER, STEADY STATE`, `*FILM`, `*CFLUX`, `*DFLUX`) | CalculiX, NASTRAN-95 |
| Heat transfer, transient | refused (SOL 159, same text) | ran (`*HEAT TRANSFER`, `*AMPLITUDE`) | CalculiX, NASTRAN-95 |
| Radiation to ambient; heat loads on shells | refused (no heat solution) | ran (`*RADIATE`, `*FILM`, `*DFLUX`) | CalculiX; NASTRAN-95 steady only |
| Film coefficient against temperature | refused (no heat solution) | ran by repeated steady solutions | CalculiX, steady only |
| Modal damping tabled against frequency | refused (no dynamic solution) | ran (`*MODAL DAMPING` per mode) | CalculiX, NASTRAN-95 (one table for every mode) |
| Coupled temperature-displacement | not attempted: no heat solution | ran | not offered |
| Frequency response, modal | refused (SOL 111) | ran (`*STEADY STATE DYNAMICS` after `*FREQUENCY, STORAGE=YES`) | CalculiX, NASTRAN-95 |
| Frequency response, direct | refused (SOL 108) | refused: `parameter not recognized: DIRECT`, then `cannot open eigenvalue file` | NASTRAN-95 |
| Transient response, modal | refused (SOL 112) | ran (`*MODAL DYNAMIC`) | CalculiX, NASTRAN-95 |
| Transient response, direct | refused (SOL 109, 129) | ran (`*DYNAMIC`) | CalculiX, NASTRAN-95 |
| Response spectrum | not attempted: only SOL 101, 103, 105 and 1, 3, 31 are accepted | refused: `Card image cannot be interpreted: *RESPONSESPECTRUM` | neither |
| Complex modes | refused (SOL 107, 110) | ran (`*COMPLEX FREQUENCY, CORIOLIS`) | not written or read by FEMOS |

NASTRAN-95's share of these rows is under [NASTRAN-95](#dynamics-and-heat-transfer); it also runs static, modes and
buckling analyses, and none of the others.

Things that matter for the decks:

* CalculiX prints `*ERROR` for some failures and still ends with exit code 0 and `Job finished`; a run with an
  `*ERROR` line is therefore reported as failed.
* ARPACK fails ("too many eigenvalues requested") on a model with very few free degrees of freedom.
* Modal Rayleigh damping is `*MODAL DAMPING, RAYLEIGH` with the line `,,alpha,beta`; direct solutions take
  `*DAMPING, ALPHA=, BETA=` of the material, which springs and point masses do not have.
* Structural damping G (modal solutions only) has no keyword of its own here: it is added to every
  mode's ratio as G/2 in `*MODAL DAMPING`, which is exact at each resonance and not away from it.
  Modal damping tabled against frequency (a ratio, Q or G, TABDMP1) is turned into one `*MODAL DAMPING` line per mode
  at that mode's frequency, which a modes run finds first.
* Radiation is `*RADIATE` with `*PHYSICAL CONSTANTS` (Stefan-Boltzmann constant and absolute zero in model units);
  shell faces are `F1`/`F2`, `R1`/`R2`, `S1`/`S2` (bottom, top). `*FILM` has no table against temperature, so FEMOS
  repeats a steady solution; a transient one is refused.
* `*AMPLITUDE` is piecewise linear only; a function with a logarithmic axis is written as 32 straight
  pieces per segment.
* The steady state `.frd` holds `DISP` and `DISPI` (real, imaginary) and the `.dat` two tables per frequency.
* No unit conversion is made: heat analyses need one consistent set (N, mm, t, s: k in mW/(mm K), cp in
  mm2/(s2 K), film coefficient in mW/(mm2 K), flux in mW/mm2).

## Gmsh (mesher and CAD import)

Obtained on 2026-12-23 from the Gmsh project's own site (no other source).

| File | URL | Bytes | SHA256 |
|---|---|---|---|
| `gmsh-5.0.0-Windows64.zip` | https://gmsh.info/bin/Windows/gmsh-5.0.0-Windows64.zip | 44,935,303 | `4e6736340f574497f443704a580425a03613108f22ed5ad2649decb360d9044c` |
| `solvers\gmsh\gmsh.exe` (from the zip) | | 100,242,432 | `f527a04f397bd0667553f3c99efab9f34dc51fa32dffcaaafaa77afadfa099ca` |
| `solvers\gmsh\LICENSE.txt` (from the zip) | | 19,676 | `ceba51be320a6ac4c246b85fe9aca6a21bbd8a170bff30bfc7499eeaf481a44d` |

`gmsh --version` prints `5.0.0` (on stderr). `gmsh -info`: built 2026-12-17 on gmsh.info, Windows64, OpenCASCADE 8.0.1,
with HXT, MMG, Netgen and Blossom. `CREDITS.txt`, `README.txt`, `CHANGELOG.txt` and `licenses\` are kept beside the exe.

**Licence.** GNU GPL version 2 or later, with an exception allowing it to be combined with Netgen, METIS,
OpenCASCADE and others (`LICENSE.txt`). FEMOS runs `gmsh.exe` as a separate program: it writes `.geo` scripts,
passes command-line options and reads MSH files. It never links Gmsh, loads it as a library or contains its code, so
FEMOS's own licence is unaffected. **For the installer:** ship the official binary unmodified, with `LICENSE.txt`,
`CREDITS.txt` and `licenses\`, and offer the corresponding source: https://gmsh.info/src/gmsh-5.0.0-source.tgz. Keep a
copy of that archive with each release, so the offer does not depend on the site (not downloaded yet).

### Invocation

    # working directory = the job folder
    gmsh.exe model.geo -2 -o mesh.msh -format msh41 -nopopup        # -3 for solid meshes; -nt N for threads

* stdin closed, no window; `GMSH_HOME` is set to the job folder so that the user's Gmsh option files play no part.
* Errors are lines starting `Error   :`, with exit code 1. Gmsh 5.0.0 writes MSH 4.2 unless `-format msh41` is given.
* **Never pass an option it does not know, and always pass `-nopopup` with `-2` or `-3`:** otherwise it may open its
  window and wait (`-help_fields` did).
* Observed hang: `Mesh.MeshSizeFromCurvature` beside a *flat* face written as a filled `Surface` never finishes.
  FEMOS writes flat patches as `Plane Surface`.
* CAD files are copied into the job folder as `input.<ext>`, so user paths never appear inside a script.
* Cancel, the time limit and closing FEMOS end the whole process tree (a Windows job object).
* Found as the solvers are: configured path, `--solvers` folders, `FEMOS_SOLVERS`, `solvers` beside the program
  (each also its `gmsh` subfolder); parent folders and `PATH` only when "also search" is on. A program not named by
  folder for the run is confirmed by the user before its first run.

---

## NASTRAN-95

**Built from NASA's source and run** (2026-12-23): `tools/build-nastran95.ps1` puts `nastran95.exe` in
`solvers\nastran95\` (static: only Windows' own DLLs). Build, patches and compiler settings:
`docs/NASTRAN95-BUILD.md`. The translator is `crates/sf-n95`, the runner `crates/sf-solve/src/nastran95.rs`.

### NASTRAN-95: the evidence behind the build

Until 2026-12-23 FEMOS showed an "experimental" badge on this solver, for three reasons: it is built from NASA's
1995 source with a numerical patch to the symmetric decomposition (patch 06); solid elements read about 14% too stiff
in bending; one NASA demonstration problem (d14011a) differs from NASA's listing. A bar was set for each reason.
All three are met, each by a check that anyone can run again, and the badge was removed. The status is data on the
solver's registry entry (`SolverDef::maturity`, `crates/sf-solve/src/nastran95.rs`); the badge and its reason now
mark a translator that has never been run against its program (Elmer).

**What patch 06 changes.** The symmetric decomposition (`SMC2RS`, `SMC2RD`, `SMC2CS`, `SMC2CD`) no longer reuses
the buffered rows of earlier columns: it reloads the buffer for every pivot column and indexes `LASROW` by buffer
slot, not by column number. With reuse, a column with no rows left kept a stale mark and its terms were subtracted
from later pivot columns.

The three points, the evidence for each and how it meets the bar.

**1. The patch changes NASA's numerics. Bar: the lead re-runs patched against unpatched on a sample of decks.**

* `tools\nastran95-compare.ps1` builds the program with and without patch 06, runs 27 demonstration problems
  (statics, modes, buckling, frequency, transient, heat) on both and compares each with NASA's listing:
  `powershell -NoProfile -ExecutionPolicy Bypass -File tools\nastran95-compare.ps1`. Exit 0 means the patched build is
  nowhere further from NASA.
* Result ([nastran95-patch06-evidence.md](nastran95-patch06-evidence.md)): 135 quantities; patched closer in 5, all of
  `d01011a`, unpatched closer in none, equal in 130.
* All 132 demonstration decks were also run with each build variant ([NASTRAN95-BUILD.md](NASTRAN95-BUILD.md),
  "Patch 06"): five decks differ from NASA by more than 0.1% without the patch, `d01011a` by up to 5% of a column's
  largest value; with it `d01011a` agrees and the other four are unchanged.
* The lead built both programs again from the source on 2026-12-23 and ran the script on them: the report was the
  same, byte for byte. Counted number by number, the two builds differ in 263 of 32,108 numbers, every one in
  `d01011a`; the patched build is closer to NASA in 215 of them and the unpatched in none.
* **Meets the bar.** What stays open: the evidence is NASA's own problems; no review of the patch by a second person
  has been made.

**2. `d14011a` differs from NASA's listing. Bar: checked against an independent solver or a hand value.**

* The whole plate, built without cyclic symmetry and solved as plain statics with the deck's own `CQUAD2` and
  `PLOAD2` cards and the same harmonics as the deck (`PARAM KMAX 2`), gives our numbers: `T3` 0.809870, 0.859171,
  0.921157 at theta 0, 60 and 90 degrees, r = 0.68, and 1.807006 at theta 60, r = 0.31
  (`crates/sf-solve/tests/nastran95_d14011a.rs`).
* NASA's listing gives 0.809870 on one side of the join at theta 60 and 0.865441 on the other (1.742529 and 1.819767
  at r = 0.31). A plate has one displacement there. Its two halves of segment 1 are also labelled the other way round
  from ours.
* MYSTRAN's solution of the whole plate (its own element) rises from theta 0 to theta 60 by 1.0665; ours 1.0609;
  NASA's two values 1.0000 and 1.0686. CalculiX's thin shell locks on this mesh (0.06 to 0.37 against 0.81) and
  decides nothing.
* A second check, written separately and run outside the test suite (`tools\nastran95-d14-check.ps1`, report
  [nastran95-d14011a-check.md](nastran95-d14011a-check.md)): with the deck unchanged our build satisfies every mirror
  and continuity condition of the problem to 1e-8 and NASA's listing breaks nine of ten; with all harmonics
  (`KMAX 3`) our cyclic run equals the whole plate to 1e-6.
* **Meets the bar.** Ours is right; why NASA's 1995 run differs is not known. Cyclic symmetry is not something FEMOS
  writes.

**3. The 8-node hexahedron is too stiff in bending. Bar: explained, or documented as a limit of the element.**

* FEMOS writes Hexa8 as `CIHEX1`, NASTRAN's linear isoparametric brick. It is fully integrated and has no option for
  reduced or selective shear integration: `PIHEX` offers only the number of points (2, 3, 4), and all three give the
  same tip deflection. NASA's manual says as much: the linear element is best for shear, the higher orders for bending
  (User's Manual Vol. II §1.3, `um/INTR.TXT`).
* The other 8-node choices, `CHEXA1` and `CHEXA2` (built from tetrahedra), are stiffer still, so no element choice is
  offered. 20-node bricks (`CIHEX2`, FEMOS's Hexa20) are accurate.
* Numbers and mesh needed: [BENCHMARKS.md](BENCHMARKS.md), "NASTRAN-95 bricks in bending". Within 2% of the closed
  form takes about 80 x 8 x 8 `CIHEX1` on the 100 x 20 x 20 cantilever, or 20 x 4 x 4 `CIHEX2`.
* The same study as one command, written separately (`tools\nastran95-brick-check.ps1`, report
  [nastran95-brick-check.md](nastran95-brick-check.md)): the gap of `CIHEX1` to `CIHEX2` falls from 12.57% to 3.25%
  to 0.36% as the element size is halved twice, and `CIHEX2` equals CalculiX C3D20 on the same mesh.
* **Meets the bar**: a property of the element (shear locking), documented.

### Source and licence

* https://github.com/nasa/NASTRAN-95 (the 1995 release of COSMIC NASTRAN), commit
  `65e29e9db7b21a02bb42e723afa74fa7635ed765`; downloaded as `master.zip`, 90,624,507 bytes, SHA256
  `3ac2560e376a147c188862ed1550ddc1cda07e09d68e5b7c87556ea653aee20e`. No GitHub releases, and NASA publishes no
  Windows binary. NASA's repository is to be archived on 2027-01-11 (its issue #25). Third-party builds are not used.
* Licence: **NASA Open Source Agreement, version 1.3** (`NASA Open Source Agreement-NASTRAN 95.doc`; Original Software
  LAR-16804-GS). A copy is in `fixtures\nastran95\` and beside the program. A redistributor of a **modified** build,
  which ours is, must (summary; the agreement itself governs):
  * distribute it under the same agreement, with a copy of the agreement in every copy;
  * if handing out more than source (a program), make the source freely available as well and tell every recipient
    how to get it (here: `nastran95-source-modified.zip` and `patches\` beside the program);
  * keep NASA's use-and-copy notice and show it prominently;
  * mark the changes as modifications, name who made them, keep a file describing each change and its date, and state
    that they consent to their use (`CHANGES.txt`);
  * not claim or imply NASA's endorsement; offer warranty or support only in its own name;
  * pass on the warranty disclaimer, the waiver of claims against the US Government and the indemnity;
  * observe US export law.
  Registration with NASA by e-mail is requested, and a modifier is asked to tell NASA how to get the modification
  (**the project owner's step; not done**). A larger work may contain it, the NASTRAN part staying under the
  agreement. Rights end if a breach is not cured within 30 days.

### Invocation

```
# working directory = the job folder; the console output is the listing (<job>.log)
nastran95.exe <job>.nas
```

* NASA's program reads the deck from standard input; the file argument is one of the patches.
* Environment (from NASA's `bin\nastran` and `mds\nastrn.f`): `RFDIR` (the `rf` folder; `rf` beside the program
  unless configured; the program takes at most 72 characters, so a longer folder is copied into the job folder and named `rf`), `DIRCTY=.`,
  `LOGNM=nastran.f03`, `DBMEM=12000000`, `OCMEM=2000000` (words), and `none` for `NPTPNM PLTNM DICTNM PUNCHNM OPTPNM
  FTN11`-`FTN21 SOF1`-`SOF10` (the program opens a file of that name; it is removed with the scratch files).
* Files: scratch `scr1`-`scr90`, log `nastran.f03`. Cancel ends the whole process tree.
* Success: the listing has `* * * END OF JOB * * *` and no `USER FATAL MESSAGE`, `SYSTEM FATAL MESSAGE` or
  `I/O SUBSYSTEM ERROR` (a crash of its file system still "ends" the job). The exit code is not used. The banner
  carries no version number, so results record none. Dates show `**` for the year.
* Without an executable, preflight says `NASA NASTRAN-95: executable not installed: see docs/NASTRAN95-BUILD.md`.

### Deck

`ID`, `APP DISPLACEMENT`, `SOL 1` (statics), `3` (normal modes) or `5` (buckling) (the dynamic and heat formats are
below), `TIME`, `CEND` (manual
`um\EXEC.TXT` §2.2); case control `um\CASE.TXT` §2.3; fixed 8-column bulk data `um\BULK.TXT` §2.4.

* `PARAM,AUTOSPC,1` is written unless the analysis sets it: NASTRAN-95 leaves it off.
* `MAXLINES = 99999999` is written: by default the program stops after 20,000 printed lines (message 3019).
* Modes: `EIGR` FEER (default), INV, DET, GIV, MGIV with `NORM` `MASS`; FEER takes F1 as a centre frequency and has no
  upper limit. Buckling: `EIGB` FEER only, one static subcase. Lanczos does not exist. Modes take one subcase.
* FEER checks its eigenvectors and vouches only for the first n (message 2399): the rest are dropped, with a warning
  that says how many. Ask for more modes than needed. On a model with a single dynamic degree of freedom FEER crashed
  (I/O subsystem error): choose INV or GIV for such toy models *(those were not tried)*.

### Capability matrix

"Run" means a solve on the built program, checked against a closed form (`crates/sf-solve/tests/nastran95.rs`) or
against the benchmark table (`docs/BENCHMARKS.md`, "NASTRAN-95").

| FEMOS | NASTRAN-95 card | State |
|---|---|---|
| Rod | `CROD` + `PROD` | run: displacement, axial stress and force |
| Bar | `CBAR` + `PBAR` | run: cantilever statics and modes, end moment |
| Spring | `CELAS1` + `PELAS`, or `CELAS2` | run: statics, modes |
| Mass | `CONM2` | run: modes, spin load |
| Tria3 | `CTRIA3` + `PSHELL` | run: membrane statics, mixed fixture |
| Quad4 | `CQUAD4` + `PSHELL` or `PCOMP` | run: plate statics, pressure, modes, buckling; composite displacements |
| Shear | `CSHEAR` + `PSHEAR` | run: statics |
| Tetra4 | `CTETRA` (names the material) | run: statics |
| Penta6 | `CWEDGE` (names the material) | run: statics |
| Hexa8 | `CIHEX1` + `PIHEX` | run: statics, pressure, modes, buckling; fully integrated, locks in bending |
| Hexa20 | `CIHEX2` + `PIHEX` (nodes reordered to its layered order) | run: end pressure |
| Rigid | `CRBE2` | run |
| Interp | `CRBE3` | run; the independent points and components must by themselves fix all six rigid motions, or the program stops with message 2038 (other Nastrans accept less) |
| Beam | refused: no `CBEAM` | use Bar (no taper, shear offsets or warping) |
| Bush | refused: no `CBUSH` | use one spring per direction |
| Tria6 | refused: only the membrane `CTRIM6` and the shell `CTRSHL`, different formulations not mapped | mesh with Tria3 |
| Quad8 | refused: none | mesh with Quad4 |
| Tetra10 | refused: none | mesh with Tetra4 (stiff) or hexahedra, or use MYSTRAN or CalculiX |
| Penta15 | refused: none | mesh with Penta6 |

| FEMOS | NASTRAN-95 | State |
|---|---|---|
| Coordinate systems, nodes | `CORD2R/C/S`, `GRID` | written; not run |
| Isotropic material | `MAT1` | run |
| 2-D orthotropic, anisotropic | `MAT8`, `MAT2`, on shells only | run through `PCOMP` (composite fixture) |
| 3-D orthotropic; solid material axes | refused | |
| Force, moment | `FORCE`, `MOMENT` | run |
| Pressure: shells | `PLOAD4` | run |
| Pressure: shear panels | `PLOAD2` | written; not run |
| Pressure: hexahedron face | `PLOAD3`, value negated | run: sign confirmed |
| Pressure: tetrahedron or wedge face | refused: no such card | apply nodal forces |
| Gravity, rotation, temperature (`TEMPD`) | `GRAV`, `RFORCE`, `TEMP`, `TEMPD` | run (`TEMP` per node not run) |
| Enforced displacement | `SPC` / `SPCD` (not together with gravity or in a combination) | run (static) |
| Constraints | `SPC1`, `SPC`, `MPC` | run |
| Frequency response and transient, direct and modal | rigid formats 8, 9, 11, 12 | run: see "Dynamics and heat transfer" |
| Heat transfer, steady and transient; film, radiation (steady), flux, sources | `APP HEAT` 1, 3, 9 | run |
| Nonlinear static, prestressed modes, response spectrum, complex modes | refused | |

Not written: strain and strain energy output; `TREF`/`GE` of `PCOMP`; `alpha` of rigid elements. Cards kept from an
imported deck are written only if they are fixed-format NASTRAN-95 cards; others are named in a warning.

### Dynamics and heat transfer

**The rigid formats**, from the manual NASA ships with the source (`um\EXEC.TXT` §2.2, executive control `SOL`; User's
Manual Vol. II, NASA SP-222(08), `NASTRAN Users Manual 2.pdf`):

| Rigid format | Analysis | Manual | FEMOS |
|---|---|---|---|
| `APP DISPLACEMENT`, 8 | direct frequency and random response | §2.8; case control p. 2.8-16, parameters p. 2.8-17 | frequency response, direct |
| 9 | direct transient response | §2.9; p. 2.9-15, 2.9-16 | transient, direct |
| 11 | modal frequency and random response | §2.11 | frequency response, modal |
| 12 | modal transient response | §2.12; p. 2.12-15 | transient, modal |
| `APP HEAT`, 1 | linear steady heat | §3.1; case control p. 3.1-11 | steady heat |
| 3 | nonlinear steady heat | §3.2; p. 3.2-6 | steady heat with radiation |
| 9 | transient heat | §3.3; p. 3.3-9, 3.3-11, case control p. 3.3-13 | transient heat |

The bulk data cards and their fields are in `um\BULK.TXT` §2.4.2; heat transfer is introduced in `um\INTR.TXT` §1.8.
FEMOS does not write random response, complex eigenvalues (7, 10), prestressed modes (13) or a response spectrum.

**What is written.** `crates/sf-n95/src/write/dynamic.rs`: `EIGR`, `FREQ`/`FREQ1`, `TSTEP`, `DAREA`, `TABLED1`,
`RLOAD1`/`TLOAD1`, `DLOAD`, `TABDMP1`, `TIC`, `PARAM G`, `W3`, `LMODES`. `write/heat.rs`: `MAT4`, `PHBDY`, `CHBDY`
(film and radiating surfaces), `QBDY1`, `QVOL`, `SLOAD`, `RADLST`/`RADMTX`, `PARAM SIGMA`, `TABS`, `TEMPD`/`TEMP`,
`SPC`; hexahedra of a heat analysis as `CHEXA2` (`CIHEX1`'s `PIHEX` wants a `MAT1` of the material's id, which the
program refuses beside a `MAT4`). The reader takes complex displacements (with magnitude and phase), time histories,
temperatures, heat flows and element fluxes. Element stresses of dynamic runs are not read.

**Refused, with a reason, before the run:** prestressed or nonlinear structural analyses; Rayleigh damping; a damping
table that does not cover all modes; non-zero enforced displacements in dynamics; initial velocity except in a direct
transient; loads other than forces and moments in dynamics; several transient subcases; radiation in a transient; film
functions; multipoint constraints in heat; elements other than rods, bars, 3- and 4-node shells and 4-, 6- and 8-node
solids in heat.

**What this proves.** FEMOS's dynamic and thermal definitions, translated to COSMIC NASTRAN's cards, are accepted by a
parser and solver that share no code with FEMOS, and give the closed-form answers
([BENCHMARKS.md](BENCHMARKS.md), "Dynamics and heat transfer through NASTRAN-95"). **What it does not.** It does not
show that the MSC/NX-style cards FEMOS writes into `.bdf` files (checked against FEMOS's own reader) are accepted by
MSC or NX. The forms differ:

| Subject | MSC/NX style | NASTRAN-95 |
|---|---|---|
| Eigenvalue extraction | `EIGRL` | none: `EIGR` with a `NORM` continuation |
| `TABDMP1` | `TYPE` field (`G`, `CRIT`, `Q`) | no `TYPE`: the values are structural damping g (a ratio becomes 2z, Q becomes 1/Q); each mode takes g/2 as viscous damping |
| `TABLED1` | `XAXIS`/`YAXIS` linear or log | linear only; extrapolates beyond the ends, so FEMOS repeats the end values |
| `RLOAD1` `TC`, `TD` | a number or a table | table ids only |
| `TLOAD1` | type field 5 | field 5 blank, field 6 is the table |
| Damping parameters | `ALPHA1`, `ALPHA2`; `W4` | no Rayleigh parameters; `G` in a transient needs `W3` |
| Modes kept in modal solutions | from the `METHOD` card | `PARAM LMODES` is also needed |
| Convection | `CHBDYE`/`CHBDYG`, `PCONV`, `CONV` | `CHBDY` with a type and grid points, ambient points on a continuation; the film coefficient is the `K` of a `MAT4` named by `PHBDY` |
| `MAT4` | `K`, `CP`, `RHO`, ... | `K`, `CP` only, `CP` per unit volume (rho c) |
| Heat flux load | `QBDY1`, `QBDY3`, `QHBDY` | `QBDY1` (no `QBDY3`) |
| Radiation | `RADM`, `RADBC`, `SPOINT` ambient | `RADLST`/`RADMTX` with a surface standing for the ambient, emissivity on `PHBDY`, `PARAM SIGMA`, `TABS` |
| Initial temperatures | `TEMPERATURE(INITIAL)` or `IC` | `IC = n` naming `TEMP`/`TEMPD`; nonlinear steady heat takes its first estimate from `TEMP(MATERIAL)` |
| Held temperatures | `SPC` with the value | rigid format 1: `SPC` value; 3: `SPC` marks the point, `TEMP(MATERIAL)` gives the value; 9: `SPC` holds zero only, so FEMOS shifts the temperature scale and holds other values with stiff springs |
| Parameters | free field | 8 columns: `5.67-11` |
| Case control | `ANALYSIS`, `THERMAL`, `FLUX` | `APP HEAT` in executive control; `THERMAL`, `SPCFORCES`, `ELFORCE` |

Limits found by running: the nonlinear heat solution diverges from a first estimate far above or below the answer
(FEMOS estimates it from the loads), and rigid format 3 finds `TEMP(MATERIAL)` only outside `SUBCASE`.

### Reading results

The printed listing is read: displacements, eigenvectors, applied loads, SPC forces, the real eigenvalue table; bar,
rod and spring forces and stresses; plate forces and fibre stresses (von Mises computed; first fibre line is Z1, taken
as Bot); membrane and shear panel stresses; `CHEXA`, `CTETRA`, `CWEDGE` and `CIHEX` (centre point) stresses. Not read,
with a warning: laminate ply stresses, shear panel forces and other tables. No punch or OUTPUT2 file is used. Mode
shapes exist only where the analysis asks for displacements.

Checked in the tests: `CQUAD4` and `CTRIA3` stresses of a square element are in element axes with x along the first
side; the `CTETRA` and `CWEDGE` stress rows. Not checked: the element axes of a skewed quadrilateral against
FEMOS's.
### NASA's demonstration problems

All 132 decks of `inp\` for which `demoout\` holds NASA's listing (Sun Solaris, May 1995) were run; `alt\` files were
copied beside each. 111 reach END OF JOB without a fatal message. The other 21 need files from an earlier run that
were not made: restarts (9), substructuring databases (10), an input tape (1); one has no bulk data (1). Numeric
tables of 107 decks were compared, 215,140 values; a difference is taken relative to the largest value of its column.
100 decks agree everywhere within 0.1%.

| Deck | Solution, elements | Compared | NASA | Ours | Worst of all values |
|---|---|---|---|---|---|
| d01011a | statics; rod, shear, membrane | largest displacement | -0.423794 | -0.423794 | 0.0% |
| d01021a | statics; `CTRIA2` | largest displacement | -4.090099e-4 | -4.090099e-4 | 0.0% |
| d01031a | statics; `CQDMEM` | largest displacement | 2.816095e-2 | 2.816095e-2 | 0.0% |
| d01081a | statics; `CHEXA1` | largest displacement | 1.059195e-4 | 1.059195e-4 | 0.0% |
| d01131a | statics; `CIHEX1` | largest displacement | 4.348077e-3 | 4.348077e-3 | 0.0% |
| d01161a | statics; rod, membrane | largest displacement | 1.548968e-2 | 1.548968e-2 | 0.0% |
| d03011a | modes; `CQUAD1` | frequency 1 (Hz) | 0.9055634 | 0.9055634 | 0.0% |
| d03081a | modes; bar, spring, mass, rigid | frequency 7 (Hz), first elastic | 2.987344 | 2.987344 | 0.0% |
| d05011a | buckling; `CTRIA1` | factor 1 | 0.9942567 | 0.9942567 | 0.0% |
| d05021a | buckling; `CTRSHL` | factor 1 | 17144.25 | 17144.24 | 0.003% |
| t01181a | statics; bar, spring, elbow | largest displacement | 5.612461 | 5.612461 | 0.0% |
| t01301a | statics; `CQUAD4` | largest displacement | 1.128044e-2 | 1.128044e-2 | 0.0% |
| t01321a | statics; `CTRIA3` | largest rotation | -3.372213e-3 | -3.372213e-3 | 0.0% |

The seven with a difference above 0.1%:

* `d14011a` (cyclic symmetry statics): NASA's listing gives two different displacements at a point where two segments
  join; the whole plate solved without cyclic symmetry gives ours ("NASTRAN-95: the evidence behind the build", point 2).
* `d12011a`: rows misaligned in the comparison (our listing has two more lines); lines compared by hand differ only in
  the last digits.
* `d02011a`: 29% on a constraint force of 0.003 where the reactions are 100 (round-off).
* `t09051a` 0.53% (complex eigenvectors), `d03031a` 0.29% (mode 7, a close pair), `d01071a` 0.18% (ring element
  forces), `t08031a` 0.11% (complex stresses).

`d03021a` crashed once (access violation) in the first of these runs and completed, with NASA's numbers, in every
repeat: not explained.

Of the decks of the dynamic and heat rigid formats, these are re-run by `tools\nastran95-compare.ps1` and agree with
NASA's listing to 0.01% of the column's largest value (`d12011a` bar stresses to 0.18%):

| Rigid format | Decks |
|---|---|
| frequency response | `d08011a` (8), `d11011a`, `d11021a` (11) |
| transient response | `d09011a`, `d09031a` (9), `d12011a` (12) |
| heat | `d01121a`, `t01191a`, `t01201a` (1), `d03051a`, `d03061a` (3), `d09041a` (9) |

These are NASA's decks, not FEMOS's: they check the build, while the benchmarks check FEMOS's writer and reader.

### NASA's decks through the Nastran importer

`fixtures\nastran95\*.n95`: `d03011a` imports nodes only (`CQUAD1`, `PQUAD1`, `CNGRNT`, `PLOTEL` unknown);
`d05011a` nodes only (`CTRIA1`, `PTRIA1`, `CNGRNT`, `SEQGP`); `t01181a` drops `CELBOW`/`PELBOW`; `t01301a` uses the
`=` repeat shorthand, not supported; `d01011a` fails on a blank inside a number (`10.4  +6`). The importer also writes
`SOL 1,0` in its NASTRAN-95 flavour and MSC-style solids and rigid elements: use `sf-n95`, not that flavour.

### URLs relied on

https://github.com/nasa/NASTRAN-95 (and `/issues`, GitHub API for releases),
https://github.com/Foadsf/NASTRAN-95 (and `/pull/6`), https://github.com/AeroDME/NASTRAN-95,
https://github.com/Avinyatech/cae-studio,
http://hillyuan.blogspot.com/2016/04/build-nasa-nstrain-95-in-windows-by.html,
https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-gcc-fortran, https://winlibs.com/,
https://api.github.com/repos/brechtsanders/winlibs_mingw/releases/tags/16.2.0posix-23.1.3-14.0.0-ucrt-r3

## Elmer (optional solver): run against Elmer 26.1

The translator (`crates/sf-elmer`, run by `crates/sf-solve/src/elmer.rs`) was written from the documentation on
2026-12-23 and carried an "experimental" badge until a real run reproduced a closed-form value for each analysis it
offers. That was done on 2026-12-31 with the official Windows build of Elmer 26.1
(`ElmerFEM-nogui-nompi-Windows-AMD64-rel26.1.zip`, compiled 2026-01-20; the program calls itself `Version: 9.0`):
`crates/sf-solve/tests/elmer_benchmarks.rs`, table in [BENCHMARKS.md](BENCHMARKS.md), "Elmer". The badge is off; to
put it back, set `maturity` in `crates/sf-solve/src/elmer.rs`. The tests skip, with a message, when no
`ElmerSolver.exe` is under `solvers/elmer` (CI has none, so CI does not repeat these runs).

What the first real runs found, all corrected:

* Control lines of an imported Nastran deck (`ECHO = UNSORT`) were appended to the input file, and ElmerSolver
  stopped at them ("Unknown input section name"). They are left out now, with a warning.
* Stresses arrive as six arrays `stress_xx` ... `stress_xz`, not as one array of six; the reader found none.
* `Lumped Mass Matrix = Logical True` stops the eigen solver ("Error with DNAUPD, info = -9999"), on a bar held to
  axial motion and on a plain cantilever alike, while the same files without the line run. The keyword is no longer
  written: the Analysis Manager shows the choice as not available, and an analysis that still asks for it gets the
  consistent mass and a warning. Why Elmer fails was not looked into.

### Where it comes from

Elmer is not in the package. The archive was downloaded from CSC's server on 2026-12-31: 129,530,276 bytes, SHA-256
`8ce866cc6ff16a842f01edc1dc56c9a801cdd758210ec02cf1353398e6839455` (CSC publishes none; this pins what was run here
and proves nothing about the file's origin). `tools/package/third-party.toml` records both but keeps the status
`pending`, because the list of files to unpack is not written: `fetch.ps1` fetches nothing and the installer shows
Elmer greyed. Until then the user unpacks the archive and sets `bin\ElmerSolver.exe` in Preferences > Solvers. The
archive holds one top folder with `bin`, `lib`, `share` and `stripped_gfortran`.

### Capability matrix

| Analysis | Elmer translator | State |
|---|---|---|
| Linear static, solids (Tetra4/10, Penta6/15, Hexa8/20) | `StressSolve` | run: exact on uniform tension in all six kinds; own weight |
| Normal modes, solids | `StressSolve`, `Eigen Analysis` | run: three axial modes of a bar, consistent mass; no lumped mass |
| Heat transfer, steady, solids | `HeatSolve` | run: exact with flux, film and nodal power; all six kinds with flux |
| Heat transfer, transient, solids | `HeatSolve`, BDF 2 | run: cooling through a weak film, 0.07% at two time constants |
| Shells, rods, bars, beams, springs, masses, rigid and interpolation elements | refused by the check | not translated |
| Buckling, prestressed modes, nonlinear, dynamic response | refused | not translated |
| Thermal stress, moments, rotational velocity, constraint equations, anisotropic materials | refused | not translated |
| More than one subcase | refused: one analysis per subcase | not translated |

Shells are refused because Elmer's `ShellSolver` (Models Manual, chapter 8) needs director data and a set-up of its
own, and nothing of it could be checked. Reaction forces are not read, so the equilibrium check reports "not checked".

### Keywords written, and where each was read

Documents: **SM** = ElmerSolver Manual, **MM** = Elmer Models Manual, both of 2026-01-20 (version 26.1), from
https://www.nic.funet.fi/pub/sci/physics/elmer/doc/ ; **src** = files of https://github.com/ElmerCSC/elmerfem,
branch `devel`, read on 2026-12-23.

| Written | Source |
|---|---|
| `mesh.header`, `mesh.nodes`, `mesh.elements`, `mesh.boundary` | SM appendix A.1 to A.4 |
| Element codes 504, 510, 706, 715, 808, 820, 303, 306, 404, 408 | SM appendix D |
| Node order of the volume elements (715 differs from Nastran in its midside order) | src `fem/src/elements.def` |
| `Header`: `Mesh DB` | SM 2.2 |
| `Header`: `Results Directory` | accepted by 26.1; the VTU files still went to the mesh folder |
| `Coordinate System`, `Coordinate Mapping`, `Simulation Type`, `Steady State Max Iterations`, `Output Intervals`, `Post File` | SM 2.2, 5.2; MM 1.3, 63.2 |
| `Max Output Level = 5` (for the eigenvalue lines) | src `EigenSolve.F90` prints them at level 4; keyword not looked up in SM |
| `Timestepping Method`, `BDF Order`, `Timestep Sizes`, `Timestep Intervals` | SM 6.3; MM 1.3 |
| `Body`, `Material`, `Body Force`, `Equation`, `Active Solvers`, `Solver`, `Initial Condition`, `Boundary Condition`, `Target Boundaries` | SM 2.2 |
| `Procedure = "StressSolve" "StressSolver"`, `Equation`, `Eigen Analysis`, `Eigen System Values`, `Calculate Stresses`, `Displace Mesh`, `Youngs Modulus`, `Poisson Ratio`, `Density`, `Stress Bodyforce i` (force per volume), `Force i`, `Displacement i` | MM 6.3 |
| `Variable = -dofs 3 "Displacement"` | SM 13 (`-dofs`); the name `Displacement` from MM 6.3 |
| `Eigen System Select` | SM 7.3 |
| `Procedure = "HeatSolve" "HeatSolver"`, `Variable = "Temperature"`, `Heat Conductivity`, `Heat Capacity`, `Temperature`, `Heat Flux BC`, `Heat Flux`, `Heat Transfer Coefficient`, `External Temperature` | MM 1.3 |
| `Linear System Solver = "Direct"`, `Linear System Direct Method = "Umfpack"` | SM 4.6 |
| `Lumped Mass Matrix` | SM 6.3 (listed for time integration). **No longer written**: it stops the eigen solver of 26.1 (see above) |
| `Steady State Convergence Tolerance` | SM 5.2; MM 1.3 |
| `Target Nodes` | SM 8.1 |
| `Displacement i Load`, `Temperature Load` | SM 12.1 |

### Loads and constraints

* **Nodal forces and point heat sources.** SM 12.1 sets a right-hand-side entry with `<variable> Load`, given "as
  the Dirichlet conditions" are; SM 8.1 sets conditions on single nodes with `Target Nodes`. The translator combines
  the two: `Displacement 3 Load = Real F` in a boundary condition with `Target Nodes`. SM shows the `Load` form in a
  `Body Force` section; with `Target Nodes` it gave the exact displacement and temperature in 26.1 (nodal forces
  on a bar in tension, nodal power on a conducting bar).
* `Target Nodes` refers to Elmer's node numbering; nodes are written as 1..N in the order of their FEMOS ids.
* **Pressure** is written as traction components `Force 1..3` along the inward face normal computed by FEMOS, so
  it does not depend on Elmer's sign of `Normal Force`.
* **Gravity** is a body force per volume, `density x acceleration`, per body.
* Prescribed temperatures (constraint dof 1 or nodal temperature loads) are `Temperature = Real T` on `Target Nodes`.

### Running and reading results

| Item | Source |
|---|---|
| `ElmerSolver <job>.sif`, `--version` | src `ElmerSolver.F90` |
| Success: `Elmer Solver: ALL DONE` in the console output | src `ElmerSolver.F90` |
| Error lines starting `ERROR::` | seen from 26.1 |
| `ELMER_HOME` set to the parent of `bin` | without it 26.1 prints "Caught LUA error" lines (it looks where it was built) and still ends; with it the runs are clean |
| Output `case_t0001.vtu`, ..., in the job folder or the mesh folder | src `VtuOutputSolver.F90` (naming); 26.1 writes into the mesh folder |
| Mode arrays named `<field> EigenMode<n>` | src `VtuOutputSolver.F90`; read from 26.1 |
| Field names `displacement`, `vonmises`, `stress_xx` ... `stress_xz`, `temperature` | as written by 26.1 (one array of six named `stress` is also taken) |
| Eigenvalue lines `EigenSolve: n: real imaginary`; frequency = sqrt(value) / 2 pi | src `EigenSolve.F90` |

The VTU reader takes ASCII, inline base64 and appended (raw or base64) arrays, each plain or zlib compressed, with
32 or 64 bit headers; all forms are tested on small hand-made files (`crates/sf-elmer/tests/vtu.rs`). Elmer's own
writer was read to produce raw appended data.

## OpenRadioss / OpenCourant (optional solver): explicit dynamics, run against OpenCourant

The translator (`crates/sf-radioss`, run by `crates/sf-solve/src/radioss.rs`) was written on 2026-12-31 against the
OpenCourant Windows release (build of 2026-10-11; see [OPTIONAL-SOLVERS.md](OPTIONAL-SOLVERS.md), "Run here") and
every card it writes was run: `crates/sf-solve/tests/radioss_benchmarks.rs`, table in
[BENCHMARKS.md](BENCHMARKS.md), "OpenRadioss / OpenCourant". The tests skip, with a message, when no Starter is under
`solvers/openradioss` (CI has none, so CI does not repeat these runs). An existing OpenRadioss should take the same
files; none was at hand to try.

It runs FEMOS's **direct transient analysis by explicit integration**: the time step of the analysis is the interval
between the states that are kept, the number of steps their count; the solver chooses its own (much smaller) stable
step. There is no separate analysis type.

### Capability matrix

| Item | State |
|---|---|
| Elements | 8-node brick (`/BRICK`, fully integrated, Isolid 14), 4-node and 10-node tetrahedron (`/TETRA4`, `/TETRA10`), 4-node and 3-node shell (`/SHELL`, QEPH; `/SH3N`, DKT18) of a plain plate property: one material, bending ratio 1, no offset, no corner thicknesses, no non-structural mass. 6- and 8-node shells, laminates, wedges, 20-node bricks, bars, springs, masses and rigid elements are refused |
| Material | isotropic with density: elastic (`/MAT/LAW1`), or, when the analysis has plasticity switched on and the material has a yield curve, elastic-plastic with isotropic hardening along that curve (`/MAT/LAW36`), held at its last stress beyond its last point. With plasticity off the curves are left out with a warning. No density is refused (no mass, no explicit solution). No strain-rate effect, no kinematic hardening, no failure |
| Constraints | zero translations in basic directions, and zero rotations of shell nodes (`/BCS`); a node with an output coordinate system only if all three of a kind are held. Rotations of nodes that only solids use are left out. Non-zero prescribed displacements and constraint equations are refused |
| Loads | forces on nodes and moments on shell nodes (`/CLOAD`), pressure on solid faces and on shells (`/SURF/SEG` + `/PLOAD`), gravity (`/GRAV`), each following the time function of its load set (`/FUNCT`) or constant from time zero. Moments on nodes of solids only, thermal loads, rotational velocity and pressure with a direction vector are refused |
| Initial state | one initial velocity for all nodes that are not fully held (`/INIVEL/TRA`) |
| Damping | Rayleigh, C = alpha M + beta K (`/DAMP`). Damping ratios and structural damping are not applied, with a warning |
| Results | at each kept state: displacement and velocity of the nodes, and the rotation of the nodes of shells; reaction forces (and reaction moments on shell nodes) when constraint forces are asked for; when stresses are asked for, one value an element: for solids von Mises stress and the six components in the basic system; for shells, on the top surface (the side of the normal) and the bottom one, the components x, y and xy in the element coordinate system, the two principal values and von Mises; with plasticity on, the equivalent plastic strain of solids and of the two surfaces of shells; when strains are asked for, the strain components the same way (basic system for solids, element coordinate system on the two surfaces for shells, with the two principal values), the shear being the tensor shear, half the engineering one. No stress or strain at the middle surface of shells, no values at nodes, no time-history file reading |
| Linearity | none: the solver follows the deformed shape, whatever the analysis says. A pull stiffens a shell against bending as in a large-displacement analysis (shown by a benchmark), and pressure follows the face. Results agree with a linear solver only while displacements and rotations are small and stresses are far below what would buckle or stiffen the part |
| Not modelled | contact, failure and erosion, rate-dependent materials, rigid bodies, time-step control (mass scaling), several subcases in one run |

### Keywords written, and how each was confirmed

The cards of `/CLOAD`, `/PLOAD`, `/GRAV` and `/DAMP` follow the format descriptions that ship with the solver
(`hm_cfg_files/config/CFG/radioss*/LOADS`, `DAMP`); the others were written from the Radioss input format as
remembered. All are fixed format 2022: fields of 10 characters, numbers of 20.

| Card | Confirmed by |
|---|---|
| `/BEGIN` with `kg m s` as input and as work units | a deck without units is refused (error 574, "UNIT NOT DEFINED"). The same system twice converts nothing, so the numbers stay in the model's own consistent units |
| `/MAT/LAW1` (rho; E, nu) | settled tension: displacement and contraction |
| `/MAT/LAW36` (rho; E, nu; one function, no smoothing, isotropic hardening; blank line; function id; scale 1; strain rate 0) with `/FUNCT` of yield stress against plastic strain and one added point that holds the last stress. Layout in `hm_cfg_files/config/CFG/radioss2017/MAT/matl36_plas_tab.cfg` | bar pulled past yield, held and let go: strain under the load, contraction at half the plastic strain, plastic strain kept |
| `/PROP/SHELL` of a shell that may yield: N 5 points through the thickness, Ithick 2 (thickness kept, small strain as the solids; with Ithick 1 the strip stretched 0.7 % more), Iplas 1 (return to the yield surface by iteration) | strip pulled past yield in its plane |
| Engine `/ANIM/ELEM/EPSP` (read as `3DELEM_Plastic_Strain`), `/ANIM/SHELL/EPSP/UPPER` and `/LOWER` (read as `2DELEM_Plastic_Strain_Upper`, `_Lower`) | the same bar and strip; a strip pulled and bent yields on the top surface only |
| `/PROP/SOLID`: Isolid 14 for bricks, Ismstr 1 (small strain), q_a = q_b = 1e-20 | the default bulk viscosity (1.1, 0.05) took 3.7% off the reflected wave of the stopped bar; switched off it is 0.9%. A value of 0 means the default |
| `/BRICK`, `/TETRA4`; `/TETRA10` with the id on a line of its own and the ten nodes on the next, midside nodes in Nastran's order | settled tension in each kind. Ten nodes on two lines after the id gave error 489 (negative sub-volume) |
| `/BCS` with `/GRNOD/NODE`, one group per combination of held directions | every case |
| `/CLOAD`, one per direction and value | settled tension by forces |
| `/PLOAD` on `/SURF/SEG`, the corner nodes of the face in FEMOS's order seen from outside; FEMOS pressure times -1 | settled tension by a negative pressure gives a positive displacement. The pressure follows the face: on the contracted area the force is lower by 2 nu sigma/E |
| `/PROP/SHELL`: Ishell 24 (QEPH), Ismstr 1, Ish3n 30 (DKT18); Dn = 1e-20 (numerical damping off, as the bulk viscosity of the solids); N 0 (global integration through the thickness), Istrain 1, thickness, shear factor. Layout of format 2020 in `hm_cfg_files/config/CFG/radioss2020/PROP/prop_p1_shell.cfg` | strip in tension and in bending, both element kinds |
| `/SHELL` (id, four nodes), `/SH3N` (id, three nodes) | the same |
| `/BCS` with the rotations in the second triple (`111 111`) | clamped strip |
| `/CLOAD` with `XX`, `YY`, `ZZ` for moments | strip under a moment on its end: the deflection has the sign and size of beam theory |
| `/PLOAD` on shells: the element's nodes as the segment, FEMOS pressure times +1 | strip under pressure: a positive pressure moves it along its normal |
| Starter `/IOFLAG` with Idrot 1, Engine `/ANIM/VECT/DROT` (read as `Rotational_DOF`); without Idrot the Engine warns and writes none | strip under a moment: the rotation of its end |
| Engine `/ANIM/VECT/MREAC` (read as `Reaction_Moments`) | the same strip: the moment at its root |
| Engine `/ANIM/SHELL/TENS/STRESS/UPPER` and `/LOWER` (read as `2DELEM_Stress_(upper)`, `(lower)`: xx, xy, yy in the first two rows). Upper is the side of the normal. The axes are the solver's own, not the element coordinate system: two directions of the element (the first two sides of a triangle from its first node; the lines joining the middles of opposite sides of a quadrilateral), made perpendicular evenly about the line that halves their angle. The reader turns the stress into the element coordinate system | found on a strip turned by 30 degrees; confirmed on a skewed mesh in even tension, where every component of every element is within 0.0015 % |
| `2DELEM_Von_Mises` is not read: in a strip both pulled and bent it held the value of the pull alone. Von Mises of each surface is worked out from its components | |
| Engine `/ANIM/BRICK/TENS/STRAIN` (read as `3DELEM_Strain`, basic system), `/ANIM/SHELL/TENS/STRAIN/UPPER` and `/LOWER` (read as `2DELEM_Strain_(upper)`, `(lower)`, in the solver's axes like the stresses). The shear is the tensor shear | bar turned by 30 degrees: xy is eps sin cos, not twice that; skewed shells in tension and the bent strip, every component of every element |
| `/GRAV` on all nodes, one per direction | settled own weight |
| `/FUNCT`: the function's points, with a point added on each side | Radioss extends a curve along its end slopes where FEMOS holds the end values; seen in the ramp of the settled cases |
| `/INIVEL/TRA` | stopped bar |
| `/DAMP` (alpha, beta) | the settled cases |
| Engine: `/RUN/femos/1` with the end time, `/ANIM/DT`, `/ANIM/VECT/DISP`, `/ANIM/VECT/VEL`, `/TFILE`, `/PRINT/-100` | every case |
| Engine: `/ANIM/VECT/FREAC` (read as `Reaction_Forces`, the force of the support on the model) | settled tension: the reactions along x add up to minus the load |
| Engine: `/ANIM/ELEM/VONM`, `/ANIM/BRICK/TENS/STRESS` (read as `3DELEM_Von_Mises` and the symmetric tensor `3DELEM_Stress`, for tetrahedra too) | the bar turned by 30 degrees: the components are those of the basic system |

Card fields the 2022 format does not have (the function type of `/CLOAD` and `/PLOAD`, added in 2023) draw "WARNING
ID 100214, unsupported field exists" when written as 0; they are left blank.

### Running and reading results

| Item | Seen |
|---|---|
| Three programs, one after the other: `starter -i femos_0000.rad -np 1`, `engine -i femos_0001.rad`, then `anim_to_vtk femosA###` once for each state, its output kept as `femosA###.vtk` | the job runner asks the solver for the next program after each one that ends with exit code 0 (`Solver::next_program`) |
| The Starter takes its input only as `<root>_0000.rad` | `-i job.rad` gives "WRONG RADIOSS INPUT FILE NAME". The deck is `<job>.rad` in the job folder and is copied to `femos_0000.rad` just before the run, so an edited deck is what runs |
| Engine and converter are found beside the Starter, by the same name with `engine` or `anim_to_vtk` in place of `starter` | `exec\engine_win64.exe`, `exec\anim_to_vtk_win64.exe` |
| Environment: `OPENRADIOSS_PATH`, `OPENCOURANT_PATH`, `RAD_CFG_PATH`, `RAD_H3D_PATH`, the two `extlib` folders in front of `PATH`; `OMP_NUM_THREADS` (the thread choice, default 1), `KMP_STACKSIZE = 400m` | which of them are needed was not separated |
| Success: each of Starter and Engine prints `NORMAL TERMINATION`; the Starter prints `TERMINATION WITH WARNING` instead when it has warnings | lines with `ERROR` fail the run, `WARNING ID` lines are shown |
| A state is written at the first cycle at or after each multiple of the interval; where the run ends, in some runs and not in others | the Engine is run half an interval past the end, so the last state asked for exists; a state at that later end is dropped by the reader. The time shown for a state is the one its file carries, not the multiple |
| The converter writes legacy ASCII VTK: the time in a `TIME` field, `NODE_ID` and `ELEMENT_ID` arrays, `Displacement` vectors, element scalars | numbers have six digits, which bounds what a comparison can show |

A run that keeps many states starts the converter as many times (about 0.05 s each here). Not tried: a run from the
program's own window, models of a size where the Starter's domain decomposition matters, more than one thread.

## Code_Aster (optional solver): written, not yet run

FEMOS shows an "experimental" badge on Code_Aster wherever it is offered or named, with the reason that the
translator was written from the version 14 manuals and has not been run against the program. The badge goes when a
real run reproduces a closed-form value for each analysis it offers.

The translator (`crates/sf-aster`, run by `crates/sf-solve/src/aster.rs`) was written from the documentation on
2026-12-23. **No Code_Aster executable was available, so nothing here has been run.** Treat every row and every
keyword as untested.

**The command documents read are those of version 14** (the official French manuals, mirrored at
https://ericca.uqtr.ca/fr14.4/man_u/ ), while the current Windows installer is 17.4. Every keyword is therefore
**unverified on 17.x**. In particular, later versions are believed to have renamed `ORIE_PEAU_3D` of `MODI_MAILLAGE`,
which solid models with a pressure, heat flux or film use (unverified).

### Where it comes from

Code_Aster is not bundled and not downloaded: the user installs it (see [OPTIONAL-SOLVERS.md](OPTIONAL-SOLVERS.md)).
FEMOS looks for `run_aster.bat` in the solver folders and then in the installer's default,
`%LOCALAPPDATA%\code_aster\bin\run_aster.bat`; another installation is pointed at by setting its `bin\run_aster.bat`
in Preferences > Solvers. Code_Aster has no unit system: the model's numbers must be consistent.

### Capability matrix

| Analysis | Commands | State |
|---|---|---|
| Linear static: solids, shells, bars, beams, rods | `MECA_STATIQUE`, `CALC_CHAMP` | written, not yet run |
| Normal modes: the same | `CALC_MATR_ELEM`, `NUME_DDL`, `ASSE_MATRICE`, `CALC_MODES` | written, not yet run |
| Linear buckling, solid models only | `MECA_STATIQUE`, `CREA_CHAMP`, `RIGI_GEOM`, `CALC_MODES` | written, not yet run |
| Steady heat conduction, solid models only | `THER_LINEAIRE` | written, not yet run |
| Buckling or heat with shells or beams | refused | geometric stiffness not confirmed; thermal shells not translated |
| Transient, nonlinear, dynamic response, prestressed modes | refused | not translated |
| Tria6, Quad8 shells | refused | `COQUE_3D` needs elements with a centre node |
| Shear panels, springs, bushes, point masses, rigid and interpolation elements | refused | not translated |
| Laminates, anisotropic materials, shell offsets and tapers, beam offsets, pins and tapers | refused | not translated |
| Constraint equations, thermal stress, rotational velocity, radiation, nodal heat sources, `PARAM,WTMASS` | refused | not translated |
| More than one subcase | refused: one analysis per subcase | not translated |

Read back: displacements and rotations, reactions (statics), frequencies and mode shapes, buckling factors and shapes,
temperatures. **No stresses, strains or element forces are read**, and there is no grid point force balance.

| Element | Mesh keyword | Modelling (the first is the default) | Data |
|---|---|---|---|
| Tetra4/10, Penta6/15, Hexa8 | `TETRA4`/`TETRA10`, `PENTA6`/`PENTA15`, `HEXA8` | `3D` | |
| Hexa20 | `HEXA20` | `3D`, `3D_SI` | |
| Tria3, Quad4 | `TRIA3`, `QUAD4` | `DKT`, `DST`, `Q4GG` | `COQUE`: `EPAIS` |
| Bar, Beam | `SEG2` | `POU_D_E`, `POU_D_T` | `POUTRE`: `A`, `IY`, `IZ`, `JX`; `ORIENTATION`: `VECT_Y` |
| Rod | `SEG2` | `BARRE` (no torsion) | `BARRE`: `A` |

The node order of the solids is FEMOS's (Nastran) order, unchanged: the figures of U3.01.00 show the same numbering.
The beam's local y is FEMOS's plane 1, so `IZ` = I1, `IY` = I2, and for `POU_D_T` `AY` = 1/K1, `AZ` = 1/K2 (U4.42.01
defines `AY` as the area divided by the sheared area).

Choices: element modellings (Analysis Manager, *Element formulation*); equation solver `MUMPS` (default), `MULT_FRONT`, `LDLT`,
`GCPC`; eigenvalue method `SORENSEN` (default), `TRI_DIAG`, `JACOBI`, `QZ`; lumped mass; processors; and the solver
settings `time_limit` (s), `memory_limit` (MB) and `coef_rigi_drz`. The number of modes and the frequency band are
those of the analysis. Lines of the analysis's extra text go into the command file unchanged, before `FIN()`; lines
marked as Nastran executive, case or model control are left out with a warning.

### Commands and keywords written, and where each was read

The numbers are Code_Aster user documents. The study is three files: `<job>.export` (the deck), `study.comm` and
`study.mail`; a run adds `study.mess` and `study.resu`.

| Written | Document |
|---|---|
| Mesh file: `TITRE`, `COOR_3D`, element blocks `SEG2` ... `HEXA20`, `GROUP_MA`, `GROUP_NO`, `FINSF`, `FIN`; 80 columns, names of at most 8 characters | U3.01.00 |
| Element blocks `TRIA6`, `QUAD8` (faces of loaded quadratic solids): order of the middle nodes | U3.01.00 names the blocks; the order is **unverified** |
| `DEBUT()` | U4.11.01 |
| `FIN()` | U4.11.02 |
| `LIRE_MAILLAGE(UNITE=, FORMAT='ASTER')` | U4.21.01 |
| `MODI_MAILLAGE(reuse=, MAILLAGE=, ORIE_PEAU_3D=_F(GROUP_MA=))` | U4.23.04 |
| `AFFE_MODELE(MAILLAGE=, AFFE=_F(GROUP_MA=, PHENOMENE='MECANIQUE'/'THERMIQUE', MODELISATION=))` | U4.41.01 |
| `AFFE_CARA_ELEM(MODELE=, COQUE=_F(GROUP_MA=, EPAIS=, COEF_RIGI_DRZ=), POUTRE=_F(SECTION='GENERALE', CARA=, VALE=), BARRE=_F(...), ORIENTATION=_F(CARA='VECT_Y', VALE=))` | U4.42.01 |
| `DEFI_MATERIAU(ELAS=_F(E=, NU=, RHO=))`, `DEFI_MATERIAU(THER=_F(LAMBDA=))` | U4.43.01 |
| `AFFE_MATERIAU(MAILLAGE=, AFFE=_F(GROUP_MA=, MATER=))` | U4.43.03 |
| `AFFE_CHAR_MECA(MODELE=, DDL_IMPO=_F(GROUP_NO=, DX=...DRZ=), FORCE_NODALE=_F(GROUP_NO=, FX=...MZ=), PESANTEUR=_F(GRAVITE=, DIRECTION=))` | U4.44.01 |
| `PRES_REP=_F(GROUP_MA=, PRES=)`, positive against the outward normal; `FORCE_COQUE=_F(GROUP_MA=, PRES=)`, positive against the element normal, so written with the sign changed | U4.44.01 |
| `AFFE_CHAR_THER(MODELE=, TEMP_IMPO=_F(GROUP_NO=, TEMP=), FLUX_REP=_F(GROUP_MA=, FLUN=), ECHANGE=_F(GROUP_MA=, COEF_H=, TEMP_EXT=), SOURCE=_F(GROUP_MA=, SOUR=))` | U4.44.02 |
| `SOLVEUR=_F(METHODE=)` | U4.50.01 |
| `MECA_STATIQUE(MODELE=, CHAM_MATER=, CARA_ELEM=, EXCIT=_F(CHARGE=), SOLVEUR=)` | U4.51.01 |
| `CALC_MODES(TYPE_RESU=, MATR_RIGI=, MATR_MASS=/MATR_RIGI_GEOM=, OPTION='PLUS_PETITE'/'BANDE', CALC_FREQ=_F(NMAX_FREQ=, FREQ=), CALC_CHAR_CRIT=_F(NMAX_CHAR_CRIT=), SOLVEUR_MODAL=_F(METHODE=), SOLVEUR=)` | U4.52.02 |
| `THER_LINEAIRE(MODELE=, CHAM_MATER=, EXCIT=, SOLVEUR=)`, steady because no increment is given | U4.54.01 |
| `CALC_MATR_ELEM(OPTION='RIGI_MECA'/'MASS_MECA'/'MASS_MECA_DIAG'/'RIGI_GEOM', ..., SIEF_ELGA=)` | U4.61.01 |
| `NUME_DDL(MATR_RIGI=)` | U4.61.11 |
| `ASSE_MATRICE(MATR_ELEM=, NUME_DDL=)` | U4.61.22 |
| `CREA_CHAMP(TYPE_CHAM='ELGA_SIEF_R', OPERATION='EXTR', RESULTAT=, NOM_CHAM='SIEF_ELGA', INST=0.0)` | U4.72.04; the instant of a static result is **unverified** |
| `CALC_CHAMP(reuse=, RESULTAT=, FORCE='REAC_NODA')` | U4.81.04 |
| `IMPR_RESU(FORMAT='RESULTAT', UNITE=8, MODELE=, RESU=_F(RESULTAT=, NOM_CHAM=, GROUP_NO=, TOUT_ORDRE='OUI'))` | U4.91.01 |
| `.export`: `F comm`/`mail` `... D 1`/`D 20`, `F mess`/`resu` `... R 6`/`R 8`, `P time_limit`, `P memory_limit`, `P ncpus`; `run_aster <job>.export` | U1.04.00 and the `run_aster` page of the developer guide |

### Reading results

| Item | Source |
|---|---|
| Heading `CHAMP AUX NOEUDS DE NOM SYMBOLIQUE <field>`, `NUMERO D'ORDRE`, column line `NOEUD ...`, one row per node | U1.05.00 section 4, U4.91.01 |
| `NUME_MODE`, `FREQ` on the heading lines of a mode | U4.91.01 |
| Rows and column lines that wrap; `CHAR_CRIT` on the heading of a buckling mode | **unverified** |
| Buckling factor = minus `CHAR_CRIT` | **unverified** |
| Messages `<A>` (alarm), `<S>` (exception), `<F>` (fatal) | U1.04.00, U4.11.01; their layout is **unverified** |
| Success: exit code 0 and no `<S>` or `<F>` | **unverified** |
| Version from the header line `Version x.y.z du <date>` | U1.05.00 |
| `run_aster --version` for the version check of Preferences | **unverified** |

The listing tests (`crates/sf-aster/tests/listing.rs`) use listings made by hand from that layout: Code_Aster wrote
none of them. U4.91.01 says the layout of this format is not fixed.

## Grid point force balance (freebody)

* **MYSTRAN 19.0.0**: `GPFORCE = ALL` is written when *Grid point forces* is ticked. The table
  `GRID POINT FORCE BALANCE` of the F06 is read: per grid, the applied, SPC and MPC force and what each element puts on
  the grid. Verified on the fixture outputs (`crates/sf-f06/tests/fixtures.rs`).
* **CalculiX 2.24**: nothing is read. It writes reaction forces (`RF`) and, on request, total forces over a surface
  (`*SECTION PRINT`, which FEMOS neither writes nor reads; it can be added as extra deck lines and read in the
  `.dat` file), but no per-element grid balance.
* **NASTRAN-95** and **Elmer**: not requested and not read.
