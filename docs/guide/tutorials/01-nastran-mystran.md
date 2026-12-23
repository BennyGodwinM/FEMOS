---
title: 1. Nastran deck on MYSTRAN
parent: Tutorials
nav_order: 1
---

# Import a Nastran deck and solve it on MYSTRAN

**File:** `fixtures/plate_cantilever/plate_cantilever_static.bdf`. A plate 200 ×
40 × 2 mm, 10 × 2 CQUAD4, E = 210000 MPa, ν = 0.3, clamped at x = 0, with 10 N
downward on the tip edge (2.5, 5, 2.5 N).

## Import

1. Copy the deck to a working folder.
2. *File > Import > Nastran bulk data (.bdf, .dat, .nas)...* and choose it.
3. Read the Messages pane: 33 nodes, 20 Quad4 elements, 1 load set (3 loads),
   1 constraint set, 1 analysis. Two case-control lines (`ECHO`, `GPFORCE`) are
   kept unchanged on the analysis and written back to the deck.

![An imported Nastran deck](../assets/img/import-bdf.png)

The picture shows the import of another fixture, `fixtures/mixed/mixed_static.bdf`.

## Solve

{:start="4"}
4. *File > Analysis Manager...*. The imported analysis is listed with solver
   MYSTRAN, type Static.
5. Press *Preview deck* to see exactly what will be written.

![Deck preview](../assets/img/analysis-preview.png)

{:start="6"}
6. Press *Analyze*. The first time, you are asked to allow the solver to run.
7. The Messages pane reports *Set 1: largest translation 4.6719 at node 22*, and
   a warning that the grid point force balance table was skipped (it is not read).

![The Analysis Manager](../assets/img/analysis-manager.png)

## Look at the results

{:start="8"}
8. Open *PostProcessing* (the pane, or the Post toolbar). Tick *Deformed shape*
   and *Contour*, choose *T3 Translation*: the minimum is **−4.6719 mm at node
   22**.
9. Choose *Plate Top VonMises Stress*. The largest value is **65.894 MPa on
   element 1**, the smallest 4.027 MPa on element 10.
10. *List > Output > Summary* lists extremes and totals of every vector.

![Contour and deformed shape](../assets/img/post-pane.png)

![Von Mises stress after a solve](../assets/img/solved-mystran.png)

## Check it

| Quantity | Beam theory | Result |
|---|---|---|
| Tip deflection F L³ / (3 E I), I = 40·2³/12 | 4.762 mm | 4.672 mm (−1.89 %) |
| σx at the centre of element 1 (x = 10 mm), 6 M / (b t²) with M = 10 × 190 N·mm | 71.25 MPa | 71.25 MPa (*Plate Top X Normal Stress*) |
| Sum of T3 reactions at the three root nodes | 10 N | −6.40 + 22.81 − 6.40 = 10.0 N |

MYSTRAN stresses are **element-centre** values. The peak at the clamped edge is
higher than any value shown.

## Without the window

```
stressfield --solvers solvers --analyze all plate_cantilever_static.bdf
```

Next: [the same model on CalculiX](02-calculix-compare.md).
