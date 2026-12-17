# 0024 · Reuse measurements by node ID

17 December 2026 · Status: Accepted

An edit can leave most outputs unchanged. Reading each mesh and rebuilding its edge index
to measure it again costs time even when every operation in that part was reused.

Keep the measurement JSON for each selected output in `measurements/` under its node ID.
Only `run` uses these records. Before opening a record, check that both it and the mesh
resolve to regular files. A link to a record passes, because the digest binds the bytes to
the node. Verify the record's BLAKE3 digest over a format tag, node ID and JSON
bytes. Check the fields and their types and require the decoded value to reproduce the
exact compact JSON bytes. This rejects duplicate keys and objects decoded as numbers.
The workspace's round-trip float parser preserves the digits in replies. An unknown volume
stays `null`.
Change the tag if the measurement rules or stored form change.

On a hit, report a single `measurements` visit without loading the mesh. On a miss,
evaluate and measure normally. Restore a missing mesh and its directory even on a memory
hit. If the mesh cannot be saved, fail the run and identify the operation and part. The
store's writer recreates any of its directories removed while a host is open, so the same
holds for recipes and revisions. Replace missing, unreadable or damaged measurement records
by rename. Leave a directory at a record's path in place and measure that part on each run.
If the cache cannot be written, return the fresh measurements and retry on a later miss.
Older stores acquire records on demand. Discarding these records leaves geometry and
revision identities intact.

This project measured release `mw run` processes on one shared Windows laptop with one
part of 516,096 faces. Four hits peaked between 5,337,088 and 5,386,240 bytes. Three runs
that loaded and measured the stored mesh peaked at a median 59,506,688 bytes.
