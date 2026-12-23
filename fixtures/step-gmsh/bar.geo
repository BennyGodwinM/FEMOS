// Plain prismatic bar 100 x 20 x 10 mm: end displacement in tension is F L / (E A).
// STEP: gmsh bar.geo -0 -o bar.step -format step
SetFactory("OpenCASCADE");
Box(1) = {0, 0, 0, 100, 20, 10};
