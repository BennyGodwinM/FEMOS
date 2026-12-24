---
title: Finite elements and solvers
parent: Theory manual
nav_order: 1
---

# Finite elements as used here

A static analysis solves \( K u = f \): stiffness matrix, nodal displacements,
nodal loads. Stresses are recovered from the displacements element by element.
Which element formulation is used is decided by the **solver**, from the card or
type FEMOS writes.

## What each element becomes

| FEMOS element | MYSTRAN (Nastran card) | CalculiX type |
|---|---|---|
| Rod | CROD | T3D2 |
| Bar | CBAR | B31 (default) |
| Beam | CBEAM: **MYSTRAN 19 cannot run it** | B31 (default) |
| Spring | CELAS1 / CELAS2 (a grounded spring is rejected) | SPRINGA, SPRING2 or SPRING1 |
| Bush | CBUSH | **not available** |
| Mass | CONM2 | MASS |
| Tria3 | CTRIA3 | S3, solved as S6 by default |
| Quad4 | CQUAD4 | S4, solved as S8R by default |
| Tria6 | CTRIA6: **MYSTRAN 19 cannot run it** | S6 |
| Quad8 | CQUAD8 | S8R (default) |
| Shear panel | CSHEAR | **not available** |
| Tetra4 / Tetra10 | CTETRA | C3D4 / C3D10 |
| Penta6 / Penta15 | CPENTA | C3D6 / C3D15 |
| Hexa8 | CHEXA (`IN` = 2) | **C3D8I** by default; C3D8 or C3D8R selectable per analysis |
| Hexa20 | CHEXA | C3D20R (default); C3D20 in buckling analyses |
| Rigid | RBE2 | *RIGID BODY or *KINEMATIC |
| Interpolation | RBE3 | DCOUP3D |

CalculiX accepts composite layups only on 8-node quadrilaterals and 6-node
triangles, and not a 2D anisotropic (MAT2) material.

## Analysis types

| Type | MYSTRAN | CalculiX |
|---|---|---|
| Linear static | yes (SOL 101) | yes (*STATIC) |
| Normal modes | yes (SOL 103) | yes (*FREQUENCY) |
| Linear buckling | yes (SOL 105) | yes (*BUCKLE) |
| Thermal stress | yes (temperature load) | yes (temperature load) |
| Prestressed modes | no | yes |
| Nonlinear static: large displacement, plasticity | no | yes |
| Heat transfer, steady and transient, with convection, radiation, shell and volume loads | no | yes |
| Film coefficient against temperature | no | steady only |
| Modal damping tabled against frequency | no | yes |
| Frequency response, modal | no | yes |
| Transient response, modal and direct | no | yes |
| Frequency response (direct), response spectrum, complex modes | no | no |

