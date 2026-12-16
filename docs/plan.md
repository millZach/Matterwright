# Matterwright · Project plan

**Design stage** · [Overview](../README.md) · [Research](research.md)

An agent should be able to create, inspect, revise, rig, animate and light **any real or imagined subject**. The brief might be a photograph, a dimensioned drawing, a rough sketch, a paragraph about a creature that has never existed, or a combination. A reference is optional. The agent needs to see the result even when it started from words alone.

This is a design goal. We have a visual inspection study and research. We have yet to build or validate the Blender toolchain.

## Two ways to start

**Reconstruct something that exists.** Identify which evidence governs scale, proportions, surface detail, material and pose. Preserve explicit dimensions and their tolerances. Separate what is visible from what is inferred. A single photo may show a profile beautifully and say very little about the back.

**Invent something new.** Extract the brief’s required features, relationships, behavior and visual direction. Keep genuine design choices open. For example, “a transparent sea creature carrying a floating garden inside its ribs” requires readable internal layers and suspended plants. The number of fins can remain a creative choice. When ambiguity matters, compare a few inexpensive blockouts before committing to detail. Preserve the chosen direction across revisions.

These can coexist in one asset. A measured bicycle frame can grow imaginary wings. Protect the frame dimensions while judging wing shape and motion against the creative brief.

## The architecture

Start with Python and a warm Blender process. Make inspection useful on arbitrary Blender builds before designing a new modeling language. Keep native Blender scripting available when a high-level operation falls short.

1. **Describe the intent.** Record hard requirements, creative choices, uncertainties, relevant references, output needs and things an edit must preserve. Treat physical realism, symmetry, watertightness, connectivity, scale and even gravity as conditional requirements. A floating island is allowed to float. Before building, translate the requirements into named checks, each with its target, units, tolerance and evidence. Record what an edit must preserve. Keep creative judgments separate from numerical checks.
2. **Build in the representation that fits.** Support construction through ordinary Python and Blender operations. A precise part can use a parametric solid. A face may need subdivision and sculpted detail. A cable can be a curve, a forest can use instances, and mist can be a volume. Mix methods within one model. Accept supplied meshes. Keep construction methods replaceable.
3. **Identify what matters.** Give objects, regions, controls or parameters meaningful stable names. Parts, skeletons and joints are optional. A continuous surface can expose regions or landmarks without being cut into components. Preserve source, inputs, seeds, units where known, rest state, pose and revision identity.
4. **Inspect the evaluated result.** Check what the camera or export actually receives after modifiers and deformation. Always check for invalid numerical data, a usable review view, clean rebuilds within declared tolerances and a file that reopens. A deliberately cropped final shot is allowed. Select other pass criteria from the brief. Additional diagnostics can warn without failing an intentional design. Return a named finding, its evidence, uncertainty and a way to inspect it. If a check cannot run, report what is unknown.
5. **Revise and deliver.** Rebuild from a clean state, retain the last good revision and compare unaffected areas. Save an editable Blender scene with the required controls, materials, cameras, lighting and clips. Reopen it and verify that it can be revised and rendered. Export other formats only when the brief calls for them.

The shared interface is the brief, a reproducible build, a way to inspect the result and a way to revise it. No asset category, template, specific joint layout or preselected camera is a prerequisite.

## Efficient visual feedback

Return measurements on routine changes. At initial blockout and before acceptance, attach one compact image sheet directly to the agent’s tool result. Add a focused view when a problem is unclear or the agent requests it. Choose views that expose the uncertainty, then keep those cameras fixed while comparing revisions. A path alone is insufficient for a model without file access.

| Situation | What to show | How to judge it |
| --- | --- | --- |
| Known projection and reliable landmarks | Target, aligned model and missing or excess regions | Fit framing on stable points. Validate on independent ones. Withhold local scores if pose, visibility or alignment is unreliable. |
| Uncalibrated photograph or sketch | Source, model from a similar angle and a revealing second angle | Review proportions and visible features. Mark hidden areas as inferred. Avoid a numerical likeness claim. |
| Text only | A clear view of the whole form and a complementary view, section or detail | Check the brief, silhouette, readability, coherence and explicit constraints. Keep prior accepted views as revision evidence. |
| Deliberately stylized, translucent or luminous form | A neutral shape view where useful and a lit study | Judge layering, value, highlights, emission and visual hierarchy under suitable lighting. An opaque clay view can conceal the defining feature. |
| Rigged or changing asset | Rest state and an informative pose, with a failing frame or short motion sample when needed | Check movement, deformations, contact and timing against the intended behavior. Report which frames were sampled. |

