# Releasing FEMOS

Nothing is released automatically. The **Release** workflow builds everything and,
if asked, leaves a **draft** that only a person can publish.

## What the workflow makes

| File | Contents |
|---|---|
| `FEMOS-<v>-setup.exe` | installer (Inno Setup) |
| `FEMOS-<v>-win64.zip` | portable folder: program, solvers, Gmsh, examples, licences |
| `FEMOS-<v>.cdx.json` | CycloneDX 1.5 bill of materials |
| `build-info.json` | version, commit, date, compiler, target, features, program hash |
| `THIRD-PARTY-NOTICES.txt` | licences and source offer |
| source archives | CalculiX and Gmsh, only when a draft is made |
| `SHA256SUMS.txt` | hashes of all of the above |

## Procedure

1. **Version.** Set `[workspace.package] version` in `Cargo.toml`, build once so
   that `Cargo.lock` follows, and add the entry to `CHANGELOG.md`. Merge to `main`.
2. **Checks before the run** (all must hold):
   - CI is green on that commit, both jobs.
   - The benchmarks of `docs/BENCHMARKS.md` were re-run on a PC with the solvers
     (CI has none) and agree.
   - Click-through of the real window with a real mouse: menus, docking, 3D
     view, file dialogs, import, analyse on both solvers, mesh with Gmsh.
   - `tools\package\portable.ps1` runs locally and the packaged program opens.
3. **Dry run.** Actions > Release > Run workflow, version as above,
   `create_draft_release` unticked. Download the artifact; install it on a clean
   Windows account; try per-user and per-machine, the file association, and
   removal.
4. **Draft.** Run again with `create_draft_release` ticked (`main` only). The run
   refuses if the version differs from `Cargo.toml`, if a release or draft of
   that tag exists, or if a download, source-archive or Inno Setup hash is
   missing from `tools/package/third-party.toml`.
5. **Publish** by hand on the Releases page, after reading the draft: keep
   "pre-release" ticked for early builds, check the attached files against
   `SHA256SUMS.txt`, and have the decisions below answered. Publishing creates
   the tag.

To withdraw a bad release, mark it in its notes and publish a higher version; do
not replace files of a published release.

## The privacy search

