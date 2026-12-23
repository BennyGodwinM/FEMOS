---
title: Limitations and solver defects
parent: Verification
nav_order: 2
---

# Known limitations and solver defects

## Solvers can return wrong numbers without an error

| Solver | What happens | What Stressfield does |
|---|---|---|
| CalculiX 2.24 (bundled build) | **Multithreaded SPOOLES** factorisation gave wrong displacements in several of 251 runs on a 208-node block | Forces one factorisation thread. You can override this in the Analysis Manager; do not |
| CalculiX 2.24 | ***BUCKLE misses the lowest factor** when few modes are asked for (14350 with 1 mode against 8758 with 3, on a tip-loaded block) | Asks for at least 6 and reports the lowest |
| MYSTRAN 19.0.0 | **Buckling of solid elements** uses an incomplete geometric stiffness: about 17 to 18 % low under shear preload, about +3 % under axial load | Warns. The cause was read from MYSTRAN's source and has not been confirmed by its authors |
| MYSTRAN 19.0.0 | Ends with exit code 0 after a fatal error | Reads the F06 and reports the failure |
| CalculiX | Reactions omit distributed load on constrained nodes | Documented only |

## Modelling traps

* **CalculiX hexahedra default to C3D8**, which is stiff in bending (−14 % on a
  block two elements deep, against −3 % with C3D8I). The published benchmarks use
  C3D8I. Choose it in *File > Export > CalculiX input...* before solving.
* CalculiX linear shells S4/S3 can be 64 % wrong; keep the quadratic promotion on.
* MYSTRAN uses lumped mass; torsion frequencies on coarse meshes are low.
* Peak stresses from centre values are under-read.

## Program limitations

* MYSTRAN 19 cannot run CBEAM or CTRIA6 and rejects grounded springs.
* MYSTRAN writes no element forces for composite (`PCOMP`) elements and CalculiX
  results carry no shell resultants, so **the laminate strength check cannot run on
  a composite model solved by either solver**. It runs on resultants typed into a
  script, or on F06 results that hold isotropic-shell element forces.
* MYSTRAN's layered composite stress table is not read.
* CalculiX has no CBUSH or shear panel element.
* Frequency response and transient analyses have no deck writer.
* A CAD shape opened through Gmsh is not saved with the model.
* Gmsh 5.0.0 can hang on some curvature settings; Stressfield works around the
  known case. Set a time limit under *Preferences > Meshing* for unattended work.
* A rare stall has been seen with an iterative solver and several threads.
* No installer, no release, Windows only.

## Strength methods

Many formulas and constants are **recalled from the literature and not compared
with printed copies**. Each theory page has a source-status section; the audit is
in [Sources](../theory/sources.md). None of the methods is approved by any
authority, and none replaces your company's approved methods.
