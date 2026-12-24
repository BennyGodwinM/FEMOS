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

The second audit of 2026-12-23 covered rows F, B, L, M, P and T, and a third on
the same day rows Q and V. Only the rows below are left.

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

No rows left. The three quadrilateral measures (aspect ratio, skew, taper) were
compared with published definitions and pinned on hand-worked shapes: see
"sf-mesh" in [Sources](sources.md) and [Mesh quality metrics](mesh-quality.md).
J. Robinson's papers, to which the measures are usually credited, were not read.

## Reference values used to verify solver results

No rows left. The six values (shear-flexible column, elastica, slab conduction,
two beam frequencies, lateral-torsional buckling) were recomputed by solving
their governing equations numerically and agree: see "Reference values of the
benchmarks" in [Sources](sources.md). The books usually cited for them were
not read.

## Counts

| Group | unverified | recalled | own choice | Total |
|---|---|---|---|---|
| Fastened joints | 1 | 0 | 0 | 1 |
| Bonded joints | 0 | 0 | 1 | 1 |
| Composite laminates | 0 | 0 | 0 | 0 |
| Metallic strength and stability | 1 | 0 | 1 | 2 |
| Composite and sandwich panels | 1 | 0 | 1 | 2 |
| Fatigue and damage tolerance | 0 | 0 | 0 | 0 |
| Mesh quality metrics | 0 | 0 | 0 | 0 |
| Verification reference values | 0 | 0 | 0 | 0 |
| **Total** | **3** | **0** | **3** | **6** |
