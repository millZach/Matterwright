# 0020 · Share requests and isolate geometry by process

17 December 2026 · Status: Accepted

A command, a persistent agent and a future Python host need the same operations, diagnostics
and revision semantics. Put the full registry and one Serde request interface in
[mw-engine](../../crates/mw-engine/README.md). Generate the request index from the dispatch
enum and share command usage with the CLI. Named commands unwrap the result for shell use,
with `mw reference` printing the text directly. A failed check remains a finding,
so a host can distinguish missing evidence from an engine error.

Name each saved revision explicitly. Include the optional parent in the revision ID
and keep earlier revisions available. Use the same parent to replay the script from `show`.
A second client can branch from the same source without relying on
the order of requests or on a helper remembering the previous call.
Combining revisions with `before` requires matching unit labels because geometry IDs omit them.
Treat scene parts as a named set and list them by name in every ordered engine output so declaration order cannot change colors or GLB node order, while retaining file order in the import report.

Send exchange files and review sheets by path. This avoids copying model or image buffers
through JSON and lets the engine verify exactly what it will deliver. Write a temporary
sibling, close it, reopen GLBs for verification and publish by rename. Return the path,
byte length and BLAKE3 digest. Keep destinations outside the project folder to protect stored
revisions and geometry from replacement. The rule protects the resolved project folder and does
not support stores with internal folders linked elsewhere. Reject directories and require a file
name without a trailing separator. Refuse an existing file whose digest matches an input
recorded by a revision in the request, so exporting an imported revision cannot replace its
source. The host and helper need a shared filesystem. A host serving a model without file
access reads the sheet at the returned path and attaches the image to the agent's tool result.

A small recipe can expand into a large mesh. Inspection, preview and export allocate
their own buffers, and a native abort could end the host. In `mw serve` keep only
`reference` and `show` local. For every other request, start one `mw request` against
the same store, drain both output pipes while writing the request and wait for exit before
handling the next line. Keep only the tail of stderr. Pass IDs, results and errors as raw JSON
to preserve exact numbers and user keys. Encode each reply in full before writing it.
A process failure becomes a diagnostic. One-shot commands already exit after one request.

This project [measured a release build at `d88c375`](../../crates/mw-engine/README.md#process-measurements)
on one Windows laptop. Refining 2,000 quads to 2,048,000 used a helper peak of about
402 MiB and left each warmed server at its earlier size. Across three trials of three warm box
runs per mode, the server took 7.88–13.50 ms per request and one-shot execution took
7.39–15.96 ms. Each path starts a process. These measurements include input and output
and cannot predict the cost of an embedded host evaluating in process.
