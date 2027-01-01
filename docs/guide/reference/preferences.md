---
title: Preferences
parent: Reference
nav_order: 3
---

# Preferences

*File > Preferences...* has seven tabs, with *Cancel*, *Apply* and *OK*. The
dialog shows where the settings file is, normally
`%APPDATA%\FEMOS\settings.json`. A file `femos.defaults.json` beside
the program sets company defaults (`stressfield.defaults.json`, the earlier
name, is read when the new one is absent). A damaged settings file is copied to
`.json.bad` and defaults are used.

## Appearance

The styling follows Nuxt UI's design system (`docs/DESIGN.md`); the layout is
FEMAP's. Changes take effect on *Apply* or *OK*.

| Setting | Default | Range or choices |
|---|---|---|
| Theme | Dark | Dark, Light, System (follows Windows) |
| Primary colour | FEMOS blue | FEMOS blue, Green, Blue, Violet, Purple, Indigo, Sky, Cyan, Teal, Emerald, Amber, Orange, Rose |
| Neutral colour | Slate | Slate, Gray, Zinc, Neutral, Stone |
| Corner radius (rem) | 0.25 | 0, 0.125, 0.25, 0.375, 0.5 |
| Density | Compact | Compact, Comfortable |
| Font | Public Sans | Public Sans (built in), Segoe UI (system), Built-in |
| UI scale (percent of the system scale; 100 % follows the system; Ctrl + plus, minus and 0) | 1.0 | 0.6 to 2.5 |
| Font size | 12.5 | 9 to 22 |

### Theme colours

Each theme's colours are built from the primary and neutral colours above. Any
one of them can be changed; only the changed ones are stored, and *Restore
defaults* clears them. The values below are the defaults (FEMOS blue on
Slate), as red, green, blue.

| Colour | Dark default | Light default |
|---|---|---|
| Menu and status bars | 15,23,43 | 248,250,252 |
| Toolbars | 15,23,43 | 248,250,252 |
| Toolbar outlines and grips | 29,41,61 | 226,232,240 |
| Splitters between panes | 15,23,43 | 226,232,240 |
| Panes | 0,0,0 | 255,255,255 |
| Pane caption bars | 15,23,43 | 248,250,252 |
| Caption text | 202,213,226 | 69,85,108 |
| Active caption bar | 30,54,94 | 215,225,251 |
| Active caption text | 186,214,252 | 26,61,226 |
| Tab strips | 2,6,24 | 241,245,249 |
| Table headers and pane toolbars | 15,23,43 | 248,250,252 |
| Property category bands | 29,41,61 | 241,245,249 |
| Alternate row tint | 8,12,22 | 252,253,254 |
| Grid lines and tree lines | 29,41,61 | 226,232,240 |
| Input fields and table ground | 0,0,0 | 255,255,255 |
| Borders | 29,41,61 | 226,232,240 |
| Control borders | 49,65,88 | 202,213,226 |
| Buttons | 0,0,0 | 255,255,255 |
| Hover highlight | 29,41,61 | 241,245,249 |
| Popups, dialogs and cards | 15,23,43 | 255,255,255 |
| Slider rails and switches that are off | 49,65,88 | 226,232,240 |
| Text | 226,232,240 | 49,65,88 |
| Headings | 255,255,255 | 15,23,43 |
| Secondary text | 144,161,185 | 69,85,108 |
| Accent (selection and focus) | 76,154,255 | 26,83,246 |
| Text on the accent | 15,23,43 | 255,255,255 |
| Selected row | 18,37,61 | 221,229,254 |
| Success | 5,223,114 | 1,102,48 |
| Information | 81,162,255 | 21,93,252 |
| Warnings | 253,199,0 | 166,95,0 |
| Errors | 255,100,103 | 193,0,7 |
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
| When FEMOS starts | Start with an empty model | or Reopen the last file; Open the example model |
| Ask to save imported models that were not edited | on | |
| After an analysis, show the new results deformed and contoured | on | |
| Default contour vector | Total Translation | A vector name; the set's first when it has no such vector |
| Default deformation vector | Total Translation | A vector triple's name |
| Check for a newer version at start-up | off | |
| Include pre-releases | on | used only when the check is on |

