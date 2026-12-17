# 0006 · Record named outputs in revisions

16 December 2026 · Status: Accepted

Agents need to compare edits and recover a previous state without duplicating a scene.

A scene exposes named parts and settings such as units. Store the normalized recipe with its node labels and without source locations. Hash the revision record containing the recipe ID, the map of part names to node IDs, recorded inputs, settings and optional parent. Compare node identities by part name.

A diff identifies added, removed and changed parts. It cannot establish visual equivalence or compliance with a requirement.
