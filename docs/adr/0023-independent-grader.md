# 0023 · Grade reopened deliveries independently

17 December 2026 · Status: Accepted

An error in an inspection operation can guide both modeling languages toward
the same wrong answer. Reusing that operation to grade their deliveries would
hide the error. Apply the same [grading rules](../../eval/README.md#grading-a-delivery)
to every producer, including headless Blender. Read only the assignment checks,
the supplied OBJ when specified and the delivered files.

Use a separate [Python program](../../eval/tools/grade.py) with no engine code.
NumPy is its only external dependency. It reads typed, strided and sparse
buffers. The program resolves scene instances itself and uses integers and
rational numbers for geometry, including transforms and clipping. This keeps
seams exact even after a large translation.

NumPy is BSD-3-Clause. Its binary wheels also carry OpenBLAS under
BSD-3-Clause and the GCC runtime library under GPL-3.0-or-later with the GCC
Runtime Library Exception, which lets a program under another license use
that runtime. This project read those terms in the license file of the
NumPy 2.4.4 wheel. The grader imports NumPy in its own process, installed
from the package index when the grader runs. Nothing from it is copied into
this repository, linked into the engine or shipped with it, so the
[license policy](0011-license-check.md) for the engine's dependency graph
is unchanged.

Allow a node rotation quaternion to differ from unit length by at most
0.005 to accommodate rounding. A zero, non-finite or out-of-range rotation
leaves the affected parts without evidence. For accepted rotations, divide
the homogeneous quadratic rotation matrix by the squared quaternion length.
This normalizes the rotation exactly in rational arithmetic and preserves size.

Require the whole measurement interval to fit inside the allowed range. A
sample can demonstrate a violation. A pass needs proof over the requested
area or span. A plane contact can require a flat patch of positive area or
coverage of the shell's footprint. For example, the distance to a single target
triangle is convex, so its largest value on a source triangle is attained at
a corner. Use that as an upper bound and subdivide where needed. Report
missing evidence if refinement cannot resolve the decision. Keep numerical
acceptance separate from visual review.

## Measurement

This project measured **7.61 seconds** elapsed and **202.1 MiB** peak working
set on one Windows laptop. Timing covered a fresh Python process through
JSON output and exit. The Windows process counters supplied the memory
measurement. Input generation ran separately.

The project built a sphere and an ellipsoid with 100,000 triangles apiece.
The chosen centers were at X = −3 and +3 meters, with unit radii except for
the ellipsoid's X radius of 1.125 meters. Each mesh had 200 interior latitude
rings of 250 points around X and two poles. The grader measured the volume,
shell count and boundary count of each part, one outer contour through the
ellipsoid center, 3,875 mm solid clearance and 125 mm symmetric surface
distance after reflection across X = 0.

The coordinate extrema and corresponding triangle bounds agreed in this
case. Different tessellations or narrow tolerances can require much more
refinement. This run measures capacity on that input only.