## Solvers

For each of MYSTRAN, CalculiX and NASA NASTRAN-95 (the last only once built;
see [limitations](../verification/limitations.md)):

| Setting | Default |
|---|---|
| Executable | empty (search for it) |
| Extra arguments | empty |

The tab also shows which file will run, how it was found, its version and whether
it is allowed to run (*Forget* withdraws the permission). *Browse* and *Detect*
help to set the path.

### Optional solvers (Elmer, Code_Aster, OpenRadioss)

These are not in the package. Until a path is set, the Analysis Manager lists each
of them greyed with how to get it. The tab shows one of three states: *not
installed*, *found at* a path, or a *version*.

| Setting | Default |
|---|---|
| Executable | empty (not installed) |
| Version arguments | Elmer `--version`, Code_Aster `--version`, OpenRadioss `-version` |
| Extra arguments | empty |

*Check version* asks before it runs the program, then records that it may run,
the version it printed and the SHA-256 of the file. The Code_Aster translator has been written from the documentation and never run
(see "Code_Aster" in the solver notes). Code_Aster's default installation,
`%LOCALAPPDATA%\code_aster`, is found without setting a path. For OpenRadioss
(or its fork OpenCourant) set the Starter, `exec\starter_win64.exe`: the Engine
and the result converter are taken from the same folder. It runs the direct
transient analysis on solid and shell elements by explicit integration (see "OpenRadioss /
OpenCourant" in the solver notes); its `-version` prints a build date and no
version number, so it shows as *found*. The Code_Aster arguments have not been
tried against an installed copy.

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
| Element formulation of new CalculiX analyses | solver defaults (Hexa8 C3D8I) | |
| Element formulation of new MYSTRAN analyses | solver defaults (PSOLID IN=2) | |
| MYSTRAN buckling: warn when solid elements are buckled | on | |
| CalculiX buckling: fewest modes to ask for | 6 | 1 to 1000 |
| CalculiX buckling: request that many and report the lowest | on | |
| CalculiX buckling: otherwise warn when fewer are asked for | on | |
| Applied load versus reactions: flag above | 1000 ppm (0.1 %); 0 turns the check off | 0 to 1,000,000 ppm |

Settings held by each analysis (Analysis Manager, *Setup*):

| Setting | Default |
|---|---|
| Damping against frequency | none; values read as a critical ratio |
| Stefan-Boltzmann constant, absolute zero | not set: a radiating run is refused until both are given; a button fills them from the model units |
| Film coefficient against temperature: most solutions | 30 |
| Film coefficient against temperature: relative change to stop at | 0.0001 |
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

### Criteria plot, vector plot and freebody

Set in the PostProcessing pane and kept with the other settings.

| Setting | Default |
|---|---|
| Criteria fails | above the upper limit (also below the lower, between, outside) |
| Lower limit, upper limit | 0, 250 |
| Show failing only | off |
| Value labels, most labels | on, 200 |
| Fail colour, pass colour | red, green |
| Vector quantity | Displacement (also Reaction forces, Applied loads, Principal stresses) |
| Shell face of principal stresses | Top (also Bottom, Middle) |
| Arrow scale (longest arrow as a fraction of the model size; freebody too) | 0.12 |
| Arrow width (points) | 2 |
| Size labels, most arrows | off, 5000 |
| Tension colour, compression colour | red, blue |
| Freebody moment about the cut | on; off takes the given point |
| Freebody point | 0, 0, 0 |
| Freebody moment arrows, force labels | on, on |
| Freebody force colour, moment colour | amber, violet |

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
| Average shell components in a common direction | on |
| Contour corner values, where the solver reports them | off |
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
| Side panes, percent of the window width | 18 | 10 to 40; applied while the pane has not been sized by hand |
| Bottom panes, percent of the window height | 20 | 10 to 50; the same |
| Side panes, at least (points) | 330 | 160 to 900; wider when the tree's text needs it |
| Bottom panes, at least (points) | 180 | 80 to 600 |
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
| Recovery folder | empty: `%LOCALAPPDATA%\FEMOS\recovery` | |
| Log folder | empty: `%LOCALAPPDATA%\FEMOS\logs` | |
| Crash report folder | empty: `%LOCALAPPDATA%\FEMOS\crashes` | |
| Log file size limit, KB | 2048 | |
| Log files kept | 5 | |
| Log lines in a crash report | 200 | |
| Allow deck includes outside the deck's folder tree | off | |

## Settings kept elsewhere

These are stored in the same file but edited outside this dialog.

### Script pane (gear button)

| Setting | Default |
|---|---|
| Scripts folder | empty: `%APPDATA%\FEMOS\scripts` |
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
| CalculiX 8-node hexahedron, mesh exported without an analysis | C3D8I, as analyses (see *Element formulation*) |
| CalculiX 20-node hexahedron | C3D20R |
| CalculiX bar | B31 |
| CalculiX rigid | `*RIGID BODY` |
| Precision | shortest exact |
| Write groups as sets | on |

Solid element formulations of analysis runs, and of an export made for an
analysis, come from the analysis (Analysis Manager, *Element formulation*), not
from this dialog.

The Geometry Options form, the STEP import form and the PostProcessing pane also
remember their values (built-in mesh size 1.0, tetrahedron size 1 with quadratic
elements, 16 animation frames at 12 per second, static swing half, mode swing
full).

## Tools, Connect and Help defaults

Kept in the settings file; lengths and stiffnesses are in the model's units.

| Setting | Default |
|---|---|
| Address of the user guide (`http` or `https`) | the published guide |
| Automatic connection tolerance | 0.1 |
| Spring connection stiffness (3 translations, 3 rotations) | 1e5 ×3, then 0 ×3 |
| Fastener diameter | 5 |
| Fastener spider radius, in diameters | 2 |
| Fastener stiffness (axial, two shear, three rotational) | 1e5, 1e4, 1e4, 1e5 ×3 |
| Hex mesh: layers through the sweep | 4 |
| Hex mesh: element size on the swept face | 5 |


## Every key in the settings file

The names below are the keys of `settings.json`, written with dots for nesting.
A key missing from your file takes the built-in or company default. There are
392 keys; a key whose value is a list or map counts once.
`tools/docs-check` fails if the program gains a key this table lacks.

| Set from | Keys | Names |
|---|---|---|
| Preferences > Appearance | 11 | `theme` `appearance.follow_system` `appearance.primary` `appearance.neutral` `appearance.radius` `appearance.density` `appearance.font` `dark_overrides` `light_overrides` `ui_scale` `font_size` |
| Preferences > General | 9 | `undo_levels` `recent_count` `startup` `ask_save_imported` `update.check` `update.include_prereleases` `post.show_results_after_analyze` `post.default_contour_vector` `post.default_deform_vector` |
| Edited in the file only | 2 | `update.url` `analysis.approved` |
| Kept by the program | 2 | `recent` `analysis.trusted` |
| Preferences > Solvers | 19 | `solvers` `analysis.scratch_folder` `analysis.keep_jobs` `analysis.parallel_jobs` `analysis.timeout_seconds` `analysis.search_elsewhere` `analysis.keep_solver_files` `analysis.ask_on_warnings` `analysis.log_lines` `analysis.default_solver` `analysis.quadratic_shells` `analysis.formulations` `analysis.ask_before_closing_with_jobs` `analysis.checks.mystran_solid_buckling` `analysis.checks.calculix_few_buckling_modes` `analysis.checks.calculix_min_buckling_modes` `analysis.checks.calculix_request_min_modes` `analysis.checks.equilibrium_tolerance_ppm` `gmsh.executable` |
| Preferences > Meshing | 25 | `gmsh.engine` `gmsh.options.algorithm_tri` `gmsh.options.algorithm_quad` `gmsh.options.algorithm_3d` `gmsh.options.recombination` `gmsh.options.parabolic` `gmsh.options.serendipity` `gmsh.options.size_min` `gmsh.options.size_max` `gmsh.options.from_curvature` `gmsh.options.growth` `gmsh.options.optimize` `gmsh.options.optimize_netgen` `gmsh.options.smoothing` `gmsh.options.threads` `gmsh.options.extra_lines` `gmsh.heal.fix_degenerated` `gmsh.heal.fix_small_edges` `gmsh.heal.fix_small_faces` `gmsh.heal.sew_faces` `gmsh.heal.make_solids` `gmsh.heal.tolerance` `gmsh.heal.scaling` `gmsh.heal.target_unit` `gmsh.time_limit_seconds` |
| Preferences > Layout and Toolbars > Customize | 23 | `toolbars.bars` `toolbars.icon_size` `toolbars.disabled_strength` `toolbars.custom` `toolbars.contents` `chrome.caption_height` `chrome.splitter_width` `chrome.tree_icon_size` `chrome.tree_lines` `chrome.row_tint` `chrome.property_label_width` `chrome.group_min_width` `chrome.group_min_height` `chrome.center_min_width` `chrome.center_min_height` `chrome.flyout_delay` `chrome.native_floating` `chrome.drag_threshold` `chrome.default_layout` `chrome.dock_width_percent` `chrome.dock_height_percent` `chrome.dock_min_width` `chrome.dock_min_height` |
| Window arrangement (dragging, Window menu) | 8 | `layout.arrangement.panes` `layout.arrangement.closed` `layout.arrangement.views` `layout.arrangement.saved` `layout.arrangement.active_view` `layout.named` `layout.window` `layout.auto_dock` |
| Preferences > Safety | 10 | `safety.autosave` `safety.autosave_seconds` `safety.recovery_dir` `safety.crash_dir` `safety.log_dir` `safety.backups` `safety.log_max_kb` `safety.log_files` `safety.crash_log_lines` `safety.allow_outside_includes` |
| Preferences > Graphics (colours) | 12 | `graphics.dark_top` `graphics.dark_bottom` `graphics.light_top` `graphics.light_bottom` `graphics.node` `graphics.line_element` `graphics.shell_element` `graphics.solid_element` `graphics.connection` `graphics.mass` `graphics.load` `graphics.constraint` |
| Preferences > Graphics and View Options: mouse | 29 | `graphics.view.mouse.rotate.button` `graphics.view.mouse.rotate.shift` `graphics.view.mouse.rotate.ctrl` `graphics.view.mouse.rotate.alt` `graphics.view.mouse.rotate_alt.button` `graphics.view.mouse.rotate_alt.shift` `graphics.view.mouse.rotate_alt.ctrl` `graphics.view.mouse.rotate_alt.alt` `graphics.view.mouse.pan.button` `graphics.view.mouse.pan.shift` `graphics.view.mouse.pan.ctrl` `graphics.view.mouse.pan.alt` `graphics.view.mouse.pan_alt.button` `graphics.view.mouse.pan_alt.shift` `graphics.view.mouse.pan_alt.ctrl` `graphics.view.mouse.pan_alt.alt` `graphics.view.mouse.zoom.button` `graphics.view.mouse.zoom.shift` `graphics.view.mouse.zoom.ctrl` `graphics.view.mouse.zoom.alt` `graphics.view.mouse.zoom_alt.button` `graphics.view.mouse.zoom_alt.shift` `graphics.view.mouse.zoom_alt.ctrl` `graphics.view.mouse.zoom_alt.alt` `graphics.view.mouse.select.button` `graphics.view.mouse.select.shift` `graphics.view.mouse.select.ctrl` `graphics.view.mouse.select.alt` `graphics.view.mouse.wheel_reverse` |
| Preferences > Graphics and View Options: colours | 36 | `graphics.view.palette` `graphics.view.single_color` `graphics.view.no_data` `graphics.view.axis_colors` `graphics.view.moment_color` `graphics.view.pressure_color` `graphics.view.gravity_color` `graphics.view.interp_color` `graphics.view.geometry.dark.point` `graphics.view.geometry.dark.curve` `graphics.view.geometry.dark.surface` `graphics.view.geometry.dark.solid` `graphics.view.geometry.light.point` `graphics.view.geometry.light.curve` `graphics.view.geometry.light.surface` `graphics.view.geometry.light.solid` `graphics.view.dark.edge` `graphics.view.dark.highlight` `graphics.view.dark.label` `graphics.view.dark.undeformed` `graphics.view.dark.element_label` `graphics.view.dark.label_halo` `graphics.view.light.edge` `graphics.view.light.highlight` `graphics.view.light.label` `graphics.view.light.undeformed` `graphics.view.light.element_label` `graphics.view.light.label_halo` `graphics.view.light_elements.node` `graphics.view.light_elements.line_element` `graphics.view.light_elements.shell_element` `graphics.view.light_elements.solid_element` `graphics.view.light_elements.connection` `graphics.view.light_elements.mass` `graphics.view.light_elements.load` `graphics.view.light_elements.constraint` |
| Preferences > Graphics and View Options: the rest | 70 | `graphics.view.display_mode` `graphics.view.color_by` `graphics.view.default_view` `graphics.view.perspective` `graphics.view.fov_deg` `graphics.view.rotate_speed` `graphics.view.rotate_about_center` `graphics.view.zoom_step` `graphics.view.drag_zoom_speed` `graphics.view.fit_margin` `graphics.view.rotate_step_deg` `graphics.view.show_elements` `graphics.view.show_nodes` `graphics.view.show_node_labels` `graphics.view.show_element_labels` `graphics.view.show_loads` `graphics.view.show_constraints` `graphics.view.show_coord_systems` `graphics.view.show_basic_triad` `graphics.view.show_view_axes` `graphics.view.show_legend` `graphics.view.show_title` `graphics.view.load_values` `graphics.view.constraint_labels` `graphics.view.symbol_sets` `graphics.view.hidden_opacity` `graphics.view.symbol_size` `graphics.view.scale_arrows` `graphics.view.arrow_head` `graphics.view.shrink` `graphics.view.free_edges_only` `graphics.view.edge_width` `graphics.view.line_width` `graphics.view.connector_width` `graphics.view.symbol_width` `graphics.view.highlight_width` `graphics.view.node_size` `graphics.view.selected_node_size` `graphics.view.mass_size` `graphics.view.highlight_fill` `graphics.view.ambient` `graphics.view.diffuse` `graphics.view.contour_lighting` `graphics.view.contour_map` `graphics.view.contour_levels` `graphics.view.contour_reversed` `graphics.view.contour_average` `graphics.view.contour_conversion` `graphics.view.contour_split` `graphics.view.contour_corners` `graphics.view.contour_common_axes` `graphics.view.legend_width` `graphics.view.legend_height` `graphics.view.deform_fraction` `graphics.view.show_undeformed` `graphics.view.label_limit` `graphics.view.labels_visible_only` `graphics.view.label_size` `graphics.view.axes_size` `graphics.view.show_points` `graphics.view.show_curves` `graphics.view.show_surfaces` `graphics.view.geometry.point_size` `graphics.view.geometry.curve_width` `graphics.view.geometry.surface_opacity` `graphics.view.geometry.chord_tolerance` `graphics.view.select_mode` `graphics.view.pick_tolerance` `graphics.view.box_touching` `graphics.view.box_visible_only` |
| Export dialog | 19 | `export.nastran.field` `export.nastran.flavor` `export.nastran.auto_large` `export.nastran.output_options` `export.nastran.comments` `export.nastran.nastran95_time` `export.nastran.mystran_solid_in` `export.nastran.mystran_solid_isop` `export.calculix.quad4` `export.calculix.quad8` `export.calculix.hexa8` `export.calculix.hexa20` `export.calculix.tetra10` `export.calculix.bar` `export.calculix.rigid` `export.calculix.precision` `export.calculix.write_groups` `export.calculix.print_dat` `export.include_analysis` |
| PostProcessing pane | 39 | `post.legend_format.style` `post.legend_format.digits` `post.value_format.style` `post.value_format.digits` `post.show_markers` `post.marker_label` `post.query_on_click` `post.animation_frames` `post.animation_fps` `post.static_swing` `post.mode_swing` `post.common_scale` `post.common_range` `post.animation_sets` `post.csv_separator` `post.max_color` `post.min_color` `post.criteria_condition` `post.criteria_lower` `post.criteria_upper` `post.criteria_failing_only` `post.criteria_labels` `post.criteria_max_labels` `post.criteria_pass_color` `post.criteria_fail_color` `post.vector_quantity` `post.vector_face` `post.vector_scale` `post.vector_width` `post.vector_labels` `post.vector_max_arrows` `post.tension_color` `post.compression_color` `post.freebody_force_color` `post.freebody_moment_color` `post.freebody_moments` `post.freebody_labels` `post.freebody_auto_point` `post.freebody_point` |
| Meshing Toolbox > Meshing Options | 19 | `meshing.tolerance` `meshing.merge_keep_highest` `meshing.merge_same_output_cs` `meshing.merge_keep_constraints_apart` `meshing.weld_tolerance` `meshing.node_start` `meshing.element_start` `meshing.property_start` `meshing.group_start` `meshing.max_new` `meshing.combine_max_fold` `meshing.combine_max_angle_error` `meshing.quality.aspect` `meshing.quality.skew` `meshing.quality.taper` `meshing.quality.warp` `meshing.quality.jacobian` `meshing.quality.min_angle` `meshing.quality.max_angle` |
| Geometry Options and STEP import forms | 28 | `geometry.mesh.size` `geometry.mesh.method` `geometry.mesh.quads` `geometry.mesh.pid` `geometry.mesh.quad_quality` `geometry.mesh.growth` `geometry.mesh.smoothing` `geometry.mesh.min_circle_divisions` `geometry.mesh.corner_angle` `geometry.mesh.max_nodes` `geometry.tolerance` `geometry.tet.size` `geometry.tet.growth` `geometry.tet.quadratic` `geometry.tet.min_circle_divisions` `geometry.tet.optimize_passes` `geometry.tet.target_dihedral` `geometry.tet.boundary_clearance` `geometry.tet.max_boundary_points` `geometry.tet.max_nodes` `geometry.tet.pid` `geometry.import.unit` `geometry.import.factor` `geometry.import.heal_tolerance` `geometry.import.solids` `geometry.import.surfaces` `geometry.import.max_megabytes` `geometry.import.max_instances` |
| Gmsh CAD import panel | 5 | `gmsh.cad_size` `gmsh.cad_solid` `gmsh.cad_quads` `gmsh.cad_parabolic` `gmsh.cad_property` |
| Script pane (gear button) | 18 | `script.scripts_folder` `script.folders` `script.grant_model_folder` `script.grant_scripts_folder` `script.grant_script_folder` `script.allow_unc` `script.blocked_extensions` `script.limits.max_operations` `script.limits.max_seconds` `script.limits.max_solver_seconds` `script.limits.max_string` `script.limits.max_array` `script.limits.max_map` `script.limits.max_call_levels` `script.output_lines` `script.toolbar` `script.line_numbers` `script.editor_font_size` |
| Tools, Connect and Help commands, or the file | 8 | `tools.guide_url` `tools.connect_tolerance` `tools.spring_stiffness` `tools.fastener_diameter` `tools.spider_factor` `tools.fastener_stiffness` `tools.hex_layers` `tools.hex_size` |
