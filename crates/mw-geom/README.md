# mw-geom

Polygon meshes, modeling operations and measurements for Matterwright.
Call `mw_geom::register(&mut registry)` once for a `Registry<Mesh>`.
Run `mw ops` for parameter types, units and defaults. Try the [lathe recipe](../../examples/lathe.recipe.json).

## Recipe operations

Use right-handed XYZ triples, +Z up, scene lengths and degrees.
[Coordinate and group conventions](../../docs/adr/0012-coordinates-and-face-groups.md) define the stable region names.
The following limits and defaults are design choices.

| Operation | Behavior |
| --- | --- |
| `mesh` | Supply `vertices` and zero-based polygon `faces`. Open surfaces and disconnected parts are valid. |
| `box@2` | Center positive XYZ lengths `size` at the origin. Each face has a group. |
| `cylinder` | Center `height` on Z. Set either `bottom_radius` or `top_radius` to zero for a cone. Disable `caps` for an open wall. |
| `sphere` | Set `radius`, `segments` around Z and `rings` from pole to pole, counting both triangle bands (minimum two bands). |
| `torus` | Use `major_radius > minor_radius > 0` and independent `major_segments` and `minor_segments`. |
| `grid` | Center an open +Z sheet of X `width` and Y `depth` with positive `x_divisions` and `y_divisions`. |
| `extrude` | Extend a closed XY `profile` from Z zero to positive `height`. Preserve polygon caps. |
| `revolve` | Turn an XZ `profile` with X ≥ 0 about Z by `angle` in (0, 360]. Set `closed` to connect its ends. Only closed contours get angular caps. |
| `sweep` | Carry a closed XY `profile` along an XYZ `path`. Set `closed` for a loop. On open paths interpolate positive `end_scale` by distance. |
| `translate`, `rotate`, `scale` | Add `offset`, rotate by `angle` about `axis` through the origin or apply XYZ `factors`. These share topology. |
| `join` | Append one or more mesh inputs in order. Coincident vertices remain separate. |
| `mirror@5` | Reflect across the origin plane with the given `normal` and reverse winding. With `keep_original`, share seam vertices and omit interior plane caps of closed shells. |
| `repeat` | Include the original in `count`. Copy i rotates by i × `angle` about `axis` through the origin, then moves by i × `offset`. |
| `weld@4` | Merge connected sets of vertices strictly closer than `distance`, retaining the earliest position. Split pinched faces and keep each loop with area in its original groups. |
| `flip` | Reverse every face. |
| `triangulate` | Split simple polygons into triangles, preserving winding and source groups. |

## Limits

Use at least three segments per turn and three points per profile. Profiles must be simple, without holes.
Choose dimensions and offsets that keep grid lines, angular samples and sweep sections distinct in `f64`.
Spin operations check vertex and index counts before sampling. A mesh within the format limits can still exceed available RAM.
XY profiles have Z zero and XZ profiles have Y zero. Repeating the first point closes a profile or path.
Closed contours accept either winding. Open meridians follow point order unless both ends meet the axis.
A path needs two points, or three for a loop. Avoid zero-length segments and reversals.
Sweeps project the least aligned coordinate axis onto the first section for local X, breaking ties in XYZ order.
They parallel transport the frame through tangent bisectors and distribute closing roll by arc length.
Each section keeps its authored size on the plane bisecting the bend. Tube thickness in the bend direction scales by the cosine of half the bend angle, about 29% thinner at a right angle. Use more path points for a round elbow.
A loop requires unit end scale. Tight bends can self-intersect. Check clearance separately.

With `keep_original`, `mirror` shares a vertex with its reflection if its distance from the plane is at most `tolerance` (default `1e-6` scene units).
Use a smaller nonnegative value to preserve fine features. On oblique planes, the per-vertex roundoff bound sets a lower limit.
Mirror does not cut crossing faces.
Groups of the same name combine. Surviving edges retain creases, with maximum sharpness on a weld.
Removed faces leave their groups. A group may become empty. Added diagonals have no crease.

- For oblique `mirror` and `repeat`, keep coordinates well below roughly 2^53 times the smallest detail or distinct vertices can coincide.
- For `vertex_normals`, keep the net area vector well above roughly 2^-53 of the incident areas or cancellation can change its direction or erase it.
- For `measure`, keep each face area and shell volume well above the `f64` minimum positive value of 2^-1074 or contributions can round to zero even when the total fits.

## Rust API

- `Mesh::new` validates flat buffers, groups and creases. `Mesh::from_faces` takes positions and polygon lists.
  Read `positions`, `indices`, `face_offsets`, `faces`, `face_groups`, `creases`, `vertex_count` and `face_count`.
  `transform` maps positions while sharing topology. `mw_core::Artifact` provides binary I/O and byte estimates.
- `Mesh::bounds` and `measure` give extents, counts, planar area and optional volume.
  Open, inconsistently wound or ambiguously overlapping shells give no volume. Self-intersection is unchecked.
  Severe cancellation triggers exact integer sums before conversion back to `f64`.
- `Mesh::triangulate()` returns ordered `Triangle { indices, face }` records. Ear clipping uses the dominant projection.
  Use simple planar faces. If projection fails for a quad, use the first diagonal that gives two triangles with nonzero area in 3D.
- `Mesh::face_normals()` and `vertex_normals()` give unit vectors in mesh order. Vertex normals weight by area
  and ignore creases. Undefined normals are zero.
- `Mesh::edge_topology()` indexes all face corners. `EdgeTopology::edges()` pairs sorted endpoints with
  directed `EdgeUse { from, to, face }` records. `is_closed()` checks for two opposite uses per edge.
  `boundary_loops()` follows single-use edges without repeating the first vertex and rejects ambiguous walks.
  `connected_shells()` returns a dense edge-connected shell ID per face, in first-face order.
- `MeshBuilder::default()`, `append(&mesh)` and `finish()` implement the same remapping as `join`.

## Cold runs

This project measured a unit grid with 512 × 512 divisions (262,144 quads) on one Windows laptop.
The debug `mw run` process peaked at 29.6 MiB and took 1.58 s including measurement and storage.
Within that run, `--stats` recorded 127 ms for grid evaluation and publication. Compilation was excluded.

On the same laptop, this project measured a cold debug run rotating a 256 × 256 grid onto the mirror plane and mirroring it with the original. The process peaked at 16.3 MiB and took 0.77 s, including 388 ms for mirror evaluation and publication.
