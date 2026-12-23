---
title: Home
nav_order: 1
---

# FEMOS user guide

**F**inite **E**lement **M**odelling for **O**pen **S**olvers. FEMOS is a finite element **pre- and post-processor** for Windows, written
in Rust, in the FEMAP style of working: a model tree, a graphics window, property
editors, a meshing toolbox. It drives open-source **solvers** (MYSTRAN and
CalculiX) and an open-source mesher (Gmsh), and has a toolbox of hand-calculation
**strength checks**.

![The main window with the example model](assets/img/dark.png)

This guide is for a stress engineer who already knows FEMAP and Nastran. It
describes the program as it is, including what it cannot do.

| Part | What is in it |
|---|---|
| [Getting started](getting-started/index.md) | Scope, installation, the window, units |
| [Tutorials](tutorials/index.md) | Eight worked examples with the numbers to expect |
| [Reference](reference/index.md) | Menus, panes, preferences, file formats, command line, shortcuts |
| [Theory manual](theory/index.md) | Elements, results, strength methods, sources |
| [Verification](verification/index.md) | Benchmarks, known limitations, known solver defects |
| [Scripting](scripting/index.md) | The script pane, the command line, the API |
| [Licences](licences.md) | FEMOS and third-party software |

## Read this before using a result

* **Pre-release software.** No version has been released.
* **Not certified or qualified** for airworthiness, pressure equipment or any
  other regulated use. Nothing here claims fitness for a purpose.
* **You check the results.** Solvers and formulas can be wrong. Several cases
  where a solver returns a wrong number without saying so are listed under
  [Known solver defects](verification/limitations.md).
* Many strength formulas have **not been compared with the printed source**.
  Each theory page says which; see [Sources](theory/sources.md).

FEMAP, Nastran and Abaqus are trademarks of their owners. FEMOS is not
affiliated with them; the names are used only to describe compatibility and style.
