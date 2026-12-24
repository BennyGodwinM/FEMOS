---
title: Benchmarks
parent: Verification
nav_order: 1
---

# Benchmarks

Each value goes through the whole chain: fixture deck read, deck written, solver
run, results read back. Percentages are (value − closed form) / closed form.
Units N, mm, s. CalculiX runs solve linear shells as S8R/S6, bars as B31 and
hexahedra as **C3D8I**, the application's default for analyses (see
[limitations](limitations.md)).

| Case | Quantity | Closed form | MYSTRAN | % | CalculiX | % |
|---|---|---|---|---|---|---|
| Beam cantilever<!-- bench: =beam_cantilever; tip deflection --> | tip deflection | 1.4881 | 1.4881 | −0.00 | 1.4855 | −0.18 |
| Beam cantilever<!-- bench: =beam_cantilever; frequency 1 --> | frequency 1, Hz | 16.71 | 16.63 | −0.45 | 16.75 | +0.21 |
| Plate cantilever<!-- bench: =plate_cantilever; tip deflection --> | tip deflection | 4.7620 | 4.6719 | −1.89 | 4.6021 | −3.36 |
| Plate cantilever<!-- bench: =plate_cantilever; frequency 1 --> | frequency 1, Hz | 41.78 | 42.11 | +0.79 | 42.72 | +2.24 |
| Plate cantilever<!-- bench: =plate_cantilever; buckling factor --> | buckling factor 1 | 345.40 | 350.87 | +1.59 | 353.96 | +2.48 |
| Plate, pressure<!-- bench: =plate_pressure; centre deflection --> | centre deflection | 0.4225 | 0.4362 | +3.23 | 0.4224 | −0.02 |
| Plate, pressure<!-- bench: =plate_pressure; frequency 1 --> | frequency 1, Hz | 245.90 | 241.90 | −1.63 | 246.01 | +0.04 |
| Solid block<!-- bench: =solid_block; tip deflection --> | tip deflection | 0.012276 | 0.011547 | −5.94 | 0.011916 | −2.93 |
| Solid block<!-- bench: =solid_block; frequency 1 --> | frequency 1, Hz | 1671.00 | 1678.99 | +0.48 | 1653.16 | −1.07 |
| Solid block<!-- bench: =solid_block; buckling factor --> | buckling factor 1 | 673.60 | 700.64 | +4.01 | 678.08 | +0.67 |
| Tet block<!-- bench: =solid_block_tet; tip deflection --> | tip deflection | 0.012276 | 0.012004 | −2.22 | 0.012004 | −2.22 |
| Tet block<!-- bench: =solid_block_tet; frequency 1 --> | frequency 1, Hz | 1671.00 | 1643.66 | −1.64 | 1643.66 | −1.64 |

**Closed forms.** Beam and plate cantilevers: tip load F L³/(3 E I) and
Euler-Bernoulli frequencies; plate buckling: the Euler column (the wide-plate
value 379.6 N is an upper bound). Pressure plate: thin plate theory, simply
supported, 0.00406235 p a⁴/D. Solid column buckling: Euler with the Engesser shear
correction (formula re-derived numerically, not read in its source). Solid frequencies
are against Euler-Bernoulli theory, which is slightly high for so short a block.

## Further analysis types

CalculiX 2.24 except where a solver is named; hexahedra C3D8I. Limits and full
rows are in `docs/BENCHMARKS.md`. *Re-derived* means the reference value was not read
from a document but recomputed by solving its governing equation numerically:
see [Sources](../theory/sources.md).

| Case | Result | Reference | Error % |
|---|---|---|---|
| Large deflection of a cantilever, deflection/L (elastica, re-derived)<!-- bench: Cantilever large deflection --> | 0.301692 | 0.30172 | -0.009 |
| Same at three times the load<!-- bench: P L^2/(EI) = 3, deflection --> | 0.603190 | 0.60325 | -0.010 |
| Plastic bar, elongation<!-- bench: Plastic bar; elongation --> | 3.133333 | 3.133333 | 0.000 |
| Conduction with film, end temperature<!-- bench: Conduction + film --> | 31.0345 | 31.0345 | 0.000 |
| Conduction with surface flux<!-- bench: surface flux q --> | 120.000 | 120.000 | 0.000 |
| Transient conduction at 100 s (series, re-derived)<!-- bench: Transient conduction --> | 9.1592 | 9.0343 | +1.38 |
| Same at 200 s<!-- bench: same at 200 s --> | 31.2775 | 31.3290 | -0.16 |
| Held bar, thermal stress, MYSTRAN<!-- bench: Bar held at both ends --> | 252.000 | 252 | 0.000 |
| Frequency response at resonance, peak<!-- bench: Single freedom --> | 0.100000 | 0.1 | 0.000 |
| Structural damping G = 0.1, resonance peak<!-- bench: Same oscillator, structural damping --> | 0.100000 | 0.1 | 0.000 |
| Half-sine pulse, modal, largest displacement<!-- bench: Half-sine pulse --> | 0.017319 | 0.017320 | -0.008 |
| Step load, modal, peak<!-- bench: Step load, undamped --> | 0.020000 | 0.02 | -0.002 |
| Damped step load, peak<!-- bench: Step load, zeta --> | 0.018536 | 0.018545 | -0.048 |
| Ramp load, half way, modal<!-- bench: Ramp over --> | 0.005025 | 0.005 | +0.51 |
| Pinned beam frequency, Hz (re-derived)<!-- bench: Pinned beam 1000 --> | 23.4775 | 23.4533 | +0.10 |
| Same under axial tension, Hz (re-derived)<!-- bench: axial tension P --> | 33.1847 | 33.1680 | +0.05 |
| Radiating shell plate, equilibrium temperature<!-- bench: Radiating shell plate -->| 417.8410 | 417.7295 | +0.027 |
| Shell fin with convection, mid span<!-- bench: Shell fin with convection -->| 35.6315 | 35.6292 | +0.006 |
| Shell strip with uniform flux, free end<!-- bench: Shell strip, uniform flux -->| 47.7788 | 47.7778 | +0.002 |
| Film coefficient against temperature, surface rise<!-- bench: Film coefficient rising -->| 39.2561 | 39.2572 | -0.003 |
| Damping table, second resonance peak<!-- bench: second resonance peak -->| 0.062500 | 0.062500 | 0.000 |

## Stress concentration

Plate with a hole, 200 × 100 × 2 mm, 20 mm hole, 10 kN, reference peak 157.0 MPa
(Heywood Kt 2.512 on net section; the formula matches a secondary source, see [Sources](../theory/sources.md)). Built-in mesher:

| Divisions on the hole | 56 | 96 | 144 | 192 |
|---|---|---|---|---|
| Largest von Mises, MPa | 125.2 | 142.7 | 146.1 | 150.8 |

With Gmsh at 96 divisions, [tutorial 4](../tutorials/04-plate-with-hole.md) gets
144.22 MPa. The values approach the reference from below and have not reached it.

## Re-run them

With the solvers in `solvers\`:

```
cargo run -p sf-solve --example benchmarks
```

This **overwrites `docs/BENCHMARKS.md`** in your copy of the repository. The
fixtures, their decks and the unedited solver outputs are under `fixtures/`; the
hand calculations are described in `fixtures/README.md`.
