# 0022 · Compare complete modeling requests at equal geometry

17 December 2026 · Status: Accepted

[The benchmark](../../crates/mw-bench/README.md) measures what a host pays to build and
revise a model. Use a fresh project and processes for each repetition. Time startup to a
ready response separately from the first build and each edit. In the persistent comparison
both hosts are ready when the timer starts. Matterwright starts a fresh helper, measures
the mesh and saves a child revision. Blender updates its dependency graph in memory.
Show one-shot commands separately because each includes a new process. Keep both Blender
paths, direct access to the evaluated mesh and a temporary mesh copy.

Count resident system memory without subtracting startup. For a single process use its
operating-system high-water mark through the workload. After a server reply also read
its current footprint, since the helper has exited. Neither the server alone nor the
sum of independent lifetime peaks measures the tree while modeling. Sample the server and
its one live helper together. A helper can peak between polls. Also pair its high-water
mark with the smallest concurrent server reading, using the pre-request reading if the
entire helper went unseen. Keep the larger estimate and disclose the sampling method.
This can double-count shared pages and cannot capture an exact instantaneous total.

Differences in subdivision placement can save time or memory by changing the surface.
Feed the same indexed cage and edit to both engines. Outside the measured interval,
compare evaluated counts and the worst nearest-vertex distance in both directions,
normalized by the evaluated model diagonal. Reuse the
[subdivision tolerance](../../crates/mw-subdiv/README.md#blender-comparison).
For the gauge frame, allow triangulation of the same flat walls when corner positions,
area and volume agree. With missing or mismatched geometry, retain the measurements
and withhold comparative conclusions. Judge the memory target against the smaller
Blender median peak. These are method choices for the [proposed targets](../plan.md#memory-and-edit-speed).
