---
title: Panes and toolbars
parent: Reference
nav_order: 2
---

# Panes

| Pane | What it holds |
|---|---|
| Model Info | The model tree: coordinate systems, geometry, connections, model items, mesh, groups, analyses, results. Tick boxes show or hide; the tools on top expand, hide, copy, delete and activate |
| Entity Editor | Property grid of the selected entity, and the forms for new elements, loads and constraints |
| Meshing Toolbox | Mesh Creation (Node, Nodes on Line, Element, Mesh Between, Extrude / Revolve, Copy / Move), Mesh Editing (Merge Nodes, Split / Convert, Update Elements, Renumber, Delete), Mesh Quality and Checks (Mesh Quality, Check Model, Meshing Options), Surface and Mesh Sizing |
| Messages | What happened, with filters for information, warnings, errors and commands; copy, save, clear |
| Data Table | Model or result values as a table; copy, or save as CSV |
| PostProcessing | Output set, deformed shape, contour vector, range, legend, markers, query, animation, criteria plot, vector plot, freebody |
| Strength Checks | *Checks* on results and *Calculators* for hand calculations |
| Script | Editor, output, recorder, script settings |

The **Analysis Manager** is a window, not a pane, with five tabs: *Setup* (title,
solver, type, subcases, output requests, solution method and the fields of the
chosen type; among them damping against frequency, the constants of radiation
and the passes of a film coefficient against temperature), *Functions* (tables of value against time, frequency or temperature used by
loads), *Extra deck text*, *Deck preview* and *Jobs / Monitor*.

**Charting** (*Model > Analysis > Charting...*, or *Chart...* in the
PostProcessing pane) is also a window. It plots up to six series against time or
load factor, frequency, mode frequency, buckling mode or subcase, shows complex
results as magnitude and phase or as real and imaginary parts, saves the series
as CSV, and can make output sets at a chosen number of phase angles.

![Charting a transient response](../assets/img/chart-transient.png)

![The analysis types offered for CalculiX](../assets/img/analysis-types.png)

Commands of the Connect menu, *Tools > Measure* and *Mass Properties*, *Modify >
Move To, Rotate To, Project* and *Color*, *Model > Output*, *Group* operations
and the hex mesh and mid-surface tools each open a floating form. F1 opens this
guide at the page for what is open.

## Features behind the commands

**Connect and fasteners.** *Automatic* finds parts (one per property, or per
group) within a tolerance and ties them as rigid, interpolation, spring or glued
connections; *Find Connections* previews the pairs. *Connection Region* does the
same between chosen groups and *Connector* between chosen slave nodes and master
elements. *Fastener* puts a spider on each plate and a bush between them, with
stiffness typed in or taken from the joint calculator. *Connection Property*
edits or deletes one, and Model Info lists each. See
[Connections and fasteners](../theory/connections.md).

**Measure.** Distance from node to node, point to point, or node to a line or
plane; the angle at three typed nodes (the vertex second); or the angle between
two element normals.

**Mass Properties.** Length, area, volume, mass, centre of gravity and inertia
(about the centre of gravity and the system origin) of the picked elements, else
the whole model, in the chosen coordinate system.

**Project.** Moves the picked nodes onto a plane, a line through two nodes,
element faces, a geometry surface or a geometry curve, as one undo step.

**Colour by.** *Colour elements by* offers element type, property, material,
group (the first that holds the element), element id or one colour, with a legend
for property, material and group. A colour set with *Modify > Color* wins.

**Output Calculate and Envelope.** *Expression* makes a vector from others, such
as `sqrt([T1]^2 + [2:T2]^2)`, using `+ - * / ^`, `abs`, `sqrt`, `min` and `max`.
*Envelope* makes a new output set with the maximum, minimum or absolute maximum
over chosen sets, plus the governing set of each value. *Linear combination*
adds sets with factors, such as `1:1.5, 2:-1`.

**Automatic groups.** *Group > Automatic Add* makes one group per property,
material or element type. Their rules keep the members following the model.

**Help.** F1 opens the page for the open dialog, else for Preferences or About,
else for the pane under the pointer.

**Element formulation.** Each analysis chooses it in the Analysis Manager, under
*Element formulation*; *Preferences > Solvers* sets the choice for new analyses.
The defaults include C3D8I for CalculiX 8-node hexahedra and PSOLID `IN=2` for
MYSTRAN.

**Criteria plot.** Elements are coloured pass or fail on the output vector chosen
for the contour, which it replaces. A nodal vector is judged by the worst node of
each element. The condition, the limits, *show failing only* and the value labels
are in the PostProcessing pane; the count of failing elements is written to the
Messages pane and to the graphics window.

**Vector plot.** Arrows for displacements, reaction forces or applied loads at
the grids, coloured by size, or for the two principal stresses of each shell at
its centre (tension and compression in their own colours, the chosen face). The
longest arrow is a set fraction of the model size. Applied loads are drawn from
the results, so MYSTRAN must have been asked for them.

**Freebody display.** Select the elements of one side of a cut, or a group, and
run *View > Results Display > Freebody Display*. At each grid the arrow is the
force on that freebody: minus the sum of what the chosen elements put on the
grid, so loads, reactions and the neighbouring elements together. The total force
and moment are taken over the grids shared with other elements (or over the grids
you selected) about their middle, or about a point you give. On a cantilever cut
at any station, the clamped side carries the applied load, and its moment about
the cut is the load times the distance to it. It needs a grid point force balance
in the results: tick *Grid point forces* in the Analysis Manager and run MYSTRAN.
CalculiX writes no such balance (its reaction forces can be drawn with the vector
plot), and the Elmer and NASTRAN-95 translators do not read one.

**Averaging options.** The PostProcessing pane sets the conversion, where not to
average, the common direction of shell components and corner values: see
[Results, averaging and recovery](../theory/results.md).

**Equilibrium check.** Static results record applied load against reactions and
warn above the tolerance set in *Preferences > Solvers*.

# Toolbars

Standard, View, View Orient, Model, Select, Entity Display, Post, Script,
Geometry, Solids / Mesh, Loads / Constraints, Panes. Their icons run the menu
commands of the same names; hover for the name.

![The Meshing Toolbox](../assets/img/mesh-toolbox.png)
