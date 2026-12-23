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
stressfield --run composite_layup_sweep.rhai
stressfield --run plate_hole_study.rhai --solvers <solvers folder>
stressfield --run solver_comparison.rhai --solvers <solvers folder>
stressfield --run strength_report.rhai --solvers <solvers folder>
stressfield --run regression.rhai --solvers <solvers folder> --json
```

| Script | Output |
|---|---|
| `build_plate` | 55 nodes, 40 elements, mass 0.08896 kg; saves `output/plate.sfm` |
| `max_displacement` | maximum displacement 4.671871 at node 22 |
| `batch_margins` | 5 margins to `output/margins.csv`; lowest −0.7207 in `compression`, output set 4 |
| `panel_study` | 20 cases to CSV; lightest passing t = 1.6 mm at 125 mm pitch, margin 0.1614 |
| `composite_layup_sweep` | first-ply margin of [0/+a/-a/90]s for seven angles; best 30°, margin 0.07 |
| `plate_hole_study` | hole of 20, 30, 40 mm: Kt 2.511, 2.355, 2.241, within 0.4 % of the closed form |
| `solver_comparison` | three decks on MYSTRAN and CalculiX, differences 0.2 % to 3.2 % |
| `strength_report` | `output/strength.html`; minimum margin 3.74 |
| `regression` | six numbers against `decks/limits.csv`; exit code 1 if one has moved |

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
// stressfield-api: 1.1
app.view("top");
app.style("wire");
model.put("group", #{id: 3, title: "Group 3", elements: [], nodes: []});
app.select_all("element");
app.fit();
```

![A recording](../assets/img/script-recording.png)

A recording replays onto the model it was made on. Geometry, meshing,
connections, solver runs and strength checks are recorded too.
