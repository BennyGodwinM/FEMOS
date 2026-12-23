# Large-model performance

Measured on 2026-12-22 with `tools/bigmodel`. At one million nodes the model
imports, saves and reloads in acceptable time. **Picking is far from
interactive** (25 to 35 ms a click against a 5 ms budget), box selection takes
seconds, and peak memory, solid-model validation and solid-model scene building
are over budget.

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
`build_annotations` with default options; 1000 picks (500 `pick_node` and 500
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

## Results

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

## Budgets at one million nodes

| Stage | Budget | Worst 1M median | Verdict |
|---|---|---|---|
| read deck | 10 s | 6.8 s | met |
| node_positions | 0.2 s | 0.07 s | met |
| validate | 2 s (runs after import, so it adds to the wait) | 2.22 s | **missed** (block) |
| build_scene | 3 s | 4.54 s | **missed** (block); barrel only just inside at 2.93 s |
| build_annotations | 0.5 s | 0.10 s | met |
| single pick | 5 ms | 34 ms, worst single query 150 ms | **missed** |
| visible-only box pick | 1 s (a drag-release should feel immediate) | 6.2 s | **missed** (barrel) |
| save .sfm | 5 s | 1.33 s | met |
| load .sfm | 5 s | 1.85 s | met |
| peak memory | 1.5 GB (leaves room for results and the GPU buffers on a 16 GB machine) | 1.98 GB | **missed** |

A 1000-pick total has no budget of its own: it is 1000 single picks.

## Where the time goes

The timings below come from one run of each 1M deck against a throw-away copy of
the crates with timers added (under `target/bigmodel/profile`; the real crates
were not changed). That run was slower than the medians, so use the shares, not
the absolute values. Line numbers are for the source as of this date.

### Picking (missed)

* `Picker::pick_node`, `crates/sf-scene/src/pick.rs:116`, is a linear loop over
  all nodes. Each step calls `Camera::project` (`camera.rs:260`), which
  recomputes `eye`, `forward`, `right` and `up` (quaternion rotations) every
  time. Projecting all 1M nodes and testing the distance took **33.9 ms** that
  way and **4.4 ms** with `view_proj` computed once.
* `Picker::pick_element`, `pick.rs:156`, ray-tests every triangle (2.0 M on the
  barrel) and walks every segment (2.2 M). The block has 140 k triangles and
  picks elements in 1.5 ms, so the cost is proportional to the buffer sizes.

Fix, in two steps: (1) precompute the projection once per pick (about 8x for
node picks, a few lines); this alone leaves node picks at the edge of the budget
and element picks over it. (2) Build a camera-independent bounding volume
hierarchy over triangles, bar segments and nodes with the scene (or on first
pick) and query it with the pick ray, which makes a pick roughly logarithmic.

### Box pick, visible only (missed)

The same box with `front_only = false` takes 0.64 s, so about 90 % of the time is
the visibility test. `occluders` (`pick.rs:197`) projects all 2 M triangles and
bins them into at most 256x256 cells (30 or more triangles a cell), and
`visible` (`pick.rs:224`) scans a whole cell list for up to four sample points
per element. `pick_box` (`pick.rs:245`) also allocates two vectors per triangle
or segment and updates a `BTreeMap`.

Fix: rasterise a coarse depth buffer (or read back a GPU id buffer) once and test
samples against it; use a per-element array in place of the `BTreeMap` and stack
arrays in place of the vectors.

### build_scene (missed on solids)

Block (7.65 s in the profiled run):

| Part | s | Location | Cause and fix |
|---|---|---|---|
| `free_faces` | 4.26 | `sf-model/src/topology.rs:192-219` | A heap `Vec` key for each of 5.8 M faces, then a `HashMap` of them. Use `[Id; 4]` keys in one vector and `sort_unstable`; sorting can run in parallel. |
| element loop for lines and constraints | 1.82 | `sf-scene/src/scene.rs:464` | Collects a `Vec` of node positions for every element before looking at its shape, including solids that are then ignored. Move the collection into the line, point and constraint arms. |
| displayed nodes and bounds | 0.74 | `scene.rs:502-506` | Two `HashSet`s of every element node id. Use a bit set or a sorted vector indexed like the positions. |

Barrel (2.9 s BDF, 6.7 s INP in the profiled runs): `draw_edges` (`scene.rs:342`)
is the largest and most variable part, 1.07 s and 4.54 s on the two identical
meshes. It builds a `Vec` of `Vec`s per face and deduplicates through a `HashSet`
of 2 M+ keys. Push `(lo, hi)` pairs into one vector, then sort and dedup.
`resolve_faces` (0.6 s, `scene.rs:318`, a `Vec` per face and `BTreeMap` position
lookups) is next: an id-to-index table with positions in a flat array would
speed it, `draw_edges` and the displayed-node pass together.

### validate (missed on solids)

`Check::elements` (`sf-model/src/validate.rs:190`) is 2.35 s of 2.47 s on the
block and 1.4 s of 1.6 s on the barrel. It allocates a `BTreeSet` of missing
nodes for every element (`validate.rs:205`) and computes each element's volume
and edge lengths (`element_size`, `validate.rs:276`); the two were not timed
separately. Fix: build the set only when `any` node is missing, and split the
element check over threads (it only reads the model). Running validation off the
UI thread would also remove it from the import wait.

### Peak memory (missed)

The finished model is about 0.5 GB; the peak of 1.65 to 1.98 GB is reached while
reading. The Nastran reader holds every line as its own `String`, copies each one
again after loading (`sf-nastran/src/deck.rs:116`, `line.clone()`), and then
builds every card with a `String` per field (`deck.rs:241-247`, `315`) before
converting any of them. The INP reader also keeps the whole deck as
`SourceLine` strings (`sf-calculix/src/deck.rs:96`) and then as blocks of
`String` fields.

Fix: keep the file as one buffer with fields borrowed as `&str`, and convert and
drop cards as they are read (two passes over the buffer handle the ordering).

### Met, but worth knowing

* BDF read, barrel: 8.6 s profiled, of which `deck::cards` (`deck.rs:262`) is
  6.0 s, building the model 1.7 s and file load 0.9 s. The memory fix above
  would also remove most of the card time. It is the margin to watch for 5M,
  where linear scaling puts the read near 35 s and peak memory near 10 GB
  (estimates, not measured).
* INP read, barrel: 4.6 s profiled: blocks 1.5 s, definitions 1.6 s, file 0.8 s.
* `.sfm` load parses the whole JSON twice, once only for the header
  (`sf-model/src/io.rs:176` and `181`): 0.5 s of 2.5 s profiled. Read the header
  and body in one pass. The files are about 2.5 times the size of the BDF; a
  binary format would be the next step if 5M matters.
