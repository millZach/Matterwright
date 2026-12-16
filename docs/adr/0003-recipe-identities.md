# 0003 · Stable identities for recipe nodes

16 December 2026 · Status: Accepted

An edit to one branch should preserve work on unrelated branches.

Scripts build an acyclic graph of operation calls. Evaluate requested roots lazily and memoize each node by a BLAKE3 hash of operation name, version, canonical typed parameters and ordered input identities. Reject nonfinite numbers and encode floats by their bits.

Renaming a script variable leaves geometry reusable. Distinct bit patterns, including the two signs of zero, give distinct identities.
