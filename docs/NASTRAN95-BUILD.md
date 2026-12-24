# Building NASTRAN-95 for Windows

**Status: built on 2026-12-23 and in use** (`solvers\nastran95\`, git-ignored). What was checked against what is in
the NASTRAN-95 section of `docs\SOLVERS.md`.

## What is needed

| | |
|---|---|
| Source | NASA's `NASTRAN-95-master.zip`, commit `65e29e9db7b21a02bb42e723afa74fa7635ed765`, 90,624,507 bytes, SHA256 `3ac2560e376a147c188862ed1550ddc1cda07e09d68e5b7c87556ea653aee20e`, kept in `solvers\nastran95-src\`. NASA's repository is to be archived on 2027-01-11: keep the zip. |
| Compiler | x86_64 MinGW-w64 gfortran, GCC 10 or later. Built with WinLibs GCC 16.2.0 (`solvers\gcc\PROVENANCE.txt`). |

Only NASA's source is used: no community fork and no third-party binary.

## Steps

```powershell
cd <the FEMOS folder>
powershell -ExecutionPolicy Bypass -File tools\build-nastran95.ps1 -Gfortran <folder>\bin\gfortran.exe -BuildDir <folder without spaces> -RunDemos
```

The script installs and downloads nothing and changes `PATH` only in its own process. It checks the compiler and the
archive's hash, unpacks into `-BuildDir` (default `%TEMP%\femos-n95-build`; no spaces allowed there, the
compiler and the repository may have them), applies the patches, compiles `bd`, `mds` (without the utility `chkfil.f`)
and `mis` (1,843 files, about 10 minutes), links and installs. Do not run it while NASTRAN-95 is running: the last
step replaces the program.

## Changes to NASA's source

Each is a unified diff in `tools\nastran95-patches\`, applied strictly (a line that differs stops the build) and
listed with its reason in the installed `CHANGES.txt`.

| Patch | Files | Why |
|---|---|---|
| 01 deck argument | `mds/nastrn.f` | NASA's program reads the deck from standard input only; it may now be named by the first argument. |
| 02 rigid format path | `mds/rfopen.f`, `mds/nasopn.f` | 72 characters instead of 44, and `NASINFO` is found when the folder name has a space. |
| 03 `ETIME` | `mds/cputim.f`, `mds/nastim.f` | Does not compile: gfortran's subroutine needs the second argument. |
| 04 `LINK`, `RENAME` | `mis/endsys.f`, `mis/pexit.f`, `mis/sofut.f` | Does not compile: NASTRAN's own routines collide with gfortran intrinsics without `EXTERNAL`. |
| 05 missing routines | `mds/dummy.f` | Does not link: `Q8SHPD`, `T6SHPD`, `JACOBD` are not in NASA's release. Only `SHTRMD` calls them, which NASA's comment says is not used; they stop with a message. |
| 06 symmetric decomposition | `mis/smc2rs.f`, `smc2rd.f`, `smc2cs.f`, `smc2cd.f` | **Wrong answers** (a defect of NASA's): static displacements of `d01011a` off by up to 5%. See below. |

### Patch 06

The decomposition NASA added after the 1995 listings (`SMCOMP`, routines `SMC2RS`, `SMC2RD`, `SMC2CS`, `SMC2CD`)
keeps the rows of earlier columns in a circular buffer and reuses them for the next pivot column. **The defect is in
NASA's source**, not in the way it is compiled. `LASROW` says up to where each buffered column holds rows, and zero
means "skip it". A column whose last row lies above the current pivot is zero after a fresh load, but with reuse it
keeps its old mark; the buffer has moved past it, the mark then reads as "wrapped round", and terms of other columns
are subtracted from the pivot column. Separately, `LASROW(J)` is indexed by column number where the buffer slot is
meant, which runs past the array once `J` exceeds it.

The patch reloads the buffer for every column (NASA's own path for a column with no overlap) and indexes `LASROW` by
slot. The cost is more copying in the decomposition; it was not timed against the unpatched program.

How this was established (all 132 decks each time; 69 give result tables that could be compared):

| Build of the four routines | Differ from NASA by more than 0.1% |
|---|---|
| unpatched, the project's flags | `d01011a` (static displacements, up to 5% of a column's largest value), `d02011a`, `d03031a`, `d14011a`, `t13022a` |
| unpatched, `-g -fcheck=all -finit-local-zero` | the same, to the same digits; no run-time error |
| the same with `-finit-integer=-99999 -finit-real=snan -ffpe-trap=invalid,zero,overflow` | the same; nothing trapped |
| reuse kept, only "ended columns are zeroed" and the `LASROW` index corrected | all but `d01011a` |
| patch 06 | all but `d01011a` |

For the two checked builds, assumed-size stand-ins in the declarations (`ZI(10)`, `NAR(I3)`, `RTEMP(I3)`) were widened,
as `-fcheck=all` otherwise stops on them. Either correction alone was tried: the index one changes nothing, the ended
columns one removes the error. Another slip seen by reading (`DO 2524 I = IILROW1` should start at `IILROW`) does not
change these results and cannot be reached when every column is reloaded.

`tools\nastran95-compare.ps1` repeats a sample of this on demand: it builds with and without patch 06
(`build-nastran95.ps1 -SkipPatch '06-*'`), runs 27 demonstration problems on both and writes
`docs/nastran95-patch06-evidence.md`.

## Compiler and linker settings

* `-O0 -w -fallow-invalid-boz -fallow-argument-mismatch -fdec -fno-automatic -fno-strict-aliasing -fwrapv
  -fno-aggressive-loop-optimizations -ffp-contract=off -fno-sign-zero -fno-backtrace -ffpe-summary=none`. Do not add
  `-std=legacy`. Unoptimised on purpose: nothing higher was tried.
* `-static`: the program imports only Windows' own DLLs (`KERNEL32` and the Universal CRT); no `libgfortran`,
  `libquadmath`, `libgcc` or `winpthread`.
* `-Wl,--disable-dynamicbase,--disable-high-entropy-va,--image-base=0x400000`: `mds\mapfns.f` keeps a memory address
  divided by 4 in a default `INTEGER`, so the program is kept at a low fixed address.
* A gfortran in a folder with a space cannot link (`cannot find C:/.../default-manifest.o`): the script then passes a
  specs file that leaves the default manifest out, and changes nothing else.

## Installed

`solvers\nastran95\`: `nastran95.exe`, `rf\` (rigid formats), the NASA Open Source Agreement, `CHANGES.txt`,
`patches\`, `nastran95-source-modified.zip` and `PROVENANCE.txt` (date, commit, source hash, compiler, flags, patches,
run-time DLLs, size and SHA256 of the program). The program differs in hash from build to build (the build folder is
compiled into it).
