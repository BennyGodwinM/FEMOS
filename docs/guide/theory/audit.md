---
title: Audit list of unchecked formulas
parent: Theory manual
nav_order: 10
---

# Audit list: formulas and constants still to check

Every formula or constant used by FEMOS, or quoted by its documents as a
reference value, whose status is **unverified** (no source giving it was read) or
**recalled** (written from memory of a source). Work through it with the printed
references and record the outcome in `docs/theory/SOURCES.md`.

**The references named here are themselves recalled.** Titles, authors, editions,
chapter and article numbers have not been checked; confirm each before relying on
it. Where a row says *own choice* there is nothing to check against: it needs an
engineering decision.

Status words:

* **unverified**: listed as `no source found` in [Sources](sources.md).
* **recalled**: written from memory, outside that audit.
* **own choice**: chosen by the project.

Rows that were compared with a secondary source (`matches secondary` in
[Sources](sources.md)) or re-derived (`derived: agrees`) are not repeated here,
although most of them have not been
compared with the original publication either. Huth, Swift, Tate-Rosenfeld,
Boeing and Grumman flexibility are in that group.

The second audit of 2026-12-23 covered rows F, B, L, M, P and T. Only the rows
below are left from those groups. Rows Q and V were not audited.

## Fastened joints

| No | Item | In FEMOS | Status | Check against (recalled) | Tried |
|---|---|---|---|---|---|
| F2 | Shear-out angle | θ = 40° | unverified | Bruhn (1973), ch. D1 | One web page states 40° for lugs (https://mechanicalc.com/reference/lug-analysis); no primary source. Bruhn not read |

## Bonded joints

| No | Item | In FEMOS | Status | Check against (recalled) | Tried |
|---|---|---|---|---|---|
| B3 | Bond interaction exponents | 2, 2 | own choice | none | Documented in the joints note, section 5.4 |

## Composite laminates

No rows left.

## Metallic strength and stability

| No | Item | In FEMOS | Status | Check against (recalled) | Tried |
|---|---|---|---|---|---|
| M5 | Koiter | 1.2x^0.4 − 0.65x^0.8 + 0.45x^1.2 | unverified | W. T. Koiter (1943), effective width of flat plates | Searched the web, NTRS, the NASA manual, TN 3781 and TN 3784 |
| M11 | Three-way interaction | Rc + Rb^1.75 + Rs² | own choice | none | none |

## Composite and sandwich panels

| No | Item | In FEMOS | Status | Check against (recalled) | Tried |
|---|---|---|---|---|---|
| P2 | Core shear exponent | 2 | unverified | Hexcel, *HexWeb Honeycomb Sandwich Design Technology* | The Hexcel guide gives no interaction |
| P8 | Anisotropy threshold | 0.1 | own choice | none | No threshold found in NASA TP-3568 |

## Fatigue and damage tolerance

No rows left.

## Mesh quality metrics

| No | Item | In FEMOS | Status | Check against (recalled) |
|---|---|---|---|---|
| Q1 | Quadrilateral aspect ratio | longer / shorter midline | recalled | J. Robinson, quadrilateral shape parameters (CRE papers, 1980s) |
| Q2 | Quadrilateral skew | 90° minus the acute angle between midlines | recalled | Robinson, as above |
| Q3 | Quadrilateral taper | largest deviation of the four diagonal-triangle areas | recalled | Robinson, as above (normalisation is own) |

## Reference values used to verify solver results

These are not used in any calculation of the program. They are the "closed form"
side of some benchmarks.

| No | Item | Value or formula | Status | Check against (recalled) |
|---|---|---|---|---|
| V1 | Engesser shear correction of the Euler column | P = P_E/(1 + P_E/(kGA)), k = 5/6 | recalled | Timoshenko and Gere, section 2.17 |
| V2 | Elastica of an end-loaded cantilever | deflection and shortening ratios 0.30172, 0.05643, 0.60325, 0.25442 | recalled | K. E. Bisshopp and D. C. Drucker, *Quarterly of Applied Mathematics* 3 (1945) |
| V3 | Transient conduction in a slab, series solution | insulated-face temperatures 9.0343, 31.3290 | recalled | H. S. Carslaw and J. C. Jaeger, *Conduction of Heat in Solids*, 2nd ed. (1959) |
| V4 | Pinned beam natural frequency | f1 = (π/(2L²))√(EI/(ρA)) | recalled | R. D. Blevins, *Formulas for Natural Frequency and Mode Shape* |
| V5 | Frequency of a pinned beam under axial tension | f1 √2 at a tension equal to the Euler load | recalled | Blevins, as above |
| V6 | Lateral-torsional buckling of a cantilever | 4.013 √(E Iz G J)/L² (end load); π √(E Iz G J)/(2L) (end moment) | recalled | Timoshenko and Gere ch. 6 |

## Counts

| Group | unverified | recalled | own choice | Total |
|---|---|---|---|---|
| Fastened joints | 1 | 0 | 0 | 1 |
| Bonded joints | 0 | 0 | 1 | 1 |
| Composite laminates | 0 | 0 | 0 | 0 |
| Metallic strength and stability | 1 | 0 | 1 | 2 |
| Composite and sandwich panels | 1 | 0 | 1 | 2 |
| Fatigue and damage tolerance | 0 | 0 | 0 | 0 |
| Mesh quality metrics | 0 | 3 | 0 | 3 |
| Verification reference values | 0 | 6 | 0 | 6 |
| **Total** | **3** | **9** | **3** | **15** |
