# Large-model performance

Measured on 2026-12-22 with `tools/bigmodel`. At one million nodes every time
budget is now met by the library crates, and since the readers stopped keeping a
`String` per line and field (2026-12-23) so is peak memory while reading. The
pick budgets are met through `sf_scene::PickIndex`, which a
caller has to keep beside its scene: code that still calls
`Picker::pick_element` directly scans every primitive (39 ms on the barrel).

## Method

`tools/bigmodel` is a stand-alone crate (not a workspace member). `gen` streams a
deck to disk; `bench` runs one deck through the library crates in a fresh
process, release build (`opt-level = 3`, thin LTO, as the application), and
writes a table and a JSON report beside the deck. Commands are run from the
workspace root.

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
cargo build --release --manifest-path tools\bigmodel\Cargo.toml --target-dir target\bigmodel-build
$bm = "target\bigmodel-build\release\bigmodel.exe"
& $bm gen --model barrel --nodes 1M --format bdf --out target\bigmodel\barrel_1M.bdf
& $bm bench target\bigmodel\barrel_1M.bdf
```

The exact commands behind the columns of the results table (the 1M benches were run
four times each):

```powershell
& $bm gen --model barrel --nodes 10k --format bdf --out target/bigmodel/barrel_10k.bdf; & $bm bench target/bigmodel/barrel_10k.bdf
& $bm gen --model barrel --nodes 100k --format bdf --out target/bigmodel/barrel_100k.bdf; & $bm bench target/bigmodel/barrel_100k.bdf
& $bm gen --model barrel --nodes 1M --format bdf --out target/bigmodel/barrel_1M.bdf; & $bm bench target/bigmodel/barrel_1M.bdf
& $bm gen --model barrel --nodes 10k --format inp --out target/bigmodel/barrel_10k.inp; & $bm bench target/bigmodel/barrel_10k.inp
& $bm gen --model barrel --nodes 100k --format inp --out target/bigmodel/barrel_100k.inp; & $bm bench target/bigmodel/barrel_100k.inp
& $bm gen --model barrel --nodes 1M --format inp --out target/bigmodel/barrel_1M.inp; & $bm bench target/bigmodel/barrel_1M.inp
& $bm gen --model block --nodes 10k --format bdf --out target/bigmodel/block_10k.bdf; & $bm bench target/bigmodel/block_10k.bdf
& $bm gen --model block --nodes 100k --format bdf --out target/bigmodel/block_100k.bdf; & $bm bench target/bigmodel/block_100k.bdf
& $bm gen --model block --nodes 1M --format bdf --out target/bigmodel/block_1M.bdf; & $bm bench target/bigmodel/block_1M.bdf
```

`gen` options: `--model barrel|block`, `--nodes 10k|100k|1M|5M` (any count),
`--format bdf|inp`, `--field small|large|free` (BDF), `--solid hex8|tet10`
(block). Output is deterministic.

* **barrel**: stiffened cylinder, radius 2000, length 6000 mm. CQUAD4 skin,
  CBAR stringers and frames, PSHELL / PBAR / MAT1, clamped at one end, RBE2
  spider with a FORCE at the other, one PLOAD4 per skin element. INP: S4, B31
  (one element set per stringer, for its section direction), `*RIGID BODY`,
  `*BOUNDARY`, `*CLOAD`, `*DLOAD`. S8R is not generated.
* **block**: 4:1:1 cantilever of CHEXA8 (or CTETRA10) with PSOLID, SPC1 and FORCE.

Stages: read deck to `Model`; `Model::node_positions`;
`sf_model::validate::validate`; `sf_scene::build_scene` with default options;
`build_annotations` with default options; `PickIndex::prepare`; 1000 picks through the index (500 `pick_node` and 500
`pick_element`, 6 px tolerance, seeded random points in the middle 60 % of a
1600x900 fitted isometric view); one visible-only box pick of the middle quarter
of the view; `sf_model::io::save` and `load`. Memory is the process working set
read with `GetProcessMemoryInfo`; "peak" is the process peak over the whole run.

Not measured: GPU upload and frame rate, deformed or contoured scenes, any 5M
bench run (the 5M BDF barrel, 4,999,321 nodes and 768 MB, generates in 23 s).

## Machine

AMD Ryzen 9 6900HS (8 cores, 16 threads), 39.2 GiB RAM, Windows 11 Home
10.0.26300, rustc 1.100.1. All measured stages are single threaded.

Other builds were running on the machine. The 1M figures are medians of four
runs; single runs spread widely (barrel BDF scene build 2.4 to 4.5 s, block
3.5 to 4.9 s), so read differences under about 40 %
as noise. The 10k and 100k figures are single runs.

`sf-scene` gained contour-conversion options while the measurements were being
taken. The benchmark passes no results, so that code does not run; the tool was
rebuilt and smoke-tested against the newer source.

## Correctness of the generated decks

* 10k barrel, BDF and INP: 9,937 nodes, 12,025 elements, no warnings, no
  passthrough, no validation issues. Large and free field BDF give the same.
* Block BDF: the reader warns `PSOLID: IN / STRESS / ISOP are not kept`. The
  `IN=2` field is there because MYSTRAN needs it for 8-node hexahedra.
* MYSTRAN 19.0.0, 10k barrel BDF as generated (SOL 101): `MYSTRAN terminated
  normally.`, maximum translation 3.75 mm over 9,937 grids, 68 s CPU.

```powershell
# in target\bigmodel\mystran10k, stdin closed
..\..\..\solvers\mystran\mystran-19.0.0-windows-x86_64.exe barrel_10k.bdf
```

The INP decks have been read by `sf-calculix` but not run in CalculiX.

## Results at one million nodes, before and after

"Before" is the first measurement (the table further down); "after" is the
median of four `bench` runs with the picking, free-face and validation changes.
The old binary was re-run alternately with the new one on the same decks and
agreed with "before" within the noise (barrel box pick 5.6 s, block validate
2.5 s, block scene 4.6 s).

| Stage (s unless marked) | barrel before | barrel after | block before | block after |
|---|---|---|---|---|
| read deck | 6.8 | 6.9 | 6.3 | 6.0 |
| node_positions | 0.062 | 0.061 | 0.063 | 0.072 |
| validate | 1.35 | 0.76 | 2.22 | **0.78** |
| build_scene | 2.93 | 2.72 | 4.54 | **1.87** |
| build_annotations | 0.095 | 0.084 | 0.087 | 0.085 |
| build pick index (once per scene) | - | 0.27 | - | 0.074 |
| node pick, median ms | 25 | **0.010** | 24 | **0.058** |
| element pick, median ms | 34 | **0.013** | 1.5 | **0.020** |
| worst single pick, ms | 150 | 0.28 | 160 | 0.22 |
| node pick without the index, median ms | 25 | 4.0 | 24 | 4.1 |
| element pick without the index, median ms | 34 | 39 | 1.5 | 2.5 |
| 1000 picks | 34 | 0.036 | 13 | 0.042 |
| box pick, visible only | 5.6 | **0.44** | 0.094 | 0.028 |
| save .sfm | 1.18 | 1.26 | 0.73 | 0.74 |
| load .sfm | 1.49 | 1.55 | 1.09 | 1.16 |
| peak memory, MB | 1984 | 1985 | 1652 | 1652 |

The box pick is the call without an index (`Picker::pick_box`), so existing
callers get that gain. The index adds about 60 MB to the barrel's working set
(10 MB for the block) and does not change the peak.

## Budgets at one million nodes

| Stage | Budget | Worst median before | After | Verdict |
|---|---|---|---|---|
| read deck | 10 s | 6.8 s | 6.9 s | met |
| node_positions | 0.2 s | 0.07 s | 0.07 s | met |
| validate | 2 s (runs after import, so it adds to the wait) | 2.22 s | 0.78 s | met |
| build_scene | 3 s | 4.54 s | 2.72 s (barrel; single runs up to 3.1 s) | met, little margin on the barrel |
| build_annotations | 0.5 s | 0.10 s | 0.09 s | met |
| single pick | 5 ms | 34 ms | 0.06 ms with `PickIndex`; first pick also builds it, up to 0.27 s | **met with the index**; without it element pick is missed (39 ms) |
| visible-only box pick | 1 s (a drag-release should feel immediate) | 6.2 s | 0.44 s | met |
| save .sfm | 5 s | 1.33 s | 1.26 s | met |
| load .sfm | 5 s | 1.85 s | 1.55 s | met |
| peak memory | 1.5 GB (leaves room for results and the GPU buffers on a 16 GB machine) | 1.98 GB | 1.01 GB over the run, 0.81 GB reading | met |

A 1000-pick total has no budget of its own: it is 1000 single picks. The INP
barrel was not re-run.

## Reader memory, before and after

Read of the 1M-node decks, old and new readers run alternately on the same
machine (2026-12-23; time is the median of three or four runs, single runs
spread from 2.1 to 4.2 s after and 3.6 to 13 s before).

| 1M nodes | read before | read after | peak before | peak after |
|---|---|---|---|---|
| barrel BDF | 6.5 s | 2.4 s | 1984 MB | **806 MB** |
| block BDF | 5.7 s | 2.3 s | 1652 MB | **647 MB** |
| barrel INP | 3.8 s | 2.3 s | 1689 MB | **769 MB** |

    cargo build --release --manifest-path tools\bigmodel\Cargo.toml --target-dir target\bigmodel-build
    $bm = "target\bigmodel-build\release\bigmodel.exe"
    & $bm bench target\bigmodel\barrel_1M.bdf    # also barrel_1M.inp, block_1M.bdf

The readers now keep the file text and a table of borrowed lines. A card (or
keyword block) records which lines it spans, and its fields are split into a
reused buffer when it is converted. Peak over the whole `bench` run of the
barrel BDF is 1.0 GB, reached while the scene is built, and 1.4 GB after
loading a `.sfm`.

## First measurements (before)


Times in seconds unless marked. Each column is `bench` on the deck made by `gen`
with the column's model, node count and format.

| Stage | barrel BDF 10k | 100k | **1M** | barrel INP 10k | 100k | **1M** | block BDF 10k | 100k | **1M** |
|---|---|---|---|---|---|---|---|---|---|
| nodes | 9,937 | 99,865 | 1,000,569 | 9,937 | 99,865 | 1,000,569 | 10,584 | 98,397 | 1,000,188 |
| elements | 12,025 | 121,867 | 1,223,923 | 12,025 | 121,867 | 1,223,923 | 8,957 | 90,944 | 964,844 |
| deck, MB | 1.4 | 14.6 | 146.5 | 0.7 | 7.9 | 85.6 | 1.4 | 13.2 | 137.3 |
| read deck | 0.057 | 1.38 | **6.8** | 0.035 | 0.39 | **3.9** | 0.058 | 0.54 | **6.3** |
| node_positions | 0.001 | 0.011 | **0.062** | 0.001 | 0.007 | **0.069** | 0.001 | 0.007 | **0.063** |
| validate | 0.011 | 0.25 | **1.35** | 0.011 | 0.14 | **1.41** | 0.018 | 0.18 | **2.22** |
| build_scene | 0.016 | 0.62 | **2.93** | 0.017 | 0.25 | **2.47** | 0.022 | 0.28 | **4.54** |
| build_annotations | 0.001 | 0.031 | **0.095** | 0.001 | 0.010 | **0.083** | 0.001 | 0.008 | **0.087** |
| node pick, median ms | 0.22 | 3.3 | **25** | 0.24 | 2.6 | **25** | 0.26 | 2.4 | **24** |
| element pick, median ms | 0.30 | 4.2 | **34** | 0.32 | 3.6 | **34** | 0.06 | 0.30 | **1.5** |
| 1000 picks | 0.27 | 4.3 | **34** | 0.29 | 4.0 | **31** | 0.16 | 1.4 | **13** |
| box pick | 0.016 | 0.25 | **5.6** | 0.018 | 0.22 | **6.2** | 0.005 | 0.023 | **0.094** |
| save .sfm | 0.016 | 0.16 | **1.18** | 0.017 | 0.15 | **1.33** | 0.010 | 0.072 | **0.73** |
| load .sfm | 0.024 | 0.22 | **1.49** | 0.023 | 0.18 | **1.85** | 0.017 | 0.12 | **1.09** |
| .sfm size, MB | 3.5 | 36 | **371** | 3.7 | 38 | **395** | 1.8 | 19 | **205** |
| peak memory, MB | 26 | 206 | **1984** | 23 | 175 | **1689** | 22 | 164 | **1652** |

Every saved model reloaded equal to the original. Working set of the 1M barrel:
about 500 MB with the model, 810 MB with model and scene (2.0 M triangles, 2.2 M
segments).

## What changed

* Picking: `PickIndex` sorts nodes, triangles, pickable segments and points
  along a Morton curve and boxes them in runs. A pick visits only what can
  project within reach of the pointer and then applies the same rules as the
  linear scan, which a test compares it with. The camera is evaluated once per
  pick, not once per point.
* Visible-only box pick: visibility is tested only for elements the box covers,
  on a finer screen grid whose cells are sorted nearest first; per-element state
  is an array, and no vectors are allocated per triangle.
* Free faces (`sf-model/src/topology.rs`): one fixed-size record per face,
  sorted, in place of a heap key per face and a hash map.
* Validation: each element's corner positions are looked up once and reused, and
  nothing is allocated unless a node is missing. Findings are unchanged, except
  that an isotropic material with only E is now a warning.

## Where the time goes (open items)

`build_scene` on the barrel is the closest to its budget. In the profiled runs
`draw_edges` (`sf-scene/src/scene.rs`) was its largest and most variable part
(1.07 s and 4.54 s on two identical meshes): it builds a `Vec` of `Vec`s per face
and deduplicates through a `HashSet` of 2 M+ keys; push `(lo, hi)` pairs into one
vector, then sort and dedup. Next are `resolve_faces` (0.6 s) and, for solids,
the loop that collects node positions for every element before looking at its
shape.

### Met, but worth knowing

* Reading 5M nodes, by linear scaling from the figures above, would take about
  12 s and 4 GB (estimates, not measured).
* `.sfm` load parses the whole JSON twice, once only for the header
  (`sf-model/src/io.rs:176` and `181`): 0.5 s of 2.5 s profiled. Read the header
  and body in one pass. The files are about 2.5 times the size of the BDF; a
  binary format would be the next step if 5M matters.
