# mw-solid

Call `mw_solid::register(&mut registry)` once on the same `Registry<Mesh>` as
`mw_geom::register`. The host receives ordinary triangle meshes. All native geometry
is released before the operation returns. See [the kernel decision](../../docs/adr/0013-solid-booleans.md).

## Operations

These signatures and defaults are design choices. All operations use version 2.
Inputs are ordered. Lengths use the scene's units.

| Operation | Result |
| --- | --- |
| `union(mesh+)` | Fuse one or more solids. Disjoint shells stay separate. |
| `difference(mesh, mesh+)` | Subtract every subsequent solid from the first, in order. |
| `intersection(mesh, mesh+)` | Keep the volume common to all inputs. |
| `hull(mesh+)` | Convex hull of all vertices, even from open surfaces or point clouds. Supply at least four noncoplanar points. |
| `trim(mesh, point, normal, group)` | Keep positions `p` where `dot(p - point, normal) >= 0`. Close the cut. |

`trim` defaults to the origin, normal `[0, 0, 1]` and group `"cut"`.
Use a nonzero normal and a nonblank name. Reverse the normal to keep the other side.

## Surfaces and groups

Except for `hull`, each input must enclose material. Normals point away from it,
including into enclosed cavities. Multiple shells in one input must have disjoint
boundaries. Pass intersecting solids as separate inputs to `union`.
Use simple faces suitable for [triangulation](../mw-geom/README.md#rust-api).
Open edges, inconsistent winding, pinches, unused vertices, self-intersections,
degenerate triangles and empty results give errors. Input positions start at one.
Each operation checks its result again: it builds the edge topology and sweeps the
triangles for contact. It refuses a result whose surface touches or crosses itself,
as when shells meet at an edge or point. Leave a gap or overlap the solids to fuse them.

Boolean and trim triangles inherit all groups of their source polygon, including
reversed cutter walls. Identical names combine and a group may become empty.
Only generated cap triangles are added to the trim group. A hull constructs entirely
new faces from points and has no groups. All five operations drop edge creases
because the kernel can split, remove or replace edges without reporting their ancestry.

## Precision and limits

Each operation uses one local frame for all inputs. On each axis where the absolute
midpoint of their combined bounds exceeds the span, the midpoint becomes the local
origin. This makes the shift exact and restores untouched vertices bit for bit.
For point hulls only, the crate also balances the axis spans with powers of two
before computing the hull and reverses the scaling before restoring the origin.
[Manifold](https://github.com/elalish/manifold/tree/v4.0.0) defines scale as the
largest absolute XYZ coordinate in that frame.
The library uses `1e-12 × scale` for a double-precision mesh. Boolean ties use the
smaller operand epsilon. Point hulls use the library's default relative precision,
`f32::EPSILON` (about `1.19e-7`), times the scale of the balanced point cloud.

This crate rejects input triangles with minimum altitude at or below the mesh epsilon.
By this crate's choice it probes winding eight epsilons to either side of a large triangle per shell.
Keep walls and gaps well above that distance. Extreme coordinates, nearly coincident
surfaces or a triangulation exceeding signed 32-bit kernel indices can prevent evaluation.
For oblique trims, choose a point near the cut to limit cancellation in the plane offset.
Checking for self-intersections can take quadratic time when many triangle bounds overlap.
The [session tests](tests/solids.rs) use exact box volumes and a chosen relative error
limit of `1e-10` for curved cuts, comparing the bore to a regular prism.

## Release measurement

This project measured one cold session on a Windows laptop. Each unit sphere had
400 segments and 251 bands, giving 200,000 triangles after triangulation.
Subtracting a copy offset by 0.75 along X produced 201,364 triangles in 1.91 s.
The time covers validation, difference, conversion and publication. Process peak
working set was 153,227,264 bytes including inputs and the test harness.

```sh
cargo test --release -p mw-solid --test solids large_difference -- --ignored --nocapture
```
