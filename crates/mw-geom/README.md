# mw-geom

Call `mw_geom::register(&mut registry)` once for a `Registry<Mesh>`. Run `mw ops` for parameter types, units and defaults. Try the [lathe recipe](../../examples/lathe.recipe.json).

## Recipe operations

Use right-handed XYZ triples, +Z up, scene lengths and degrees. [Coordinate and group conventions](../../docs/adr/0012-coordinates-and-face-groups.md) define the stable region names. The following limits and defaults are design choices.

| Operation | Behavior |
| --- | --- |
| `mesh` | Supply `vertices` and zero-based polygon `faces`. Open surfaces and disconnected parts are valid. |
| `net` | Join rows of `columns` points into quad bands; `closed` wraps rows into rings. `start` and `end` accept `open`, `flat` (requires `closed`) or `point` (uses a pole). `points` holds an optional start pole, rows, an optional end pole and, when `rows > 0`, further points; `faces` appends zero-based polygons. Every band faces along its column direction × its row direction: columns along +X and rows along +Y face +Z, and level rings that rise along +Z with columns anticlockwise seen from +Z face outward from the ring, which need not be away from the Z axis. Follow with `flip` for the other side. Rows of different widths, rows that close back onto the first row and named face groups are not covered in this version. |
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

## Editing by name

See the [recess recipe](../../examples/recess.recipe.json) and [face editing decision](../../docs/adr/0019-face-editing.md). Each edit takes one mesh and a `group`. Unknown names and empty selections fail. Group names created here exclude commas and surrounding whitespace.

| Operation | Behavior |
| --- | --- |
| `select` | Make or replace `group` in face order. Union comma-separated names in `from` (empty means all faces), then remove `subtract` names. A name containing a comma cannot appear in either list, but other edits accept it as `group`. Other groups and creases stay intact. |
| `extrude_faces` | Move by signed nonzero `distance` along the normalized sum of selected unit normals at each connected vertex. Set `individual` for separate faces and walls on every side. |
| `inset_faces` | Requires a boundary. Offset it inward by positive `distance` with mitered corners, leaving interior vertices fixed. Both inward projections must match the width within one part per million, using polygon normals on warped faces. Corners stay on flat surfaces and on folds with equal boundary angles. Unequal angles force the corner off the surface by the least amount that preserves both widths, so compare volumes or inset each side separately when this matters. |
| `move_faces` | Apply XYZ `factors`, rotate by `angle` around `axis`, then add `offset`. Pivot at the mean of distinct selected vertices or supply `pivot=[[x,y,z]]`. Shared vertices move once. Reject moves that cause an edge or face to collapse or a corner to double back, even on unselected neighbors. Groups and creases stay intact. |
| `delete_faces` | Leave a hole. Remove only vertices that become unused in this edit. Keep previously unused vertices and remap groups and surviving creases. At least one face must remain. |
| `crease` | Set `sharpness` in [0, 1] for subdivision. Zero clears. Use `mode` of `boundary` (one selected use), `all`, or `angle` (two faces meeting above the threshold, at least one selected). Keep groups and other creases. |

- Combine `select` filters by intersection. A nonzero `normal` selects within `angle` degrees, inclusive. Use `bounds=[min,max]` for inclusive XYZ limits on the mean of each face's corners. Pass zero-based `face_ids` as one row, e.g. `[[2,5]]`. Empty arrays disable those filters.
- Regardless of the starting corner, the mean of a face's corners counts as inside if it misses a bound by at most `4 × f64::EPSILON` times the largest magnitude among that bound and the face's coordinates on the same axis. Angles within `1e-9` degrees of the threshold count as equal, so the cone includes those faces and the angle rule leaves those edges unmarked.
- Inset and extrusion keep all cap memberships. Name new quads with a fresh `rim` or `walls` group (defaults match the keys). Open edges get quads too, leaving the original base open. Surviving and moved edges inherit creases. Connecting edges start smooth.
- Use consistently wound regions for inset and extrusion. Edges on caps, rims and walls must have nonzero length and cannot double back at a corner. Normal-based rules need defined normals. Check for intersections separately, especially with large offsets or coincident walls from individual extrusion.

## Limits

- `net` requires at least two `columns` (three when `closed`), nonnegative `rows`, at least one row and at least one generated or listed face. Without `rows`, non-pole points must divide by `columns`; with `rows`, `points` must hold at least the poles and `rows × columns` points. Final vertices and faces pass through `mesh` validation.
- Use at least three segments per turn and three points per simple profile without holes. Keep grid lines, angular samples and sweep sections distinct in `f64`. Spin operations check vertex and index counts before sampling. A mesh within the format limits can still exceed available RAM.
- XY profiles have Z zero and XZ profiles have Y zero. Repeating the first point closes a profile or path. Closed contours accept either winding. Open meridians follow point order unless both ends meet the axis.
- A path needs two points, or three for a loop. Avoid zero-length segments and reversals. Loops require unit end scale. Check clearance at tight bends.
- Sweeps project the least aligned coordinate axis onto the first section for local X, breaking ties in XYZ order. They parallel transport the frame through tangent bisectors and distribute closing roll by arc length.
- Each section keeps its authored size on the plane bisecting the bend. Tube thickness in the bend direction scales by the cosine of half the bend angle, a calculated 29% thinner at a right angle. Use more path points for a round elbow.

