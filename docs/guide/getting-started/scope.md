---
title: What it is and is not
parent: Getting started
nav_order: 1
---

# What Stressfield is and is not

**It is** a desktop program that builds or imports a finite element model, writes
a solver deck, runs the solver, reads the results back and displays them, and
runs hand-calculation strength checks on them.

**It is not a solver.** Stiffness matrices, eigenvalues and stresses come from
MYSTRAN or CalculiX. Stressfield's own numbers are those of the strength checks
and of the post-processing (averaging, extremes, totals).

## What works today

* Nastran bulk data and CalculiX/Abaqus input decks, in and out; MYSTRAN F06 and
  CalculiX FRD/DAT results in.
* Static, normal modes and linear buckling runs on MYSTRAN and CalculiX;
  nonlinear static and steady heat decks for CalculiX.
* Hand-built meshes, 2D geometry and simple solids, meshing with Gmsh or a
  built-in mesher, STEP/IGES/BREP import through Gmsh.
* Contours, deformed shapes, animation, tables, strength margins, HTML reports.
* Scripting (Rhai), recording, running without a window.

## What it does not do

* No installer and no released version.
* No connections/contact tools (the Connect menu is not yet available).
* No mass properties from CAD, no measure tool, no output-vector calculator.
* Frequency response and transient analyses can be set up, but CalculiX cannot
  run them and a Nastran deck needs a hand-written `SOL` line.
* It does not convert units.
* NASTRAN-95 appears among the solver settings but is not built or working.

The full list of commands marked *not yet available* is in
[Menus and commands](../reference/menus.md).
