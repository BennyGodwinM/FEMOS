# Geometry and automatic meshing

Stage 3 foundation: `crates/sf-geom` (geometry and 2D meshing), `crates/sf-automesh`
(geometry to finite element model) and `app/src/geometry/` (commands, dialogs,
view).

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

What the own representation cannot do yet: general surface-surface intersection,
boolean operations, trimmed curved surfaces (only planar faces take arbitrary
loops and holes), STEP/IGES, and solids (`Solid` is a placeholder holding surface
ids). Tetrahedral meshing later starts from the watertight surface meshes that
shared curves already give.

### Dependencies

| Crate | Licence |
|---|---|
| spade 2.15 | MIT OR Apache-2.0 |
| robust 1.2 | MIT OR Apache-2.0 |
| hashbrown, allocator-api2 | MIT OR Apache-2.0 |
| foldhash | Zlib |
| smallvec | MIT OR Apache-2.0 |

`deny.toml` is unchanged.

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

## Meshing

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

## Known limits

* Free meshing is for planar surfaces only; no quad-only mode.
* Midside (parabolic) elements are not generated; use Modify > Convert.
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
