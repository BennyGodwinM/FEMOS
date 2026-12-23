// Prismatic bar 100 x 20 x 10 mm with a 6 mm hole through the thickness.
// STEP: gmsh box-with-hole.geo -0 -o box-with-hole.step -format step
SetFactory("OpenCASCADE");
Box(1) = {0, 0, 0, 100, 20, 10};
Cylinder(2) = {50, 10, -1, 0, 0, 12, 3};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }
