# Geometry, meshing and CAD import

Stage 3: `crates/sf-step` (STEP reader), `crates/sf-geom` (geometry, solids, surface
meshing), `crates/sf-automesh`
(geometry to finite element model) and `app/src/geometry/` (commands, dialogs,
view).

## Gmsh

Geometry meshing and CAD import go through [Gmsh](https://gmsh.info) with its
OpenCASCADE kernel, the engine chosen for the project; it is the default whenever
`gmsh.exe` is found (`docs/SOLVERS.md` records what, where from and its licence:
GPL, run as a separate program, never linked). The built-in mesher and STEP reader
described below are the alternatives, and what is used when Gmsh is not installed.
Code: `crates/sf-gmsh` and `app/src/gmsh/`.

**Through Gmsh**

* *Mesh Surface* and *Mesh Solid* (choice "Mesh with: Gmsh / Built-in" beside the
  form and in Preferences > Meshing). Native geometry is written as a `.geo` script
  for Gmsh's built-in kernel: points, lines, arcs and planes as they are, B-spline
  curves as splines through samples (nodes are put back on the curve), swept
  surfaces as four-sided patches. Curve divisions and bias give the same node
  spacing as the built-in mesher.
* *CAD import* (File > Import > Geometry - Gmsh / OpenCASCADE): STEP, IGES and
  BREP, with healing, scaling and unit options. The shape is listed and drawn by
  Gmsh tag (solids, surfaces, curves, from Gmsh's own triangulation); sizes,
  forces, pressures and constraints are given per entity; meshing runs on the
  original file.

**Built-in only:** Mesh Curve, and everything in the Meshing Toolbox that builds a
mesh by hand. The built-in forms' minimum quad quality, smoothing passes, tet
quality passes, circle divisions and node limit do not apply to Gmsh.

**Association.** Each entity gets a Physical group carrying its id (native) or
Gmsh tag (CAD), so the mesh comes back attached: native geometry gets the same
curve, surface and solid links as the built-in mesher makes (loads follow), CAD
gets a group per surface, curve and solid. The record group "Mesh by Gmsh x.y.z
(options, size)" and the job folder under `<model>.jobs\gmsh\` (script, log, mesh)
keep what was done.

**Elements.** Triangles, quadrilaterals (9 nodes reduced to 8), tetrahedra, bricks
(27 to 20) and wedges (18 to 15), linear and parabolic, turned to the model's node
order with positive Jacobians. Gmsh lines and points only tie nodes to geometry.
Pyramids and all higher orders have no model element: they are counted by name in
a warning and left out.

**Limits.** An imported CAD shape (its display and tags) is not saved in the model
file; the mesh, groups, loads and constraints are. A curved surface of native
geometry that is neither planar nor a sweep needs one loop of three or four curve
pieces (use the built-in mesher otherwise). Gmsh settings beyond the options grid
go in the "extra .geo lines".
## Representation

**Chosen: a small boundary representation of our own** (lines, exact circular
arcs, rational B-spline curves and patches; planar, ruled, extruded, revolved and
NURBS surfaces), with [`spade`](https://crates.io/crates/spade) used only for
constrained Delaunay triangulation.

Constraints: the toolchain is `stable-x86_64-pc-windows-gnullvm` with no C/C++
compiler (OpenCASCADE bindings cannot build), the licence must be permissive, and
STEP/IGES import and tetrahedral meshing must stay possible.

Candidate tried: `truck` (`truck-modeling` 0.6, `truck-stepio` 0.3), built in a
scratch project together with `spade` 2.

| | truck | own B-rep |
|---|---|---|
| Builds here | yes, pure Rust, about 78 s release from clean | yes |
| Licence | Apache-2.0; about 60 transitive crates, one (`Inflector`, BSD-2-Clause) outside `deny.toml` | MIT (ours) |
| NURBS, B-rep, STEP | yes | curves and surfaces; no STEP yet |
| IGES, meshing to our quality needs, sizing, mesh association | no | meshing and association: yes |
| Entity model with stable FEMAP-style ids | would need a layer over it | native |

The ids, sizing, mesh association and mesher had to be ours either way, so the
kernel would have contributed evaluation only, at the cost of the dependency
tree. **Fallback:** for STEP import, add `truck-stepio` (or a reader of our own)
in a separate crate that converts into `sf_geom::Geometry`. Nothing outside
`sf-geom` sees the representation's internals.

STEP import took the second route: a reader of our own (`crates/sf-step`), so
nothing was added to the dependency tree.

Not done: surface-surface intersection, boolean operations and IGES.

### Dependencies

| Crate | Licence |
|---|---|
| spade 2.15 | MIT OR Apache-2.0 |
| robust 1.2 | MIT OR Apache-2.0 |
| hashbrown, allocator-api2 | MIT OR Apache-2.0 |
| foldhash | Zlib |
| smallvec | MIT OR Apache-2.0 |

`robust` is now also used directly by the tetrahedral mesher (it was already in
the lock file through `spade`). `deny.toml` is unchanged.

## Storage

Geometry is one additive field, `sf_model::Model::geometry`, with
`#[serde(default, skip_serializing_if = "Geometry::is_empty")]`. Because it is part
of the model, one undo step, save, autosave and recovery cover it with no second
path to keep in step; old files load, and files without geometry are written as
before. A separate section of the `.sfm` container was rejected for that reason.

It holds the entities, the mesh links (which nodes and elements came from which
point, curve and surface) and the loads and constraints applied to geometry.
Node merging and renumbering keep the links.

## Loads and constraints on geometry

`Model::expand_geometry` turns them into nodal and element ones. Both deck writers
call it, so export and solve carry them while the model keeps them on geometry.

* Total force on a curve: by the length each node carries (midside nodes 4/6).
* Total force on a surface: by consistent area shares.
* Force per length: curve only. Pressure: surface only.
* Constraints: every node of the target; where two targets meet, each dof once.
* A target without a mesh is reported, not silently dropped.

Geometry loads are always in the basic coordinate system.

## Meshing (built-in mesher)

**Divisions.** A curve's own count, else `ceil(length / size)` with the curve's
size, the surface's, or the default; arcs get at least
`min_circle_divisions` per full turn. Bias is the last-to-first length ratio
(middle-to-end when symmetric).

**Mapped** (3 or 4 sides, no holes). Opposite sides (all three for triangles)
need equal divisions; undivided single curves are matched automatically. Four
sides: the discrete Coons blend. Three sides: a barycentric lattice with each
side's departure from its chord blended in. Curved surfaces are mapped only, with
interior nodes projected onto the surface.

**Free** (planar surfaces, with holes).

1. Refuse loops that cross or touch, and holes outside the outline.
2. March interior points from the boundary, smallest size first: four
   directions (quads) or six (triangles) aligned with the boundary, growing by
   `growth` up to the size. A point must keep 0.7 of its size from other points
   and 0.6 from the boundary.
3. Constrained Delaunay; keep the triangles inside.
4. Smooth, triangulate again, smooth.
5. Quads: pair triangles best first above `quad_quality`, then move pairs to
   absorb lone triangles, and smooth.

Each accepted point spawns a fixed number of candidates and the node count is
capped (`max_nodes`, reported when reached), so it terminates. Nodes on the
boundary are exactly the curve nodes; none are added.

**Quality** for a plate with a hole (tested): triangles, minimum angle at least
30 degrees; quad-dominant, minimum angle at least 25 degrees, maximum at most
150, edge-length ratio at most 3, over 85 % quads. The `sf_mesh` metrics of every
generated mesh are shown after meshing.

**Speed.** 200 x 200 at size 1: about 0.5 s for 40,000 quads (release).

## Solids

A solid is a closed set of surfaces that share their curves. It comes from
extruding or revolving a planar surface (holes and all), a box, a cylinder,
chosen surfaces, or a STEP file. Orientation is not stored: it is derived from
the triangles (neighbours across shared edges, sign by enclosed volume, voids by
nesting), so a file with faces the wrong way round still closes. Volume, area and
centroid come from two tessellations, extrapolated (relative error about 1e-6 on
boxes, extrusions and cylinders, 3e-4 on a torus). The check reports free edges,
edges with more than two faces and shells enclosing nothing.

Surfaces added for solids and STEP: cylinder, cone, sphere and torus (analytic,
any trimming loops), and NURBS patches trimmed by loops of 3D curves.

## Surface meshing in 3D

**Chosen: parameter space with a metric**, not advancing front: one mesher serves
every surface type, it reuses the constrained Delaunay already there, and it
cannot fail to close. Per face (`sf_geom::param`):

1. The boundary points are the shared curve nodes; their `(u, v)` are found on
   the surface and unwrapped across periodic parameters. Faces wrapping right
   round without a seam edge get a seam; poles and apexes are handled.
2. `u` and `v` are scaled by the mean `|dP/du|`, `|dP/dv|` so that lengths are
   close to true lengths, then points are marched in and triangulated as for a
   plane.
3. On curved faces, edges are flipped and points smoothed measuring in 3D.

Because faces only use the curve nodes on their boundary, the triangulation of a
solid is watertight: every edge is used exactly twice (tested).

## Tetrahedral meshing (built-in)

`sf_automesh::tet`, from a watertight triangulation:

1. Refuse open, non-manifold, degenerate or self-intersecting input, saying
   where.
2. Interior points on a body-centred cubic lattice graded by an octree: the size
   is the smaller of the global size and the boundary's size plus
   `(growth - 1) x distance`. Points outside or crowding the boundary are left out.
3. Bowyer-Watson Delaunay with exact predicates, points in Morton order.
4. Boundary recovery: flip where two boundary triangles lie flat, else split an
   edge (the new node is put on its curve or surface). Capped; a failure says
   where.
5. Remove the outside by counting boundary crossings.
6. Quality: edge removal, face-to-edge flips and moving interior points until
   every tetrahedron reaches the target dihedral angle or nothing improves. The
   boundary is never changed.

Ten-node elements are made with `sf_mesh` and boundary midside nodes moved onto
curves and faces. A move that would turn an element inside out (Jacobian checked
at corners, edge middles, centre and Gauss points) is undone and counted.

Options (none fixed in code): size, per-solid and per-surface size, growth,
circle divisions, quality passes, target dihedral, boundary clearance, limits on
boundary points and nodes.

**Quality measured** (dihedral angle / aspect, where the regular tetrahedron is
70.5 degrees and 1):

| Part | Smallest angle | Worst aspect |
|---|---|---|
| Box 20 x 10 x 5, size 1.5 | 25.0 | 3.6 |
| Cylinder r 5 h 12, size 2 | 25.3 | 3.6 |
| L bracket with fillet and hole (STEP), size 3 and 2.5 | 25.0 | 4.3 and 5.4 |
| Plate 50 x 50 x 1, size 4 (thinner than the size) | 6.7 | 8.9 |

Tests require at least 12 degrees on the box, 8 on curved parts and 5 where the
size is graded. A part much thinner than the element size keeps some flat
elements, since its boundary is never changed.

**Speed** (release): a 100 cube at size 4.7 gives 113,000 tetrahedra in 1.7 s
(4-node) and 2.4 s (10-node, 157,000 nodes).

## CAD import (built-in STEP reader)

`sf_step` reads ISO 10303-21 text with AP203, AP214 and AP242 boundary
representations. Sizes are capped (file, entities, values, list depth); errors
name the line; damaged files are tested not to panic.

Translated: `CARTESIAN_POINT`, `DIRECTION`, `VECTOR`, `AXIS2_PLACEMENT_3D`,
`LINE`, `CIRCLE`, `ELLIPSE` (as a rational B-spline), `B_SPLINE_CURVE_WITH_KNOTS`
(also rational), curves inside `SURFACE_CURVE` / `SEAM_CURVE`, `PLANE`,
`CYLINDRICAL_`, `CONICAL_`, `SPHERICAL_`, `TOROIDAL_SURFACE`,
`B_SPLINE_SURFACE_WITH_KNOTS` (also rational), `VERTEX_POINT`, `EDGE_CURVE`,
`ORIENTED_EDGE`, `EDGE_LOOP`, `FACE_BOUND`, `FACE_OUTER_BOUND`, `ADVANCED_FACE`,
`FACE_SURFACE`, `CLOSED_SHELL`, `OPEN_SHELL`, oriented shells,
`MANIFOLD_SOLID_BREP`, `BREP_WITH_VOIDS`, `SHELL_BASED_SURFACE_MODEL`, length and
angle units (SI and conversion based) with the stated accuracy, product names,
and assembly placements by `NEXT_ASSEMBLY_USAGE_OCCURRENCE` style
representation relationships with `ITEM_DEFINED_TRANSFORMATION`.

Everything else is counted by type and listed in Messages. In particular:
`SURFACE_OF_LINEAR_EXTRUSION`, `SURFACE_OF_REVOLUTION`, offset surfaces,
self-intersecting tori, tessellated and wireframe data, colours, layers and
annotations are not translated. A face using them is left out with a warning, and
its solid then arrives as surfaces. A spline edge running across the seam of a
closed spline, and a face bounded only by a vertex (a whole sphere written
without a seam), are not supported.

IGES is not supported (`sf_step::iges` says so); export STEP instead.

Test files are in `fixtures/step/` (see its README) and `fixtures/step-gmsh/`
(written by OpenCASCADE).

## Known limits

* Shell meshing (Mesh Surface) of curved surfaces is mapped only; curved faces are
  free meshed only as the boundary of a solid. No quad-only mode.
* Parabolic shells are not generated (use Modify > Convert); 10-node tetrahedra are.
* Mesh Solid runs on the interface thread: a very fine mesh holds the window until
  it is done.
* Intersection and splitting cover lines and arcs (splitting also splines).
* Fillet joins two lines sharing an end point.
* Scaling is uniform.

## Verification

A 200 x 100 x 2 plate with a 20 mm hole, meshed from geometry (size 5), 10 kN on
one end through a load on the curve, solved with MYSTRAN
(`cargo test -p stressfield plate_with_a_hole -- --nocapture`). Reference:
Heywood's fit, recalled rather than checked against the source,
`Kt_net = 2 + (1 - d/W)^3 = 2.512`, so the peak is 157.0 MPa. Peak von Mises
(element values) against it, by divisions round the hole:

| Divisions | 56 | 96 | 144 | 192 |
|---|---|---|---|---|
| Peak, MPa | 125.2 | 142.7 | 146.1 | 150.8 |
| Error | -20 % | -9.1 % | -7.0 % | -4.0 % |

Element values sit inside the element, not on the hole's edge, so a coarse mesh
reads low. The test uses 96.
