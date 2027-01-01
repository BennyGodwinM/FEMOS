---
title: What it is and is not
parent: Getting started
nav_order: 1
---

# What FEMOS is and is not

**It is** a desktop program that builds or imports a finite element model, writes
a solver deck, runs the solver, reads the results back and displays them, and
runs hand-calculation strength checks on them.

**It is not a solver.** Stiffness matrices, eigenvalues and stresses come from
MYSTRAN or CalculiX. FEMOS's own numbers are those of the strength checks
and of the post-processing (averaging, extremes, totals).

## What works today

* Nastran bulk data and CalculiX/Abaqus input decks, in and out; MYSTRAN F06 and
  CalculiX FRD/DAT results in.
* Static, normal modes, linear buckling and thermal stress on MYSTRAN and
  CalculiX.
* On CalculiX also prestressed modes, nonlinear static (large displacement,
  plasticity), steady and transient heat transfer, modal frequency response and
  modal and direct transient response
  ([what each solver can run](../theory/finite-elements.md#analysis-types)).
* With the optional OpenRadioss / OpenCourant solver, transient response by
  explicit integration of solids and 3- and 4-node shells. Switch
  **Plasticity** on in the analysis and the materials follow their yield
  curves; the other solvers run a transient analysis as linear and refuse it
  then ([limits](../verification/limitations.md)).
* Hand-built meshes, 2D geometry and simple solids, meshing with Gmsh or a
  built-in mesher, STEP/IGES/BREP import through Gmsh.
* Contours, deformed shapes, animation, charts, tables, strength margins, HTML
  reports.
* Scripting (Rhai), recording, running without a window.

## What it does not do

* No released version: the installer is scripted (see [`docs/RELEASING.md`](https://github.com/BennyGodwinM/FEMOS/blob/main/docs/RELEASING.md)) but nothing is published.
* Connections tie parts together (rigid, interpolation, spring, glued,
  fastener); there is no sliding contact.
* No separate volume entity and no per-region mesh controls.
* Direct frequency response only with NASTRAN-95; no response spectrum, complex
  modes or contact
  analysis.
* It does not convert units.
* NASA NASTRAN-95 runs static, modes, buckling, frequency response, transient
  and heat analyses, and you build it
  yourself from NASA's source (NASA publishes no Windows program).

The few commands marked *not yet available* are listed in
[Menus and commands](../reference/menus.md).
