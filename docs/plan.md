# Matterwright · Project plan

**Design stage** · [Overview](../README.md) · [Research](research.md)

Matterwright will be a **[standalone 3D engine](adr/0001-standalone-engine.md)** in which **[agents model and people review](adr/0025-people-review.md)**. It will have no modeling interface for people. An agent should be able to model, inspect, revise, rig, animate, light and render any real or imagined subject. A text brief is enough to start.

**Low system RAM use during modeling and revision is a primary goal.** The engine will need Blender only to export an optional editable `.blend` file. Modeling and rendering will run without it.

## Two ways to start

**Reconstruct something that exists.** Identify which evidence governs scale, proportions, surface detail, material and pose. Preserve explicit dimensions and their tolerances. Separate what is visible from what is inferred. A single photo may show a profile beautifully and say very little about the back.

**Invent something new.** Extract the brief’s required features, relationships, behavior and visual direction. Keep genuine design choices open. For example, “a transparent sea creature carrying a floating garden inside its ribs” requires readable internal layers and suspended plants. The number of fins can remain a creative choice. When ambiguity matters, compare a few inexpensive blockouts before committing to detail. Preserve the chosen direction across revisions.

These can coexist in one asset. A measured bicycle frame can grow imaginary wings. Protect the frame dimensions while judging wing shape and motion against the creative brief.

## The architecture

**A small Rust core stays running.** It manages the scene and named parts, stores the operation history and revisions on disk, and loads geometry on demand. When an agent reruns an edited script, the core rebuilds only what changed. Revisions share unchanged geometry.

**Helpers start on demand and exit.** The final render helper links Cycles directly. A path tracer keeps its own copy of the scene. That memory returns to the system when the helper exits. Blender runs separately for `.blend` export. An optional helper uses a GPU to rig assets automatically.

**Inspection is built in.** The verifier measures the evaluated scene, produces inexpensive review sheets and runs checks derived from the brief. No asset category, template, joint layout or camera is required up front.

