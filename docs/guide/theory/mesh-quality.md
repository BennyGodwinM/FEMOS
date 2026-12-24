---
title: Mesh quality metrics
parent: Theory manual
nav_order: 8
---

<!-- Copied from docs/theory/mesh-quality.md; edit that file, then copy again. -->

# Mesh quality metrics

Computed by `sf-mesh` (`quality.rs`) for shells, shear panels and solids from
node positions alone. None depends on units. Line, spring, mass and constraint
elements are not measured.

"Source" says where a definition comes from. Where it says **own**, the
definition was written for FEMOS; where it names a document, the definition was compared with that
document on 2026-12-23 and pinned on hand-worked shapes in
`crates/sf-mesh/tests/audit.rs`. The documents are the GEOMCHECK page of the
Autodesk Nastran 2022 reference
(https://help.autodesk.com/cloudhelp/2022/DEU/NSTRN-Reference/files/GUID-69125711-AB89-4A46-8FA9-B7DB2C856A13.htm)
and the Verdict library manual, Sandia report SAND2007-1751
(https://www.osti.gov/servlets/purl/901967), which credits J. Robinson (1987)
for the quadrilateral measures. Robinson's papers themselves were not read.
Other checkers define metrics of the same name differently, so numbers are
not interchangeable between programs without reading their definitions.

Solids are measured face by face for skew, taper, warp and angles; the worst
face is reported. Midside nodes of quadratic elements enter the Jacobian only;
the other metrics use corner nodes.

## Aspect ratio (1 is ideal)

| Shape | Definition | Source |
|---|---|---|
| Quadrilateral | longer / shorter of the two midlines (lines joining the midpoints of opposite edges) | same as Verdict "maximum edge ratio" (section 5.9); other programs use longest / shortest edge |
| Triangle | (longest edge / shortest altitude) x sqrt(3)/2; an equilateral triangle gives 1 | own normalisation of the edge/altitude ratio |
| Solid | longest edge / shortest edge | own |

## Skew angle (degrees, 0 is ideal)

| Shape | Definition | Source |
|---|---|---|
| Quadrilateral | 90 minus the acute angle between the two midlines | same size as Autodesk Nastran Q4_SKEW; Verdict reports the cosine of the midline angle instead |
| Triangle | for each corner, the acute angle between the median from that corner and the opposite edge; skew = 90 minus the smallest of the three | own, following common practice |

## Taper (quadrilateral faces, 0 is ideal)

Split the face along each diagonal into two triangles, four triangles in all.
With `m` their mean area (half the face area for a flat convex face):
taper = max \|Ai - m\| / m. Source: equal to
Autodesk Nastran Q4_TAPER (corner triangle area over half the face area,
minus one, largest of the four) for a flat convex face. It differs for a
concave face, and Verdict's taper is another measure.

Example: corners (0,0), (2,0), (1.5,1), (0.5,1) give areas 1, 0.5, 1, 0.5,
m = 0.75, taper = 1/3.

## Warp angle (degrees, quadrilateral faces, 0 is flat)

The angle between the normals of the two triangles a diagonal cuts the face
into; the larger over both diagonals. Source: own, following common practice.

Example: a unit square with one corner lifted by 1 gives 60 degrees.

## Jacobian ratio (1 is ideal, 0 or less is unusable)

The determinant of the map from the element's natural coordinates to space is
evaluated at every corner and at the centre, using the standard isoparametric
shape functions of the kind (serendipity for quadratic elements). For shells
it is the component of dx/dr x dx/ds along the element's mean normal.

ratio = smallest determinant / largest absolute determinant.

A rectangle or a parallelogram gives 1; the trapezoid above gives 0.5. A
negative value means part of the element is folded; -1 means a solid is
wholly inside out. A flat (zero area or volume) element gives 0.
Source: the determinant is standard finite element theory; sampling points
and the form of the ratio are own.

## Interior angles (degrees)

The smallest and the largest corner angle of the faces. A re-entrant corner
reads more than 180. Ideal: 90 for quadrilaterals, 60 for triangles.
Source: elementary geometry.

## Thresholds

An element fails a metric when it is beyond the limit. The defaults are
FEMOS's own starting values, not a standard; they are editable in the
Meshing Toolbox (Mesh Quality) and saved in the settings.

| Metric | Default limit |
|---|---|
| Aspect ratio | above 5 |
| Skew angle | above 60 |
| Taper | above 0.5 |
| Warp angle | above 10 |
| Jacobian ratio | below 0.5 |
| Minimum interior angle | below 30 |
| Maximum interior angle | above 150 |
