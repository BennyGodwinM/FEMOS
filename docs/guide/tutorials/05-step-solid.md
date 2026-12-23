---
title: 5. STEP solid
parent: Tutorials
nav_order: 5
---

# Import STEP, mesh with tetrahedra, solve

**File:** `fixtures/step-gmsh/filleted-bracket.step`, an L bracket with a 6 mm
corner fillet and a 6 mm hole.

1. *File > New*; make a steel material (E = 210000, ν = 0.3, density 7.85e-9) and
   a **solid** property.
2. *File > Import > Geometry - Gmsh / OpenCASCADE (STEP, IGES, BREP)...* and
   choose the file. The *CAD Shape (Gmsh)* window lists solids, surfaces and
   curves with their extents.

![A STEP file opened through Gmsh](../assets/img/gmsh-import-step.png)

{:start="3"}
3. Select the surface lying at x = 60 and press *Fix* (degrees of freedom 1, 2, 3).
4. Select the surface lying at z = 40, enter Force (500, 0, 0) and press *Apply
   force*. This is the total force on the surface.
5. Element size 3, *Parabolic* and *Solid elements* on, property 1. Press *Mesh*.
   Result: **9061 nodes and 5103 Tet10**.

![The tetrahedral mesh](../assets/img/gmsh-tetmesh.png)

{:start="6"}
6. *File > Analysis Manager... > New*: MYSTRAN, Static. *Analyze*. The largest
   translation is **0.28377 mm**.

![Deformed bracket](../assets/img/gmsh-solved.png)

To reproduce it: `stressfield --solvers solvers --show gmsh:solved --shot bracket.png`.

## The built-in STEP reader and mesher

Without Gmsh, *File > Import > Geometry - built-in reader (STEP)...* reads STEP
files of a limited kind, and *Mesh > Geometry - Solid...* makes tetrahedra. For
`fixtures/step/bracket-fillet.stp` at size 4, aluminium, held at the top and
loaded by 2000 N downward at the end of the foot, it gives 4523 nodes, 2653
Tet10, largest translation 3.0410 mm and largest von Mises 360.08 MPa (nodal


average).

![The bracket read by the built-in STEP reader](../assets/img/step-import-bracket.png)

![Built-in reader and mesher](../assets/img/solid-solved.png)

A peak von Mises stress on a solid is only as good as the mesh at that place.
Refine before using it.
