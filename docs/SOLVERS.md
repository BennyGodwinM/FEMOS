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
& "C:\Users\benny\Claude Code\Stressfield\solvers\mystran\mystran-19.0.0-windows-x86_64.exe" case.bdf > case.stdout.txt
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
& "C:\Users\benny\Claude Code\Stressfield\solvers\calculix\ccx_i4_static.exe" -i case > case.stdout.txt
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
`STRESSFIELD_SOLVERS` and `solvers` beside the running executable. `solvers` folders in parent folders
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
OpenCASCADE and others (`LICENSE.txt`). Stressfield runs `gmsh.exe` as a separate program: it writes `.geo` scripts,
passes command-line options and reads MSH files. It never links Gmsh, loads it as a library or contains its code, so
Stressfield's own licence is unaffected. **For the installer:** ship the official binary unmodified, with `LICENSE.txt`,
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
  Stressfield writes flat patches as `Plane Surface`.
* CAD files are copied into the job folder as `input.<ext>`, so user paths never appear inside a script.
* Cancel, the time limit and closing Stressfield end the whole process tree (a Windows job object).
* Found as the solvers are: configured path, `--solvers` folders, `STRESSFIELD_SOLVERS`, `solvers` beside the program
  (each also its `gmsh` subfolder); parent folders and `PATH` only when "also search" is on. A program not named by
  folder for the run is confirmed by the user before its first run.
