---
title: Limitations and solver defects
parent: Verification
nav_order: 2
---

# Known limitations and solver defects

## Solvers can return wrong numbers without an error

| Solver | What happens | What FEMOS does |
|---|---|---|
| CalculiX 2.24 (bundled build) | **Multithreaded SPOOLES** factorisation gave wrong displacements in several of 251 runs on a 208-node block | Forces one factorisation thread. You can override this in the Analysis Manager; do not |
| CalculiX 2.24<!-- bench: tip 20x4x4; 14350 + =Model; =10 --> | ***BUCKLE misses the lowest factor** when few modes are asked for (14350 with 1 mode against 8758 with 3, on a tip-loaded block) | Asks for at least 6 and reports the lowest |
| MYSTRAN 19.0.0 | **Buckling of solid elements** uses an incomplete geometric stiffness: about 17 to 18 % low under shear preload, about +3 % under axial load | Warns. The cause was read from MYSTRAN's source and has not been confirmed by its authors |
| MYSTRAN 19.0.0 | Ends with exit code 0 after a fatal error | Reads the F06 and reports the failure |
| CalculiX | Reactions omit distributed load on constrained nodes | Documented only |

## Modelling traps

* **The solid formulation changes the answer.** CalculiX runs use C3D8I for
  8-node hexahedra by default (C3D8 is about 14 % stiff in bending on a block two
  elements deep, C3D8R about 15 % soft). Twenty-node hexahedra use C3D20R, and
  C3D20 in buckling analyses, where C3D20R can give a spurious factor near zero.
  Change it per analysis in the Analysis Manager. A mesh exported without an
  analysis uses the export dialog's choice, which also starts at C3D8I.
* CalculiX linear shells S4/S3 can be 64 % wrong; keep the quadratic promotion on.
* MYSTRAN uses lumped mass; torsion frequencies on coarse meshes are low.
* Peak stresses from centre values are under-read.

## Program limitations

* MYSTRAN 19 cannot run CBEAM or CTRIA6 and rejects grounded springs.
* The **laminate strength check** takes MYSTRAN's ply stresses, or strains
  recovered from the nodal displacements of either solver, at element centres.
  Its limits on a solved composite model:
  * The MYSTRAN ply route has one stress point per ply, so ply surfaces, where
    bending stresses peak, are not evaluated. Choose *Nodal displacements* for
    bottom, middle and top of every ply.
  * The displacement route has no transverse shear: CalculiX results give no
    transverse or interlaminar shear stresses, and the curved-corner
    interlaminar tension check needs force resultants, which neither solver
    writes for composite elements.
  * On the `laminate_plate` fixture the MYSTRAN routes agree with lamination
    theory to 0.000 %. The CalculiX route (S8R, consistent edge loads) is within
    0.087 % on the two middle columns of elements and 2.2 % over all elements;
    with edge loads at corner nodes only it is 2 to 6 % out in the middle.
  * Folded and offset shells have not been checked.
* MYSTRAN 19.0.0 does not read a pressure on a solid element face. The pre-run
  check reports it as an error: use CalculiX, or apply nodal forces.
* **Connections in CalculiX** (see [Connections and fasteners](../theory/connections.md)):
  * A rigid connection is written as one `*RIGID BODY` over all its nodes, which
    makes the joined region rigid.
  * There is no bush element: rotational stiffness is left out, and a fastener's
    two reference nodes are moved to their midpoint in the written copy. A spring
    between separate points restrains rigid body rotation; the log says so.
  * A fastener along a direction that is not a basic axis keeps the diagonal of
    its stiffness in basic axes; the coupling terms are dropped.
* CalculiX has no CBUSH or shear panel element.
* Frequency response, transient and heat runs need CalculiX or NASTRAN-95,
  nonlinear runs CalculiX. Without NASTRAN-95 there is
  no direct frequency response; there is no response spectrum, complex modes or contact.
  The CalculiX reader keeps dynamic and plasticity keywords as text.
* **NASA NASTRAN-95** is built from NASA's 1995 source with a numerical patch to
  the symmetric decomposition (patch 06), judged on NASA's own demonstration
  problems. Its 8-node brick is about 14% too stiff in bending on a coarse mesh
  (shear locking: refine, or use 20-node bricks). It carried an "experimental"
  mark until 2026-12-23; the checks that lifted it are in
  [`docs/SOLVERS.md`](https://github.com/BennyGodwinM/FEMOS/blob/main/docs/SOLVERS.md#nastran-95-the-evidence-behind-the-build).
* **Code_Aster is marked experimental**: the translator was written from the
  program's documentation and has not been run against it. The manuals read
  are those of version 14, three major versions behind the current installer.
* **Elmer** carried the same mark until 2026-12-31, when Elmer 26.1 reproduced
  a closed form for each analysis offered and for each solid element kind
  (`docs/BENCHMARKS.md`, "Elmer"). Solids only; no lumped mass (the eigen
  solver of Elmer 26.1 stops with it, so the consistent mass is used and a
  warning says so); no reaction forces.
* **OpenRadioss / OpenCourant** runs one thing: the direct transient analysis
  of solid elements (8-node bricks, 4- and 10-node tetrahedra) and of 3- and
  4-node shells of a plain plate property, of elastic
  material, integrated explicitly. It was run against the OpenCourant build of
  2026-10-11 on closed forms (`docs/BENCHMARKS.md`). The time step of the
  analysis is only the interval between kept states; the solver picks its own
  stable step, so a fine or stiff mesh makes a long run. No contact, failure,
  laminates, prescribed motion or thermal loads. Plasticity (isotropic
  hardening along the yield curve) is solved only when it is switched on in
  the analysis; the other solvers then refuse the analysis, as they run it as
  linear. Constant-strain elements (4-node tetrahedra, 3-node shells) are
  about 1 % off in plastic flow; damping
  ratios are not applied (Rayleigh damping is); results are displacements,
  velocities, rotations of shell nodes, reaction forces and moments, and
  stresses (one value an element; shells on their top and bottom surfaces, in
  element axes), strains the same way with the tensor shear. The solver is
  not linear: it follows the
  deformed shape, so a pull stiffens a shell in bending and pressure follows
  the face, where the other solvers run this analysis as linear.
* **NASA NASTRAN-95** must be built from NASA's source
  ([`docs/NASTRAN95-BUILD.md`](https://github.com/BennyGodwinM/FEMOS/blob/main/docs/NASTRAN95-BUILD.md)).
  It runs static, modes, buckling, frequency response, transient and heat
  analyses; its dynamic results have no element stresses. It has no CBEAM, CBUSH, 6-node triangle,
  8-node shell or 10-node tetrahedron, so FEMOS refuses those. Its 8-node
  hexahedron locks in bending on coarse meshes. Modes that fail its own accuracy
  test are not shown (ask for more than you need). The stress axes of skewed
  shells were not checked. Six patches to NASA's source were needed, one of them
  correcting wrong static results.
* A CAD shape opened through Gmsh is not saved with the model.
* Gmsh 5.0.0 can hang on some curvature settings; FEMOS works around the
  known case. Set a time limit under *Preferences > Meshing* for unattended work.
* A rare stall has been seen with an iterative solver and several threads.
* No release has been published; Windows only.

## Strength methods

Many formulas and constants are **recalled from the literature and not compared
with printed copies**. Each theory page has a source-status section; the audit is
in [Sources](../theory/sources.md), and the unchecked ones are listed in the
[audit list](../theory/audit.md). None of the methods is approved by any
authority, and none replaces your company's approved methods.
