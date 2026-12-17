# 0018 · Keep review cameras and surface evidence together

17 December 2026 · Status: Accepted

A host needs to see the complete evaluated asset, locate an edit and check the rest of the frame. The image must travel with the tool result. Reframing each revision independently can make a small edit look like a change to the entire asset.

Use the [inspection index](0015-inspection-and-checks.md) and its two-sided CPU rays in [mw-preview](../../crates/mw-preview/README.md). Share one immutable index across views and workers. A ghosted part or group focus holds a second index, of the surrounding surfaces, beside it. Build each revision separately so their indexes do not overlap in memory. Sample once through each pixel center. Keep ray distance, part and original polygon separate from the image annotations. Return PNG bytes and a JSON-ready description with the actual cameras, visible shares and missing parts. Timing belongs in the description only.

The following are design choices. Front looks from −Y toward +Y, putting +X to the right and +Z up. Side looks from +X and top from +Z with +Y up. The three-quarter camera sits above the front-right corner. Fit each orthographic span to the projected bounding box with 12% added to its limiting dimension. Save the aspect with the projection so the same camera can be padded to fit a different panel. A comparison without saved cameras fits the union of both revisions.

Use neutral shading, rose back faces and orange open edges. Test edges against authored polygon topology before discarding the temporary edge table. Keep smooth shading optional. A focused view may omit other surfaces or show them faintly where the selection misses. It must never fill a hole or cap a cut.

Compare the nearest visible part by name and ray distance at each pixel. Ignore relative depth differences up to 32 times machine epsilon to absorb last-bit changes on coincident planes. Moving a hidden surface, retessellating a flat face or changing a material can leave the image comparison empty. Use [geometry checks](../../crates/mw-inspect/README.md) for properties that a camera cannot establish.

Encode RGB images with the [png crate](https://docs.rs/png/0.18.1/png/), available under MIT or Apache-2.0. The bitmap labels are defined in mw-preview. Rendering requires neither a display nor a font installation.
