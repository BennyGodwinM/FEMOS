# STEP test files

Written for the `sf-step` tests (not exported from any CAD system). Lengths in
millimetres unless stated.

| File | What it holds | Expected |
|---|---|---|
| `box.stp` | prismatic bar 100 x 10 x 20, product "Bar" | 1 solid, 6 faces, volume 20000 |
| `plate-hole.stp` | plate 60 x 40 x 5 with a 12 mm hole (seam edge) | 1 solid, 7 faces, volume (2400 - 36 pi) x 5 |
| `cylinder-inch.stp` | cylinder r 1, h 4 in **inches** | volume 4 pi cubic inches |
| `bracket-fillet.stp` | L bracket, 6 mm inner fillet, 20 wide | 9 faces, volume (1000 + 36 (1 - pi/4)) x 20 |
| `nurbs-top.stp` | 10 x 10 x 5 block with a biquadratic B-spline top | volume 500 + 300/9 |
| `assembly.stp` | one 10 mm cube placed twice with transformations | 2 solids |
| `unsupported.stp` | a cube plus a surface of revolution, an annotation and colours | 1 solid; the rest counted or warned |
| `broken.stp` | `box.stp` cut off inside a record | error naming the line |
