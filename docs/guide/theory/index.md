---
title: Theory manual
nav_order: 5
has_children: true
---

# Theory manual

The first two pages describe the finite element background as it applies to
Stressfield and its solvers. The method pages are copied from the theory notes
kept beside the code, unchanged in every formula, assumption, validity range and
source status.

**Source status matters.** A formula marked *recalled* or *unverified* was
written from memory of a source and has not been compared with a printed copy.
Check it against the source before relying on it.

| Page | Covers |
|---|---|
| [Finite elements and solvers](finite-elements.md) | Element types, shells, mass, eigenvalues, buckling |
| [Results, averaging and recovery](results.md) | What a contour shows |
| [Metallic strength](metallic.md) | Yield, plasticity, columns, crippling |
| [Panels](panels.md) | Panel buckling and stiffened panels |
| [Composite laminates](laminates.md) | Lamination theory and failure criteria |
| [Connections and fasteners](connections.md) | What Connect builds and what each solver is given |
| [Joints](joints.md) | Fasteners, bolt groups, bonded joints, lugs |
| [Fatigue and damage tolerance](fatigue.md) | S-N, strain-life, crack growth |
| [Mesh quality metrics](mesh-quality.md) | Definitions of the checks |
| [Sources and their status](sources.md) | Audit of formulas and constants |
| [Audit list](audit.md) | What is still to be checked against printed sources |
