# 0014 · Sample Catmull-Clark surfaces with OpenSubdiv

16 December 2026 · Status: Accepted

A fair comparison with Blender needs the same surface at each requested resolution. A fixed number of smoothing passes alone would leave the vertices off Blender’s default limit surface.

Build [OpenSubdiv Far](https://opensubdiv.org/docs/far_overview.html) from the pinned `opensubdiv-core-sys` 0.1.0+3.8.0 crate. Its build uses the existing `cc` dependency and a C++17 compiler. It excludes GPU back ends, TBB and examples.

The higher-level `opensubdiv-petite` 0.3.1 binding exposes single-precision interpolation and requires bindgen with libclang, which we could not locate on the Windows build path. The `opensubdiv-rs` crate is a separate implementation. Use a small local binding to keep double-precision mesh positions and call Pixar’s implementation directly. One call owns and releases all native resources.

Rust builds a shared grid across adjacent polygons and keeps face and edge ancestry. Use the output positions as temporary patch coordinates. For limit placement, evaluate adaptive patches at Blender’s observed default quality of 3. Otherwise map the uniformly refined vertices to grid indices and interpolate the last level directly into the output. Uniform refinement retains more topology. The [measurements and Blender comparisons](../../crates/mw-subdiv/README.md) cover both paths.

The wrapper is MIT. OpenSubdiv ships under the [Tomorrow Open Source Technology License](https://github.com/PixarAnimationStudios/OpenSubdiv/blob/v3_8_0/LICENSE.txt). Allow its SPDX identifier `Pixar` only for the pinned source crate. Include its license and [notices](https://github.com/PixarAnimationStudios/OpenSubdiv/blob/v3_8_0/NOTICE.txt) when distributing binaries.
