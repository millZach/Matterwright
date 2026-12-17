# 0022 · Compare complete modeling requests at equal geometry

17 December 2026 · Status: Accepted

[The benchmark](../../crates/mw-bench/README.md) measures what a host pays to build and
revise a model. Use a fresh project and processes for each repetition. Time startup to a
ready response separately from the first build and each edit. In the persistent comparison
both hosts are ready when the timer starts. Stop both clocks at receipt of a complete
reply line, before decoding JSON. Matterwright starts a fresh helper, measures changed
selected meshes, answers unchanged ones from
[stored measurements](0024-stored-measurements.md) without loading them and saves a revision. Blender retains unchanged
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
peak with pre-request server memory. Keep the larger of the sampled and reconstructed
totals. Every tree peak is an estimate. The server can grow or shrink between polls,
so the estimate can be high or low. Shared pages can count twice.

Read persistent hosts through the last workload reply, before verification or shutdown.
On Windows keep each one-shot child handle through exit and read the final counter
after stopping the clock. Retain handles to observed helpers for their final counters.
For an unseen helper use the engine's earlier counter. Mark a trial incomplete if any
helper lacks a concurrent server sample or an exit counter. Linux procfs readings stop
short of exit, so both modeled mw peaks are incomplete. Withhold the affected memory
verdict and carry the mark into estimates above idle, which use independent medians.

Format 1 requires a record for each server build and edit. On replay check the peak
mark against those records, the selected names in both mw modes against the workload,
and the presence of the final byte comparison, the engine identity, each start time, the
server's waiting memory and one geometry check per expected part. Refuse a file that fails. For unversioned files compare only the
server and Blender, mark both modeled mw peaks incomplete and withhold the memory verdict.

Differences in subdivision placement can save time or memory by changing the surface.
Feed the same indexed cage and edit to both engines. Outside the measured interval,
check identical server and one-shot artifact bytes for each selected final part. Require
each expected part exactly once per repetition and Blender path. Compare evaluated counts
and the worst nearest-vertex distance in both directions, normalized by the evaluated
part's bounding-box diagonal. Reuse the
[subdivision tolerance](../../crates/mw-subdiv/README.md#blender-comparison).
For the gauge frame alone, allow triangulation of the same flat walls when corner positions,
area and volume agree. With mismatched geometry, no Blender or an unversioned file that lacks
a check, retain the measurements and withhold comparative conclusions. Judge the memory target against the smaller
Blender median peak. These are method choices for the [proposed targets](../plan.md#memory-and-edit-speed).

The plan does not say which revisions are routine. Print the 100 ms verdict for every
workload that has edits, from the server's median. Fix each workload before a full run.
Report every workload, and state any later change to one with its reason.
