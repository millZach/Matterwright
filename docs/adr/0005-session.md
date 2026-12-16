# 0005 · Let the host own a session

16 December 2026 · Status: Accepted

The CLI, Python and a future long-running host need the same behavior with separate project lifetimes.

Put the project folder, registry, cache and store behind a `Session`. Supply the artifact type and the operation implementations from outside the core.

A host can retain a session across edits or drop it after one run. No server, global project state or geometry library is required by the core.
