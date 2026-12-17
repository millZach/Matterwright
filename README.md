# Matterwright

**Matterwright is a standalone 3D engine under development for agents only.**

The goal is to keep system RAM use low while agents model, inspect and revise scenes. Agents will be able to build, rig, animate, light and render a scene from a text brief alone. Photographs, drawings and dimensions can guide the work. Blender will be needed only to export an editable `.blend` file.

**Status** · The [stage 1 engine](docs/architecture.md) accepts scripts, [Python calls](crates/mw-py/README.md) and JSON recipes, saves revisions, checks geometry, makes CPU review sheets and verifies GLB exports. This project counted 30 operations with `mw ops`. In [this project's benchmark](crates/mw-bench/README.md) on one Windows laptop, modeling half-million-face meshes peaked at an estimated 19% to 28% of headless Blender's RAM, and Blender revised them about ten times faster.

## Try a script

With Rust, Git, CMake and a C++17 compiler installed, run the [plug gauge](examples/gauge.mw) from the repository root. The first build fetches Manifold and compiles both native libraries.

```sh
cargo run -p mw-cli -- run examples/gauge.mw --stats
```

Repeat the command to see `measurements` hits for the unchanged parts. Copy the returned revision ID into `cargo run -p mw-cli -- sheet <revision> --to gauge.png` for a four-view review. Try the [leaning bud](examples/bud.mw) or [floating echo trap](examples/echo.mw) with the same commands.

[Read the plan](docs/plan.md) · [Explore the research](docs/research.md) · [Download the visual study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip)

## The idea

Imagine two requests.

> Reconstruct a folding camera from its drawings. Extend the bellows and keep the lens centered.

> Make a glazed ceramic bird with three rings orbiting its body. Give it wider wings without changing the orbit.

Both need a way to inspect the result and preserve what already works. The checks differ. A detached lens mount might be a mistake. Detached rings are part of the design.

An agent gives the engine a script, recipe or mesh file. After an edit, the core reuses unchanged results from disk. In `mw serve`, each request that needs geometry runs in a separate helper that exits after replying.

| What the agent needs | What it should get |
| --- | --- |
| See a first draft | A compact set of views chosen to reveal the form |
| Match a reference | A side-by-side comparison, with measured differences when camera and pose are reliable |
| Diagnose a failed edit | A named region, measurement, close-up or frame that exposes the problem |
| Verify a revision | Evidence that the requested change worked and protected details still hold |
| Deliver the asset | Renders, GLB and USD files, and an optional editable `.blend` |

## Why standalone

Agents can work from scripts without a human modeling interface. To keep memory use low, the core loads geometry on demand and shares unchanged geometry across revisions.

Blender’s renderer, Cycles, is licensed under Apache-2.0 and builds without Blender. When the render helper exits, the system will reclaim the memory used by its copy of the scene.

The [plan](docs/plan.md#the-architecture) pairs the Rust core with [proven open-source libraries](docs/research.md#libraries-to-build-on).

| Task | Library |
| --- | --- |
| Cuts and joins | Manifold |
| Smooth subdivision | OpenSubdiv |
| Inspection and review sheets | [Shared CPU triangle index](docs/adr/0015-inspection-and-checks.md) |
| Final renders | Cycles and Open Image Denoise |

## Try the visual study

Download the [prototype archive](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip), extract it and open `visual-feedback.prototype.html`. No dependencies or network access are needed to run it.

Try **Mixed errors** and change the arm bend. Then choose **No reference** and align the joint. The study shows why a camera shift, a pose mismatch and a physical gap need different corrections.

The example uses synthetic geometry and known landmarks. It illustrates a feedback technique. It is excluded from the evaluation of general modeling ability.

## First milestone

Use `mw reference` or `python -m matterwright reference` to read the corresponding language and request catalog. The [engine interface](crates/mw-engine/README.md) covers mesh import, parent revisions, inspection, comparison and file delivery. CI checks formatting, lint, tests and dependency licenses on every pull request.

This project [measured the server](crates/mw-engine/README.md#process-measurements) on one Windows laptop. In release mode it stayed below 5.39 MiB while a helper peaked near 402 MiB during subdivision.

To finish [stage 1](docs/plan.md#stages), test the core on three unfamiliar inputs. Revise a measured assembly, a deforming organic form and an invention described only in words. Check both the intended change and what should have stayed fixed.

Compare a Python library and a compact command language on the same briefs using the same operations. Choose between them based on accuracy, token use and retries.

The broader evaluation will repeat at least three tasks per group. In each group, at least two independently authored briefs will stay hidden from developers until the interface is frozen. See [How to avoid designing for a single example](docs/plan.md#how-to-avoid-designing-for-a-single-example) for the full evaluation plan.

## License

[MIT](LICENSE) © 2026 millZach
