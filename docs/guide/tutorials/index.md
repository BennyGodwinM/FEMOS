---
title: Tutorials
nav_order: 3
has_children: true
---

# Tutorials

Each tutorial uses files that are in the repository, and gives the numbers that a
build of 23 December 2026 produced with MYSTRAN 19.0.0, CalculiX 2.24 and Gmsh
5.0.0. Units are N, mm, t, s throughout.

Copy a deck to a folder of your own before solving it: job folders are made
beside the model.

1. [Import a Nastran deck and solve it on MYSTRAN](01-nastran-mystran.md)
2. [The same model on CalculiX, and comparing the two](02-calculix-compare.md)
3. [Build a plate by hand](03-hand-mesh.md)
4. [A plate with a hole: geometry and Gmsh](04-plate-with-hole.md)
5. [A STEP solid: import, tetrahedral mesh, solve](05-step-solid.md)
6. [Normal modes and animation](06-modes.md)
7. [Strength checks and the report](07-strength.md)
8. [Scripting](08-scripting.md)

The commands below assume a POSIX-style or PowerShell prompt in the repository
folder, and that `stressfield` stands for the built executable.
