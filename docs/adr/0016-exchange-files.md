# 0016 · Reopen exchange files and keep the source

17 December 2026 · Status: Accepted

A scene can use arbitrary length units, overlapping groups and polygon faces.
An exchange file needs to open at the right size and draw each surface once.
The host also needs to know which edits survive a trip through another tool.

Write [GLB 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) directly
from evaluated parts. Use a node per part, with a translation near its center
so local float32 coordinates retain small details. Convert explicitly to meters
and +Y up. Use the first group in lexical order for overlapping faces. Keep
empty group names in extras. Record revision and node identities so an agent
can return to the original polygons and all their memberships.

Use [gltf](https://docs.rs/crate/gltf/1.4.1) (MIT or Apache-2.0) to reopen
the bytes and to read supplied GLBs. It provides independent parsing, transform
composition and accessor iteration. Disable its filesystem and image loader.
Check chunk sizes, references and accessor ranges before the corresponding
reader steps. Measure drawn positions instead of trusting stored bounds.
A failed comparison stops delivery.

Read OBJ, STL and PLY directly. OBJ needs polygon boundaries, part labels and
relative indices. STL needs exact sharing across triangles and an unambiguous
binary length check. PLY needs typed properties in declaration order, including
lists to skip. Small readers can consume values as they arrive, name discarded
data and avoid reserving memory from untrusted counts.

Turn each imported part into a [mesh call](0008-raw-geometry.md) and give the
host the BLAKE3 identity of the input bytes. This reuses literal storage and
revision tracking. Keep the source alongside the recipe. Conversion loses
non-geometric data and some topology, including vertices split at normal seams.
The [exchange API](../../crates/mw-io/README.md) describes the limits and reports.
