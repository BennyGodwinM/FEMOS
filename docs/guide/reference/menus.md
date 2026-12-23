---
title: Menus and commands
parent: Reference
nav_order: 1
---

# Menus and commands

This is the whole menu bar of the build the guide describes. **Not yet
available** means the entry is shown greyed out and does nothing. Forms that open
from the Geometry and Mesh menus are also in the Meshing Toolbox pane.

![The File menu](../assets/img/menu-file.png)

## File

| Command | What it does |
|---|---|
| New | Empty model (Ctrl+N) |
| Open... | Open a `.sfm` model, or import a deck or results by file type (Ctrl+O) |
| Save | Save the model and its results (Ctrl+S) |
| Save As... | Save under a new name (Ctrl+Shift+S) |
| Recover Unsaved Work... | Open recovery copies left by an earlier session |
| Import > Nastran bulk data (.bdf, .dat, .nas)... | Read a Nastran deck |
| Import > CalculiX / Abaqus input (.inp)... | Read a CalculiX or Abaqus deck |
| Import > Results... | Load F06, FRD or DAT results onto the model |
| Import > Geometry - Gmsh / OpenCASCADE (STEP, IGES, BREP)... | Open CAD through Gmsh |
| Import > Geometry - built-in reader (STEP)... | Open STEP with the built-in reader |
| Export > Nastran bulk data... | Write a Nastran deck, with flavour and field options |
| Export > CalculiX input... | Write a CalculiX deck; the element choices are also used by analysis runs |
| Analyze | Run the active analysis |
| Analysis Manager... | Set up, check, preview, run and monitor analyses |
| Preferences... | All settings |
| Recent > (a file) | Open a recent file |
| Recent > Clear Recent Files | Empty the list |
| Exit | Close the program |

## Tools

| Command | What it does |
|---|---|
| Undo | Ctrl+Z |
| Redo | Ctrl+Y |
| Model Info | Show or hide the pane |
| Entity Editor | Show or hide the pane |
| Meshing Toolbox | Show or hide the pane |
| Messages | Show or hide the pane |
| Data Table | Show or hide the pane |
| PostProcessing | Show or hide the pane |
| Strength Checks | Show or hide the pane |
| Script | Show or hide the pane |
| Toolbars > (each of the 12 toolbars) | Show or hide it |
| Toolbars > Customize... | Choose toolbar contents |
| Toolbars > Reset Toolbars | Back to the default arrangement |
| Reset Pane Layout | Back to the default panes |
| Switch Dark / Light Theme | Change theme |
| Script > Editor | Open the Script pane |
| Script > Run Script File... | Choose a script file and run it |
| Script > Stop Script | Stop a running script |
| Script > Record Script | Start or stop recording |
| Measure... | Distance (node to node, point to point, node to line or plane) or angle (three nodes, element normals) |
| Mass Properties... | Length, area, volume, mass, centre of gravity and inertia of the picked elements or the whole model, in any coordinate system |
| Check Model... | Model checks in the Meshing Toolbox |

## Geometry

| Command | What it does |
|---|---|
| Point... | Create a point |
| Curve - Line... | Line between two points |
| Curve - Arc > 3 Points... | Arc through three points |
| Curve - Arc > Center... | Arc from centre, start, end |
| Curve - Circle... | Circle |
| Curve - Spline... | Spline through points |
| Rectangle... | Rectangle, optionally with its surface |
| Fillet... | Fillet between two lines |
| Split Curve... | Split a curve |
| Intersect Curves... | Intersect curves |
| Surface - Boundary... | Plane surface inside a closed set of curves |
| Surface - Ruled... | Surface between curves |
| Surface - Extrude... | Extrude a curve |
| Surface - Revolve... | Revolve a curve |
| Copy / Move... | Translate, rotate, reflect or scale geometry |
| Delete... | Delete geometry |
| Options... | Tolerances and built-in mesher settings |
| Solid > Box... | Box solid |
| Solid > Cylinder... | Cylinder solid |
| Solid > Extrude Surface... | Solid by extrusion |
| Solid > Revolve Surface... | Solid by revolution |
| Solid > From Surfaces... | Solid from a closed set of surfaces |
| Volume | **Not yet available**: a solid is a closed set of surfaces (*Geometry > Solid*); there is no separate volume entity |

