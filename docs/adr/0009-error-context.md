# 0008 · Identify failed operations and affected parts

**Accepted**

A failure inside a shared subgraph can affect more than one requested output.

Report the operation, local node name, node identity, affected part names and any supplied script location. If validation fails before an identity exists, retain the local name and omit the digest.

Front ends can point an agent to the source of the failure and the outputs that depend on it. No identity is fabricated for invalid input.