- With `keep_original`, `mirror` shares a vertex with its reflection within a nonnegative `tolerance` of the plane (default `1e-6` scene units). Lower it for fine features. Oblique planes impose a per-vertex roundoff floor. Mirror does not cut crossing faces.
- Groups of the same name combine on join and copy. Surviving edges retain creases, with maximum sharpness on a weld. Removed faces leave their groups, which can become empty. Added diagonals have no crease.

- For oblique `mirror` and `repeat`, keep coordinates well below roughly 2^53 times the smallest detail or distinct vertices can coincide.
- For `vertex_normals`, keep the net area vector well above roughly 2^-53 of the incident areas or cancellation can change its direction or erase it.
- For `measure`, keep each face area and shell volume well above the `f64` minimum positive value of 2^-1074 or contributions can round to zero even when the total fits.

## Rust API

- `Mesh::new` validates flat buffers, groups and creases. `Mesh::from_faces` takes positions and polygon lists. Read `positions`, `indices`, `face_offsets`, `faces`, `face_groups`, `creases`, `vertex_count` and `face_count`. `transform` maps positions while sharing topology. `mw_core::Artifact` provides binary I/O and byte estimates. The estimate includes the mesh handle, which this project measured at 32 bytes on 64-bit Windows, up 8 bytes with independently shared face groups and creases.
- `Mesh::bounds` and `measure` give extents, counts, planar area and optional volume. Open, inconsistently wound or ambiguously overlapping shells give no volume. Self-intersection is unchecked. Severe cancellation triggers exact integer sums before conversion back to `f64`.
- `Mesh::triangulate()` returns ordered `Triangle { indices, face }` records. Ear clipping uses the dominant projection. Use simple planar faces. If projection fails for a quad, use the first diagonal that gives two triangles with nonzero area in 3D.
- `Mesh::face_normals()` and `vertex_normals()` give unit vectors in mesh order. Vertex normals weight by area and ignore creases. Undefined normals are zero.
- `Mesh::edge_topology()` indexes all face corners. `EdgeTopology::edges()` pairs sorted endpoints with directed `EdgeUse { from, to, face }` records. `is_closed()` checks for two opposite uses per edge. `boundary_loops()` follows single-use edges without repeating the first vertex and rejects ambiguous walks. `connected_shells()` returns a dense edge-connected shell ID per face, in first-face order.
- `Mesh::group_faces(name)` borrows the stored IDs, even for an empty group. `group_boundary(name)` returns directed `EdgeUse` records with one selected use, sorted by endpoint pair. It requires a nonempty group.
- `MeshBuilder::default()`, `append(&mesh)` and `finish()` implement the same remapping as `join`.

`Mesh::measure()` computes from the mesh on every call. It indexes edges directed from a
lower to a higher vertex ID, then pairs each reverse use once and joins the incident faces.
A mesh with more vertices than face corners uses the sorted edge index instead. So does a
mesh whose pairing visits more than eight list entries per edge on average, which bounds
the search at a vertex with many neighbors. A single closed shell that uses every vertex
can reuse the mesh bounds and face order directly. At `Mesh::PARALLEL_MEASURE_FACES`
(32,768) faces or more, a second thread can compute area while the caller checks closure
and volume. Both sums retain face order, so the result does not depend on the thread
count. The eight-entry limit, the face threshold and the thread cap are design choices.
The [benchmark](../mw-bench/README.md) times edits of a large mesh.

In the earlier implementation, the edge index grouped uses by lower endpoint before
sorting within each group. This project measured three release `mw run` processes per
build on one shared Windows laptop. Loading and measuring a stored part with 516,096
faces peaked at a median 59,506,688 bytes with the grouping and 59,482,112 bytes with
the full sort it replaced.
The engine's `run` request can [reuse measurements](../../docs/adr/0024-stored-measurements.md)
without loading the mesh.

## Cold runs

This project measured debug `mw run` processes on one Windows laptop, the last row in three runs at `b843862`. Times include measurement and storage, excluding compilation. Operation times from `--stats` include publication.

| Input and operation | Peak working set | Total | Operation time |
| --- | ---: | ---: | ---: |
| Unit grid with 512 × 512 divisions (262,144 quads) | 29.6 MiB | 1.58 s | Grid 127 ms |
| Rotate a 256 × 256 grid onto the mirror plane and mirror with the original | 16.3 MiB | 0.77 s | Mirror 388 ms |
| Grid of 512 × 512 unit quads, select the central 256 × 256 by bounds and extrude by 8. This project measured 263,168 faces and a surface area of 270,336. | 39.0 MiB | 2.09 to 2.15 s | Select 136 to 140 ms, extrude faces 564 to 583 ms |

In three release `mw run --stats` processes per script on one shared Windows laptop, this project measured an open 500 × 500 point sheet (250,000 vertices and 249,001 quads, identical stored mesh bytes) with `net` and with `mesh`: `net` peaked at a median 42.25 MiB (42.23 to 42.59 MiB) and took a median 367.55 ms in all (324.28 to 378.14 ms), of which the operation took a median 109.68 ms (93.59 to 149.47 ms). `mesh` peaked at a median 91.41 MiB (91.37 to 91.49 MiB) and took a median 706.35 ms in all (671.26 to 794.00 ms), of which the operation took a median 200.94 ms (178.90 to 211.59 ms).
