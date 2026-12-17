# 0011 · Enforce the license policy in CI

16 December 2026 · Status: Accepted

A transitive dependency can introduce obligations that conflict with the MIT distribution policy.

Use a cargo-deny allowlist for MIT, Apache-2.0, BSD, ISC, Zlib, Unicode and MPL-2.0. Check the dependency graph in CI. Reject requirements for GPL, AGPL or LGPL.

A dual-licensed dependency can use an allowed alternative. The check also rejects unrecognized requirements pending review. It does not authorize copying source from other projects.

When a review accepts a requirement outside the allowlist, allow it in `deny.toml` for one named crate and version only, and record the reason in a decision record. [Record 0014](0014-subdivision.md) does this for OpenSubdiv.
