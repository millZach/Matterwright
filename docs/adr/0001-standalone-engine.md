# 0001 · Use a standalone engine for Matterwright

16 December 2026 · Status: Accepted · Amended by [0025](0025-people-review.md): people review, agents still do all the modeling

## Context

The user’s main concern is system RAM use while modeling and revising scenes. Only agents will use Matterwright. They need no human modeling interface.

## Decision

Build Matterwright as a standalone engine. Its Rust core stays running and owns the scene model. Use GLB and USD for exchange.

Helpers start on demand and exit when done so the system can reclaim their memory. The render helper links Cycles directly. Use Blender only to export an optional editable `.blend` file.

Keep Matterwright under the MIT license. Never copy or link GPL code.

## Options considered

| Option | Why we ruled it out |
| --- | --- |
| Keep headless Blender as the engine | This project measured 169 MiB of RAM for an empty headless scene. Keeping Blender running would exceed the proposed idle target of under 50 MiB. |
| Build on the Sculta family | Sculta’s GPL license limits us to running it as a separate program. It lacks organic modeling, rigging and full lighting. We can still try BoneDry and Jolteon separately. |
| Use OpenUSD as the scene model | It would require too much memory and build effort. |

## Consequences

Matterwright must implement the scene model, revision store, verifier and agent interface. It also needs its own bevel, inset and loop cut tools and a material bridge to Cycles. Open exchange formats cannot carry editable rig controls, so Matterwright must rebuild them in Blender during `.blend` export.

The Cycles helper may be difficult to build on Windows. Organic modeling is the least certain area because we found no open-source library that matches Blender’s sculpting tools. Rig controls may lose behavior during export. Cycles renders strands, but simulating hair motion remains difficult.
