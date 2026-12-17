# mw-preview

Render evaluated [meshes](../mw-geom/README.md) on the CPU. No operations are registered.
[Camera and comparison decisions](../../docs/adr/0018-review-sheets.md) explain the view conventions.

## Host API

- `render(parts, &options)` accepts a slice of unique, nonempty `(&str, &Mesh)` pairs.
  Attach `sheet.png` as image/png and use `serde_json::to_string(&sheet.description)` for the JSON.
- `compare(before, after, &options)` lays out one row per camera with before, after and change panels.
  The same part name keeps its identity across revisions even if the inputs change order.
- `fit(parts, aspect)` fits the standard orthographic cameras at the given viewport width / height.
  Empty `Options::cameras` fits automatically, including both revisions or just the selected region.
  Reuse `description.cameras` to lock framing. Parse camera JSON with round-trip float support.
- Custom `Camera` values use an eye, target, up vector, name, optional aspect and orthographic height
  in scene units or perspective vertical field of view in degrees. Omitted aspect adopts the viewport.
  An explicit camera can crop the model. A changed aspect pads the original frame.

## Display choices and limits

The following defaults, colors and thresholds are design choices.

- Four views share a 1024 × 1024 PNG. Front looks from −Y, side from +X and top from +Z.
  The fourth angle looks down from the front right. Axes show projected positive directions.
  Orthographic bars use scene units. The worker cap defaults to four, limited by available parallelism.
- Set `size` for the entire PNG. Allow at least 192 × 152 pixels per panel plus room for any legend.
  The limit is 16,777,216 pixels. Bitmap text uses uppercase ASCII, substitutes ? and shortens long labels,
  so names that differ only in case read alike in the image. The description retains the original names.
- `Pass::Lines` (default) adds silhouettes, sharp folds (over 35 degrees), positive crease tags
  and orange single-use edges to `Shaded`. Set `all_edges` to see all visible polygon edges.
  Rays check visibility at the clipped edges without changing the raw hits.
  In a single view, a step between surfaces of one part gets an outline only
  if it exceeds four pixel widths in depth or has a boundary, crease tag or sharp fold,
  so use the depth pass and other views to see shallower steps.
  An open-edge stroke is about four pixels wide and can cover pixels of a neighboring surface of its part.
  Rose indicates back faces. `smooth` interpolates area-weighted vertex normals across creases.
- `Parts` assigns colors in input order for a single sheet. Comparisons list parts, assign colors
  and build the part legend in sorted order over the union of both revisions' names.
  `Groups { part }` isolates one part. The first group by name
  wins overlaps and ungrouped faces are gray. Only the selected part can appear as a ghost in
  `Groups`. Both passes include a legend.
- `Depth` maps near to light and far to dark per panel. `Normal` maps world XYZ from [−1, 1] to RGB.
- Set `focus` to `Part`, `Group` or an axis-aligned `Box`. Only partial groups need a temporary mesh.
  Box focus clips rays without capping geometry.
  A surface within eight rounding units (8 × `f64::EPSILON` × the absolute coordinate of the box face)
  counts as inside that face.
  With `ghost`, other surfaces show through misses in gray.
  A part or group focus must exist in both revisions of a comparison.
  Use a box to look at something added or removed.
  Ghost hits count in visibility, raw data and comparisons. Group smoothing uses the original mesh.
- `sheet.samples[i]` holds the row-major viewport of `description.panels[i]`, starting at its PNG
  `origin`. `Sample::hit()` distinguishes misses. Depth is ray distance in scene units, part indexes
  `description.parts` and face is the zero-based source polygon. Misses have infinite depth and MAX IDs.
- Change panels mark additions in teal, removals in red and changed depth or part in amber.
  Samples retain the new hit or the removed hit, with misses elsewhere. Relative depth differences
  within 32 times f64 epsilon are ignored. Shares and changed fractions divide by all viewport pixels.
  Where two parts have coincident faces, the part shown is unstable and a comparison can mark that overlap.
  `not_visible` lists names with no hit anywhere. Timing varies independently of the PNG.
- One center ray per pixel can miss subpixel features. Coplanar rays miss that face.
  [Ray query limits](../mw-inspect/README.md) apply. Invisible and material changes need other checks.

Run `cargo run -p mw-preview --example sheet -- <folder>` for the three sample images and assembly JSON.

## Release measurement

This project measured one release run on one Windows laptop at commit `89a9122`.
The [rolling grid](examples/preview_budget.rs) has 1,000,000 triangles and 501,501 vertices.
The default four-panel 1024 × 1024 Lines sheet took 785.814 ms from fitting through PNG encoding,
excluding mesh generation and compilation. A separate process read the Windows `PeakWorkingSet64`
counter between `WaitForExit(2)` calls and observed a peak of 79,847,424 bytes including the input.
Subtracting the `Artifact::byte_size` estimate of 28,036,052 bytes gives an estimated 51,811,372
extra bytes (1.85 times the mesh size). Smooth, ghost and comparison views have different memory needs.
