---
title: Connections and fasteners
parent: Theory manual
nav_order: 11
---

<!-- Copied from docs/theory/connections.md; edit that file, then copy again. -->

# Connections and fasteners

What `Connect` builds in the model (`sf_mesh::connect`) and what each solver is
given. All quantities are in the model's own units.

## Automatic detection

The structural elements are split into parts (one per property, or per group).
A node of one part is tied to a face of another when its distance to the face is
within the tolerance; the face is a shell or an unshared solid face, split into
triangles. Of a pair of parts, the side with more nodes in reach is the slave.
Nodes the two parts already share are not ties. Faces are held in a uniform
grid, so the search costs O(nodes + faces) for meshes of roughly even size.
Edge-to-edge contact is found through the nodes on the edges.

## Connection types

| Type | In the model | Note |
|---|---|---|
| Rigid | RBE2 per master node | Transfers moments through the offset |
| Interpolation | RBE3 per slave node, translations 123, shape-function weights | A single dependent node carries no moment |
| Spring | Bush to the nearest master node | Stiffness K1..K6 from the settings |
| Glued | Slave nodes and master faces | Written per solver, below |
| Fastener | Two RBE3 spiders and a bush | Below |

Rotational bush stiffness between two shell nodes resists their *relative*
rotation only. A rotation of both about the shell normal is not restrained by
the shells, so a torsional stiffness there can leave a singular matrix; the
default is zero.

## Fastener idealisation

The usual aerospace model of a fastener in a shell mesh:

1. On each plate a reference node is placed at the closest point to the hole
   centre.
2. An RBE3 (interpolation) element makes it follow the plate nodes within the
   spider radius (default: fastener diameter, i.e. twice the radius of the
   hole). If those nodes do not span a plane, the nodes of the face under the
   centre are used. The spider adds no stiffness to the plate.
3. A bush joins the two reference nodes. Its axis runs from plate 1 to plate 2:
   K1 axial, K2 and K3 shear, K4 torsion, K5 and K6 bending.

With "Joint calculator" the six values come from `sf-joints`: shear `1/C` with
`C` from Huth (bolted metallic, single shear), axial `E_f A / (t1 + t2)`, and
the shank as a beam of length `t1 + t2` for torsion (`G J / L`) and bending
(`E_f I / L`). See `joints.md` for the formulas and their sources. The spider
radius affects the local flexibility of the joint, so it should be kept at
about the fastener diameter and not changed with mesh refinement without
checking the result.

## What the solvers are given

The model keeps the connection as it was made. A copy is converted when the
deck is written, and the Messages pane says what was converted.

| | MYSTRAN and Nastran | CalculiX |
|---|---|---|
| Rigid | RBE2 | One `*RIGID BODY` per connection over all its nodes |
| Interpolation | RBE3 | Distributing coupling |
| Spring, fastener bush | CBUSH; scalar springs when the ends coincide | Translational springs along the basic axes |
| Glued | RBE3 per slave node (no glued contact) | `*SURFACE` and `*TIE` |

CalculiX limits:

- A shell node's rotations do not follow a `*RIGID BODY`, so separate two-node
  links would be mechanisms. The whole connection is written as one body, which
  makes the joined region rigid.
- There is no bush element. Rotational stiffness is left out. A fastener's two
  reference nodes are moved to their midpoint in the written copy, so that the
  springs do not restrain rigid body rotation. A node-to-node spring connection
  between separate points does restrain it; the log says so.
- A fastener along a direction that is not a basic axis gets the diagonal of its
  stiffness in basic axes; the coupling terms are dropped.

## Check

`crates/sf-mesh/tests/connect.rs` pulls two lapped plates joined by each type in
both solvers: the root reaction equals the applied load.
