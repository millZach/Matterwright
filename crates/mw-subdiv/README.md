# mw-subdiv

Call `mw_subdiv::register(&mut registry)?` alongside `mw_geom::register` before opening a session.
This adds `subdivide@3`, a Catmull-Clark operation from one mesh to one quad mesh.
Cargo builds the CPU parts of [OpenSubdiv](../../docs/adr/0014-subdivision.md) with a C++17 compiler.
Blender is needed only to regenerate the comparison data.

| Parameter | Type | Default | Effect |
| --- | --- | --- | --- |
| `levels` | Integer | `1` | Split each polygon into a quad per corner, then each quad into four per further level. |
| `boundary` | Text | `"all"` | Smooth open boundaries. Use `"preserve_corners"` to pin boundary vertices incident to just one face. |
| `limit_surface` | Boolean | `true` | Sample the limit surface at Blender's observed default quality of 3. Use `false` for the finite refinement positions. |

Open surfaces stay open and separate shells stay separate. Each group receives all children of its faces.
Use Blender edge weights in `[0, 1]`. To match Blender at integer sharpness transitions,
we square the weight in single precision, then multiply by 10 in single precision.
At weight 1 the edge stays sharp. Where exactly two edges meet, the weaker of their
mapped values sets the corner sharpness. Each child segment retains the original positive
weight in double precision. Zero weights and duplicate edges are omitted from both the
output and the native crease arrays.

## Limits chosen here

- Supply a consistently wound manifold cage with faces, no repeated vertices within a face
  and no isolated vertices. To bound native refinement tables and local neighborhoods,
  allow up to 131,072 face corners, 256 corners per face and 256 incident faces per vertex.
- Request 1 through 10 levels. Even a single triangle at level 11 would need an estimated
  132 MiB for the resulting grid, above the 128 MiB output budget.
- Before allocating the output, bound vertex and index counts by 32 bits and estimated
  mesh storage by 128 MiB, including offsets and groups. Counting a distinct edge per face
  corner can overestimate vertex storage. The estimate counts child segments only for
  distinct edges with positive weights. Working memory is additional.

## Blender comparison

Run `cargo test -p mw-subdiv blender_surfaces -- --nocapture`. To regenerate from this directory,
run `blender -b --factory-startup --python-exit-code 1 --python fixtures/make_fixtures.py`.
This project measured the largest nearest-vertex distance in either direction divided by
the cage bounding-box diagonal. Counts, oriented quads and crease weights matched Blender
5.2.0 LTS in every case. We allow `5e-7` of the diagonal to accommodate single-precision
rounding in Blender and differences in arithmetic order. This is a fixture tolerance.

| Fixture | Worst fraction | Fixture | Worst fraction |
| --- | ---: | --- | ---: |
| asymmetric | 6.402154e-8 | mixed | 9.183378e-8 |
| creased | 5.932806e-8 | mixed_control | 5.336409e-8 |
| creased_coarse | 5.737252e-8 | shells | 1.583561e-7 |
| creased_control | 3.935130e-8 | strip | 1.499855e-7 |
| cube | 4.214685e-8 | strip_control | 0 |
| cube_fine | 6.973792e-8 | strip_corners | 1.466504e-7 |
| grid | 1.444637e-7 | valences | 8.934662e-8 |

## Memory and speed

This project measured a 50 × 40 open grid at level 5 on one Windows laptop in release mode.
The 2,000 input quads became 2,048,000 quads and 2,050,881 vertices. The mesh byte estimates
were 90,212 bytes in and 90,181,172 bytes out. Each row uses three separate test processes.
Time covers subdivision alone, excluding disk I/O. Peak working set includes the test process.

| Placement | Median time | Highest peak working set |
| --- | ---: | ---: |
| Limit surface | 98 ms | 95,809,536 bytes |
| Finite refinement | 351 ms | 412,446,720 bytes |

Rust keeps a cage edge map and one grid row, using output positions for temporary patch
coordinates. Both modes rescale extreme coordinates by powers of two per shell and axis.
They subtract the midpoint only when the axis bounds have the same sign and differ
in magnitude by at most a factor of two. This protects short edges near zero. The bridge
tracks shell membership on the cage and restores coordinates in runs of output rows.
Limit sampling needs adaptive patch tables and their control points. Finite
refinement retains OpenSubdiv's uniform topology and parent-child tables across levels,
intermediate point buffers and a final vertex index map. Both write positions directly
into the output. Native storage is released before building the face offsets.

```sh
cargo test --release -p mw-subdiv two_million_quads_limit -- --ignored --nocapture
cargo test --release -p mw-subdiv two_million_quads_control -- --ignored --nocapture
```
