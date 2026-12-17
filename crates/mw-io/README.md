# mw-io

Exchange evaluated polygons and named scene parts. The host handles paths and storage.
This library registers no operations. Reports serialize with Serde.

## Export and reopen

- `export_glb(&parts, &settings, revision, options)` returns `Export { bytes, report }`.
  Borrow each evaluated mesh in a `Part { name, node, mesh }`. Use the node ID from
  `Scene::parts()` and the revision ID from `Session::save_revision`.
  Part names must be unique and nonblank. Input order determines node order.
- `verify_glb(&bytes, &parts, &settings, options)` reopens the active scene with the
  independent `gltf` reader. Export verifies in memory, then the host should check
  `report.matches` on the saved bytes. Names, parts, triangle counts per group and bounds must match.
  Verification compares corners and winding in triangulation order within groups,
  allowing cyclic shifts and reversing winding for reflected instances.
  It refuses active skins and nonzero POSITION morph weights (node weights override mesh defaults).
  It requires finite float32 VEC3 normals with length within `1e-6` of one.

These are design choices for [GLB 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html).

- Map scene XYZ to (X, Z, −Y) in meters. Recognize `m`, `mm`, `cm`, `km`, `in`, `ft`.
  A positive finite `ExportOptions::meters_per_unit` overrides the label.
  Asset extras hold source units, scale, up axis and revision. Node extras hold the node ID.
- Use the nearest float32 bounds center as the node translation. Store float32 offsets
  from that translation. The reported error is the largest Euclidean displacement of
  paired corners in scene units. Corner and bounds tolerance uses the source's predicted
  rounding error plus eight float64 epsilons times the largest absolute source coordinate.
  A viewer that flattens world positions to float32 can lose additional detail.
- `Mesh::triangulate` supplies the triangles. Each nonempty group gets a primitive
  with `extras.face_group`. The first group in lexical order owns an overlapping face.
  Unassigned triangles use a separate primitive with a null group. Groups without
  triangles survive in `mesh.extras.empty_groups`. All share a neutral two-sided material.
- `ExportOptions::default()` uses flat triangle normals. Set `smooth_angle_degrees`
  in [0, 180] to average unit polygon normals across consistently wound manifold
  neighbors. Positive creases and bends above the limit stop smoothing.
  If smoothing around a vertex gives both sides of a sharp edge the same float32
  normal, each corner there gets its own polygon normal and a separate index.
  Coplanar faces can still point the same way. Crease tags stay in the source.
- Export requires faces, referenced vertices, defined normals and a file that fits
  the GLB 32-bit length field. Export names the face and refuses a triangle if its
  source area is zero in any corner order or its source and stored area vectors have a nonpositive dot product.

## Import

`import(format, &bytes)` returns ordered `ImportedPart { name, call }` values and a report.
Insert each `mesh` call into `Recipe::nodes`, map output names to labels and put
`report.source` (BLAKE3 of the original bytes) into `Recipe::inputs` under the source name.
Keep the original file. Check `dropped` and `notes` before accepting the conversion.
Duplicate names gain suffixes starting at `.2`. The following limits are design choices.

| Format | Geometry and naming |
| --- | --- |
| `Format::Glb` | Default or first scene, otherwise root nodes or bare meshes. Prefer node names over mesh names. Bake nested transforms, reverse winding for reflections and rotate to +Z up in meters. Accept triangles, strips and fans in one embedded buffer. No compression, external resources or sparse accessors in drawn data. Limit expanded coordinates plus indices to 16 million scalar values and expanded node names to 16 MiB. |
| `Format::Obj` | UTF-8 polygon faces, including negative references. Object and group directives start parts. A label keeps its spaces. An empty group restores the object name. A trailing backslash continues a line. Each part numbers its used vertices in first-use order. |
| `Format::Stl` | Standard binary records or line-based ASCII solids. Exact equality shares vertices within each solid, including both signs of zero. |
| `Format::Ply` | ASCII or binary little-endian PLY 1.0. Read scalar XYZ and polygon lists named `vertex_indices` or `vertex_index`. |

OBJ, STL and PLY coordinates stay unchanged. Their units and up axis are unknown
(`None`). Resolve both before assigning scene settings. Calls contain only positions
and polygons. GLB groups, extras, materials, normals, UVs, skins, morphs and animation do not enter them.

Both GLB readers reject positional arrays in place of objects, non-finite base float
attributes and drawn indices equal to the largest value of their encoded width.
Each GLB part numbers only drawn vertices in first-use order across its primitives.
Distinct position indices stay separate even where coordinates coincide. The report
lists omitted mesh nodes by index and name and counts positions unused across all active instances.

## Release measurements

This project measured a 1,000 × 500 quad grid on one Windows laptop at `f5045ab`.
Export and in-memory reopen of 1,000,000 triangles took 556 ms and produced 24,037,260 bytes.
`Session::stats` read a process peak working set of 99,409,920 bytes including grid creation.
Timing excludes grid creation, compilation and disk output. Reproduce with
`cargo test --release -p mw-io --test exchange million_triangles -- --ignored --exact --nocapture`.

On the same laptop at `f0a3819` this project measured 10,000 triangles, each in its own
named group, with corners (2i, 0, 0), (2i+1, 0, 0) and (2i, 1, 0), from a program that was not kept.
Export and reopen took 121 ms and produced 2,690,688 bytes. The process peaked at 41,246,720 bytes with the mesh.
