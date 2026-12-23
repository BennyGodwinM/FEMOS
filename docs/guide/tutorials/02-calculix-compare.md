---
title: 2. CalculiX and comparison
parent: Tutorials
nav_order: 2
---

# The same model on CalculiX

Continue from [tutorial 1](01-nastran-mystran.md), with the model and its
MYSTRAN results still open.

1. *File > Analysis Manager... > New*.
2. Title *Static CalculiX*, solver *CalculiX*, type *Static*, load set 2,
   constraint set 1.
3. Look at *Solution method*. **Promote linear shells to quadratic (S8R, S6) for
   the solve** is selected: CalculiX's linear shells are too stiff in some cases
   (see [Finite elements](../theory/finite-elements.md)). Stressfield solves a
   copy with midside nodes and brings the results back to your nodes. SPOOLES is
   held to one thread because the bundled build can return wrong results with
   more.
4. Press *Analyze*: *largest translation 4.6021 at node 22*.

![CalculiX result](../assets/img/solved-calculix.png)

## Compare

There is no dedicated compare command. Each run adds an **output set**; step
between them with the Post toolbar or choose them in the PostProcessing pane,
where *common scale and range* keeps both on the same colours.

| Quantity | MYSTRAN | CalculiX | Difference |
|---|---|---|---|
| T3 at node 22, mm | −4.6719 | −4.6021 | 1.49 % |
| Beam theory 4.762 mm, error | −1.89 % | −3.36 % | |
| Largest top von Mises, MPa | 65.89 (element 1 centre) | 84.44 (node 12) | not comparable |

The stresses differ mainly because they are **at different places**. The MYSTRAN
reader gives one value per element, at its centre. CalculiX writes stresses at
nodes, so node 12 on the clamped edge can be read. Compare stresses at the same
location before concluding that solvers disagree.

## A second comparison you should know about: solid hexahedra

Stressfield writes 8-node hexahedra to CalculiX as **C3D8 by default**, which is
stiff in bending. The benchmark tables use **C3D8I**. On
`fixtures/solid_block/solid_block.inp` (two elements through the depth) the mean
tip deflection is:

| CalculiX element | Tip deflection, mm | Against 0.012276 mm |
|---|---|---|
| C3D8 (default) | 0.010510 | −14.4 % |
| C3D8I | 0.011915 | −2.9 % |

To use C3D8I, open *File > Export > CalculiX input...*, set the 8-node
hexahedron to C3D8I and export once. The choice is remembered and analysis runs
use it too.