**People review in a light viewer.** A person opens a revision in a browser page, turns it, compares it with an earlier revision and pins notes to its surface. The agent receives each pin as the revision, the part, the surface point, the view, the note and a picture. The viewer never edits the model. It starts from the [prototype's verdict](https://github.com/millZach/Matterwright/issues/40): pins with a before and after switch.

Support Windows and Linux. The full workflow must run on CPU. Use a GPU for final renders when available. Build native components on GitHub Actions and run only focused checks locally.

### How an agent works

1. **Describe the intent.** Record requirements, references, inferences, design choices, outputs and what an edit must preserve. Treat physical realism, symmetry, watertightness, connectivity, scale and even gravity as conditional requirements. A floating island is allowed to float. Turn requirements into named checks. State the target, evidence and any units and tolerances. Keep creative judgments separate from numerical checks. Preserve deliberate asymmetry, open surfaces, detached parts and impossible motion when the brief calls for them.
2. **Build in the representation that fits.** Mix a dimensioned solid, a subdivided face, a sculpted surface, curves or instances in one scene. Accept supplied meshes. An agent can create unfamiliar geometry without registering an object type.
3. **Identify what matters.** Give parts, regions, controls and parameters stable names. A continuous surface can expose landmarks without being cut apart. Rigs are optional. Preserve source, inputs, seeds, known units, rest state, pose and revision identity. Never silently replace approved inputs or publish private references.
4. **Inspect the evaluated result.** Check the geometry the camera or exporter receives after subdivision and deformation. Look for invalid numbers. Show the whole asset even if the final shot is cropped. Check a second angle. Distinguish camera, pose and shape errors. Additional diagnostics can warn without failing an intentional design. Name each finding, show the evidence and report uncertainty. If a check cannot run, report what is unknown.
5. **Revise and deliver.** Keep the last good revision. Compare unaffected regions and verify a clean rebuild within tolerance. Deliver the requested renders, GLB and USD files, and optionally an editable `.blend`. Reopen saved assets and verify the requested controls, motion, materials, cameras and lighting.

## Stages

Test **every stage on three unrelated subjects** before moving on. Use a measured assembly, a deforming organic form and an invention described only in words. Revise each and check what should stay unchanged.

| Stage | What gets built | What it must prove |
| --- | --- | --- |
| 1. Spine | Rust core, Python library and compact command language, meshes, cuts, subdivision, inspection, previews, GLB export and a review viewer with pins | Compare RAM and edit speed with headless Blender at equivalent accuracy. Choose the agent language. Show that a pin reaches the agent with its part, surface point and view, and measure what the viewer costs in memory. |
| 2. Light | Cycles helper, materials, lights, environment lighting, cameras, USD export and static `.blend` export | Reopen the exported file and check that the scene matches the render. |
| 3. Organic and textures | Blended implicit shapes, displacement, UV unwrapping and texture baking | Check that creatures and soft forms hold up from a second angle. |
| 4. Rig and motion | Skeletons, skin weights, reach-to-target posing and clips, with clip playback in the review viewer | Move the controls after reopening the `.blend` and verify the resulting motion. |
| 5. Hair, fur and cloth | Strand grooms and a cloth solver | Verify static grooms first, then test motion. |

**Stage 1 language test.** Expose the same operations through a Python library and a compact command language. Run both on the same briefs with the same model, examples, feedback, budgets and grader. Compare accuracy, token use and retries before choosing. Count tokens spent on documentation and repeated attempts.

Try Jolteon for cheap previews in stage 1 and BoneDry for rigs and motion in stage 4. Keep each only if it wins in Matterwright’s own measurements.

Support both painted and baked texture maps. Smoke, fire and fluid simulation are out of scope for now.

## What to reuse and what to write

Matterwright will own the scene model, revision store, verifier and agent interface. Keep the scene in the Rust core and use USD for exchange. The [library survey](research.md#libraries-to-build-on) gives the license details and limits of each candidate.

| Need | Open-source candidates | License |
| --- | --- | --- |
| Previews and inspection rays | Jolteon and Embree | MIT and Apache-2.0 respectively |
| Final renders and materials | Cycles, Open Image Denoise, OpenPBR and MaterialX | Apache-2.0 |
| Cuts, joins and hulls | Manifold | Apache-2.0 |
| Smooth subdivision | OpenSubdiv | Tomorrow Open Source Technology License (Apache-style, per project) |
| Exact solids | OpenCascade via opencascade-rs, or Truck and vcad | LGPL-2.1 for OpenCascade, Apache-2.0 for the Rust kernels |
| Organic forms | Fidget and OpenVDB | MPL-2.0 and Apache-2.0 respectively |
| Mesh processing and UVs | PMP, geometry-central, meshoptimizer and xatlas | MIT |
| Rigs and motion | BoneDry or ozz-animation, optional UniRig for automatic rigging | MIT or Apache-2.0 for BoneDry, MIT for ozz-animation (per its own documentation) and UniRig |
| GLB and USD exchange | gltf and openusd | Apache-2.0 / MIT |
| Python binding | PyO3 | Apache-2.0 or MIT |

Matterwright stays MIT. Do not copy or link GPL source, including Blender’s modeling and rigging code. Run Sculta only as a separate program. Keep LGPL code dynamically linked or in a separate process.

We found no permissively licensed library to fill these gaps.

- **Polygon editing.** Implement bevels, insets and loop cuts.
- **Editable rig controls.** Store the controls in Matterwright and rebuild them inside Blender during `.blend` export. Open exchange formats do not carry them.
- **Materials.** Write the bridge from the material description to Cycles. Its OpenPBR support is still in progress.

## Memory and edit speed

We [measured headless Blender 5.2](research.md#memory-measurements) on one Windows laptop without rendering.

| Modeling workload | Measured system RAM |
| --- | ---: |
| Empty scene | 169 MiB |
| Editing one mesh with 516,096 faces | 266 MiB |
| Four subdivided objects, about 2.06 million faces, all at full detail | 478 MiB |
| Same scene, only the edited object at full detail | 338 MiB |

Selective detail reduced measured RAM by 29%. After restoring full detail, all 2,064,392 vertex positions matched.

**Our estimate.** Flat position and index arrays for the same 2.06 million faces would take roughly 60 MB. This covers only the arrays.

**Proposed targets.** Keep idle engine RAM under 50 MiB. With no helpers running, this is the core’s RAM alone. Use at least 50% less RAM than headless Blender on equivalent modeling workloads. Complete routine geometry revisions in under 100 ms at equivalent geometric accuracy. Run the core workflow without Blender.

**Measured against the targets.** This project ran [mw-bench](../crates/mw-bench/README.md) once on a Windows laptop with no other build or test running. It compared the median server tree peak, an estimate, with the lower Blender median at matching geometry. Idle RAM was 4.82 MiB. Peaks on the three large subdivision workloads were 19% to 28% of Blender's. The reading on the small gauge was incomplete, so its RAM verdict is withheld. Median gauge revisions took 14 ms. Revisions of a 516,096-face mesh took 133 ms to 164 ms and missed the target. Blender completed them in 13 ms to 18 ms.

## Efficient visual feedback

Return measurements on routine changes. At initial blockout and before acceptance, attach one compact image sheet directly to the agent’s tool result. Add a focused view when a problem is unclear or the agent requests it. Choose views that expose the uncertainty, then keep those cameras fixed while comparing revisions. A path alone is insufficient for a model without file access.

| Situation | What to show | How to judge it |
| --- | --- | --- |
| Known projection and reliable landmarks | Target, aligned model and missing or excess regions | Fit framing on stable points. Validate on independent ones. Withhold local scores if pose, visibility or alignment is unreliable. |
| Uncalibrated photograph or sketch | Source, model from a similar angle and a revealing second angle | Review proportions and visible features. Mark hidden areas as inferred. Avoid a numerical likeness claim. |
| Text only | A clear view of the whole form and a complementary view, section or detail | Check the brief, silhouette, readability, coherence and explicit constraints. Keep prior accepted views as revision evidence. |
| Deliberately stylized, translucent or luminous form | A neutral shape view where useful and a lit study | Judge layering, value, highlights, emission and visual hierarchy under suitable lighting. An opaque clay view can conceal the defining feature. |
| Rigged or changing asset | Rest state and an informative pose, with a failing frame or short motion sample when needed | Check movement, deformations, contact and timing against the intended behavior. Report which frames were sampled. |

Use the engine’s cheap previews where suitable. Keep depth, normal and object data available for diagnosis. Prefer a local measurement to an aggregate score. Store older evidence by revision and retrieve it only as needed. Use the Cycles helper with the intended lighting for final appearance review. Record whether an agent, a person or a deterministic check made each judgment.

## How to avoid designing for a single example

Test the first inspection loop on three unrelated inputs. Use a measured assembly, a deforming organic form and an invention described only in words. Give each a meaningful edit and check what was supposed to stay unchanged. The examples below illustrate coverage. They are neither a fixed catalog nor the hidden evaluation set.

| Capability | Illustrative assignment | Edit that exposes a brittle approach |
| --- | --- | --- |
| Measured geometry and mechanical motion | A folding field camera with a sliding lens board | Extend the bellows while preserving the lens axis and body clearances. |
| Organic shape and deformation | A hand based on a sketch | Change finger length after rigging, then verify a closed grasp and silhouette. |
| Curves, flexible surfaces and repeated detail | A woven basket with a cloth lining | Widen its mouth while preserving the weave spacing and drape. |
| Natural variation and instancing | A wind-shaped tree growing through an arch | Alter the arch while preserving branch attachments and deliberate asymmetry. |
| Materials, light and internal structure | A cut-glass vessel containing luminous liquid | Change the fill level while preserving wall thickness and identifiable reflections. |
| Original anatomy and nonphysical motion | A wingless animal that swims through the air on ribbons of cloud | Change the gait while preserving detached elements and the creature’s identity. |
| Abstract form with no canonical front | A continuous folded ribbon casting different shadows from two directions | Revise one shadow and verify the other from its original light. |

**Protect the evaluation from overfitting.** Define briefs and independent checks before designing the capabilities they test. Use three evaluation groups covering measured objects, deforming subjects and invented forms. Run at least three different tasks per group with repeat trials. In each group reserve at least two independently authored tasks that remain unseen until the interface is frozen. Include an unfamiliar combination of techniques, a task without an image, and a deliberate exception to a usual rule. Hold out a view or requirement for independent evaluation where possible. Count a task-specific workaround separately from a general success. Never give the agent the hidden grader or target-building code.

Test cases where the correct action is to leave the model alone. Examples include a camera-only change, an intentional opening in cloth, overlapping leaves and a deliberately disconnected magical effect. Run the same checks after removing semantic labels. Missing metadata should reduce the precision of a diagnosis while leaving basic inspection usable.

## Order of work and decision points

Apply these checks as each stage makes them possible.

1. **Set the standard.** Define hard pass criteria and a separate visual rubric for each brief. For inventions, use a fresh reviewer who sees only the brief and the review sheet. Judge faithfulness to intent, coherence and visual quality without seeing the code or method. Compare judgments with a small set of the user’s own ratings before treating them as reliable. Until then, keep them advisory. Never compare inventions against a fabricated ground truth.
2. **Verify existing scenes.** Demonstrate useful measurements and visible feedback on all three initial inputs, including an unannotated scene. Confirm that a vision-capable agent actually receives the image. Record unresolved visual checks for text-only runs.
3. **Prove editability.** Revise a measured assembly, a deforming organic form and an invention described only in words. Check surface contact independently of named anchors. Evaluate animation limits, skin collapse, loop continuity and foot slip only when relevant. Reopen saved scenes and exercise any requested controls.
4. **Measure what helps.** Use headless Blender as the baseline. Compare against the Sculta family where tasks overlap, with Sculta for hard surfaces, BoneDry for motion and Jolteon for rendering. Test measurements alone and with images. Hold the model, brief, budgets and grading constant. Track RAM, accuracy, retries, time, image and text tokens, failure rate and cost per verified revision. Report individual task results and group summaries, including the spread across repeated trials. Check whether the conclusion changes if the strongest task is removed.
5. **Add operations where they help.** Prefer operations that transfer across unrelated briefs. Profile geometry, scene updates, inspection and rendering separately. Measure the cost of starting a helper separately from routine edit time.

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

## Risks

- The Cycles helper may be difficult to build on Windows.
- Stage 3 is the least certain. The survey found no open-source library that matches Blender’s sculpting tools.
- Rig controls may lose behavior when rebuilt for `.blend` export.
- Cycles renders strands. Simulating how hair moves remains difficult.

## Evidence and limits

One benchmark on one Windows laptop is this project's only measurement of the stage 1 engine against Blender. The earlier RAM table covers only headless Blender. The [Sculta family’s benchmarks](research.md) are self-reported. We have yet to run those engines.

The [desk-lamp study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip) is a synthetic illustration of visual feedback. It is excluded from the generalization results. Review of the initial design exposed three traps. Test combined errors, check landmarks independently and distinguish anchor alignment from surface contact. The study handles 2D translation with known scale and orientation, supplied landmarks and two coaxial contact faces. It cannot establish automatic photo interpretation, general collision detection or modeling quality.
