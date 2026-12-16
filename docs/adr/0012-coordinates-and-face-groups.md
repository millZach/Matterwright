# 0012 · Name face groups in the primitive's coordinates

16 December 2026 · Status: Accepted

Recipes need to select the same region after an edit changes the number of faces. World-space position and polygon indices alone cannot identify that region after a rotation or a change in resolution.

Use right-handed coordinates with +Z up, lengths in scene units and angles in degrees. Never convert units implicitly. Positive turns about +Z go from +X toward +Y. A face winds counterclockwise as seen from its normal side. Closed primitives face outward.

Assign these names at construction. Keep empty groups when a cap or band is absent. The names follow the faces through subsequent operations, even when a reflection exchanges their positions.

| Primitive | Face groups |
| --- | --- |
| `box` | `x_min`, `x_max`, `y_min`, `y_max`, `z_min`, `z_max` name the coordinate extremes. |
| `cylinder`, `extrude` | `side` spans the height. `start` and `end` are the lower and upper caps. |
| `revolve` | `side` contains all faces swept by the profile. `start` and `end` cap the initial and final angles of a partial turn of a closed profile. |
| `sweep` | `side` follows the path. `start` and `end` cap the first and last sections of an open path. |
| `sphere` | `south` and `north` contain the pole triangles. `side` contains the intervening quads. |
| `grid`, `torus` | `surface` contains every face. |

Joining and copying combine groups by name in input order. Each triangle inherits every group of its source face. Removed faces and edges lose their memberships and creases. New diagonals have no crease. When welding identifies several creased edges, keep the greatest sharpness.

Adding groups changes the stored box, so use `box@2`. Recipes pinned to the previous version need an explicit update.