## Connect

| Command | What it does |
|---|---|
| Automatic... | Find parts (properties or groups) within a tolerance and join them |
| Connection Property... | Edit the title and stiffness of a connection, or delete it |
| Connection Region... | Automatic connection between chosen groups |
| Connector... | Join chosen slave nodes to chosen master elements |
| Fastener... | Two RBE3 spiders joined by a bush, between two plates or two nodes |

## Model

| Command | What it does |
|---|---|
| Coord Sys > New... | New coordinate system |
| Coord Sys > Edit Selected | Edit in the Entity Editor |
| Node > New... | New node |
| Node > Edit Selected | Edit in the Entity Editor |
| Element > New... | New element form |
| Element > Edit Selected | Edit in the Entity Editor |
| Material > New... | New material |
| Material > Edit Selected | Edit in the Entity Editor |
| Property > New Shell Property | Homogeneous shell |
| Property > New Laminate Property | Ply layup |
| Property > New Bar Property | Bar |
| Property > New Beam Property | Beam |
| Property > New Rod Property | Rod |
| Property > New Solid Property | Solid |
| Property > New Shear Property | Shear panel |
| Property > New Spring Property | Spring |
| Property > New Bush Property | Bush |
| Load > New Load Set | Empty load set |
| Load > New Combination | Scaled sum of load sets |
| Load > Nodal... | Force, moment or temperature on nodes |
| Load > Elemental... | Pressure on elements |
| Load > Body... | Gravity, rotation, default temperature |
| Load > On Geometry... | Load on curves, surfaces or points |
| Constraint > New Constraint Set | Empty constraint set |
| Constraint > Nodal... | Fix degrees of freedom of nodes |
| Constraint > Equation... | Constraint equation |
| Constraint > On Geometry... | Constraint on geometry |
| Analysis > Analysis Manager... | As on the File menu |
| Analysis > New... | New analysis |
| Analysis > Analyze | Run the active analysis |
| Analysis > Charting... | Plot results against time, load factor, frequency, mode or subcase |
| Output > Vector... | Rename, copy or delete an output vector (needs output sets) |
| Output > Set... | Rename, copy or delete an output set (needs output sets) |
| Output > Calculate... | Expression, envelope or linear combination of output sets (needs output sets) |
| Output > Summary | Extremes and totals of the active output set |

## Mesh

| Command | What it does |
|---|---|
| Mesh Control... | Divisions, size or bias on curves |
| Size on Surface... | Element size on a surface |
| Geometry - Curve... | Mesh curves with line elements |
| Geometry - Surface... | Mesh surfaces |
| Geometry - Solid... | Mesh solids with tetrahedra |
| Region... | **Not yet available**: the meshers take no per-region controls yet; size curves and surfaces instead |
| Between... | Structured mesh between nodes |
| Extrude... | Sweep elements along a vector |
| Revolve... | Sweep elements about an axis |
| Copy... | Copy translated |
| Radial Copy... | Copy rotated |
| Scale... | Copy scaled |
| Rotate... | Copy rotated |
| Reflect... | Mirrored copy |

## Modify

| Command | What it does |
|---|---|
| Edit Selected | Edit the selected entity |
| Copy Selected | Copy the selected entity |
| Move To... | Move nodes or geometry points to coordinates or onto a node |
| Rotate To... | Turn nodes about a centre so that one direction aligns with another |
| Project... | Project nodes onto a plane, line, element faces, geometry surface or curve |
| Color... | Set or clear the colour of elements or of properties |
| Move By... | Move nodes and elements |
| Rotate By... | Rotate nodes and elements |
| Merge Nodes... | Merge coincident nodes, with preview |
| Split / Convert... | Split, combine, refine, change element order, reverse normals |
| Update Elements... | Change element properties |
| Renumber... | Renumber nodes and elements |

## List

List prints the entities of one kind to the Messages pane.

| Command | What it does |
|---|---|
| Coord Sys | List coordinate systems |
| Node | List nodes |
| Element | List elements |
| Material | List materials |
| Property | List properties |
| Load Set | List load sets |
| Load Combination | List combinations |
| Load | List loads |
| Constraint Set | List constraint sets |
| Group | List groups |
| Analysis | List analyses |
| Output > Summary | Extremes and totals of the active output set |

