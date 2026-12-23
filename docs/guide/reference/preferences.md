---
title: Preferences
parent: Reference
nav_order: 3
---

# Preferences

*File > Preferences...* has seven tabs, with *Cancel*, *Apply* and *OK*. The
dialog shows where the settings file is, normally
`%APPDATA%\Stressfield\settings.json`. A file `stressfield.defaults.json` beside
the program sets company defaults. A damaged settings file is copied to
`.json.bad` and defaults are used.

## Appearance

| Setting | Default | Range |
|---|---|---|
| Theme | Dark | Dark, Light |
| UI scale | 1.0 | 0.6 to 2.5 |
| Font size | 12.5 | 9 to 22 |

### Theme colours

Each theme has its own palette with *Restore defaults*. Values are red, green,
blue.

| Colour | Dark default | Light default |
|---|---|---|
| Menu and status bars | 30,35,46 | 240,241,244 |
| Toolbars | 38,44,58 | 229,233,240 |
| Toolbar outlines and grips | 66,76,98 | 182,191,206 |
| Splitters between panes | 56,65,86 | 188,197,213 |
| Panes | 18,21,29 | 253,253,254 |
| Pane caption bars | 44,52,70 | 203,213,231 |
| Caption text | 190,200,218 | 32,44,68 |
| Active caption bar | 30,84,162 | 30,108,206 |
| Active caption text | 255,255,255 | 255,255,255 |
| Tab strips | 27,32,43 | 221,226,236 |
| Table headers and pane toolbars | 34,40,54 | 230,234,242 |
| Property category bands | 40,52,78 | 212,222,241 |
| Alternate row tint | 24,29,40 | 243,245,250 |
| Grid lines and tree lines | 48,56,74 | 212,217,227 |
| Input fields and table ground | 0,0,0 | 255,255,255 |
| Borders | 58,67,88 | 178,187,204 |
| Buttons | 42,49,65 | 232,235,242 |
| Hover highlight | 56,70,100 | 205,220,244 |
| Text | 224,229,237 | 22,27,36 |
| Secondary text | 146,156,176 | 90,99,116 |
| Accent | 76,154,255 | 16,98,208 |
| Selected row | 28,70,132 | 188,214,252 |
| Warnings | 236,178,70 | 150,92,0 |
| Errors | 255,112,112 | 188,30,42 |
| Icon outlines | 222,230,244 | 42,52,74 |
| Icon faces | 120,138,172 | 214,225,246 |
| Icon red (X axis) | 255,88,88 | 212,38,38 |
| Icon green (Y axis) | 82,214,108 | 22,138,56 |
| Icon blue (Z axis) | 82,156,255 | 28,96,212 |
| Node icon | 255,218,66 | 196,138,0 |
| Element icon | 52,200,196 | 0,134,142 |
| Material icon | 232,154,82 | 176,98,34 |
| Property icon | 186,134,250 | 124,60,190 |
| Load icon | 255,100,80 | 208,40,22 |
| Constraint icon | 76,196,255 | 0,112,194 |
| Group icon | 255,172,56 | 206,116,0 |
| Analysis icon | 128,224,98 | 50,140,34 |
| Results icon | 255,122,200 | 190,34,124 |
| Geometry icon | 132,168,255 | 62,90,196 |
| Connection icon | 230,112,230 | 160,36,160 |
| Folder and file icons | 242,198,94 | 214,158,36 |

## General

| Setting | Default | Range or choices |
|---|---|---|
| Undo levels | 50 | 0 to 1000 |
| Recent files kept | 8 | 0 to 30 |
| When Stressfield starts | Start with an empty model | or Reopen the last file; Open the example model |
| Ask to save imported models that were not edited | on | |

## Solvers

For each of MYSTRAN, CalculiX and NASA NASTRAN-95 (the last is not working in
this version):

| Setting | Default |
|---|---|
| Executable | empty (search for it) |
| Extra arguments | empty |

The tab also shows which file will run, how it was found, its version and whether
it is allowed to run (*Forget* withdraws the permission). *Browse* and *Detect*
help to set the path.

| Setting (Gmsh) | Default |
|---|---|
| Executable | empty (search for it) |

### Running analyses

| Setting | Default | Range |
|---|---|---|
| Scratch folder for jobs | empty: `<model>.jobs` beside the model | |
| Job folders kept | all (0) | |
| Jobs running at once | 1 | 1 to 64 |
| Time limit per job | none (0) | seconds |
| Solver of a new analysis | MYSTRAN | |
| Solver log lines shown | 100000 | 100 to 2,000,000 |
| Keep solver working files after a good run | on | |
| Ask before running when the check warns | on | |
| Also search parent folders and PATH | off | |
| New CalculiX analyses: solve linear shells as quadratic (S8R, S6) | on | |
| MYSTRAN buckling: warn when solid elements are buckled | on | |
| CalculiX buckling: fewest modes to ask for | 6 | 1 to 1000 |
| CalculiX buckling: request that many and report the lowest | on | |
| CalculiX buckling: otherwise warn when fewer are asked for | on | |
| Ask before cancelling jobs when closing | on | |

