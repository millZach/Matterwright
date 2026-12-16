# 0008 · Keep literal geometry available

16 December 2026 · Status: Accepted

A short list of primitives cannot anticipate every form an agent may invent.

Register a mesh operation that accepts vertex and polygon arrays. Move large arrays into `literals/` in the project store. Refer to a stored array as `Value::Literal { literal }` in Rust and `{"literal":"<hex ID>"}` in saved recipes. The ID is the typed digest of the inline array.

An unfamiliar form needs no new operation. Reopening a compact recipe requires its referenced literal files.
