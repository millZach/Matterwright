# 0024 · Reuse measurements by node ID

17 December 2026 · Status: Accepted

An edit can leave most outputs unchanged. Reading each mesh and rebuilding its edge index
to measure it again costs time even when every operation in that part was reused.

Keep the measurement JSON for each selected output in `measurements/` under its node ID.
Only `run` uses these records. Require the corresponding mesh file to exist and check the
record's BLAKE3 digest over a format tag, node ID and JSON bytes. Check the fields and their
types before counting a hit. The workspace's round-trip float parser preserves the digits
in replies. An unknown volume stays `null`.
Change the tag if the measurement rules or stored form change.

On a hit, report a single `measurements` visit without loading the mesh. On a miss,
evaluate and measure normally. Replace missing, unreadable or damaged records by rename.
If the cache cannot be written, return the fresh measurements and retry on a later miss.
Older stores acquire records on demand. Discarding these records leaves geometry and
revision identities intact.
