# 0013 · Cut and fuse closed meshes with Manifold

16 December 2026 · Status: Accepted

A cut must leave a closed surface and keep track of which faces came from
the cutter. Position alone cannot identify a source reliably at coincident faces.

Use [Manifold 4.0.0](https://github.com/elalish/manifold/tree/v4.0.0) through
[manifold3d 0.5.1](https://github.com/zmerlynn/manifold-csg/tree/ae64dd23e4caa6fbef71a063fdfa2bc5a763de9a/crates/manifold3d).
The surveyed `manifold-csg` now re-exports that binding. The safe API exposes
double-precision meshes, source IDs, Boolean operations, plane cuts and point hulls.
Keep its types private to [mw-solid](../../crates/mw-solid/README.md).

The locked `manifold3d-sys` 4.0.1 build fetches the upstream release tag with Git
and builds static libraries using CMake and a C++17 compiler. A cold build needs
network access to GitHub. Disable default features to run without TBB. Evaluate
pairs in recipe order and release native buffers before returning a mesh.

The kernel checks topology on import but can split pinched vertices and accepts
intersecting or inward surfaces. Check edge uses, triangle crossings and import
counts, then test winding on both sides of each shell. This accepts an outward
solid with a cavity while rejecting a reversed detached shell. Use
[robust](https://github.com/georust/robust) (MIT or Apache-2.0) for adaptive
orientation predicates when checking triangle crossings.

Use the input position as the run ID and the polygon index as the face ID.
The resulting triangles can inherit all source groups, even after subtraction
reverses a face. A plane cutter has no input ID, so assign its faces to the
requested cut group. Point hulls create new faces without polygon ancestry.

Manifold and the native Rust bindings are Apache-2.0. The source crate also
ships [WebAssembly support files](https://github.com/zmerlynn/manifold-csg/tree/ae64dd23e4caa6fbef71a063fdfa2bc5a763de9a/crates/manifold3d-sys/wasm32-uu/LICENSES)
under MIT and Apache-2.0 with the LLVM exception. The Windows and Linux builds
do not compile these files. Allow the additional SPDX expression only for
`manifold3d-sys` 4.0.1 under the [license policy](0011-license-check.md).
