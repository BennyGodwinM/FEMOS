# Optional solvers: Code_Aster, OpenRadioss, Elmer

Checked on **2026-12-23**. Pages were read; no installer, archive or solver binary was downloaded or run.

**How statements are marked**

* `[Vn]` verified on 2026-12-23 at source *n* in "Sources" at the end. Most pages were read through a tool that returns a
  summary of the page, so re-read the source before relying on exact wording (especially licence terms).
* `[S]` seen only in a search-result summary, page not opened. **Not verified.**
* `[R]` recalled, not verified.
* `[A]` my assessment (effort, value, recommendation), not a fact about the project.

## Summary

| | Code_Aster | OpenRadioss | Elmer |
|---|---|---|---|
| Alive? | Yes [V1][V2] | **No. Shut down upstream** [V10][V11][V12][V15]; community fork **OpenCourant** is active [V16][V18] | Yes [V30][V31] |
| Licence | GPL-3.0 [V2] | AGPL-3.0, plus binary-only reader under an Altair limited-use notice [V17][V20] | Solver library LGPL-2.0; modules mostly GPL-2.1; ElmerGrid, ElmerGUI GPL-2.1 [V32] |
| Official native Windows x86-64 binary | Yes, `.msi` on the download site the project links to; no checksum [V4][V5] | **None from OpenRadioss.** The fork publishes a `.zip` with SHA-256 [V19] | Yes, on CSC's file server; no checksum [V33][V34] |
| Input / output | `.comm`, `.export`, `.mail` or MED mesh / `.resu` text or MED [V7], mesh and results `[S]` | `.rad` or LS-DYNA `.k` / `Annn`, `Tnn` binary, converters to VTK, CSV [V17][V22] | `.sif` + `mesh.*` files / VTU [V37], mesh `[S]` |
| Translator effort [A] | Large | Large | Medium |
| Recommendation [A] | Bring your own installation | Bring your own installation (OpenCourant); no fetch yet | Install-time download, hash pinned by us |

## Code_Aster

### Is it alive?

* Yes. https://code-aster.org is up, carries an EDF 2026 copyright and announces a user meeting on 2027-03-31; the site is
  created and hosted by Simvia [V1].
* Source: https://gitlab.com/codeaster/src [V2]. Newest commit on `main` 2026-12-23; newest tag `18.2.1` (2026-12-18); the
  tags `stable` and `17.6.0` point to the same commit (2026-12-11) [V3].
* The download site still lists **17.4** as "Stable" and 18.1 as unstable [V6], so packaged builds lag the source tags.

### Licence

* GPL-3.0 [V2]. The SALOME_MECA bundle carries "lgpl" in its Linux file name [V4a]; the licence of the bundle as a whole
  was not checked.
* [A] FEMOS would run it as a separate program and exchange files with it. Under the FSF's reading that is normally
  two separate programs, not one combined work [V40], so FEMOS stays MIT.
* [A][R] Sending the user to the publisher's own download adds no source obligation for us. Putting the binaries in our
  installer, or hosting a copy, does: we would have to pass on the licence and provide or offer the corresponding source
  for that exact build.

### Windows

* The project's site sends "Download" to https://open-simulation-center.org/fr/downloads/code_aster, published by
  SIMVIA [V1][V5]. EDF is described there as the developer of code_aster.
* 17.4 offers [V4]: `code_aster_17.4.0.msi` (stored as `code_aster_17.4.0_win64.msi`), 305 MB; a Debian 12 `.tar.gz`
  (975 MB); Docker `simvia/code_aster:17.4.0` (1.49 GB); Singularity `.sif` (1.42 GB).
* SALOME_MECA 2025 offers [V4a]: `SALOME-MECA-2025-win64.msi`, 1.43 GB, and a `.sif`, 5.34 GB.
* The pages have a column "Nuclear qualified version". In the 2025 SALOME_MECA data only the Linux `.sif` is flagged; no
  Windows package is [V4][V4a].
* **No checksum or signature** is shown on the download pages [V4][V4a].
* **No plain download URL.** The page data stores `s3://open-sim-center/...` and the site's script turns that into a
  download [V4]. I did not work out how, or whether an account is needed (the terms say "certain features" may need one
  [V5]). An installer should not depend on this.
* The installer puts code_aster in `%LOCALAPPDATA%\code_aster` by default; the launcher is `bin\run_aster.bat` [V7a].
  So a Windows user needs **neither WSL nor containers**: download the `.msi`, install it, point FEMOS at the folder.
