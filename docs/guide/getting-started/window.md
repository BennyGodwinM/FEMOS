---
title: The window
parent: Getting started
nav_order: 3
---

# The window

![Dark theme](../assets/img/dark.png)

![Light theme](../assets/img/light.png)

* **Menu bar**: File, Tools, Geometry, Connect, Model, Mesh, Modify, List,
  Delete, Group, View, Window, Help.
* **Toolbars** (12): Standard, View, View Orient, Model, Select, Entity Display,
  Post, Script, Geometry, Solids / Mesh, Loads / Constraints and Panes. Drag a
  toolbar by its grip to move, float or dock it on any edge. Choose which show
  under *Tools > Toolbars*.
* **Panes** (8): Model Info (the model tree), Entity Editor, Meshing Toolbox,
  Messages, Data Table, PostProcessing, Strength Checks, Script. Drag a caption
  bar to dock, tab or float a pane; the pin hides it to an edge strip.
  *Tools > Reset Pane Layout* puts them back.
* **Graphics views**: *Window > New View* opens another
  view of the same model; tile, cascade or tab them from the *Window* menu.
  Each view has its own camera and display settings.
* **Appearance**: dark (true black), light or as Windows is set; the accent,
  greys, corner radius and density are under *File > Preferences > Appearance*
  (see [Preferences](../reference/preferences.md#appearance)).
* **Status bar**: node and element counts, the active property, load set,
  constraint set, group, output set and vector, and the running job.

## Mouse (defaults)

| Action | Mouse |
|---|---|
| Pick | Left click; drag a box; Ctrl adds or removes |
| Rotate | Middle drag, or Alt + left drag |
| Pan | Shift + middle drag, or right drag |
| Zoom | Ctrl + middle drag, Shift + right drag, or the wheel |

All are editable under *Preferences > Graphics*. See
[Keyboard shortcuts](../reference/shortcuts.md).

## Layouts

Panes, toolbars and views can be saved as a named layout (*Window > Save Layout
As*) and written to a file. Two layouts are built in: "FEMAP default" and
"Classic".
