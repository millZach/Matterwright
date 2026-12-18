# mw-inspect

Inspect evaluated `mw_geom::Mesh` values without changing them or registering operations.
Results implement `Serialize`. Checks, regions and planes also implement `Deserialize`.
Use scene coordinates, zero-based polygon and vertex IDs, and planes given by `origin` and `normal`.

## Measurements

- `describe(mesh, pair_budget)` returns `Mesh::measure` fields, edge and shell counts, closedness,
  boundary paths with lengths, face group sizes (each face once) and bounds, and indexed topology findings.
  Coincident vertices have identical coordinates. Winding conflicts traverse a shared edge in the same direction.
  A branched or inconsistently wound boundary has null loops and a reason. Empty groups have null bounds.
  `None` skips self-intersection. `Some(limit)` runs exact tests only on triangle pairs with
  overlapping axis-aligned boxes, capping exact pair tests at `limit`, broad-phase work at
  `64 * limit` and the estimated cubic work of ear clipping large polygons at `limit`. A skipped
  test says `not checked`. A completed test reports the first intersecting pair or null. A repeated
  ID means a crossing within one polygon. Ordinary joints are excluded.
  Volume follows `mw-geom` even when intersection testing is off. Check both when solidity matters.
- `relate(a, b, tolerance)` finds the closest surface points and distance, even for containment.
  All surfaces contribute to distance. Only closed shells contribute occupied intervals along
  triangle normals. Overlap needs a witness off both surfaces. Unresolved crossings after a retry
  return an error unless another line proves overlap. Thin or grazing intersections can escape these rays.
  Estimated depth uses the shortest axis-aligned translation separating the closed shells' bounds.
  It can overestimate penetration for rotated, disconnected or concave shapes.
  Contact area clips parallel triangles within tolerance and counts each covered patch once per side.
  With tolerance above the gap, remaining patches are sampled by area with up to four subdivisions
  by design. Narrow strips can be missed. Areas and sample counts follow input order.
- `extent(mesh, group, direction)` returns projection limits, length and extremal points.
  Use `None` for the whole part. `directional_distance(a, group_a, b, group_b, direction)`
  gives the gap between projected intervals, zero when they intersect.
  `normal_angle(a, group_a, b, group_b)` uses area-weighted normals in degrees and rejects unresolved cancellation.
- `wall_thickness(mesh, samples)` casts against the authored normal and skips the source polygon. Use outward
  winding. Only a hit that leaves through the back of a face counts. The minimum and endpoints are null if none does.
- `section(mesh, plane)` returns world paths without repeating the first point, plane axes, local bounds,
  perimeters and areas. It traces coplanar patch boundaries and splits paths at branches.
  Total area uses even-odd fill between vertex heights. Coincident edges cancel. Open paths or
  crossings inside a height interval give null area. A check reports unresolved crossings as `no_evidence`.
- `symmetry(mesh, plane, samples)` reports maximum and RMS reflected-point distances to the surface.
- `compare(before, after, region, samples)` tests identity, reports changed groups by ordered polygon
  coordinates, and gives bound deltas plus sampled maximum and mean distances in both directions.
  Use `None`, `Region::Group` or `Region::Box`. Regions retain intersecting groups and ignore unused
  vertices and creases. An enclosing region borrows the mesh. Box cuts separate planar islands
  and reject ambiguous crossings. Warped faces retain corner order and use triangles for cuts.
  Distances are null for identity or a missing surface. An edge split without moving is a change at zero distance.

Thickness, symmetry and comparison stratify samples by triangle index. Symmetry and comparison
start with triangle corners. Interior samples start at centroids, then vary barycentric coordinates.
Small features can be missed. Sample counts are per direction. Use positive counts.
Surface queries require triangulable faces, representable nonzero squared area vectors and finite inputs.
The spatial index limits coordinate magnitudes to `1e70` by design to leave headroom for products.

## Checks

`run_checks(parts, scene_units, checks)` takes pairs of `(&str, &Mesh)` with unique names and a `&[Check]`.
Supply both revisions under distinct names for change checks. Each result repeats its selector and target.
Only a named check can fail. Advisory checks set `required` to false. Missing evidence carries a reason.
Use the literal scene length unit, its `^2` or `^3` suffix, `deg` for angles and `""` for counts and flags.
Flags use zero or one. Targets are inclusive. This example specifies an illustrative design tolerance.

```json
[{"name":"opening width","part":"frame","measure":{"kind":"extent","group":"rim","direction":[1,0,0]},
  "target":{"value":24,"tolerance":0.2},"units":"mm","required":true}]
```

See [Measure](src/checks.rs) for selectors. `distance` works independently of solid crossings.
`clearance` uses negative estimated depth for overlap and returns `no_evidence` for unresolved containment.
`contact_area` measures the first part. Change checks use the larger maximum
or average of both means. Exact means direct evaluation on the supplied geometry within floating-point precision.

## Preview queries and memory

Build `RayScene::build(parts)` once. Share it immutably across threads. `cast_ray(origin, direction)` and
`closest_point(point)` return an optional hit with part, source polygon, point, distance and geometric normal.
Rays are two-sided, normalize direction and include distance zero. A ray lying in a face's plane misses that face.
Parts without faces are skipped. `index_bytes()` counts reserved heap buffers, excluding borrowed inputs and overhead.

This project measured three release runs of [one workload](examples/million.rs) on one Windows laptop at
commit `358ee6c`. Building the [index](../../docs/adr/0015-inspection-and-checks.md) for 1,000,000 triangles
took 376 to 421 ms and reserved 30,680,352 bytes (30.68 bytes per triangle). One thread cast 1,000,000 coherent
perpendicular rays at the flat grid in 491 to 521 ms, checking every polygon and distance. The example prints
both. A second process read its Windows peak working set every 10 ms: 61.32 MiB in each run, including input.