*Restore defaults* keeps the list of trusted programs.

## Meshing

| Setting | Default |
|---|---|
| Mesher for geometry | Gmsh (or Built-in) |
| Time limit of a Gmsh run | none (0) |
| 2D algorithm, triangles | Gmsh default |
| 2D algorithm, quadrilaterals | Frontal-Delaunay for quads |
| 3D algorithm | Gmsh default |
| Recombination | Gmsh default |
| Element order: parabolic (native surfaces) | off |
| Parabolic quadrilaterals and bricks | Serendipity (8, 20 nodes) |
| Smallest size | not set (Gmsh default) |
| Largest size | not set |
| Elements per turn of curvature | 16 |
| Size growth ratio | not set |
| Optimise tetrahedra | Gmsh default |
| Optimise with Netgen | Gmsh default |
| Smoothing steps | not set |
| Threads | not set |
| Extra .geo lines | empty |
| CAD healing: Fix degenerated | off |
| CAD healing: Fix small edges | off |
| CAD healing: Fix small faces | off |
| CAD healing: Sew faces | off |
| CAD healing: Make solids | off |
| CAD healing: Tolerance | not set |
| CAD healing: Scale | 1.0 |
| Convert STEP and IGES units to | millimetres |

## Graphics

### Mouse

| Binding | Default |
|---|---|
| Rotate | Middle drag |
| Rotate (second) | Alt + Left drag |
| Pan | Shift + Middle drag |
| Pan (second) | Right drag |
| Zoom | Ctrl + Middle drag |
| Zoom (second) | Shift + Right drag |
| Pick | Left (Ctrl adds or removes) |
| Reverse the wheel | off |

### Display

| Setting | Default |
|---|---|
| Model style | Shaded with edges |
| Colour elements by | Element type (or Property, Material, One colour) |
| Load / constraint sets | Active set only |
| Elements | on |
| Nodes | off |
| Node labels | off |
| Element labels | off |
| Loads | on |
| Load values | off |
| Constraints | on |
| Constraint degrees of freedom | off |
| Coordinate system triads | on |
| Triad at the basic origin | off |
| View axes in the corner | on |
| Model title | on |
| Free edges only | off |
| Scale load arrows by size | off |
| Label only what is visible | on |
| Element shrink | 0.0 |
| Symbol size | 0.05 |
| Arrow head | 0.25 |
| Opacity of hidden symbols | 0.4 |
| Most labels on screen | 1500 |
| Label size | 11 |
| View axes size | 34 |

### Widths and sizes

| Setting | Default |
|---|---|
| Element edges | 1.0 |
| Line elements | 3.0 |
| Rigid / interpolation | 1.6 |
| Load and constraint symbols | 1.4 |
| Highlight outline | 2.5 |
| Nodes | 5 |
| Selected nodes | 11 |
| Mass points | 10 |
| Selected face tint | 0.65 |

### Lighting

| Setting | Default |
|---|---|
| Ambient | 0.45 |
| Directional | 0.6 |
| On contour colours | 0.3 |

### Contour and deformation

| Setting | Default |
|---|---|
| Colour map | Rainbow (also FEMAP-like, Viridis, Turbo, Grey, Cool to warm) |
| Colour bands (0 = smooth) | 12 |
| Legend width | 18 |
| Legend height | 0.6 |
| Auto deflection (fraction of model size) | 0.05 |
| Reverse the colour map | off |
| Average element values at nodes | on |
| Show the legend | on |
| Outline the undeformed shape | on |

### Camera

| Setting | Default |
|---|---|
| View of a new window | Isometric |
| Perspective angle | 30 |
| Rotation speed | 0.008 |
| Wheel zoom step | 1.15 |
| Drag zoom speed | 0.008 |
| Autoscale margin | 1.08 |
| Rotate window step | 15 |
| Perspective projection | off |
| Rotate about the model centre | on |

### Selection

| Setting | Default |
|---|---|
| Pick | Elements |
| Pick tolerance, points | 8 |
| Box takes what it touches | off |
| Box takes only what is visible | off |

### Graphics colours

*Restore graphics defaults* resets this tab.

| Colour | Dark theme | Light theme |
|---|---|---|
| Background, top | 24,50,102 | 176,198,236 |
| Background, bottom | 0,0,0 | 250,251,254 |
| Nodes | 230,232,236 | 40,46,58 |
| Line elements | 255,196,66 | 176,116,0 |
| Shell elements | 86,156,214 | 104,168,224 |
| Solid elements | 120,180,140 | 124,188,146 |
| Rigid / interpolation | 214,112,214 | 168,52,168 |
| Mass elements | 240,130,80 | 206,92,40 |
| Loads (forces) | 255,92,92 | 206,34,44 |
| Constraints | 80,200,220 | 0,128,156 |
| Element edges | 8,14,24 | 28,36,52 |
| Highlight | 255,222,40 | 255,122,0 |
| Node labels | 236,238,242 | 20,24,32 |
| Element labels | 255,232,140 | 10,34,96 |
| Label shadow | 0,0,0 | 255,255,255 |
| Undeformed outline | 80,88,104 | 150,158,172 |

