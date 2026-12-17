# Matterwright

**Matterwright will be a standalone 3D engine for agents only.**

The goal is to keep system RAM use low while agents model, inspect and revise scenes. Agents will be able to build, rig, animate, light and render a scene from a text brief alone. Photographs, drawings and dimensions can guide the work. Blender will be needed only to export an editable `.blend` file.

**Status** · Design and research. The standalone engine has yet to be built. The interactive study runs in a browser.

[Read the plan](docs/plan.md) · [Explore the research](docs/research.md) · [Download the visual study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip)

## The idea

Imagine two requests.

> Reconstruct a folding camera from its drawings. Extend the bellows and keep the lens centered.

> Make a glazed ceramic bird with three rings orbiting its body. Give it wider wings without changing the orbit.

Both need a way to inspect the result and preserve what already works. The checks differ. A detached lens mount might be a mistake. Detached rings are part of the design.

An agent will drive a small Rust core from a script. When the agent reruns the script after an edit, the core will rebuild only what changed. Helpers for final renders and `.blend` export will start on demand and exit when done.

| What the agent needs | What it should get |
| --- | --- |
| See a first draft | A compact set of views chosen to reveal the form |
| Match a reference | A side-by-side comparison, with measured differences when camera and pose are reliable |
| Diagnose a failed edit | A named region, measurement, close-up or frame that exposes the problem |
| Verify a revision | Evidence that the requested change worked and protected details still hold |
| Deliver the asset | Renders, GLB and USD files, and an optional editable `.blend` |

## Why standalone

Agents can work from scripts without a human modeling interface. In our [headless Blender test](docs/research.md#memory-measurements), an empty scene used 169 MiB of RAM. To keep memory use low, the core will load geometry on demand and share unchanged geometry across revisions.

Blender’s renderer, Cycles, is licensed under Apache-2.0 and builds without Blender. When the render helper exits, the system will reclaim the memory used by its copy of the scene.

The [plan](docs/plan.md#the-architecture) pairs the Rust core with [proven open-source libraries](docs/research.md#libraries-to-build-on).

| Task | Library |
| --- | --- |
| Cuts and joins | Manifold |
| Smooth subdivision | OpenSubdiv |
| Ray queries for inspection | Embree |
| Final renders | Cycles and Open Image Denoise |

## Try the visual study

Download the [prototype archive](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip), extract it and open `visual-feedback.prototype.html`. No dependencies or network access are needed to run it.

Try **Mixed errors** and change the arm bend. Then choose **No reference** and align the joint. The study shows why a camera shift, a pose mismatch and a physical gap need different corrections.

The example uses synthetic geometry and known landmarks. It illustrates a feedback technique. It is excluded from the evaluation of general modeling ability.

## First milestone

In [stage 1](docs/plan.md#stages), build the Rust core with support for meshes, cuts, subdivision, inspection, previews and GLB export.

Test the core on three unfamiliar inputs. Revise a measured assembly, a deforming organic form and an invention described only in words. Check both the intended change and what should have stayed fixed.

Measure RAM use and edit speed against headless Blender at equivalent geometric accuracy. Compare a Python library and a compact command language on the same briefs using the same operations. Choose between them based on accuracy, token use and retries.

The broader evaluation will repeat at least three tasks per group. In each group, at least two independently authored briefs will stay hidden from developers until the interface is frozen. See [How to avoid designing for a single example](docs/plan.md#how-to-avoid-designing-for-a-single-example) for the full evaluation plan.

## License

[MIT](LICENSE) © 2026 millZach