## Delete

A delete that would leave a dangling reference is refused.

| Command | What it does |
|---|---|
| Selected | Delete the selection (Del) |
| Coord Sys | Delete coordinate systems |
| Node | Delete nodes |
| Element | Delete elements |
| Material | Delete materials |
| Property | Delete properties |
| Load Set | Delete load sets |
| Load Combination | Delete combinations |
| Load | Delete loads |
| Constraint Set | Delete constraint sets |
| Group | Delete groups |
| Analysis | Delete analyses |

## Group

| Command | What it does |
|---|---|
| New Group | Empty group |
| Activate Selected | Make the selected item active |
| Operations... | Union, intersection, subtraction or difference of groups, or add related entities |
| Automatic Add... | One rule-driven group per property, material or element type; edit its rules |

## View

| Command | What it does |
|---|---|
| Rotate... | Rotate the view by angles |
| Autoscale | Fit the model (Ctrl+A) |
| View Select... | Pick a standard view (F5) |
| View Options... | Display options (Shift+F6) |
| Redraw | Redraw |
| Panes > Model Info | Show or hide |
| Panes > Entity Editor | Show or hide |
| Panes > Meshing Toolbox | Show or hide |
| Panes > Messages | Show or hide |
| Panes > Data Table | Show or hide |
| Panes > PostProcessing | Show or hide |
| Panes > Strength Checks | Show or hide |
| Panes > Script | Show or hide |
| Orientation > Isometric | Standard view |
| Orientation > Top (XY) | Standard view |
| Orientation > Bottom | Standard view |
| Orientation > Front (XZ) | Standard view |
| Orientation > Back | Standard view |
| Orientation > Right (YZ) | Standard view |
| Orientation > Left | Standard view |
| Orientation > Dimetric | Standard view |
| Orientation > Trimetric | Standard view |
| Render Style > Shaded with edges | Style |
| Render Style > Shaded | Style |
| Render Style > Wireframe | Style |
| Render Style > Hidden line | Style |
| Show > Nodes | Toggle |
| Show > Elements | Toggle |
| Show > Node labels | Toggle |
| Show > Element labels | Toggle |
| Show > Loads | Toggle |
| Show > Constraints | Toggle |
| Show > Coordinate systems | Toggle |
| Show > View axes | Toggle |
| Show > Contour legend | Toggle |
| Show > Perspective | Toggle |
| Show > Geometry points | Toggle |
| Show > Geometry curves | Toggle |
| Show > Geometry surfaces | Toggle |
| Pick > Elements | What a click picks |
| Pick > Nodes | What a click picks |
| Pick > Points | What a click picks |
| Pick > Solids | What a click picks |
| Pick > Curves | What a click picks |
| Pick > Surfaces | What a click picks |
| Results Display > Deformed Style | Draw the deformed shape |
| Results Display > Contour Style | Colour by the chosen output vector |
| Results Display > Criteria Plot | Colour elements pass or fail against a limit |
| Results Display > Vector Plot | Arrows for displacement, reactions, applied loads or principal stresses |
| Results Display > Freebody Display | Force balance and section load of the selected elements |
| Show / Hide | Hide or show the selection |
| Show All | Show everything |
| Clear Selection | Esc |

## Window

| Command | What it does |
|---|---|
| New View | Another view of the model |
| Close View | Close the active view |
| Next View | Ctrl+Tab |
| Tile Horizontally | Arrange views |
| Tile Vertically | Arrange views |
| Cascade | Arrange views |
| Tabbed Views | Arrange views |
| Next Pane | F6 |
| Save Layout As... | Name the current layout |
| Load Layout > (name) | Restore a saved or built-in layout |
| Load Layout > Load Layout from File... | Read a layout file |
| Save Layout to File... | Write a layout file |
| Delete Layout > (name) | Shown once you have saved one |
| Reset Layout | Back to the default |
| View n | Activate view n |

## Help

| Command | What it does |
|---|---|
| User Guide | Open this guide in the web browser (F1 opens the page for what is open) |
| Open Example | Load the built-in stiffened panel |
| Open Log Folder | Open the folder of log files |
| Collect Diagnostics... | Zip of logs and settings information |
| About Stressfield | Version, licence, solvers found and third-party notices |

