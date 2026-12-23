---
title: Results, averaging and recovery
parent: Theory manual
nav_order: 2
---

# Results, averaging and recovery

## Where stresses come from

Stressfield does not recover stresses itself. It displays what the solver wrote.

* **MYSTRAN**: one value per element, at the element centre. Shells have a
  bottom (`Plate Bot`) and top (`Plate Top`) surface.
* **CalculiX**: values at nodes, from CalculiX's own extrapolation on its
  expanded solid mesh, mapped back to your nodes.

A centre value under-reads a peak at an edge, a hole or a fillet. Refine the mesh
until the value stops changing.

## Turning element values into a picture

For an elemental vector the contour can combine the elements meeting at a node:

| Choice | Value at a node |
|---|---|
| Average (default) | Arithmetic mean of the values of the visible elements at that node |
| Maximum | Largest of them |
| Minimum | Smallest of them |
| Off (*Average element values* unticked) | No combination: each element is one colour |

*Split* limits the combination to elements with the same **property** or
**material**, so that a step in stress at a change of thickness or material is not
smeared. Default: no split. Only visible elements take part, so hiding elements
can change the values at the boundary of what is left.

The mean is not weighted by area or angle. Averaging across a fold or a
T-junction mixes surfaces that have different stress directions; split by
property or show unaveraged values there.

Min/max markers report the extreme of **what is shown**, which after averaging is
usually smaller than the extreme element value. *List > Output > Summary* reports
the extremes of the vector itself.

## Deformed shape

Nodes are moved by the translation vector times a scale. The automatic scale makes
the largest movement 5 % of the model size (a setting). Read the scale in the
view's title line. Rotations are not drawn.

## Totals

The summary adds the nodal components of applied loads and of constraint forces.
Use them to check equilibrium. Sums smaller than 1e-9 of the largest are shown as
zero. CalculiX reactions omit distributed loads acting on constrained nodes.

## Buckling and mode shapes

Eigenvector amplitudes are arbitrary; only the shape and the frequency or factor
mean anything.
