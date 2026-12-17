# mw-core

A [session](src/session.rs) prepares recipes, evaluates requested outputs and saves revisions.
The host supplies the operation registry and the artifact type. `Session::evaluate` returns
a shared artifact from memory, disk or computation.

For `run`, the engine first calls `Session::cached_measurements`. A hit records a
`measurements` visit without loading an artifact. On a miss the engine evaluates the part
and calls `Store::save_measurements` with the artifact and its measurement JSON.
The [store](src/store.rs) restores a missing artifact file and its directory even on a memory
hit. The run fails if the artifact cannot be restored. The measurement cache is optional.
The [architecture](../../docs/architecture.md#identities-storage-and-measurements) describes
the file layout, identities and statistics.
