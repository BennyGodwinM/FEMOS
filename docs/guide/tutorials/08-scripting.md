---
title: 8. Scripting
parent: Tutorials
nav_order: 8
---

# Run example scripts and record a macro

The examples are in `examples/scripts/`. Copy that folder somewhere and run them
from inside it: they write into `output/`.

```
stressfield --run build_plate.rhai
stressfield --run max_displacement.rhai
stressfield --run batch_margins.rhai
stressfield --run panel_study.rhai
```

| Script | Output |
|---|---|
| `build_plate` | 55 nodes, 40 elements, mass 0.08896 kg; saves `output/plate.sfm` |
| `max_displacement` | maximum displacement 4.671871 at node 22 |
| `batch_margins` | 5 margins to `output/margins.csv`; lowest −0.7207 in `compression`, output set 4 |
| `panel_study` | 20 cases to CSV; lightest passing t = 1.6 mm at 125 mm pitch, margin 0.1614 |

Then solve the plate that the first script built:

```
stressfield output/plate.sfm --solvers <solvers folder> --analyze all
```

Largest translation: **65.558 mm**.

## In the window

*Tools > Script > Editor* opens the Script pane. Open a file and press *Run*;
output appears below the editor.

![The Script pane after a run](../assets/img/script-pane.png)

## Record a macro

1. Press *Record* (Script pane, Script toolbar or *Tools > Script*).
2. Change the view, set wireframe, create a group, autoscale.
3. Press *Record* again. The pane holds a script such as:

```rust
// stressfield-api: 1.0
app.view("top");
app.style("wire");
model.put("group", #{id: 3, title: "Group 3", elements: [], nodes: []});
app.command("select_all_element");
app.fit();
```

![A recording](../assets/img/script-recording.png)

A recording replays onto the model it was made on. Meshing tools, geometry and
CAD import have no script functions yet.
