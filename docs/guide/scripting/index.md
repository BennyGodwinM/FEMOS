---
title: Scripting
nav_order: 7
has_children: true
---

# Scripting

Scripts are written in [Rhai](https://rhai.rs), a small language that reads like
the C family, and saved as `.rhai` files. They can build and edit models, make
geometry and meshes, run the solvers, check strength and drive the window. The
full list of functions is the [API reference](api.md), generated from the code.

## Run a script

* In the window: *Tools > Script > Editor*, open a file, *Run*. One run is one
  Undo step. After an error, *Stop* or a limit, the model is unchanged (files the
  script already wrote stay written; removing output sets is outside Undo).
* Without the window:

```
femos [model file] --run script.rhai [--arg name=value]... [--allow <folder>]... [--json]
```

A worked run is in [tutorial 8](../tutorials/08-scripting.md).

## First script

The first line, `// femos-api: 1.1`, names the API version the script needs.
Scripts that start with the older `// stressfield-api:` still run.

```rust
// femos-api: 1.1
let al = model.add_isotropic("Aluminium", 72000.0, 0.33, 2.8e-9);
let skin = model.add_shell_property("Skin", al, 2.0);
let n = [];
for p in [[0, 0], [100, 0], [100, 50], [0, 50]] {
    n.push(model.add_node(p[0], p[1], 0));
}
model.add_element("Quad4", skin, n);
print(`Mass: ${model.mass_summary().mass}`);
```

While you type, the Script pane offers the functions that fit and shows the
signature of the current call; its **?** button opens a searchable list of every
function, and the line of an error is marked.

## What a script can reach

No network. The only programs it can cause to run are the solvers and Gmsh, and
only ones you have named or allowed; a run without a window needs
`--trust <program>=<sha256>` or the setting `analysis.approved` for any other.
Files only in the model's folder, the scripts folder, the script's folder and
folders you add. It cannot write programs or command files, or change protected
settings. There are limits on operations, script time, solver waiting time and
output. A script **can** change or delete anything in the open model and
overwrite files in the granted folders: read other people's scripts before
running them.

Exit codes, `--json`, the version and deprecation rules and the table of which
menu command maps to which function are in
[SCRIPTING.md](https://github.com/BennyGodwinM/stressfield/blob/main/docs/SCRIPTING.md).
