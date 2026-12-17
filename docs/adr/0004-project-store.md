# 0004 · Store evaluated geometry on disk

16 December 2026 · Status: Accepted

Keeping every result in memory makes large revisions expensive and loses reuse when a host exits.

Make the project store authoritative. Write each evaluated object under its node identity in the project folder, normally `.matterwright/`. Keep a byte-budgeted cache of shared results in memory.

Fresh processes and multiple revisions can reuse the same files. Evicting an object costs a disk read when its geometry is needed again. A `run` can reuse [stored measurements](0024-stored-measurements.md) without reading that geometry.
