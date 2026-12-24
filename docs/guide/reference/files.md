---
title: File formats
parent: Reference
nav_order: 4
---

# File formats

| Format | Read | Written |
|---|---|---|
| FEMOS model (`.sfm`), versioned JSON, with `.sfm.results`, `.checks` and `.bak` beside it | yes | yes |
| Nastran bulk data `.bdf .dat .nas` | yes | yes (MYSTRAN, NASTRAN-95, MSC flavours) |
| CalculiX / Abaqus `.inp` | yes | yes |
| MYSTRAN `.f06` | yes | |
| CalculiX `.frd`, `.dat` | yes | |
| Gmsh `.msh` 4.1 and 2.2 ASCII | yes | |
| STEP | yes (Gmsh or built-in reader) | |
| IGES, BREP | yes, through Gmsh only | |
| HTML and CSV strength report; CSV tables; PNG pictures from scripts | | yes |

`.sfm` is the one extension of FEMOS's own model files; it did not change with
the product's name.

Text of a deck that FEMOS does not understand is **kept and written back**
to a deck of the same kind, and listed in the Messages pane on import. It is not
displayed, checked or converted to the other dialect. Always preview the deck
before running it.

## Nastran bulk data

| Group | Cards understood |
|---|---|
| Geometry | GRID, GRDSET, CORD1R/C/S, CORD2R/C/S |
| Materials | MAT1, MAT2, MAT4, MAT8, MAT9 |
| Properties | PROD, PBAR, PBARL, PBEAM, PBEAML, PSHELL, PCOMP, PSOLID, PSHEAR, PELAS, PBUSH |
| Elements | CONROD, CROD, CBAR, CBEAM, CBUSH, CELAS1, CELAS2, CONM2, CTRIA3, CQUAD4, CTRIA6, CQUAD8, CSHEAR, CTETRA, CPENTA, CHEXA, RBE2, RBE3, BAROR, BEAMOR |
| Loads and constraints | FORCE, MOMENT, PLOAD2, PLOAD4, GRAV, TEMP, TEMPD, SPCD, RFORCE, LOAD, SPC, SPC1, MPC, SPCADD, MPCADD |
| Solution | EIGRL, EIGR, EIGB, PARAM, INCLUDE |
| Dynamics | FREQ, FREQ1, FREQ2, TSTEP (one segment), TABLED1, TABLED2, TABDMP1, DAREA, DLOAD, RLOAD1, RLOAD2 (no delay or phase), TLOAD1; PARAM G, ALPHA1, ALPHA2 |
| Heat | CHBDYE, CHBDYG, CONV with PCONV and a MAT4 film coefficient, RADBC with RADM, QBDY3, QVOL, TEMPBC, SLOAD; PARAM TABS, SIGMA |
| Executive and case control | SOL 101, 103, 105, 108, 109, 111, 112, 153, 159; CEND, TITLE, SUBTITLE, LABEL, SUBCASE, LOAD, SPC, MPC, METHOD, TEMPERATURE, DLOAD, FREQUENCY, TSTEP, SDAMPING, IC, PARAM, SET, DISPLACEMENT, SPCFORCES, OLOAD, STRESS, STRAIN, FORCE, ESE |

Other lines are kept unchanged. Parts of some cards are also kept unchanged, for
example the `UM`/`ALPHA` fields of RBE3 and the location fields of CBUSH.
`INCLUDE` files outside the deck's folder tree are refused unless allowed under
*Preferences > Safety*.

## CalculiX input

| Group | Keywords understood |
|---|---|
| Mesh | *NODE, *ELEMENT, *NSET, *ELSET, *HEADING, *INCLUDE |
| Element types | T3D2, B31/B31R, B32/B32R, S3, S4/S4R, S6, S8/S8R, C3D4, C3D10, C3D6, C3D15, C3D8/R/I, C3D20/R, SPRINGA, SPRING1, SPRING2, MASS, DCOUP3D |
| Materials | *MATERIAL, *ELASTIC (isotropic, ENGINEERING CONSTANTS), *DENSITY, *EXPANSION, *CONDUCTIVITY, *SPECIFIC HEAT, *ORIENTATION, *TRANSFORM |
| Sections and coupling | *SOLID SECTION, *SHELL SECTION, *BEAM SECTION (RECT, CIRC, PIPE, BOX), *SPRING, *MASS, *SURFACE, *RIGID BODY, *DISTRIBUTING COUPLING, *COUPLING with *KINEMATIC or *DISTRIBUTING |
| Loads and constraints | *BOUNDARY (also ENCASTRE, PINNED, XSYMM, YSYMM, ZSYMM), *CLOAD, *DLOAD (P, GRAV, CENTRIF), *TEMPERATURE, *EQUATION, *INITIAL CONDITIONS, *AMPLITUDE (name and value pairs) |
| Heat and dynamics | *CFLUX, *DFLUX (faces and BF), *FILM, *RADIATE, *PHYSICAL CONSTANTS, *HEAT TRANSFER, *FREQUENCY with *MODAL DYNAMIC or *STEADY STATE DYNAMICS, *DYNAMIC, *MODAL DAMPING, *DAMPING (the same on every material) |
| Steps and output | *STEP, *END STEP, *STATIC, *FREQUENCY, *BUCKLE, *NODE FILE, *EL FILE, *NODE PRINT, *EL PRINT |

Not supported (kept as text or warned): face-based coupling surfaces, *MPC,
explicit dynamics, user subroutines, line loads, plasticity and anisotropic
elasticity. A beam element reads back as a bar.

## Dynamic and heat definitions

A card is taken into the model only when the model holds everything it says:
phases, delays that differ between points, TLOAD2 and the like stay as text and
are listed in the import report. Analyses read from a Nastran deck of SOL 108
to 159 are set to CalculiX, as MYSTRAN runs none of them. FEMOS writes these
Nastran cards with the MSC export flavour only.

## Results

**F06 (MYSTRAN only).** One output set per static subcase, mode or buckling
factor. Nodal vectors are in the basic system. Elements give **centre values
only** (corner rows are dropped with a warning). Shell Z1 is "Bot" and Z2 is
"Top". Solid stresses are in the material system. Strain tables, grid point force
balance, composite ply tables and rod/bar safety margins are not read.

**FRD and DAT (CalculiX).** CalculiX expands shells and beams into solids; the
results are mapped back to your nodes (displacements averaged, forces summed).
2D FRD output gives only the mid surface. Reactions omit distributed loads on
constrained nodes.

## MSH

Triangles, quadrilaterals (9-node read as 8), tetrahedra, bricks (27 as 20) and
wedges (18 as 15), linear and parabolic. Pyramids and higher orders are skipped
with a warning.

## STEP with the built-in reader

AP203, AP214 and AP242 boundary representations with planes, cylinders, cones,
spheres, tori and B-spline surfaces, assemblies and units. Surfaces of linear
extrusion or revolution, offsets, tessellated data, colours and annotations are
not translated; a solid with an untranslated face arrives as surfaces. Use Gmsh
for general CAD files. A CAD shape opened through Gmsh is not saved in the model;
its mesh is.

## Export options

![Nastran export dialog](../assets/img/export-nastran.png)
