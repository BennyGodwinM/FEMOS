---
title: Scripting
nav_order: 7
has_children: true
---

# Scripting

Scripts are written in [Rhai](https://rhai.rs), a small language that reads like
the C family, and saved as `.rhai` files. They can build and edit models, import
and export decks, read results, run hand calculations and drive the window. The
full list of functions is the [API reference](api.md), generated from the code.

## Run a script

* In the window: *Tools > Script > Editor*, open a file, *Run*. One run is one
  Undo step. After an error, *Stop* or a limit, the model is unchanged (files the
  script already wrote stay written; removing output sets is outside Undo).
* Without the window:

```
stressfield [model file] --run script.rhai [--arg name=value]... [--allow <folder>]...
```

A worked run is in [tutorial 8](../tutorials/08-scripting.md).

## First script

```rust
// stressfield-api: 1.0
let al = model.add_isotropic("Aluminium", 72000.0, 0.33, 2.8e-9);
let skin = model.add_shell_property("Skin", al, 2.0);
let n = [];
for p in [[0, 0], [100, 0], [100, 50], [0, 50]] {
    n.push(model.add_node(p[0], p[1], 0));
}
model.add_element("Quad4", skin, n);
print(`Mass: ${model.mass_summary().mass}`);
```

## What a script can reach

No network and no other programs. Files only in the model's folder, the scripts
folder, the script's folder and folders you add. It cannot write programs or
command files, or change settings. There are limits on operations, time and
output. A script **can** change or delete anything in the open model and overwrite
files in the granted folders: read other people's scripts before running them.

## Not available from scripts yet

Running a solver, meshing tools, geometry and CAD import, most strength
calculators of the pane, and writing strength check definitions field by field.
