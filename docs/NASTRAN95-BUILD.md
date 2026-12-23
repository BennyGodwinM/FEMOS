# Building NASTRAN-95 for Windows

**Status: not built. Nothing here has been compiled or run.** This PC had no Fortran or C compiler when this was written
(2026-12-23). The recipe is `tools\build-nastran95.ps1`; only its refusal path and the text matches of its two source
changes have been exercised.

## Urgent: keep the source

[Issue #25](https://github.com/nasa/NASTRAN-95/issues) of NASA's repository (opened 2026-12-18) says it will be archived
on 2027-01-11. A copy is at `target\nastran95-src\NASTRAN-95-master.zip` (90,624,507 bytes, SHA256
`3ac2560e376a147c188862ed1550ddc1cda07e09d68e5b7c87556ea653aee20e`, commit `65e29e9db7b21a02bb42e723afa74fa7635ed765`).
`target\` is scratch space that `cargo clean` deletes: **copy the zip somewhere durable.**

## What the owner must approve

One compiler, downloaded by the owner. Neither choice is redistributed with Stressfield.

| | A. WinLibs, portable (recommended) | B. MSYS2 |
|---|---|---|
| Compiler | GCC 16.2.0 (MinGW-w64 14.0.0, UCRT), x86_64 posix-seh | `mingw-w64-ucrt-x86_64-gcc-fortran` 16.2.0-8 |
| Download | [winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64ucrt-14.0.0-r3.zip](https://github.com/brechtsanders/winlibs_mingw/releases/download/16.2.0posix-23.1.3-14.0.0-ucrt-r3/winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64ucrt-14.0.0-r3.zip), from <https://winlibs.com/> | MSYS2 installer from <https://www.msys2.org/>, then `pacman -S mingw-w64-ucrt-x86_64-gcc-fortran` |
| Size | 276,414,382 bytes zipped; unpacked size not checked | gfortran package 17.24 MB (40.18 MB installed), plus MSYS2 itself, `gcc` and libraries (not totalled) |
| Checksum | the `.zip.sha256` file beside the download | SHA256 `21ad488416cada1020e8b71dab227217a3a5f02d8e89b5503238c9ac50ab735f` ([package page](https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-gcc-fortran)) |
| Licence | GPL-3.0-or-later with the GCC Runtime Library Exception (GCC); other parts have their own | the same for GCC |
| Installs to | any folder it is unzipped to; no installer, no registry, no admin | `C:\msys64` (installer default) |

For A, the release notes do not name Fortran: check that `mingw64\bin\gfortran.exe` exists after unzipping (the script
stops if it does not). The exception is what allows the statically linked `nastran95.exe` to be redistributed.

The owner must also choose the source:

1. **NASA's source with two small changes** (what the script does). Cleanest licence story; may need more fixes before it
   gives right answers (see Risks).
2. **The source of a community fork** that already carries fixes ([Foadsf/NASTRAN-95](https://github.com/Foadsf/NASTRAN-95),
   NASA Open Source Agreement). Source only: its prebuilt Windows zips are third-party binaries and are not to be used.
   The script would need to be pointed at it and its patch checks revisited.

Recommendation: A, and source 1 first. The demonstration problems will show whether it is good enough; if not, decide on 2
with the differences in hand.

## Steps

```powershell
cd "C:\Users\benny\Claude Code\Stressfield"
powershell -ExecutionPolicy Bypass -File tools\build-nastran95.ps1 -Gfortran <folder>\bin\gfortran.exe -RunDemos
$env:N95_LISTINGS = "$env:TEMP\stressfield-n95-build\listings"
cargo test -p sf-n95 --test acceptance -- --ignored --nocapture
```

The script installs and downloads nothing. It checks the compiler (10 or later, x86_64 MinGW) and the archive's SHA256,
unpacks into `%TEMP%\stressfield-n95-build` (no spaces allowed), changes two files, compiles `bd`, `mds` (without the
utility `chkfil.f`) and `mis` (about 1,800 files; minutes), and links statically.

The two changes, also written to `CHANGES.txt`:

* `mds\nastrn.f`: the deck may be named by the first argument. NASA's program reads it from standard input, and the
  Stressfield runner gives solvers none. A standard-input option in `sf-solve`'s runner would make this change unnecessary.
* `mds\rfopen.f`: the rigid format folder path may be 72 characters instead of 44.

Compiler flags are those of the Foadsf CMake build:
`-O0 -w -fallow-invalid-boz -fallow-argument-mismatch -fdec -fno-automatic -fno-strict-aliasing -fwrapv
-fno-aggressive-loop-optimizations -ffp-contract=off -fno-sign-zero -fno-backtrace -ffpe-summary=none`, link `-static`.
Do not add `-std=legacy` (that project reports it breaks reading of the rigid formats: USER FATAL MESSAGE 8020).

## Expected output

`solvers\nastran95\`: `nastran95.exe`, `rf\` (rigid formats), the NASA licence, `CHANGES.txt`,
`nastran95-source-modified.zip` (the agreement requires source with a binary) and `BUILD-RECORD.txt`
(date, commit, compiler, flags, size, SHA256). Copy the record into the NASTRAN-95 section of `docs\SOLVERS.md`,
as for the other solvers.

Accept the build only if the five demonstration decks reach "END OF JOB" without a fatal message and the acceptance test
reports no difference (0.1% of each vector's largest value) from NASA's 1995 listings. Then run the Stressfield fixture
decks and compare with MYSTRAN and CalculiX before anyone relies on it.

## Risks

| Risk | Source |
|---|---|
| Fortran 66/77 dialect (Hollerith, BOZ, mismatched arguments): needs the permissive flags; some files may still not compile. | flags of [Foadsf](https://github.com/Foadsf/NASTRAN-95) and [AeroDME](https://github.com/AeroDME/NASTRAN-95) |
| Correct only unoptimised (`-O0`), so slow. | Foadsf CMakeLists |
| Word addressing assumes 32 bits: `mds\mapfns.f` puts an address divided by 4 into a default INTEGER. A 64-bit build may crash or misbehave. | NASA source; [Foadsf PR #6](https://github.com/Foadsf/NASTRAN-95/pull/6) notes a demonstration deck still crashing on 64-bit, while its README claims 122 of 132 demonstrations match |
| **Wrong answers without a crash:** about 1% error in static displacements from the symmetric decomposition (`SMC2RD`) until patched; other fixes cover XY plots, restarts after 1999, long file names. | Foadsf release notes |
| Open core is a fixed 14,000,000-word array; `OCMEM` may not exceed it. | `mds\nastrn.f` |
| Short internal file name buffers (about 45 characters): keep the program and job folders short. | [cae-studio backend notes](https://github.com/Avinyatech/cae-studio) |
| `SOL 1,0` ends in USER FATAL 8020 in at least one build. Stressfield writes `SOL 1`. | same |
| Another published recipe builds with MSYS2 after shrinking open core. | [hillyuan, 2016](http://hillyuan.blogspot.com/2016/04/build-nasa-nstrain-95-in-windows-by.html) |

A 32-bit (i686) MinGW build would avoid the word-size risk, if 64-bit fails; the script refuses one today.
