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
cd "C:\Users\benny\Claude Code\Stressfield"
powershell -ExecutionPolicy Bypass -File tools\build-nastran95.ps1 -Gfortran <folder>\bin\gfortran.exe -BuildDir <folder without spaces> -RunDemos
```

The script installs and downloads nothing and changes `PATH` only in its own process. It checks the compiler and the
archive's hash, unpacks into `-BuildDir` (default `%TEMP%\stressfield-n95-build`; no spaces allowed there, the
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
| 06 symmetric decomposition | `mis/smc2rs.f`, `smc2rd.f`, `smc2cs.f`, `smc2cd.f` | **Wrong answers**: about 1% in the static displacements of `d01011a`. See below. |

### Patch 06

The decomposition NASA added after the 1995 listings (`SMCOMP`) keeps the rows of earlier columns in a circular buffer
and reuses them for the next column. That reuse gives wrong values: with it, `d01011a` differs from NASA's listing by
about 1%; with the old method (`DIAG 44`) or with the buffer reloaded for every column the numbers are NASA's to the
last printed digit. The patch always reloads (NASA's own path for a column with no overlap) and clears the row marker
by buffer slot instead of column number. The exact faulty branch of the reuse logic was not isolated. The cost is more
copying in the decomposition; it was not timed against the unpatched program.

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
