---
title: 3. A plate by hand
parent: Tutorials
nav_order: 3
---

# Build a plate with the meshing tools

A cantilever 200 × 80 × 2 mm in aluminium, 10 × 4 quadrilaterals, 100 N downward
on the tip. It is the same mesh that `examples/scripts/build_plate.rhai` builds,
so you can check your work against it.

The expected numbers below come from running that script and solving its model.
The toolbox steps describe the forms; the mesh they make has the same geometry,
though node ids may be numbered differently.

1. *File > New*.
2. *Model > Material > New...*. In the Entity Editor set E = 73100, ν = 0.33,
   density 2.78e-9.
3. *Model > Property > New Shell Property*: material 1, thickness 2.
4. Open the **Meshing Toolbox** pane. In *Node*, create the corners
   (0, 0, 0), (200, 0, 0), (200, 80, 0), (0, 80, 0).
5. In *Mesh Between*: method *4 corner nodes*, property 1, corners the four node
   ids in order round the face, *Divisions 1-2* = 10, *Divisions 1-4* = 4.
   Press *Apply*. You get 55 nodes and 40 elements.

![Mesh Between](../assets/img/mesh-between.png)

The picture shows a tapered, graded example of the same tool.

{:start="6"}
6. In *Mesh Quality*, check the quality measures. A rectangle mesh is perfect.

![Mesh quality contour](../assets/img/mesh-quality.png)

{:start="7"}
7. *Model > Constraint > New Constraint Set*, then *Constraint > Nodal...*: pick
   the five nodes at x = 0 (drag a box) and hold degrees of freedom 123456.
8. *Model > Load > New Load Set*, then *Load > Nodal...*: pick the five nodes at
   x = 200, force, component (0, 0, −20) on each.
9. *File > Analysis Manager... > New*: MYSTRAN, Static, that load set and
   constraint set. *Analyze*.

## Expected

| Quantity | Value |
|---|---|
| Model mass | 0.08896 kg (2.78e-9 × 200 × 80 × 2 t) |
| Largest translation | **65.558 mm** at the tip |
| Largest top von Mises (element centre) | 338.32 MPa |
| Beam theory F L³ / (3 E I) with I = 80·2³/12 | 68.40 mm |

The plate is 4 % stiffer than the beam formula, which ignores the lateral
restraint of a wide clamped strip. The deflection is more than 30 times the
thickness, so a real part would need a nonlinear analysis; this is a meshing
exercise, not a design check.
