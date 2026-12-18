# Matterwright · GitHub research

16 December 2026 · Research snapshot · [Current plan](plan.md)

**Matterwright has chosen a standalone Rust engine built on open-source libraries.** The main question is how much system RAM an agent needs to make an accurate revision. The evidence below identifies what Matterwright can reuse, what to measure against headless Blender and which claims remain unverified.

How much an agent can express in one operation and how fast that operation runs are separate questions. The language comparison needs to hold the engine and operations constant.

## Libraries to build on

This project checked licenses and activity through the GitHub API on 16 December 2026 (UTC). “Per project” means GitHub could not classify the license file and the project’s own documentation supplied the license.

| Need | Library | License | Note |
| --- | --- | --- | --- |
| Final renders and lighting | [Cycles](https://github.com/blender/cycles) with [Open Image Denoise](https://github.com/RenderKit/oidn) | Apache-2.0 | Cycles builds as a standalone program without Blender. |
| Ray queries for inspection | [Embree](https://github.com/RenderKit/embree) | Apache-2.0 | |
| Cuts, joins, hulls | [Manifold](https://github.com/elalish/manifold) | Apache-2.0 | The Rust bindings in [manifold-csg](https://docs.rs/crate/manifold-csg/latest) use Apache-2.0 or MIT. |
| Smooth subdivision | [OpenSubdiv](https://github.com/PixarAnimationStudios/OpenSubdiv) | Apache-style, per project | Pixar’s modified Apache 2.0 terms, renamed the Tomorrow Open Source Technology License. |
| Exact dimensioned solids | [OpenCascade](https://github.com/Open-Cascade-SAS/OCCT) through [opencascade-rs](https://github.com/bschwind/opencascade-rs), or the Rust kernels [Truck](https://github.com/ricosjp/truck) and [vcad](https://github.com/muni-works/vcad) | LGPL-2.1 / Apache-2.0 | LGPL code must stay dynamically linked or in a separate process. |
| Organic forms | [Fidget](https://github.com/mkeeter/fidget), [OpenVDB](https://github.com/AcademySoftwareFoundation/openvdb) | MPL-2.0 / Apache-2.0 | Implicit surfaces and volumes. |
| Remeshing, simplification, UVs | [PMP](https://github.com/pmp-library/pmp-library), [geometry-central](https://github.com/nmwsharp/geometry-central), [meshoptimizer](https://github.com/zeux/meshoptimizer), [xatlas](https://github.com/jpcy/xatlas) | MIT | GitHub showed the last xatlas update in June 2024. |
| Rigs, skinning, motion | [BoneDry](https://github.com/wrong-nebula/bonedry) or [ozz-animation](https://github.com/guillaumeblanc/ozz-animation), [UniRig](https://github.com/VAST-AI-Research/UniRig) for automatic rigging | MIT (ozz per project) | BoneDry also offers Apache-2.0. UniRig is an optional learned model that needs a GPU. |
| Materials | [OpenPBR](https://github.com/AcademySoftwareFoundation/OpenPBR) and [MaterialX](https://github.com/AcademySoftwareFoundation/MaterialX) | Apache-2.0 | |
| File exchange | glTF through [gltf](https://github.com/gltf-rs/gltf), USD through [openusd](https://github.com/mxpv/openusd), optional Blender step for `.blend` | Apache-2.0 / MIT | |
| Python binding | [PyO3](https://pyo3.rs/) | Apache-2.0 or MIT, per project | Lets Python call Rust operations. |

Matterwright will remain MIT-licensed. It cannot copy or link GPL code. Blender’s modeling and rigging code is GPL and intertwined with the rest of Blender. Matterwright could call [Sculta](https://github.com/wrong-nebula/sculta) only as a separate program.

The review found no permissively licensed library for these tasks. Matterwright will need to implement them.

- **Polygon editing.** Implement bevels, insets and loop cuts.
- **Editable rig controls.** No open exchange format carries the original controls. Rebuild them in Blender when exporting an editable `.blend`.
- **Materials for Cycles.** Build a bridge from the material description to Cycles. The 2026 talk [Adopting Open Standards: Blender’s Journey on Supporting OpenPBR](https://hosted-files.sched.co/osd2026/94/Adopting%20Open%20Standards%20Blenders%20Journey%20on%20Supporting%20OpenPBR-Sebastian_Herholz_Francesco_Siddi%281%29.pdf) describes support through OSL as work in progress and lists MaterialX under future plans.

Cycles can build as a Hydra render delegate for OpenUSD hosts. Blender’s tracker calls that path experimental. Matterwright will link Cycles directly in a separate helper. The project ruled out OpenUSD as the core scene model because of memory and build costs. USD remains an exchange format.

## Memory measurements

This project measured Blender 5.2 running headless on one Windows laptop. These measurements cover modeling without rendering.

| Scenario | System RAM used by Blender |
| --- | ---: |
| Empty headless scene | 169 MiB |
| Editing one 516,096-face mesh | 266 MiB |
| Four subdivided objects, about 2.06 million faces, all at full detail | 478 MiB |
| Same scene with only the edited object at full detail | 338 MiB |

Keeping only the edited object at full detail reduced Blender’s RAM use by 29%. When this project restored full detail, all 2,064,392 vertex positions matched the original scene.

**Storage estimate.** For the same 2.06 million faces, this project estimates roughly 60 MB for flat arrays of positions and indices alone. Matterwright’s total RAM use is not yet verified.

A path tracer keeps its own copy of the scene, so memory use rises again during rendering. Running Cycles in a short-lived process lets the operating system reclaim that memory when the process exits.

**Proposed targets.** We have yet to measure these capabilities.

- Under 50 MiB of idle engine RAM. With no helpers running, this is the core’s RAM alone.
- At least 50% less RAM than headless Blender on equivalent modeling workloads.
- Routine geometry revisions under 100 ms.
- Equivalent geometric accuracy.
- No Blender dependency in the core workflow.

## Closest projects

This review covered public source, examples, tests and trial logs. It did not run new generations or independently execute the engines below.

### The Sculta family

One author created these Rust engines for agents in early December 2026. GitHub lists [December 2](https://api.github.com/repos/wrong-nebula/sculta) for Sculta and [December 4](https://api.github.com/repos/wrong-nebula/bonedry) for BoneDry. On 16 December 2026 (UTC), GitHub showed about 28,700 stars for Sculta.

| Project | What it covers | License | Memory reported by the project |
| --- | --- | --- | --- |
| [Sculta](https://github.com/wrong-nebula/sculta) | Hard-surface [polyhedral modeling](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/explanation/architecture.md), localized Booleans, bevels, crease-aware subdivision, [clearance, section and inspection tools](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md) and CPU previews. | [GPL-3.0-or-later](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/Cargo.toml#L24) | 6 to 14 MB peak against 223 MB for Blender. |
| [BoneDry](https://github.com/wrong-nebula/bonedry) | Rigs, skinning, inverse kinematics, cloth and hair simulation and procedural clips. Exports GLB and USD. | [MIT or Apache-2.0](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/Cargo.toml#L25) | 3.4 MB peak at cold start. Benchmarks ran on one macOS machine. |
| [Jolteon](https://github.com/wrong-nebula/jolteon) | Headless rendering with real-time, fast and path-traced modes and OpenPBR materials. | MIT | 52 to 178 MB for 512-pixel path-traced tests against 574 to 752 MB for Blender on one Apple M1 machine. |

**Sculta** offers a comparison for hard surfaces and rapid checks. It supports named face and edge selections and shared snapshots. It lacks organic modeling, rigging and full lighting. Its [Blender bridge](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bin/blend-bridge.mjs) imports a GLB and saves a scene. Its own [GLB round trip](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md#L179-L211) discards rigs, animations, lights and cameras. Sculta disables pull requests and accepts contributions through issues.

**BoneDry** shows [robot arm IK](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/examples/ik_robot_arm.bd) and a [skinned biped walk](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/examples/biped_walk.bd). Its [GLB exporter](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/crates/bonedry-export/src/glb_export.rs) writes joints, weights and motion tracks. The combined [Sculta hinge example](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/examples/rigid-stack/README.md) uses a baked rigid clip. Deforming characters need a different test. A [reported BoneDry looping issue](https://github.com/wrong-nebula/bonedry/issues/15) illustrates why the last pose and velocity should be checked against the first. This review did not independently reproduce the issue.

**Jolteon** reports memory use for path tracing. The cost of a quick preview is not yet verified. Its page does not describe subsurface scattering, caustics or sun and sky lighting.

Matterwright will test Jolteon for previews in stage 1 and BoneDry for rigs in stage 4. Reuse depends on this project’s own measurements.

### Other projects

| Project | What the source shows | What to take from it |
| --- | --- | --- |
| [GeoMeshy](https://github.com/LucasLuchetta/GeoMeshy) | A [short Rhai script](https://github.com/LucasLuchetta/GeoMeshy/blob/main/examples/mesh_modifiers/procedural_animation.rhai) creates bones, binds a mesh, solves inverse kinematics, and keys a reach. Rust handles [pose and clip evaluation](https://github.com/LucasLuchetta/GeoMeshy/blob/main/crates/geomeshy-mesh/src/rig/animation.rs). | A direct example of an existing scripting language driving a native engine. |
| [FormFrame](https://github.com/sungkue/FormFrame) | Rust [skeleton generation](https://github.com/sungkue/FormFrame/blob/main/src/autorig/skeleton.rs) supports humanoid, quadruped, and custom skeletons. [Tests](https://github.com/sungkue/FormFrame/blob/main/tests/autorig_pipeline.rs) cover weight leakage, twist bones, and rebinding. | Reuse the test ideas. Legs that almost touch should bend independently. |
| [Blenderwright](https://github.com/HoldMyBeer-gg/blenderwright) | Its Python [rig tools](https://github.com/HoldMyBeer-gg/blenderwright/blob/main/addon/handlers/armature.py) create bones, constraints, mesh parenting, and IK chains. [Motion tools](https://github.com/HoldMyBeer-gg/blenderwright/blob/main/addon/handlers/animation.py) create keyframes, drivers, actions, and strips. | A practical reference for producing an editable Blender file. [Rigify’s generation stages](https://github.com/blender/blender/blob/main/scripts/addons_core/rigify/generate.py#L557-L639) show how to separate construction and control setup. |

## Can agents use an unfamiliar language?

Sculta’s [test harness](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_ablation.py#L30-L44) supplied its language reference in the prompt. This project recalculated the following figures from Sculta’s published logs at revision [bdf8553](https://github.com/wrong-nebula/sculta/tree/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b). These were six static modeling tasks across 12 models, with one model completing only one matched task.

| Measure | Blender Python | Sculta-Pipe |
| --- | ---: | ---: |
| First attempt passed | 37 / 67 | 45 / 67 |
| Passed in up to three attempts | 53 / 67 | 64 / 67 |
| Total input and output tokens, including retries | 395,846 | 171,788 |
| Median time waiting for the first model response | 15.21 s | 4.95 s |
| Median execution time on the first attempt | 1.34 s | 31 ms |

The mug accounts for seven of the eight net additional first-attempt passes. Sculta scored 8/11 against Blender’s 1/11 on the mug, and 3/11 against 5/11 on the hex nut. Three of Sculta’s 22 first-attempt failures were [classified](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_ablation.py#L70-L86) as syntax or unfamiliar operations. Fourteen landed in the broad geometry-mismatch category.

**A small vocabulary can work with a short reference.** The comparison changes the language, operation library, and geometry engine together. It leaves open whether a Python library exposing the same operations would do just as well. In a separate comparison of 48 matched tasks from [Sculta’s published logs](https://github.com/wrong-nebula/sculta/tree/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results), the terser dialect used fewer median code tokens (89 versus 117) but passed fewer first attempts (35 versus 39). Readable commands deserve priority over abbreviations.

**These are cold starts.** The [Blender timer](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_baseline.py#L122-L137) starts before a lock and launches a new process. The [Sculta timer](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_ablation.py#L50-L66) also launches a process. The table includes failed attempts. Restricting it to the 30 pairs where both passed immediately gives median execution times of 1.80 s and 136 ms, respectively. Neither comparison isolates Rust versus Python, steady-state edit time, or rendering performance.

### How to reproduce the calculation

Match the [matrix log](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/matrix_trials.jsonl) by model, reasoning setting, and task, then fill missing entries from the [Blender](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/baseline_bpy.json) and [Sculta](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/ablation_pipe.json) logs following the [report code](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_matrix.py#L304-L393). Use the first turn’s `usage.api_latency_ms` and `exec_ms` separately. The [compact log](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/ablation_compact.json) supplied the second dialect. The [verifier](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/verify.py) measures shape similarity and topology. A pass does not certify a manufacturing tolerance.

## Where Rust and Python fit

- **Python library candidate.** Use familiar functions, loops, named arguments, and type hints. Give agents a short reference with working examples and errors tied to named parts. [build123d](https://github.com/gumyr/build123d) shows how ordinary Python can drive a native solid modeling kernel when dimensioned surfaces matter.
- **Rust for heavy computation.** Keep mesh arrays, spatial indexes, and repeated calculations inside compiled operations. [FidgetPy’s mesh method](https://github.com/alexneufeld/fidgetpy/blob/main/src/lib.rs#L394-L410) illustrates one Python call invoking substantial Rust work. [PyO3](https://pyo3.rs/main/parallelism) supports native parallel work. Costs include native builds, distributing binaries, and moving data across the language boundary. Compile the engine once per release. Agent edits should never need a Rust rebuild.
- **Cycles for final renders.** Run [Cycles](https://www.blender.org/features/rendering/) as a standalone helper. Use Blender only to export an editable `.blend`. Keep named pivots, bone hierarchies, bind data, constraints, controllers and clips in Matterwright’s source. A [glTF animation](https://docs.blender.org/manual/en/latest/addons/scene_gltf2.html) can carry evaluated motion. Rebuild the original IK targets, drivers and other editable controls explicitly during export.

[UniRig](https://github.com/VAST-AI-Research/UniRig) and [SkinTokens](https://github.com/VAST-AI-Research/SkinTokens) are options for estimating bones and skin weights on an existing mesh. The agent still needs controls and motion. BoneDry’s [published rig benchmark](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/bench/tasks.json) covers four mechanical tasks. It cannot establish how well a shoulder or a face deforms.

### What an agent edit could look like

This example uses hypothetical Python syntax. The named mounting point follows the enclosure wall when its thickness changes.

```python
pivot = enclosure.anchor("lid_pin")
hinge = rig.hinge(lid, parent=enclosure, pivot=pivot, limits_deg=(0, 105))
clip = hinge.animate(degrees=(0, 95), seconds=1.2)
scene.check_clearance(clip, between=(lid, enclosure), exclude="pin_contact")
```

The engine could sample motion and report the first interference by part name and time. The agent can then correct one dimension without rebuilding the rig by hand.

## Stage 1 language comparison

Stage 1 will compare a Python library and a compact command language on the same briefs. Both interfaces will call the **same operations** in Matterwright’s running Rust core. Hold the model, examples, feedback, retry budget and grader constant.

Compare first-pass accuracy, retry counts and time to a verified revision. Count all input and output tokens, including documentation and retries. Measure edit latency with the core already running. Time model calls, geometry changes, scene updates and inspection separately.

Stage 1 can test the geometry edits in the first two examples. The lit product shot, rig checks and editable `.blend` export depend on later stages.

1. **A hinged enclosure.** Change wall thickness and verify dimensions and hinge-axis alignment. Repeat the edit after rigging and check clearance throughout the swing.
2. **A flexible character arm.** Change the forearm length, then move the hand target on the rigged arm. Verify elbow direction and skin deformation. Save the exported `.blend`, reopen it in Blender and check that the controller still moves the hand.
3. **A lit product shot.** Change only the light size and camera angle. Confirm that geometry and any existing motion stay unchanged. Time the preview and the final Cycles render separately.

These examples do not replace the [broader evaluation plan](plan.md).

A later note, [Stating computed shapes in the command language](research-command-language.md), reports the first trial figures. It separates which interfaces to keep from which operations to add and proposes an experiment that can fail.

A second note, [Proving the grader's promise](research-grader-proof.md), weighs stronger tests, certificates confirmed by a small separate checker and proof tools for that checker.
