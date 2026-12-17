# 0026 · Serve verified models and keep review evidence with the project

17 December 2026 · Status: Accepted · Implements [0025](0025-people-review.md)

A person needs a link that still shows the revision they reviewed after the agent makes an
edit. A pin must keep its original location even when nothing occupies that spot any more.
The agent needs to distinguish a near hit from a bad pick without trusting the browser.

Serve one embedded page. Its WebGL 2 reader handles only the GLB layout that Matterwright
writes and reopens. The browser draws both sides, casts a ray through the tap and reverses
the exporter's axis and unit conversion. It records the original view and a small PNG.
Before and After share the camera and the original pin coordinates.

Start a review server on demand. Give each link a random token scoped to its revision or
pair. Bind to loopback by default. Stream files from the project and save evidence there.
The server has no mesh evaluator. A separate one-shot process prepares the files. Another
answers `pins`, indexing one named part at a time to measure the nearest point on the
original mesh or the distance to that part in the new revision.

## Options considered

| Option | Why we ruled it out |
| --- | --- |
| Bundle a general viewer | It would add code and licenses for formats and features this page never uses. |
| Load meshes in the waiting process | The review could keep a large model and its surface index resident between edits. |
| Store notes in browser storage | Another device and the agent could not reliably recover them. |
| Snap old pins to the new surface | This would hide the gap a person wants to check. |

## Consequences

Each redraw casts at most one visibility ray per pin. A pin viewed from behind its
saved face needs no ray. For earlier pins the page also checks once per revision
whether the named part still touches the spot. Bounds over runs of 256 triangles
let rays skip whole regions of a large mesh. With ten pins, this project measured
the median redraw callback increasing by 0.3 ms on the plug gauge and 1.0 ms on
Benchmark One. The bounds on One cost an estimated 94.5 KiB.

The browser holds the GLB buffers and graphics resources for both versions during comparison.
Changes to the exporter layout need corresponding reader tests. The project keeps generated
GLBs, pictures and a mutable record of notes and answers. They do not participate in geometry
identity or measurement reuse. Rebuilding the surface index costs time on every checked read.
See the [measurements and limits](../../crates/mw-view/README.md).

Anyone with the link can see the shown models and change their notes. Keep links and the
project folder private. The server speaks plain HTTP. A remote deployment needs a protected
connection and must preserve the token path and trailing slash. The server expires links
on stop or idle exit. The project retains the evidence.
