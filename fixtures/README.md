# Solver fixtures

Real decks and unedited outputs from MYSTRAN 19.0.0 (`<case>\mystran\`) and CalculiX 2.24 (`<case>\calculix\`).
How to run them: `..\docs\SOLVERS.md`. Units: N, mm, t, s. E = 210000, nu = 0.3, rho = 7.85e-9.
Each deck was run in its own empty folder; `<stem>.stdout.txt` is the captured console output.
`calculix\spooles.out` is shared by all decks of a case and is empty.

Files containing run date/time (and, in CalculiX, build info) differ between runs; compare numbers, not bytes.

## Decks

| Folder | MYSTRAN decks | CalculiX decks |
|---|---|---|
| `beam_cantilever` | `beam_cantilever`, `_modes` | same, plus `_secforc` (beam section forces) |
| `plate_cantilever` | `_static`, `_modes`, `_buckling` | same, plus `_static_2d` (2D FRD output) and `_s8r_static/_modes/_buckling` |
| `plate_pressure` | `plate_pressure`, `_modes` | same (S4 + S3 row), plus `_s4only`, `_s8r`, `_s8r_modes` |
| `solid_block` | `solid_block`, `_modes` (CHEXA8, IN=2) | same (C3D8), plus `solid_block_c3d8i`, `_c3d8i_modes` |
| `solid_block_tet` | `solid_block_tet`, `_modes` (CTETRA10) | same (C3D10) |
| `mixed` | `mixed_static`, `mixed_modes` | same |

Percentages are (solver - closed form) / closed form.
Where to read a value: MYSTRAN `.F06` (`D I S P L A C E M E N T S`, `R E A L   E I G E N V A L U E S`, column CYCLES); CalculiX `.dat` (`displacements`, `FREQUENCY`, `BUCKLING FACTOR`).

## 1. beam_cantilever
L = 1000, 10 elements, section 20 (Y) x 40 (Z), clamped at node 1, F = 100 N in -Z at node 11.
* Tip deflection: F L^3 / (3 E I), I = 20*40^3/12 = 106667 -> **1.4881 mm**
* First frequency (bends about the weak axis, I = 26667): (1.8751^2 / (2 pi L^2)) sqrt(E I / (rho A)) -> **16.71 Hz**

| | uz node 11 | f1 Hz |
|---|---|---|
| MYSTRAN | -1.488095 (0.00%) | 16.634 (-0.45%) |
| CalculiX B31 | -1.485469 (-0.18%) | 16.746 (+0.22%) |

MYSTRAN vs CalculiX: 0.2% displacement, 0.7% frequency.

## 2. plate_cantilever
200 x 40 x 2, 10 x 2 quads, x = 0 clamped. Static: 10 N in -Z on the tip edge. Buckling: 1 N total compression in -X on the tip edge, so the factor is the critical load in N.
* Tip deflection (beam): F L^3 / (3 E I), I = 40*2^3/12 -> **4.762 mm**
* First frequency (beam): **41.78 Hz**
* Euler load: pi^2 E I / (4 L^2) -> **345.4 N**; wide-plate value (divide by 1 - nu^2) **379.6 N**. The true value lies between.

| | uz node 22 | f1 Hz | buckling factor 1 |
|---|---|---|---|
| MYSTRAN CQUAD4 | -4.671871 (-1.9%) | 42.109 (+0.8%) | 350.87 (+1.6% Euler) |
| CalculiX S4 | -4.535163 (-4.8%) | 43.030 (+3.0%) | 360.21 (+4.3%) |
| CalculiX S8R | -4.602455 (-3.4%) | 42.717 (+2.3%) | 353.95 (+2.5%) |

MYSTRAN vs CalculiX S4: 2.9% displacement, 2.2% frequency.

Higher modes differ more. Mode 3 (first torsion; thin-strip formula sqrt(G J / (rho Ip)) / (4 L) is about 401 Hz) is
333.9 Hz in MYSTRAN, 478.8 Hz in S4, 421.6 Hz in S8R. MYSTRAN is low consistent with its lumped mass on a two-element
width (lumped Ip is 1.5 times the true value); S4 is high from its twist stiffness. These explanations are inferred, not tested by refinement.

## 3. plate_pressure
200 x 200 x 2, 8 x 8, second row of quads split into 16 triangles, w = 0 on all edges (plus minimal in-plane restraint),
p = 0.01 MPa toward -Z.
* Centre deflection: 0.00406235 p a^4 / D, D = E t^3 / (12 (1 - nu^2)) -> **0.4225 mm**
* First frequency: (pi / a^2) sqrt(D / (rho t)) -> **245.9 Hz**

| | uz node 41 | f1 Hz |
|---|---|---|
| MYSTRAN CQUAD4 + CTRIA3 | -0.436151 (+3.2%) | 241.90 (-1.6%) |
| **CalculiX S4 + S3** (specified mesh) | **-0.150603 (-64%)** | **401.35 (+63%)** |
| CalculiX S4 only | -0.310980 (-26%) | not run |
| CalculiX S8R + S6 | -0.422428 (-0.01%) | 246.01 (+0.06%) |

**The specified S4/S3 deck does not meet the 10% or 5% targets.** The cause is the element formulation on this coarse
mesh (CalculiX expands shells to a single layer of solids): replacing the S3 row with S4 recovers part of the error,
and the same layout with quadratic S8R/S6 matches closed form. The S4/S3 files are still valid parser fixtures.
MYSTRAN vs CalculiX S8R: 3.2% displacement, 1.7% frequency. Vs S4/S3: about 65% - fails.

## 4a. solid_block (hex)
100 x 20 x 20, 10 x 2 x 2, x = 0 fixed, 100 N in -Z spread over the tip face (weights 1-2-1).
* Tip deflection (Timoshenko): F L^3 / (3 E I) + F L / (k G A), I = 13333, k = 5/6 -> **0.012276 mm**
* First frequency (Euler-Bernoulli, slightly high for this stubby block): **1671 Hz**

| | uz node 55 | f1 Hz |
|---|---|---|
| MYSTRAN CHEXA8, IN=2 | -0.011547 (-5.9%) | 1679.0 (+0.5%) |
| CalculiX C3D8 (specified) | -0.010511 (-14.4%) | 1758.1 (+5.2%) |
| CalculiX C3D8I | -0.011916 (-2.9%) | 1653.2 (-1.1%) |

* C3D8 is a fully integrated linear hex and locks in bending. MYSTRAN with `ISOP=FULL` gives the same -0.010511.
* MYSTRAN is 0.9 points outside the 5% target on this two-element-deep mesh. It is 3.8% below the TET10 result (0.012004), which is the better 3D reference: the fully fixed end is stiffer than beam theory assumes.
* MYSTRAN vs C3D8: **9.9% displacement (fails 5%)**, 4.7% frequency. Vs C3D8I: 3.1% and 1.6%.

**solid_block buckling (v2).** `solid_block_buckling_v2.bdf` / `.inp`: the block meshed 20 x 4 x 4, x = 0 fixed, 1000 N
compression on the tip face (consistent nodal loads), so the factor is the critical load in kN. Reference: fixed-free
column with Engesser shear correction, P = P_E / (1 + P_E / (k G A)), P_E = pi^2 E I / (4 L^2), k = 5/6 = **673.6 kN**
(Euler 690.9 kN). The formula was not read in its usual source (Timoshenko & Gere, *Theory of Elastic
Stability*) but re-derived numerically (`crates/sf-solve/tests/audit_reference.rs`). Through FEMOS: MYSTRAN 700.64 (+4.0%), CalculiX C3D8I 678.08 (+0.7%). Limits: MYSTRAN 4.5%,
CalculiX 1.2%, difference 3.8%. This agreement holds for axial compression only: under shear preload MYSTRAN is about
17% below CalculiX (`docs/BENCHMARKS.md`, "Solid-block buckling").

## 4b. solid_block_tet (TET10)
Same block, each hex cut into 6 ten-node tets; consistent tip traction on the face mid-side nodes.

| | uz node 55 | f1 Hz |
|---|---|---|
| MYSTRAN CTETRA10 | -0.012004 (-2.2%) | 1643.66 (-1.6%) |
| CalculiX C3D10 | -0.012004 (-2.2%) | 1643.66 (-1.6%) |

The solvers agree to the printed precision.

## 4c. laminate_plate (composite cross-check)
200 x 100 plate, 8 x 4 elements, plies of 0.25 mm: `sym` [0/45/-45/90]s and `unsym` [0/0/90/90]; E1 135000, E2 10000,
nu12 0.3, G12 5000. Subcase 1 is Nx = 100 N/mm, subcase 2 Mx = 10 N mm/mm, applied as edge loads. The allowables on the
`MAT8` cards are for testing only. The `.bdf` decks are linear `CQUAD4` for MYSTRAN, the `.inp` decks quadratic with
consistent edge loads for CalculiX. Reference: classical lamination theory, worked out in
`crates/sf-solve/tests/laminate_plate.rs`; the table is in `docs/BENCHMARKS.md`, "Laminate ply stresses".

## 5. mixed (format fixture, no overall closed form)
Table-like frame, footprint 400 x 200, height 300: four clamped columns of `CBAR` (20 x 20, two elements each), top of two
`CQUAD4` (t = 4), two diagonal `CROD` (100 mm^2), `RBE2` from grid 20 (above the deck) to the four top corners, `CONM2`
5 kg on grid 20, `RBE3` reference grid 30 on the four column mid-nodes, `CELAS2` 1000 N/mm in Z from grid 15 to ground.
Gravity 9810 mm/s^2 in -Z. Grid 40 (MYSTRAN ground for the spring) and node 21 (CalculiX rigid-body rotation node) are solver-specific.

* Mass check: 0.012065 t -> weight **118.36 N**. MYSTRAN `SPC FORCE TOTALS` T3 = 118.3577 (includes the spring's ground grid). CalculiX: see the reaction-force note in SOLVERS.md; 104.597 + 0.669 (spring) + 13.09 = 118.36.

| | MYSTRAN | CalculiX |
|---|---|---|
| uz grid 15 (spring) | -3.361e-3 | -6.69e-4 |
| uz grid 16 | -1.854e-2 | -6.91e-4 |
| uz grid 20 | -8.20e-5 | -8.34e-5 |
| uz grid 30 (RBE3) | -4.51e-5 | -4.62e-5 |
| frequencies Hz | 111.4, 115.5, 231.2, 345.8, 385.6, 1034.8 | 111.6, 113.7, 113.9, 114.0, 141.0, 389.9 |

* **The two solvers do not agree on the deck mid-points or the higher modes. Do not use this case as a cross-solver benchmark.**
* Grid 16: a clamped-clamped strip estimate, w L^4 / (384 E I) with the deck's self weight, is about 0.018 mm; MYSTRAN matches it.
  CalculiX is far stiffer, most likely because two S4 elements cannot take the clamped-clamped bending shape (inferred).
* The CalculiX cluster near 114 Hz disappears when the T3D2 rods are removed, so it comes from the truss expansion.
