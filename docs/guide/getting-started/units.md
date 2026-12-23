---
title: Units
parent: Getting started
nav_order: 4
---

# Units

Stressfield, like Nastran and CalculiX, **carries no units**. A number is a
number. You choose a **consistent set** (one in which force = mass × acceleration
holds with no conversion factor) and enter every quantity in it. The model has a
units *label*, set from a script with `model.set_units`; it is never used in a
calculation.

| Set | Length | Force | Mass | Time | Stress | Density of steel | Gravity | E of steel |
|---|---|---|---|---|---|---|---|---|
| SI | m | N | kg | s | Pa | 7850 | 9.81 | 2.1e11 |
| SI, millimetre | mm | N | t (1000 kg) | s | MPa | 7.85e-9 | 9810 | 210000 |
| SI, millimetre and kilogram | mm | mN | kg | s | kPa | 7.85e-6 | 9810 | 2.1e8 |
| US inch | in | lbf | lbf·s²/in (slinch) | s | psi | 7.35e-4 | 386.1 | 30.0e6 |

The examples and tutorials use **N, mm, t, s**.

Two places are not unit-free and you should watch them:

* A rotational velocity load is entered in **revolutions per time**.
* The automatic meshing "size" and Gmsh's STEP unit conversion are lengths. CAD
  files are converted to millimetres by default (*Preferences > Meshing*).
