---
title: Benchmarks
parent: Verification
nav_order: 1
---

# Benchmarks

Each value goes through the whole chain: fixture deck read, deck written, solver
run, results read back. Percentages are (value − closed form) / closed form.
Units N, mm, s. CalculiX runs solve linear shells as S8R/S6, bars as B31 and
hexahedra as **C3D8I** (the application's default is C3D8, see
[limitations](limitations.md)).

| Case | Quantity | Closed form | MYSTRAN | % | CalculiX | % |
|---|---|---|---|---|---|---|
| Beam cantilever | tip deflection | 1.4881 | 1.4881 | −0.00 | 1.4855 | −0.18 |
| Beam cantilever | frequency 1, Hz | 16.71 | 16.63 | −0.45 | 16.75 | +0.21 |
| Plate cantilever | tip deflection | 4.7620 | 4.6719 | −1.89 | 4.6021 | −3.36 |
| Plate cantilever | frequency 1, Hz | 41.78 | 42.11 | +0.79 | 42.72 | +2.24 |
| Plate cantilever | buckling factor 1 | 345.40 | 350.87 | +1.59 | 353.96 | +2.48 |
| Plate, pressure | centre deflection | 0.4225 | 0.4362 | +3.23 | 0.4224 | −0.02 |
| Plate, pressure | frequency 1, Hz | 245.90 | 241.90 | −1.63 | 246.01 | +0.04 |
| Solid block | tip deflection | 0.012276 | 0.011547 | −5.94 | 0.011916 | −2.93 |
| Solid block | frequency 1, Hz | 1671.00 | 1678.99 | +0.48 | 1653.16 | −1.07 |
| Solid block | buckling factor 1 | 673.60 | 700.64 | +4.01 | 678.08 | +0.67 |
| Tet block | tip deflection | 0.012276 | 0.012004 | −2.22 | 0.012004 | −2.22 |
| Tet block | frequency 1, Hz | 1671.00 | 1643.66 | −1.64 | 1643.66 | −1.64 |

**Closed forms.** Beam and plate cantilevers: tip load F L³/(3 E I) and
Euler-Bernoulli frequencies; plate buckling: the Euler column (the wide-plate
value 379.6 N is an upper bound). Pressure plate: thin plate theory, simply
supported, 0.00406235 p a⁴/D. Solid column buckling: Euler with the Engesser shear
correction (formula recalled, not checked against its source). Solid frequencies
are against Euler-Bernoulli theory, which is slightly high for so short a block.

## Stress concentration

Plate with a hole, 200 × 100 × 2 mm, 20 mm hole, 10 kN, reference peak 157.0 MPa
(Heywood Kt 2.512 on net section, recalled and unverified). Built-in mesher:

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
