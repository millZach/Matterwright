# 0015 · Share a compact triangle index across inspection and preview queries

16 December 2026 · Status: Accepted

An inspection result must refer to the polygons the host evaluated. The preview needs the same surface, with many concurrent reads and little extra memory. A measurement becomes a requirement only when the host supplies a named check.

We inspected the published Rust source of `parry3d-f64` 0.31.1 and verified its [Apache-2.0 license](https://github.com/dimforge/parry/blob/master/LICENSE). Its triangle mesh owns positions and indices. We estimate about 112 bytes per triangle for node fields alone in a large binary tree with one triangle per leaf. The estimate counts six doubles and two u32 fields per node, nearly two nodes per triangle, before padding, parent links or geometry. We did not benchmark Parry.

Use a private, immutable bounding volume hierarchy in [mw-inspect](../../crates/mw-inspect/README.md). Borrow the evaluated positions and partition the triangle records from `Mesh::triangulate` in place, retaining each source face ID. Split at the median along the longest axis, with up to eight triangles per leaf by design. Use the same layout to index the parts. Ray and closest-point traversals visit nearer children first and require no heap allocation per query. The public hit and measurement types expose no tree internals.

This project measured 30,680,352 bytes of reserved index buffers for 1,000,000 triangles, or 30.68 bytes per triangle, on one Windows laptop in release mode. The figures come from three runs of the [grid workload](../../crates/mw-inspect/examples/million.rs) at commit `358ee6c`. Index construction took 376 to 421 ms and 1,000,000 coherent rays took 491 to 521 ms on one thread. The process reached a 61.32 MiB peak working set in each run, including the source mesh. The workload prints the times and the index size. A second process read the Windows peak working set counter every 10 ms. Geometry distribution, part count and ray coherence affect these figures.

Keep direct measurements, sampled estimates and missing evidence distinguishable. Return the selector, units, target and severity with each check result. A skipped intersection test cannot pass a check. Preserve the authored topology, including intentional openings, and leave the decision to require closure, contact or symmetry to the host.