Use [neutral previews](https://docs.blender.org/manual/en/latest/render/workbench/index.html) where suitable. Keep [depth, normal and object data](https://docs.blender.org/manual/en/latest/render/layers/passes.html) available for diagnosis. Prefer a local measurement to an aggregate score. Store older evidence by revision and retrieve it only as needed. Use the intended lighting and [Cycles](https://www.blender.org/features/rendering/) for final appearance review. Record whether an agent, a person or a deterministic check made each judgment.

## How to avoid designing for a single example

Test the first inspection loop on three unrelated inputs. Use a dimensioned assembly, a continuous organic form, and an invented asset described only in words. Give each a meaningful edit and check what was supposed to stay unchanged. The examples below illustrate coverage. They are neither a fixed catalog nor the hidden evaluation set.

| Capability | Illustrative assignment | Edit that exposes a brittle approach |
| --- | --- | --- |
| Measured geometry and mechanical motion | A folding field camera with a sliding lens board | Extend the bellows while preserving the lens axis and body clearances. |
| Organic shape and deformation | A hand based on a sketch | Change finger length after rigging, then verify a closed grasp and silhouette. |
| Curves, flexible surfaces and repeated detail | A woven basket with a cloth lining | Widen its mouth while preserving the weave spacing and drape. |
| Natural variation and instancing | A wind-shaped tree growing through an arch | Alter the arch while preserving branch attachments and deliberate asymmetry. |
| Materials, light and internal structure | A cut-glass vessel containing luminous liquid | Change the fill level while preserving wall thickness and identifiable reflections. |
| Original anatomy and nonphysical motion | A wingless animal that swims through the air on ribbons of cloud | Change the gait while preserving detached elements and the creature’s identity. |
| Abstract form with no canonical front | A continuous folded ribbon casting different shadows from two directions | Revise one shadow and verify the other from its original light. |

**Protect the evaluation from overfitting.** Define briefs and independent checks before designing helpers. Use three evaluation groups covering measured objects, deforming subjects and invented forms. Run at least three different tasks per group with repeat trials. In each group reserve at least two independently authored tasks that remain unseen until the interface is frozen. Include an unfamiliar combination of techniques, a task without an image, and a deliberate exception to a usual rule. Hold out a view or requirement for independent evaluation where possible. Count a task-specific workaround separately from a general success. Never give the agent the hidden grader or target-building code.

Test cases where the correct action is to leave the model alone. Examples include a camera-only change, an intentional opening in cloth, overlapping leaves and a deliberately disconnected magical effect. Run the same checks after removing semantic labels. Missing metadata should reduce the precision of a diagnosis while leaving basic inspection usable.

## Order of work and decision points

1. **Set the standard.** Define hard pass criteria and a separate visual rubric for each brief. For inventions, use a fresh reviewer who sees only the brief and the review sheet. Judge faithfulness to intent, coherence and visual quality without seeing the code or method. Compare judgments with a small set of the user’s own ratings before treating them as reliable. Until then, keep them advisory. Never compare inventions against a fabricated ground truth.
2. **Verify existing scenes.** Demonstrate useful measurements and visible feedback on all three initial inputs, including an unannotated scene. Confirm that a vision-capable agent actually receives the image. Record unresolved visual checks for text-only runs.
3. **Prove editability.** Revise a rigid assembly, a deforming asset and a free-form design. Check actual surfaces as well as named anchors when contact is required. Evaluate animation limits, skin collapse, loop continuity and foot slip only when relevant. Reopen saved scenes and move a control.
4. **Measure what helps.** Compare plain Blender Python, Python with measurements, and Python with measurements and images first. Once the feedback policy is settled, compare a compact library against raw Python using identical feedback. Hold the model, brief, budgets and grading constant. Track accuracy, retries, time, image and text tokens, failure rate and cost per verified revision. Report individual task results and group summaries, including the spread across repeated trials. Check whether the conclusion changes if the strongest task is removed.
5. **Add leverage where demonstrated.** Prefer operations that transfer across unrelated briefs. Keep a path to raw Blender Python. Profile geometry, scene updates, inspection and rendering separately. Try native Blender and array operations first. Consider Rust for a measured bottleneck with a stable interface. Revisit a custom language only if a fair comparison shows an advantage.

## Example of turning intent into checks

A brief calls for a ceramic bird with three detached rings orbiting its body. A later edit asks for larger wings.

| Requirement | How to check it |
| --- | --- |
| Exactly three distinct rings | Count the authored rings and inspect their evaluated geometry. |
| Rings remain separate during motion | Measure clearance against the body over the intended clip. If only sampled, report those times and any gaps in coverage. |
| Preserve the orbit during the wing edit | Compare ring trajectories with the accepted revision at the same times. |
| Read as glazed ceramic | Review highlights, edge shape and material response in the lit view. This is a visual judgment. |
| Unspecified features | Leave the wing silhouette, color and decorative treatment open unless the brief or an accepted revision constrains them. |

A generic rule that rejects detached parts would mark a required design feature as a defect. The same verifier should instead flag a ring that becomes fused to the body.

## Evidence and limits

The [desk-lamp study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip) is a synthetic illustration of visual feedback. It is excluded from the generalization results. Review of the initial design exposed three traps. Test combined errors, check landmarks independently and distinguish anchor alignment from surface contact. The study handles 2D translation with known scale and orientation, supplied landmarks and two coaxial contact faces. It cannot establish automatic photo interpretation, general collision detection or modeling quality.

The [GitHub survey](research.md) covers existing engines and the limits of their benchmarks. Keep camera, pose and shape separate without requiring a particular anatomy. Automatic photo calibration, learned landmark detection, a general view cache and a new geometry engine remain open options.
