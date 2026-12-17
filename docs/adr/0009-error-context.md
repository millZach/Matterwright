# 0009 · Identify failed operations and affected parts

16 December 2026 · Status: Accepted

A failure inside a shared subgraph can affect more than one requested output.

Report the operation, local node name, node identity and affected part names. Include the script position or supplied JSON location only during the originating request. A reopened revision has no source locations, because the store keeps neither the script text nor the file they pointed into. If validation fails before an identity exists, retain the local name and omit the digest.

Front ends can point an agent to the source of the failure and the outputs that depend on it. No identity is fabricated for invalid input.
