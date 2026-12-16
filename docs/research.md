# Matterwright · GitHub research

16 December 2026 · Research snapshot · [Current plan](plan.md)

**The main question is how to reduce the cost of an accurate revision.** The evidence below informed a verifier-first approach. Start with Blender Python and measure the benefit of better feedback before committing to a larger library, a custom language or a separate engine.

Separate how much an agent can express in one operation from how fast that operation runs. The two can be tested independently.

## Closest projects

| Project | What the source shows | What to take from it |
| --- | --- | --- |
| [Sculta](https://github.com/wrong-nebula/sculta) | A Rust [polyhedral modeler](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/explanation/architecture.md) with named face and edge selections, shared snapshots, and localized Boolean operations. It also has [clearance, section and inspection tools](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md). | Evaluate first for hard surfaces and rapid checks. Its [Blender bridge](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bin/blend-bridge.mjs) imports a GLB and saves a scene. Its own [GLB round trip](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md#L179-L211) discards rigs, animations, lights, and cameras. |
| [BoneDry](https://github.com/wrong-nebula/bonedry) | Rust with [robot arm IK](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/examples/ik_robot_arm.bd), a [skinned biped walk](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/examples/biped_walk.bd), and a [GLB exporter](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/crates/bonedry-export/src/glb_export.rs) that writes joints, weights, and motion tracks. | Study mechanical and character motion separately. The combined [Sculta hinge example](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/examples/rigid-stack/README.md) uses a baked rigid clip. Deforming characters need a different path. |
| [GeoMeshy](https://github.com/LucasLuchetta/GeoMeshy) | A [short Rhai script](https://github.com/LucasLuchetta/GeoMeshy/blob/main/examples/mesh_modifiers/procedural_animation.rhai) creates bones, binds a mesh, solves inverse kinematics, and keys a reach. Rust handles [pose and clip evaluation](https://github.com/LucasLuchetta/GeoMeshy/blob/main/crates/geomeshy-mesh/src/rig/animation.rs). | A direct example of an existing scripting language driving a native engine. |
| [FormFrame](https://github.com/sungkue/FormFrame) | Rust [skeleton generation](https://github.com/sungkue/FormFrame/blob/main/src/autorig/skeleton.rs) supports humanoid, quadruped, and custom skeletons. [Tests](https://github.com/sungkue/FormFrame/blob/main/tests/autorig_pipeline.rs) cover weight leakage, twist bones, and rebinding. | Reuse the test ideas. Legs that almost touch should bend independently. |
| [Blenderwright](https://github.com/HoldMyBeer-gg/blenderwright) | Its Python [rig tools](https://github.com/HoldMyBeer-gg/blenderwright/blob/main/addon/handlers/armature.py) create bones, constraints, mesh parenting, and IK chains. [Motion tools](https://github.com/HoldMyBeer-gg/blenderwright/blob/main/addon/handlers/animation.py) create keyframes, drivers, actions, and strips. | A practical reference for producing an editable Blender file. [Rigify’s generation stages](https://github.com/blender/blender/blob/main/scripts/addons_core/rigify/generate.py#L557-L639) show how to separate construction and control setup. |

Sculta and BoneDry were created on [December 2](https://api.github.com/repos/wrong-nebula/sculta) and [December 4](https://api.github.com/repos/wrong-nebula/bonedry), respectively. Their manifests list [GPL-3.0-or-later for Sculta](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/Cargo.toml#L24) and [MIT or Apache-2.0 for BoneDry](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/Cargo.toml#L25). Treat both as candidates for evaluation. A [reported BoneDry looping issue](https://github.com/wrong-nebula/bonedry/issues/15) illustrates why the last pose and velocity should be checked against the first. This review did not independently reproduce the issue.

## Can agents use an unfamiliar language?

Sculta’s [test harness](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_ablation.py#L30-L44) supplied its language reference in the prompt. The following figures were recalculated from the published logs at revision [bdf8553](https://github.com/wrong-nebula/sculta/tree/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b). These were six static modeling tasks across 12 models, with one model completing only one matched task.

| Measure | Blender Python | Sculta-Pipe |
| --- | ---: | ---: |
| First attempt passed | 37 / 67 | 45 / 67 |
| Passed in up to three attempts | 53 / 67 | 64 / 67 |
| Total input and output tokens, including retries | 395,846 | 171,788 |
| Median time waiting for the first model response | 15.21 s | 4.95 s |
| Median execution time on the first attempt | 1.34 s | 31 ms |

The mug accounts for seven of the eight net additional first-attempt passes. Sculta scored 8/11 against Blender’s 1/11 on the mug, and 3/11 against 5/11 on the hex nut. Three of Sculta’s 22 first-attempt failures were [classified](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_ablation.py#L70-L86) as syntax or unfamiliar operations. Fourteen landed in the broad geometry-mismatch category.

**A small vocabulary can work with a short reference.** The comparison changes the language, operation library, and geometry engine together. It leaves open whether a Python library exposing the same operations would do just as well. In a [separate comparison](https://github.com/wrong-nebula/sculta/tree/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results) of 48 matched tasks, the terser dialect used fewer median code tokens (89 versus 117) but passed fewer first attempts (35 versus 39). Readable commands deserve priority over abbreviations.

**These are cold starts.** The [Blender timer](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_baseline.py#L122-L137) starts before a lock and launches a new process. The [Sculta timer](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_ablation.py#L50-L66) also launches a process. The table includes failed attempts. Restricting it to the 30 pairs where both passed immediately gives median execution times of 1.80 s and 136 ms, respectively. Neither comparison isolates Rust versus Python, steady-state edit time, or rendering performance.

### How to reproduce the calculation

Match the [matrix log](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/matrix_trials.jsonl) by model, reasoning setting, and task, then fill missing entries from the [Blender](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/baseline_bpy.json) and [Sculta](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/ablation_pipe.json) logs following the [report code](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/eval_matrix.py#L304-L393). Use the first turn’s `usage.api_latency_ms` and `exec_ms` separately. The [compact log](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/results/ablation_compact.json) supplied the second dialect. The [verifier](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/bench/verify.py) measures shape similarity and topology. A pass does not certify a manufacturing tolerance.

## Where Rust and Python fit

- **Python for authoring.** Use familiar functions, loops, named arguments, and type hints. Give agents a short reference with working examples and errors tied to named parts. [build123d](https://github.com/gumyr/build123d) shows how ordinary Python can drive a native solid modeling kernel when dimensioned surfaces matter.
- **Rust for heavy computation.** Keep mesh arrays, spatial indexes, and repeated calculations inside compiled operations. [FidgetPy’s mesh method](https://github.com/alexneufeld/fidgetpy/blob/main/src/lib.rs#L394-L410) illustrates one Python call invoking substantial Rust work. [PyO3](https://pyo3.rs/main/parallelism) supports native parallel work. Costs include native builds, distributing binaries, and moving data across the language boundary. Compile the engine once per release. Agent edits should never need a Rust rebuild.
- **Blender for the finished scene.** Keep named pivots, bone hierarchies, bind data, constraints, controllers, and clips as editable source. Generate the Blender objects, rig, and [Cycles lighting](https://www.blender.org/features/rendering/) from that source. A [glTF animation](https://docs.blender.org/manual/en/latest/addons/scene_gltf2.html) can carry evaluated motion. Reconstruct the original IK targets and drivers explicitly when editing them matters.

[UniRig](https://github.com/VAST-AI-Research/UniRig) and [SkinTokens](https://github.com/VAST-AI-Research/SkinTokens) are options for estimating bones and skin weights on an existing mesh. The agent still needs controls and motion. BoneDry’s [published rig benchmark](https://github.com/wrong-nebula/bonedry/blob/d9e347466d24891163e0ead9c23fe6a5d262b4a3/bench/tasks.json) covers four mechanical tasks. It cannot establish how well a shoulder or a face deforms.

### What an agent edit could look like

This example uses hypothetical Python syntax. The named mounting point follows the enclosure wall when its thickness changes.

```python
pivot = enclosure.anchor("lid_pin")
hinge = rig.hinge(lid, parent=enclosure, pivot=pivot, limits_deg=(0, 105))
clip = hinge.animate(degrees=(0, 95), seconds=1.2)
scene.check_clearance(clip, between=(lid, enclosure), exclude="pin_contact")
```

The engine can sample motion and report the first interference by part name and time. The agent can then correct one dimension without rebuilding the rig by hand.

## An experiment for a future language decision

If feedback alone leaves substantial authoring overhead, give the agent two ways to call the **same** geometry operations, one in typed Python and one with compact commands. Keep the model, reference brief, examples, retries, and grader constant. Compare both with a Blender process already running.

1. **A hinged enclosure.** Change wall thickness after rigging. Verify dimensions, hinge-axis alignment, and clearance throughout the swing.
2. **A flexible character arm.** Move the hand target after changing forearm length. Verify elbow direction, skin deformation, and the controller after saving and reopening the Blender file.
3. **A lit product shot.** Change only the light size and camera angle. Confirm geometry and motion stay unchanged. Measure the preview and final render separately.

Record first-pass accuracy, time to a verified revision, tokens including documentation and retries, and warm edit latency. Split model calls, geometry, Blender updates, and rendering into separate timers.

This review covered public source, examples, tests and trial logs. It did not run new generations or independently execute these engines. The examples here do not replace the [broader evaluation plan](plan.md).
