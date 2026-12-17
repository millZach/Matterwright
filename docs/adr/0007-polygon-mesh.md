# 0007 · Preserve immutable polygon meshes

16 December 2026 · Status: Accepted

Triangulating every input loses authored polygon boundaries needed for editing and subdivision.

Share immutable meshes with f64 positions, u32 indices and face offsets. Preserve optional named face groups and edge sharpness. A crease must belong to a face edge. Both directions of an edge must agree on sharpness. Store versioned little-endian data with aligned arrays before variable-length metadata.

Transforms can share topology. The layout permits a future memory-mapped reader while the initial reader validates and copies the arrays.
