# 0006 · Record named outputs in revisions

16 December 2026 · Status: Accepted

Agents need to compare edits and recover a previous state without duplicating a scene.

A scene exposes named parts and settings such as units. Save a small revision file with the normalized recipe identity, a map of part names to node identities, input identities, settings and optional parent. Compare node identities by part name.

A diff identifies added, removed and changed parts. It cannot establish visual equivalence or compliance with a requirement.
