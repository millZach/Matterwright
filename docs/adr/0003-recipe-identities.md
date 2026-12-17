# 0003 · Stable identities for recipe nodes

16 December 2026 · Status: Accepted

An edit to one branch should preserve work on unrelated branches.

Scripts build an acyclic graph of operation calls. Evaluate requested parts lazily and memoize each node by a BLAKE3 hash of operation name, version, canonical typed parameters and ordered input identities. Include each occurrence of a repeating input, even when two inputs share an identity.

Give each value kind a distinct byte tag. Keep `f`, `v`, `p` and `i` for floats, triples, points and faces. Reject nonfinite numbers and encode floats by their bits. Use `n` for little-endian i64 integers, `b` for booleans encoded as one byte (0 or 1) and `t` for UTF-8 text prefixed by its little-endian u64 byte length.

Renaming a script variable changes the revision ID while leaving the node ID and cached geometry reusable. Distinct bit patterns, including the two signs of zero, give distinct node identities.