* A merge request adding a native MSYS2 build to the main source tree was closed without merging on 2025-11-12, and it was
  sequential (no MPI) [V5a]. [A] The `.msi` therefore appears to be built outside EDF's main branch; how, and with what
  limits compared with Linux, is not documented in anything I read.
* Container route (Docker or Apptainer under WSL2) exists for users who want the Linux build [R]; realistic for a user,
  not for an installer component [A].

### Formats

| File | What | Source |
|---|---|---|
| `.export` | Study description: parameters and file list; run with `run_aster file.export` | [V7] |
| `.comm` | Command file (Python syntax [R]) | [V7] |
| `.mail` | ASCII mesh format (`COOR_3D`, one block per element type, `GROUP_MA`, `FINSF`) | [S] U3.01.00 (S1) |
| MED | Mesh and results; the usual format of `LIRE_MAILLAGE` and `IMPR_RESU`; built on HDF5 [R] | [S] U4.21.01, U7.05.21 (S2) |
| `.resu` | `IMPR_RESU FORMAT='RESULTAT'`: text listing of results; cannot be read back as a mesh | [S] U4.91.01 (S3) |

* [A] **HDF5 is avoidable**: write `.mail` for the mesh and ask for `RESULTAT` text results. Confirm both on a real
  installation before building on them. Reading MED would need a pure-Rust HDF5 reader; there is no C compiler on the
  build PC.

### What it adds, and effort

* [A][R] Strong nonlinear and contact mechanics, a large material-law library, fatigue and fracture post-processing, and
  civil-engineering elements and analyses (cables, concrete, soil, seismic). CalculiX already gives nonlinear statics,
  plasticity, contact, modal and transient dynamics and heat (see `SOLVERS.md`), so the gain for thin-walled aerospace
  work is depth rather than a new analysis class.
* Effort: **large** [A]. The main difficulty is semantic: every element needs a modelling assignment
  (`AFFE_MODELE`, `AFFE_CARA_ELEM`), beam and shell orientations follow different conventions, and `.comm` has to be
  generated per analysis type.

## OpenRadioss

### Is it alive?

**OpenRadioss, as a public open-source project, has been shut down.** The earlier "appears shut down" conclusion is
correct, although one failed request could not have shown it.

Evidence, by independent routes:

* https://www.openradioss.org/ and `/downloads/` answer 301 (moved permanently) to Siemens' page "The future of Radioss
  is Simcenter" [V10].
* That page announces the Simcenter Radioss R&D Program with a managed "Shared Source" environment for academic and
  industrial partners. It offers no download and does not name OpenRadioss or GitHub [V10].
* https://github.com/OpenRadioss still exists but has **no public repositories**; the API returns an empty list [V11].
  https://github.com/OpenRadioss/OpenRadioss answers 404 [V12].
* Siemens discontinued it on 2026-10-01 according to the fork [V16]; Wikipedia says public access to the repositories was
  removed in October 2026 [V15]. Phoronix reported the same [S] (S5).

What can and cannot be said: the repositories are **not renamed or moved** (there is no redirect) and it is **not a
temporary outage** (the site redirect is deliberate and permanent). From outside, GitHub gives the same 404 for a deleted
and a private repository, so **deleted or made private is undetermined**; press reports say deleted [S].

### The successor: OpenCourant

* A community fork, not a Siemens rename: https://github.com/OpenCourant/OpenCourant, an incubator project of the Rocky
  Enterprise Software Foundation, independent of Siemens and Altair [V16].
* Latest release `latest-20261011`, published 2026-10-11 [V19]; newest commits seen dated 2026-11-19 [V18].
* [A] It is under three months old. Activity is real; long-term upkeep is not yet proven.

### Licence

* Source: AGPL-3.0 [V17].
* The packages also contain `hm_reader` (and H3D) **in binary form only**, under an Altair limited-use notice that grants
  third parties permission "solely in connection with OpenRadioss software" [V20]. The fork redistributes them unmodified.
  [A] Whether that permission covers use with OpenCourant, or a third party pointing an installer at them, is a legal
  question I cannot answer. The fork is writing an open replacement reader [V21].
* The Windows package also ships Intel runtime files under the Intel Simplified Software License [V22a].
* [A] Running a user's installation as a separate program leaves FEMOS MIT [V40]. Redistributing the binaries would
  bring AGPL source obligations **and** the reader notice. AGPL's network clause matters only for a modified version
  offered over a network [R].

### Windows

