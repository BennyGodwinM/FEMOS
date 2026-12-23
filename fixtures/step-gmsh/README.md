# STEP files written by Gmsh 5.0.0 (OpenCASCADE 8.0.1)

Test input for the CAD import through Gmsh. Each `.step` was written from the
`.geo` of the same name:

    gmsh <name>.geo -0 -o <name>.step -format step -nopopup

| File | Shape (mm) |
|---|---|
| `bar.step` | prismatic bar 100 x 20 x 10 (end displacement in tension: F L / (E A)) |
| `box-with-hole.step` | the same bar with a 6 mm hole through the 10 mm thickness |
| `filleted-bracket.step` | L bracket with a 6 mm corner fillet and a 6 mm hole |
