<!-- DRAFT. Not sent or posted anywhere. -->
# Draft: SOL 105 with solid elements under-predicts the buckling factor when the preload carries shear

**Version:** MYSTRAN 19.0.0, released Windows x86_64 executable (`MYSTRAN Version 19.0.0   JUN 28 2026`).

## Summary
For a compact cantilever block of solid elements with a transverse tip load, the first buckling factor is about 17%
lower than CalculiX 2.24 gives on the same mesh, and the gap does not close as the mesh is refined. For the same block
in axial compression the two agree within a few percent.

## To reproduce
Block 100 x 20 x 20 mm, E = 210000, nu = 0.3, translations fixed at x = 0, 100 N in -Z on the face x = 100
(consistent nodal loads), 8-node hexahedra, `PSOLID` with `IN = 2`, `EIGRL` with 10 roots.

* MYSTRAN deck: [`mystran-solid-buckling/tip_10x2x2.bdf`](mystran-solid-buckling/tip_10x2x2.bdf)
* Same mesh and loads for CalculiX (C3D8I): [`mystran-solid-buckling/tip_10x2x2.inp`](mystran-solid-buckling/tip_10x2x2.inp)
* Axial comparison, 20x4x4, 1000 N: `fixtures/solid_block/solid_block_buckling_v2.bdf` and `.inp`

## Expected and obtained
Expected: the factor approaches the one of other solvers as the mesh is refined. Obtained (first positive factor):

| Case | Mesh (x, y, z) | MYSTRAN | CalculiX C3D8I | Difference |
|---|---|---|---|---|
| tip load | 10x2x2 | 7260 | 9346 | -22% |
| tip load | 20x4x4 | 7138 | 8757 | -19% |
| tip load | 40x8x8 | 7064 | 8569 | -18% |
| tip load | 60x10x10 | 7051 | 8545 | -18% |
| tip load, CTETRA10 / C3D10 | 20x4x4 | 6965 | 8543 | -18% |
| axial | 20x4x4 | 700.6 | 678.1 | +3% |

A separate 20-node-hexahedron solver written for this comparison, using the full geometric stiffness, gave 8523 for the
tip load (20x4x4), agreeing with CalculiX.

## Suspected cause (hypothesis, not tested in MYSTRAN)
From reading `Source/EMG/EMG5/HEXA.f90` at tag `19.0.0` on GitHub (in summary and short excerpts), the differential
stiffness appears to be assembled as `int(w^T (tr(S) I - S) w) dV`, with `w = curl(u)/2` the rotation and `S` the
preload stress. The complete linearised term is `int(S_ij u_k,i u_k,j) dV`; keeping only rotations drops every strain
contribution to the displacement gradient. The comparison solver reproduces MYSTRAN's numbers closely (not exactly) with
the rotation-only term (7043 against 7064 on the fine mesh). The routine seems to have a disabled `ELSE` branch that
looks like the complete term; it has not been built or tried. Please treat all of this as a lead to check, not a
diagnosis. The tetrahedron source was not read.
