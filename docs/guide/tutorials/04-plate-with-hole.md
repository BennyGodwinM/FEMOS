---
title: 4. Plate with a hole
parent: Tutorials
nav_order: 4
---

# Geometry, Gmsh meshing and a stress concentration

A plate 200 × 100 × 2 mm with a central 20 mm hole, in aluminium (E = 71000 MPa,
ν = 0.33), pulled by 10 kN.

## Geometry

1. *File > New*; make the material and a shell property of thickness 2.
2. *Geometry > Rectangle...*: corner (−100, −50, 0), width 200, height 100,
   *Make surface* off.
3. *Geometry > Curve - Circle...*: centre (0, 0, 0), normal (0, 0, 1), radius 10.
4. *Geometry > Surface - Boundary...*: pick the four sides and the circle.

![Surface with a hole](../assets/img/geom-surface-hole.png)

## Mesh with Gmsh

{:start="5"}
5. *Mesh > Mesh Control...*: 96 divisions on the hole.
6. *Mesh > Geometry - Surface...*: element size 5, property 1, quadrilaterals.

![A Gmsh surface mesh](../assets/img/gmsh-mesh-hole.png)

This picture shows the plate with no size on the hole (857 nodes). With 96
divisions on the hole the mesh has **2256 nodes and 2158 elements** (2138 Quad4,
20 Tria3).

## Load, hold, solve

{:start="7"}
7. *Model > Load > On Geometry...*: the right edge, *Total force* (10000, 0, 0).
8. *Model > Constraint > On Geometry...*: the left edge, degrees of freedom 1, 3,
   4 and 5; then one corner point of that edge, degree of freedom 2.
9. *File > Analysis Manager... > New*: MYSTRAN, Static. *Analyze*.

![Von Mises stress round the hole](../assets/img/geom-solved-hole.png)

## Result

| Quantity | Value |
|---|---|
| Largest translation | 0.14898 mm |
| Largest von Mises (bottom face, averaged at nodes) | **144.22 MPa**, on the hole edge |
| Net-section stress P / ((W − d) t) | 62.5 MPa |
| Reference peak, Kt = 2.512 on net section (Heywood) | 157.0 MPa |

The Heywood factor is recalled, **not compared with the printed source**. The
mesh value is 8 % below it. The solver's stresses are at element centres and the
program averages them to the nodes, so a peak at a free edge is under-read. To
converge, refine the hole (more divisions) until the peak stops changing; the
[verification page](../verification/benchmarks.md) shows such a series.

To reproduce this exact model and picture:

```
stressfield --solvers solvers --show geom:solved-hole --shot hole.png
```
