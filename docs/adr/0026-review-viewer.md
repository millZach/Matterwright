# 0026 · Serve verified models and keep review evidence with the project

17 December 2026 · Status: Accepted · Implements [0025](0025-people-review.md)

A person needs a link that still shows the revision they reviewed after the agent makes an
edit. A pin must keep its original location even when nothing occupies that spot any more.
The agent needs to distinguish a near hit from a bad pick without trusting the browser.

Serve one embedded page. Its WebGL 2 reader handles only the GLB layout that Matterwright
writes and reopens. The browser casts a two-sided ray through the tap and reverses
the exporter's axis and unit conversion. It records the original view and a small PNG.
Before and After share the camera, shading mode and original pin coordinates.

Use the surface under the pointer or pinch midpoint as the pivot. Scale its depth on
each step and keep its screen position during a turn. This lets the eye move inside
the model bounds without crossing the picked face. Over empty space retain the old
guard outside the bounds and allow no further approach from inside. Reset restores
the model center. A pin still needs only the eye, target and up vector to recover
that view. A recalled close view turns about the pinned spot.

Keep multisampling and let the rasterizer test depth per sample. Start with the
joint bounds projected along the view, with a 1% radius margin. If that range
extends close to the eye, split at 2R divided by successive powers of 64 for
24-bit depth or 16 for 16-bit depth, where R is the bounding radius. Stop at
2⁻²³R, about one float32 step at scene scale. Only foreground closer than this
can be clipped. Draw far to near with 1% overlap at each split to avoid cracks
from rounding. Clear depth between slices while keeping the color samples.

On some software rasterizers, even native depth can show the far side of a
closed shell at a silhouette. Check the original mesh before normal splits.
When every edge has two opposite uses and all faces are connected by edges,
a ray toward the first triangle tells which side the eye sees first. Skip the
other side, including for inward winding or an eye inside the shell. If the
crossing is uncertain, draw both. Open and disconnected parts stay two-sided.
This assumes a closed shell does not intersect itself.

For the review GLB only, use the exporter's crease-aware smoothing with a chosen
threshold of 30 degrees. **Facets** derives a face normal from the screen derivatives
of view-space position. This avoids storing a second normals buffer. Picking always
takes the cross product of the hit triangle's edges, so shading cannot change the
saved side or the visibility test.

Start a review server on demand. Give each link a random token scoped to its revision or
pair. Bind to loopback by default. Stream files from the project and save evidence there.
The server has no mesh evaluator. A separate one-shot process prepares the files. Another
answers `pins`, indexing one named part at a time to measure the nearest point on the
original mesh or the distance to that part in the new revision.

## Options considered

| Option | Why we ruled it out |
| --- | --- |
| Write logarithmic depth per fragment | One depth for all covered samples can put a back face in front at an outline. |
| Offset back faces | A nearby open sheet could disappear into a neighboring surface. |
| Bundle a general viewer | It would add code and licenses for formats and features this page never uses. |
| Load meshes in the waiting process | The review could keep a large model and its surface index resident between edits. |
| Store notes in browser storage | Another device and the agent could not reliably recover them. |
| Snap old pins to the new surface | This would hide the gap a person wants to check. |

## Consequences

Each redraw casts up to one ray per single closed shell and one visibility ray
per pin. A pin viewed from behind its saved face needs no ray. For earlier pins
the page also checks once per revision
whether the named part still touches the spot. Bounds over runs of 256 triangles
let rays skip whole regions of a large mesh. With ten pins, this project measured
the median redraw callback increasing by 0.3 ms on the plug gauge and 1.0 ms on
Benchmark One. The bounds on One cost an estimated 94.5 KiB.

Near slices reuse the geometry buffers. Draw only runs of blocks intersecting
a ball from the eye to a far corner of the slice. Stop when none intersect.
The browser holds the GLB buffers and graphics resources for both versions during comparison.
Changes to the exporter layout need corresponding reader tests. The project keeps generated
GLBs, pictures and a mutable record of notes and answers. They do not participate in geometry
identity or measurement reuse. Rebuilding the surface index costs time on every checked read.
See the [measurements and limits](../../crates/mw-view/README.md).

Anyone with the link can see the shown models and change their notes. Keep links and the
project folder private. The server speaks plain HTTP. A remote deployment needs a protected
connection and must preserve the token path and trailing slash. The server expires links
on stop or idle exit. The project retains the evidence.
