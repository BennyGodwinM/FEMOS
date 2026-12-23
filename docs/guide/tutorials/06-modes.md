---
title: 6. Normal modes
parent: Tutorials
nav_order: 6
---

# Normal modes and animation

**Files:** `fixtures/plate_cantilever/plate_cantilever_modes.bdf` and `.inp`, the
plate of tutorial 1.

1. Import the `.bdf`. It has one analysis of type *Modes* (`EIGRL`, 6 modes).
2. *File > Analyze*. Six output sets are added, one per mode, titled with their
   frequency.
3. Open the `.inp` in a second run and analyze it for the CalculiX values.

| Mode | MYSTRAN, Hz | CalculiX, Hz |
|---|---|---|
| 1 | 42.109 | 42.717 |
| 2 | 260.99 | 267.40 |
| 3 (first torsion) | 333.94 | 421.55 |
| 4 | 724.66 | 750.37 |
| 5 | 820.98 | 814.00 |
| 6 | 1014.2 | 1289.9 |

Mode 1 against beam theory (41.78 Hz): MYSTRAN +0.79 %, CalculiX +2.24 %.

The torsion modes differ most. The thin-strip formula for mode 3 gives about
401 Hz. MYSTRAN uses lumped mass and CalculiX consistent mass, on a mesh two
elements wide; refine across the width before trusting either.

{:start="4"}
4. In the PostProcessing pane, choose *Total Translation*, tick *Deformed shape*
   and use *Animate* (16 frames at 12 per second by default; mode shapes swing
   both ways).

![First mode](../assets/img/post-mode1.png)

{:start="5"}
5. *Animate* can also step through the output sets one after another.

![Animating through sets](../assets/img/post-anim-sets.png)

Eigenvector amplitudes are arbitrary. Do not read stresses or deflections from a
mode shape as physical values.