"No" for MYSTRAN means that version 19.0.0 accepts only static, modes and
buckling (SOL 101, 103, 105 and 31). Contact is not modelled: it can only be
added as extra deck lines. NASA NASTRAN-95 (built from NASA's source) runs
static, modes, buckling, frequency response (direct and modal), transient
(direct and modal) and heat transfer (radiation in steady analyses only). It is
the only one here that offers direct frequency response. What that proves, and
how its cards differ from MSC/NX decks, is in `docs/SOLVERS.md`.

The evidence behind each entry is in
[`docs/SOLVERS.md`](https://github.com/BennyGodwinM/FEMOS/blob/main/docs/SOLVERS.md),
and the check values in [Benchmarks](../verification/benchmarks.md).

The deck readers take frequency, transient, heat, film, radiation and damping
definitions back into analyses, loads and functions (see [Files](../reference/files.md)).
What the model cannot hold, plasticity among it, is kept as text and listed in
the import report.

## Damping and time or frequency functions

A modal frequency response or transient run takes a viscous damping ratio for
every mode, a table of ratios by mode number, a function of frequency, or
Rayleigh coefficients.
**Structural damping G** adds G/2 to every ratio. A structurally damped mode and
a viscous mode with ratio G/2 give the same amplitude at resonance,
F/(k G); away from resonance they differ.

**Damping against frequency** takes a function of frequency whose values are a
critical damping ratio, a quality factor Q (ratio 1/(2Q)) or a structural
damping G (ratio G/2). FEMOS finds the natural frequencies first and gives each
mode the value of the table at its own frequency.

A function (Analysis Manager, Functions) scales a load against time or
frequency. Its points can be typed or read from a CSV file (heading lines are
skipped), and either axis can be logarithmic. A half-sine pulse one natural
period long on an undamped oscillator reproduces Duhamel's integral to 0.01 %
at the peak (see [Benchmarks](../verification/benchmarks.md)).

## Heat loads and radiation

Convection and radiation act on a face of a solid or on either surface of a
shell; a flux acts on a face, and heat generation is per unit volume. A face
radiating to an ambient at T_a loses eps sigma (T^4 - T_a^4) on the absolute
scale, so the Stefan-Boltzmann constant and absolute zero are settings of the
analysis in the units of the model; the Analysis Manager offers the values that
fit the units label, and a run is refused where they are missing or do not fit.
A plate heated with a flux q and radiating from one side settles at
(q/(eps sigma) + T_a^4)^(1/4). A thin fin losing heat from both surfaces
follows cosh(m(L - x))/cosh(mL) with m^2 = 2h/(kt).

A film coefficient can be a function of the surface temperature. CalculiX has
no such table, so a steady solution is repeated with the coefficient of the last
temperatures until it stops changing (the number of solutions and the change to
stop at are settings); transient heat is refused. The check values are in
[Benchmarks](../verification/benchmarks.md).

## Shells in CalculiX

CalculiX turns every shell into a solid element through the thickness. Its linear
shells S4 and S3 become very stiff in bending in some meshes:

| Case | Reference | S4/S3 as modelled | S8R/S6 |
|---|---|---|---|
| Plate under pressure, centre deflection, mm | 0.4225 | 0.1506 (−64 %) | 0.4224 |
| Same plate, first frequency, Hz | 245.9 | 401.35 (+63 %) | 246.01 |
| Cantilever plate, tip deflection, mm | 4.762 | 4.5352 (−4.8 %) | 4.6021 (−3.4 %) |

FEMOS therefore **promotes linear shells to quadratic for the solve** (a
setting, on by default). It adds midside nodes to a temporary copy, keeps
pressures on their element and nodal loads on the corner nodes, holds a midside
node where both ends of its edge are held, solves, and brings the results back to
your nodes. Your model is not changed. More data:
[Benchmarks](../verification/benchmarks.md).

## Mass

A modes analysis solves \( (K - \omega^2 M) \phi = 0 \), with frequency
\( f = \omega / 2\pi \). A **lumped** mass matrix puts mass at the nodes (diagonal);
a **consistent** one uses the element shape functions. MYSTRAN 19.0.0 offers only
lumped mass, CalculiX only consistent mass. There is no choice to make, but the
two differ on coarse meshes, most for rotation and torsion modes.

## Eigenvalue extraction

MYSTRAN: Lanczos (EIGRL, default), Givens (needs mass on every free degree of
freedom, so it fails for shell and bar models), modified Givens (small models)
and inverse power (lowest root only). CalculiX: Lanczos (ARPACK) only.

## Linear buckling

A static load case gives a stress state \( \sigma_0 \) and from it the geometric
stiffness \( K_g \). The buckling factors \( \lambda \) solve

$$ (K + \lambda K_g)\,\phi = 0 $$

and the critical load is \( \lambda \) times the applied load. A negative factor
means buckling under the reversed load. It is a **linear** estimate: no
imperfections, no pre-buckling deflection, no plasticity.

Two solver pitfalls, both of which return a number with no error:

1. **CalculiX can miss the lowest factor** when few modes are requested. On one
   <!-- bench: 1 -> 12223 + 4 -> 8570 -->
   block: 1 mode requested gave a factor of 12223, 2 gave 10321, 3 gave 8744, 6
   gave 8569. FEMOS asks for at least 6 and reports the lowest.

2. **MYSTRAN's geometric stiffness for solid elements is incomplete**, about 17 %
   low under a transverse (shear) preload on a compact block and about +3 % under
   axial load. FEMOS warns. See [limitations](../verification/limitations.md).

## Equation solvers

MYSTRAN: sparse direct (SuperLU, default) or banded direct (LAPACK). CalculiX:
SPOOLES direct (default), or iterative with diagonal or Cholesky scaling (solid
models). PARDISO and PaStiX are not in the bundled build.
