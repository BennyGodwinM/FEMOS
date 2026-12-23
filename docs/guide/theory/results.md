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
| Off (*Convert to nodes* unticked) | No combination: each element is one colour |

*Keep apart at* (PostProcessing pane) limits the combination. The default,
*Property, thickness and normal breaks*, does not average across a change of
property or of thickness at the node, or between shell normals turned more than
a right angle from each other. The other choices are *Nothing*, *Property
boundaries* and *Material boundaries*. Only visible elements take part, so hiding
elements can change the values at the boundary of what is left.

*Common direction* (on by default) turns shell components given in element axes
to the basic X axis projected on each element (basic Y where the element is
normal to X) before averaging. *Corner values* (off by default) contours the
values at element corners, where the output set holds them.

The mean is not weighted by area or angle. A fold or T-junction of up to a right
angle is averaged across, mixing surfaces with different stress directions; keep
apart at property boundaries or show unaveraged values there.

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

Each static subcase also gets an **equilibrium check**, recorded with its output
set: the applied forces (point forces, pressures integrated over their faces,
gravity) are compared with the reactions. An imbalance above the tolerance
(*Preferences > Solvers*, 1000 ppm, that is 0.1 %; 0 turns it off) is warned
about. Only forces are balanced, not moments. For gravity on distorted elements
next to a support the CalculiX correction is approximate.

## Buckling and mode shapes

Eigenvector amplitudes are arbitrary; only the shape and the frequency or factor
mean anything.