* From OpenRadioss itself: **nothing any more**.
* From OpenCourant: https://github.com/OpenCourant/OpenCourant/releases [V19]
  * `OpenCourant_win64.zip`, 350,476,183 bytes, tag `latest-20261011`,
    SHA-256 `6d0ea8b43b68aa12f0a2787b339384a554978cbb65a5d3dbaf1e40598f02e7e6` (GitHub digest, also on
    https://opencourant.org/downloads/ [V22a]).
  * Naming: `OpenCourant_<platform>.zip`; tags `latest-YYYYMMDD`. No cryptographic signature of the files [V22a].
  * Contains Starter and Engine (single and double precision, SMP and Intel MPI), the converters and a launcher; set
    `OPENCOURANT_PATH`, `RAD_CFG_PATH`, `PATH`, `KMP_STACKSIZE` [V22a][V23]. No admin rights for single-node runs.

### Run here (2026-12-31)

The release above was downloaded (size and SHA-256 as published) and unpacked to `solvers/openradioss/OpenCourant`.
`tools/opencourant-smoke.ps1` writes a small deck, runs Starter, Engine and `th_to_csv` and compares with a closed
form; it passed on this PC. What that showed:

* Executables in `exec\`: `starter_win64.exe`, `engine_win64.exe` (and `_sp`, `_impi`, `_impi_sp`),
  `anim_to_vtk_win64.exe`, `th_to_csv_win64.exe`. So the converters have the names of the download page, not those
  of the fork's `Tools` README.
* `starter_win64.exe -version` prints "OpenCourant Starter", build date Oct 11 2026 and a reader id
  (`20260918_f907fe76`), but **no version number** with a dot, so FEMOS's probe reports the program as found without
  a version.
* Environment used: `OPENCOURANT_PATH`, `RAD_CFG_PATH = <home>\hm_cfg_files`, `RAD_H3D_PATH`, `KMP_STACKSIZE = 400m`,
  and `extlib\hm_reader\win64` and `extlib\intelOneAPI_runtime\win64` on `PATH`. Which of these are needed was not
  separated.
* `starter_win64.exe -i bar_0000.rad -np 1` wrote `bar_0000.out` and the restart `bar_0000_0001.rst`;
  `engine_win64.exe -i bar_0001.rad` wrote `bar_0001.out`, animation files `barA001`... and the time history
  `barT01`; `th_to_csv_win64.exe barT01` wrote `barT01.csv` (time, 23 global values, then the requested variables).
  Both programs end with `NORMAL TERMINATION` and exit code 0. The Starter took about 10 s on this small deck, the
  Engine 0.05 s.
* The deck: format 2022 keywords `/BEGIN`, `/MAT/LAW1`, `/PROP/SOLID` (Isolid 14), `/PART`, `/NODE`, `/BRICK`,
  `/GRNOD/NODE`, `/BCS`, `/INIVEL/TRA`, `/TH/NODE`; engine file `/RUN`, `/TFILE`, `/ANIM/DT`, `/ANIM/VECT/DISP`,
  `/PRINT`. Written from memory of the Radioss format and accepted without an error or warning.
* Result: a bar held at one end, started at 1000 mm/s, eight bricks: tip back through zero at 3.88314e-5 s against
  2 L/c = 3.86683e-5 (+0.42%); peak 1.84354e-2 mm against v0 L/c = 1.93342e-2 (-4.65%, the lumped mesh rounds the
  corner of the triangular wave).

Since the same day FEMOS has a translator (`crates/sf-radioss`): it runs the direct transient analysis on solids by
explicit integration and was checked against closed forms on this installation. What it writes, what it refuses
and what the runs showed is in [SOLVERS.md](SOLVERS.md), "OpenRadioss / OpenCourant"; the numbers are in
[BENCHMARKS.md](BENCHMARKS.md). Contact, failure and rate-dependent materials, the reason to want this solver, are
not modelled yet.

### Formats

* Input: `Name_0000.rad` (Starter), `Name_0001.rad` (Engine), ASCII [V22]; the Starter also reads LS-DYNA `.k`/`.key`
  directly, and `.inp` through the `inp2rad` converter [V17].
* Output: animation `NameA001`, ..., and time history `NameT01` (binary by default), listing `Name_0001.out` [V22]
  (Altair's Radioss documentation; [A] check the fork behaves the same).
* Converters `anim_to_vtk` and `th_to_csv` ship in the packages [V22a]. The fork's `Tools` repository README names them
  `anim_to_csv` and `th_to_nms` instead [V24], so check the file names in the package. No HDF5 needed [A].

### What it adds, and effort

* [A][R] Explicit dynamics for crash, impact, drop and bird strike, with element failure and large contact. Neither
  MYSTRAN nor CalculiX (as used here) does this in a practical way; it is the largest new capability of the three.
* Effort: **large** [A]. Writing `.rad` or LS-DYNA keywords is routine; the hard part is what FEMOS does not yet
  model: contact interfaces, rate-dependent materials and failure, initial velocities, time-step control, and a results
  view for hundreds of time states with deleted elements.

## Elmer

### Is it alive?

* Yes. https://github.com/ElmerCSC/elmerfem, maintained mainly by CSC, Finland [V35]. Newest commits dated 2026-12-23
  [V31]; Windows CI builds succeeded the same day [V36].
* Releases: 26.2.1 (2026-04-29, a citation-file correction to 26.2), 26.2 (2026-04-28), 26.1 (2026-01-23) [V30]. GitHub
  release assets are source only [V30a].

### Licence

* `libelmersolver` LGPL-2.0; physics modules mostly GPL-2.1, some LGPL; ElmerGUI and ElmerGrid GPL-2.1 [V32].
* [A] Same position as above: separate program, FEMOS stays MIT [V40]. A download from CSC at install time adds no
  source obligation for us [R]; bundling would (ship licences and provide the source of that tag).

### Windows

* Yes, on CSC's file server: https://www.nic.funet.fi/pub/sci/physics/elmer/bin/windows/ [V33].
* Versioned release builds: folder `rel26.1/` [V34], files
  `ElmerFEM-<gui|nogui>-<mpi|nompi>-Windows-AMD64-rel26.1.<exe|zip>` dated 2026-01-20; `nogui-nompi` is 88 MB (`.exe`) or
  124 MB (`.zip`), `gui-mpi` 159 / 220 MB.
* **No versioned Windows build of 26.2 or 26.2.1** was found. The top folder has files without a version in the name
  (June and August 2026) and 26.2 development builds of 2026-09-17 [V33]. [A] Do not fetch those: unversioned files can
  change in place.
* The folder's `Readme1st.txt` (2026-09-17) says nightly builds are broken and fresh builds come from GitHub Actions,
  which needs a GitHub login [V33a]; artifacts expire (the ones of 2026-12-23 on 2027-03-23) [V36a]. Not usable for an
  installer.
* **No checksum or signature files** [V33][V34]. [A] We can pin our own SHA-256 at the time of first download, as done
  for CalculiX. That detects later change; it does not prove the file was good when pinned.
* A third party reports that `elmerf90` (compiling user functions) in the rel26.1 build points to a compiler path that
  exists only on CSC's build machine [S] (S6). Normal solving would not need it [A].

### Formats

* Input: `case.sif` (text) plus a mesh folder with `mesh.header`, `mesh.nodes`, `mesh.elements`, `mesh.boundary` [S] (S4).
  [A] FEMOS can write these itself; ElmerGrid is not required.
* Output: VTU through `ResultOutputSolve` or `Post File = case.vtu`. **The default is binary**; set
  `Ascii Output = True` to get ASCII [V37]. No HDF5 needed.

### What it adds, and effort

* [A][R] Multiphysics: electromagnetics, fluid flow, acoustics, and coupled thermal and fluid problems. It adds little to
  structural analysis of thin-walled aircraft parts, where CalculiX already covers the need including heat transfer, and
  Elmer's structural and shell capability is limited.
* Effort: **medium** [A] for a first translator (heat or solid elasticity: all files are text). The main difficulty is
  that the model needs bodies, boundary conditions on boundary *elements* and per-physics material and solver blocks,
  which a structural model does not carry; each further physics is more work.

## Recommendation to the owner

The plan says all three are "optional parts fetched at install time". As of today only Elmer fits that without a caveat
that should stop it [A].

1. **Elmer: integrate now as an install-time download** [A]. Fetch `rel26.1` `nogui-nompi` `.zip` from CSC's server over
   HTTPS, pin the SHA-256 and size, keep the licence texts, and fail cleanly if the hash differs. Condition: CSC publishes
   no checksum, so "verifiable" means our own pin. If you require a publisher checksum, make it "bring your own" too.
   Priority is low: it adds the least to an aerospace structures tool.
2. **Code_Aster: bring your own installation** [A]. A native Windows `.msi` exists, but there is no stable download URL or
   checksum for an installer to use. FEMOS should find `%LOCALAPPDATA%\code_aster` (or a folder the user names) and
   link to https://code-aster.org for the download. No WSL needed.
3. **OpenRadioss: replace the name with OpenCourant and use bring your own installation** [A]. Accept an existing
   OpenRadioss install as well. Do not fetch at install time yet: the upstream is gone, the fork is new, and the
   binary-only reader's notice names OpenRadioss. Revisit when the open reader replaces it, or after a legal opinion.
   Writing the translator against `.rad` or LS-DYNA keywords is safe either way.

[A] Order by value to this product: OpenCourant, then Code_Aster, then Elmer; by ease: Elmer first.

## Sources

`V` entries were read on 2026-12-23. `S` entries were only seen in search results.

| Key | URL |
|---|---|
| V1 | https://code-aster.org/ |
| V2 | https://gitlab.com/codeaster/src |
| V3 | https://gitlab.com/api/v4/projects/32737231/repository/tags and `/commits` |
| V4 | https://open-simulation-center.org/downloads/code_aster/code_aster/17.4 (page and its embedded data) |
| V4a | https://open-simulation-center.org/downloads/code_aster/SALOME_MECA/2025 |
| V5 | https://open-simulation-center.org/legal |
| V5a | https://gitlab.com/api/v4/projects/32737231/merge_requests/27 |
| V6 | https://open-simulation-center.org/fr/downloads/code_aster/code_aster |
| V7 | https://codeaster.readthedocs.io/en/latest/devguide/run_aster/run_aster.html |
| V7a | https://simvia-tech.github.io/vs-code-aster/docs/installation |
| V10 | https://www.openradioss.org/ redirecting to https://www.siemens.com/en-us/products/simcenter/mechanical-simulation/radioss/rd/ |
| V11 | https://github.com/OpenRadioss and https://api.github.com/orgs/OpenRadioss/repos |
| V12 | https://github.com/OpenRadioss/OpenRadioss |
| V15 | https://en.wikipedia.org/wiki/Radioss |
| V16 | https://opencourant.org/news/announcing-opencourant/ |
| V17 | https://github.com/OpenCourant/OpenCourant |
| V18 | https://api.github.com/repos/OpenCourant/OpenCourant/commits |
| V19 | https://api.github.com/repos/OpenCourant/OpenCourant/releases/latest |
| V20 | https://github.com/OpenCourant/extlib |
| V21 | https://github.com/orgs/OpenCourant/discussions/10 |
| V22 | https://help.altair.com/hwsolvers/rad/topics/solvers/rad/faq_rad_radioss_files_r.htm |
| V22a | https://opencourant.org/downloads/ |
| V23 | https://raw.githubusercontent.com/OpenCourant/OpenCourant/main/INSTALL.md |
| V24 | https://raw.githubusercontent.com/OpenCourant/Tools/main/README.md |
| V30 | https://github.com/ElmerCSC/elmerfem/releases |
| V30a | https://api.github.com/repos/ElmerCSC/elmerfem/releases/latest (shows 26.2) |
| V31 | https://api.github.com/repos/ElmerCSC/elmerfem/commits |
| V32 | https://raw.githubusercontent.com/ElmerCSC/elmerfem/devel/license_texts/ElmerLicensePolicy.md |
| V33 | https://www.nic.funet.fi/pub/sci/physics/elmer/bin/windows/ |
| V33a | https://www.nic.funet.fi/pub/sci/physics/elmer/bin/windows/Readme1st.txt |
| V34 | https://www.nic.funet.fi/pub/sci/physics/elmer/bin/windows/rel26.1/ |
| V35 | https://research.csc.fi/service/elmer/ |
| V36 | https://api.github.com/repos/ElmerCSC/elmerfem/actions/workflows/build-windows-mingw.yaml/runs |
| V36a | https://api.github.com/repos/ElmerCSC/elmerfem/actions/runs/51327370952/artifacts |
| V37 | https://www.nic.funet.fi/index/elmer/doc/ElmerModelsManual.pdf (chapter 63, ResultOutputSolve) |
| V40 | https://www.gnu.org/licenses/gpl-faq.html#MereAggregation |
| S1 | https://docaster-en-codeaster-doc-4113bb35b8213385c636b94f1536856d7f617.gitlab.io/manuals/man_u/u3/u3.01.00/index.html |
| S2 | https://code-aster.org/V2/doc/v13/en/man_u/u4/u4.21.01.pdf and https://code-aster.org/doc/default/en/man_u/u7/u7.05.21.pdf |
| S3 | https://biba1632.gitlab.io/code-aster-manuals/docs/user/u4.91.01.html (unofficial copy) |
| S4 | https://www.nic.funet.fi/index/elmer/doc/ElmerGridManual.pdf and https://www.nic.funet.fi/index/elmer/doc/ElmerGUIManual.pdf |
| S5 | https://www.phoronix.com/news/Siemens-Ends-OpenRadioss (page refused the request) |
| S6 | https://github.com/king-aj3/EMStudioFree/releases/tag/v1.13.1 (third party, on the rel26.1 elmerf90 path) |
