// L bracket, 60 x 40 legs, 8 thick, 20 wide, with a 6 mm fillet in the corner
// and a 6 mm hole in the upright.
// STEP: gmsh filleted-bracket.geo -0 -o filleted-bracket.step -format step
SetFactory("OpenCASCADE");
Box(1) = {0, 0, 0, 60, 20, 8};
Box(2) = {0, 0, 0, 8, 20, 40};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }
// The inner corner edge is the one at x = 8, z = 8.
e() = Curve In BoundingBox {7.9, -0.1, 7.9, 8.1, 20.1, 8.1};
v() = Volume{:};
Fillet{v()}{e()}{6}
Cylinder(100) = {-1, 10, 28, 10, 0, 0, 3};
w() = Volume{:};
w() -= {100};
BooleanDifference{ Volume{w()}; Delete; }{ Volume{100}; Delete; }
