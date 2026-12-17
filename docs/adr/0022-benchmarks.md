# 0022 · Compare complete modeling requests at equal geometry

17 December 2026 · Status: Accepted

[The benchmark](../../crates/mw-bench/README.md) measures what a host pays to build and
revise a model. Use a fresh project and processes for each repetition. Time startup to a
ready response separately from the first build and each edit. In the persistent comparison
both hosts are ready when the timer starts. Stop both clocks at receipt of a complete
reply line, before decoding JSON. Matterwright starts a fresh helper, reloads unchanged
outputs from disk, measures selected meshes and saves a revision. Blender retains unchanged
evaluated objects in memory. Check the build and edit counts per trial before pooling.
Show one-shot commands separately because each includes a new process. Keep both Blender
paths, direct access to the evaluated mesh and a temporary mesh copy.
Record the benchmark build and checkout separately. Assume the default sibling matches.
An overridden engine has unknown version, profile and revision until it can identify itself.

Count resident system memory without subtracting startup. For a single process use its
operating-system high-water mark through the workload. After a server reply also read
its current footprint, since the helper has exited. Neither the server alone nor the
sum of independent lifetime peaks measures the tree while modeling. Sample the server and
its one live helper together. A helper can peak between polls. Also pair its high-water
mark with the smallest concurrent server reading. With no concurrent sample, pair the
peak with pre-request server memory and flag the trial as a lower bound, even if we
captured an exit counter. Keep the larger estimate and disclose the sampling method.
This can double-count shared pages and cannot capture an exact instantaneous total.

Read persistent hosts through the last workload reply, before verification or shutdown.
On Windows retain handles to every one-shot command and observed helper to read the
operating system's final peak after exit. For an unseen helper use the engine's earlier
counter. Linux procfs readings also stop short of exit. Mark modeled peaks without final
counters as lower bounds, including older measurements, and withhold the affected memory
verdict. Show peak minus idle peak as an estimate from independent medians only.

Differences in subdivision placement can save time or memory by changing the surface.
Feed the same indexed cage and edit to both engines. Outside the measured interval,
check identical server and one-shot artifact bytes for each selected final part. Require
each expected part exactly once per repetition and Blender path. Compare evaluated counts
and the worst nearest-vertex distance in both directions, normalized by the evaluated
part's bounding-box diagonal. Reuse the
[subdivision tolerance](../../crates/mw-subdiv/README.md#blender-comparison).
For the gauge frame, allow triangulation of the same flat walls when corner positions,
area and volume agree. With missing or mismatched geometry, retain the measurements
and withhold comparative conclusions. Judge the memory target against the smaller
Blender median peak. These are method choices for the [proposed targets](../plan.md#memory-and-edit-speed).