Further colours, the same in both themes: moments 255,170,40; pressures
205,90,240; gravity 90,190,235; interpolation spokes 60,200,100; one-colour
150,165,185; no data 128,128,128; axes X 230,70,70, Y 60,190,90, Z 76,140,255;
and an eight-colour palette for colouring by property or material.

## Layout

| Setting | Default | Range |
|---|---|---|
| Toolbar icon size | 18 | 12 to 32 |
| Colour of disabled icons | 0.5 | 0.1 to 1 |
| Each toolbar: shown, edge, row, order | shown, default arrangement | Top, Bottom, Left, Right, Float |
| Caption bar height | 22 | 18 to 40 |
| Splitter width | 4 | 0 to 12 |
| Tree icon size | 16 | 12 to 28 |
| Property name column | 146 | 90 to 320 |
| Smallest pane width | 160 | |
| Smallest pane height | 80 | |
| Smallest graphics width | 240 | |
| Smallest graphics height | 160 | |
| A drag starts after (points) | 6 | |
| Fly-out delay (seconds) | 0.3 | |
| Floating panes as operating-system windows | off | |
| Default layout | FEMAP default | |
| Model Info tree lines | on | |
| Alternate row tint | on | |

## Safety

| Setting | Default | Range |
|---|---|---|
| Autosave | on | |
| Autosave interval, seconds | 120 | 1 to 86400 |
| Previous versions kept on save | 1 | 0 to 20 |
| Recovery folder | empty: `%LOCALAPPDATA%\Stressfield\recovery` | |
| Log folder | empty: `%LOCALAPPDATA%\Stressfield\logs` | |
| Crash report folder | empty: `%LOCALAPPDATA%\Stressfield\crashes` | |
| Log file size limit, KB | 2048 | |
| Log files kept | 5 | |
| Log lines in a crash report | 200 | |
| Allow deck includes outside the deck's folder tree | off | |

## Settings kept elsewhere

These are stored in the same file but edited outside this dialog.

### Script pane (gear button)

| Setting | Default |
|---|---|
| Scripts folder | empty: `%APPDATA%\Stressfield\scripts` |
| Allow the model folder | on |
| Allow the scripts folder | on |
| Allow the script file's folder | on |
| Allow network (UNC) paths | off |
| Extra folders | none |
| Never write these types | exe dll com scr bat cmd ps1 psm1 vbs js wsf msi lnk reg sys hta |
| Operation limit | 500,000,000 |
| Time limit, seconds | 600 |
| Output lines kept | 5000 |
| Line numbers | on |
| Editor font size | 12 |
| Script toolbar entries | none |

### Meshing Toolbox > Meshing Options

| Setting | Default |
|---|---|
| Coincidence tolerance | 0.001 |
| Merge keeps the highest id | off |
| Same output coordinate system required | on |
| Keep constraints apart | off |
| Weld tolerance | 1e-6 |
| First new ids | next free |
| Most new entities | 5,000,000 |
| Largest fold when combining, degrees | 10 |
| Largest angle error when combining, degrees | 60 |
| Quality limit: aspect ratio | 5 |
| Quality limit: skew | 60 |
| Quality limit: taper | 0.5 |
| Quality limit: warp | 10 |
| Quality limit: Jacobian | 0.5 |
| Quality limit: smallest angle | 30 |
| Quality limit: largest angle | 150 |

### Export dialog

| Setting | Default |
|---|---|
| Nastran flavour | MYSTRAN (or NASTRAN-95, MSC) |
| Field format | Small (8), large where needed |
| Output request options | empty (`NAME = ALL`) |
| Comments | on |
| NASTRAN-95 TIME | 60 |
| MYSTRAN solid `IN` | 2 |
| CalculiX 4-node shell | S4 |
| CalculiX 8-node shell | S8R |
| CalculiX 8-node hexahedron | **C3D8** (see [limitations](../verification/limitations.md)) |
| CalculiX 20-node hexahedron | C3D20R |
| CalculiX bar | B31 |
| CalculiX rigid | `*RIGID BODY` |
| Precision | shortest exact |
| Write groups as sets | on |

The CalculiX element choices apply to analysis runs as well as to export.

The Geometry Options form, the STEP import form and the PostProcessing pane also
remember their values (built-in mesh size 1.0, tetrahedron size 1 with quadratic
elements, 16 animation frames at 12 per second, static swing half, mode swing
full).