`tools\package\check-privacy.ps1` searches every file of the package, zip
entries included, for the build machine's profile and workspace folders and for
any `\Users\<name>\` path, as ASCII and UTF-16. `portable.ps1` and the workflow
stop when it finds one. A file published by its maker and checked against its
recorded hash (MYSTRAN) may hold the maker's own paths; it is listed, not failed.

## NASTRAN-95 in the workflow

Left out unless *build_nastran95* is ticked. The step then fetches NASA's
source archive, checks it against the manifest and runs
`tools\build-nastran95.ps1`, which installs nothing: **the runner must have an
x86_64 MinGW-w64 gfortran, version 10 or later, on its PATH**. Whether
`windows-latest` has one has not been tried. If it was asked for and cannot be
built, the run fails. The draft's notes say whether NASTRAN-95 is included. A
package made on a PC with `solvers\nastran95` built includes it with NASA's
agreement, the modified source, patches and change log.

## Release notes

The notes of the draft are a template in the workflow. Keep its two statements:
whether NASTRAN-95 is included, and that MYSTRAN's published executable is
shipped unmodified and contains its publisher's own build paths.

## Moving the Rust toolchain

`rust-toolchain.toml` pins the exact version; CI and the release workflow read it
from there. To move: change `channel` there, `rust_version` in
`tools/package/third-party.toml` (`tools\package\test.ps1` compares them), and
the versions quoted in `docs/QUALITY.md`; then run the four checks of
`docs/QUALITY.md` before merging. `rustup` fetches a newly pinned version the
first time `cargo` runs; `RUSTUP_TOOLCHAIN` overrides the file for one shell.

## Before the first draft can be made

- Record the SHA-256 of `ccx_2.24.src.tar.bz2` and `gmsh-5.0.0-source.tgz`:
  download each from the address in the manifest, check the size, run
  `Get-FileHash`, and put the value in `sha256`. Confirm that the CalculiX source
  is the one the Windows build was made from (the server dates it after the
  build).

## Decisions that are the owner's

1. **GPL programs.** CalculiX (GPL-2.0) and Gmsh (GPL-2.0-or-later with a linking
   exception) are shipped unmodified, run as separate programs, with their
   licence texts, a source offer and the source archives attached to the release.
   Is that position accepted? CalculiX's Windows build also comes from a third
   party (Rafal Brzegowy) through the official site and has SPOOLES and ARPACK
   linked in; the official site publishes no checksum. This is not legal advice.
2. **NASTRAN-95** (NASA Open Source Agreement 1.3): distribute under that
   agreement with its notice and a change log, or leave it out. It is listed as
   pending until a build exists (`docs/NASTRAN95-BUILD.md`). NASA's repository is
   to be archived on 2027-01-11: keep the source.
3. **Code signing.** There is no certificate. Unsigned, Windows SmartScreen warns
   users and some companies block the installer. Needed: an OV or EV code
   signing certificate (or a cloud signing service) and its time stamp address.
   `tools\package\sign.ps1` signs the program and installer when
   `FEMOS_SIGN_PFX`, `_PASSWORD` and `_TIMESTAMP` are set (the earlier
   `STRESSFIELD_` names still work); the workflow does
   not set them yet. Store a certificate only as an Actions secret, never in the
   repository. The uninstaller would additionally need Inno's `SignTool`.
4. **Dependency licences**: the empty stand-in for `smartstring` (MPL-2.0), and
   the CC0 exception for `tiny-keccak` (both in the roadmap).
5. **Optional solvers.** None can be offered today:
   - OpenRadioss: the official repository is gone (404 on 2026-12-23; reported
     closed by Siemens in October 2026). Drop it, or choose a successor.
   - code_aster: no official Windows build was found.
   - Elmer: official Windows builds have neither version in their names nor
     published checksums. Hosting a verified copy would be needed.
   The roadmap's decision about these three needs revisiting.
6. **Update check**: off by default in the program. Keep it so.

## Deployment in a company

```
FEMOS-<v>-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /ALLUSERS
    /DIR="C:\Program Files\FEMOS" /COMPONENTS="core,mystran,calculix,gmsh"
    /TASKS="assocsfm" /LOG="C:\Temp\femos-setup.log"
```

`/CURRENTUSER` (the default) needs no administrator. Optional parts, when there
are any, also need `/ACCEPTLICENCES="id,..."`; setup ends with code 100 if one
could not be fetched or was not accepted. `unins000.exe /VERYSILENT` removes the
program and keeps user data; add `/DELETEUSERDATA` to remove settings, logs and
recovery files of the account running it. Defaults for all users go in
`femos.defaults.json` beside the program (for example
`{"update":{"check":false}}`); copy it there after setup.

Each user is asked once before FEMOS first runs a solver or Gmsh.

The installer's `AppId` is `{8487ACD6-50B5-4137-BA5D-E8087AB9AD22}`. It was
changed when the product was renamed from Stressfield, so setup treats FEMOS as
a new program and leaves an installed Stressfield in place.

## Working locally

```powershell
powershell -File tools\package\fetch.ps1       # solvers, verified (downloads)
powershell -File tools\package\portable.ps1    # build, assemble, zip
powershell -File tools\package\test.ps1        # checks of fetch and the manifest, no network
powershell -File tools\package\check-installer.ps1 -Package dist\package\FEMOS-<v>-win64
powershell -File tools\package\release-dryrun.ps1   # the workflow's steps, run here; publishes nothing
```

`installer.ps1` without `-Iscc` only writes the generated part of the installer
script. Reproducibility: see the head of `tools\package\build.ps1`.

## Not yet proven

The workflow, the installer script and the code signing path have never run.
Treat the first dry run as their test.
