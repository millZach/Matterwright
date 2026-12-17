# 0019 · Edit named regions on the polygon cage

17 December 2026 · Status: Accepted

A recess needs a floor that can be selected again after the rim and walls
exist. Splitting each polygon independently would also put walls across
every internal edge of a tessellated floor.

Use the [primitive groups](0012-coordinates-and-face-groups.md) as sets of
face IDs. Resolve a selection against the input before replacing its name.
Keep positions and polygon buffers shared for metadata edits. Moving a group
changes each distinct vertex once, including corners of neighboring faces.
Deleting faces compacts the surviving faces and vertices in input order.

For inset and extrusion, pair opposite uses of each selected edge. Join
corners across these pairs to find each connected fan at a vertex. Patches
that touch only at a point can then move independently. Reuse interior
vertices and duplicate the boundary for the moved polygons. Keep the original
face IDs and memberships. Append a quad from each old boundary edge to its
new position, including along open edges. Leave the base uncapped. Give the
quads a fresh group and copy sharpness to descendants of creased edges.

Extrude along the normalized sum of incident selected unit normals in each
fan. This keeps the travel distance fixed even at a fold. Individual mode
skips pairing and makes a wall on every side. Adjacent coplanar faces can
then have coincident walls.

Inset only the boundary. Cross each polygon normal with the directed edge
to get its inward direction. Start with the shortest displacement that
projects to the requested width along both inward directions at a corner.
Keep both widths and minimize the sum of squared distances to the two face
planes, so corners stay on flat surfaces and folds with equal boundary angles.
Unequal angles force the corner off the surface, so compare volumes or inset
each side separately when this matters. On warped faces use the polygon
area normal to approximate the surface. Reject undefined directions and
local collapses. Check clearance separately since distant edges can still
cross.

The [operation reference](../../crates/mw-geom/README.md) gives the recipe
syntax and limits. Keep the existing parameter kinds and mesh format.
