# Matterwright

**Matterwright is a standalone 3D engine under development. Agents do the modeling and people review it.**

The goal is to keep system RAM use low while agents model, inspect and revise scenes. Agents will be able to build, rig, animate, light and render a scene from a text brief alone. Photographs, drawings and dimensions can guide the work. A person will be able to open any revision in a light viewer, point at a spot and leave a note for the agent. Blender will be needed only to export an editable `.blend` file.

**Status** · The [stage 1 engine](docs/architecture.md) accepts scripts, [Python calls](crates/mw-py/README.md) and JSON recipes, saves revisions, checks geometry, makes CPU review sheets and verifies GLB exports. This project counted 30 operations with `mw ops`. In [this project's benchmark](crates/mw-bench/README.md) on one Windows laptop, modeling half-million-face meshes peaked at an estimated 19% to 28% of headless Blender's RAM, and Blender revised them about ten times faster. A person can [open a revision in the review viewer](#review-a-revision), pin notes to its surface and answer whether an edit fixed them.

## Try a script

With Rust, Git, CMake and a C++17 compiler installed, run the [plug gauge](examples/gauge.mw) from the repository root. The first build fetches Manifold and compiles both native libraries.

```sh
cargo run -p mw-cli -- run examples/gauge.mw --stats
```

Repeat the command to see `measurements` hits for the unchanged parts. Copy the returned revision ID into `cargo run -p mw-cli -- sheet <revision> --to gauge.png` for a four-view review. Try the [leaning bud](examples/bud.mw) or [floating echo trap](examples/echo.mw) with the same commands.

## Review a revision

```sh
cargo run -p mw-cli -- review <revision>
```

Open the link it prints. Scroll or pinch toward a detail, then drag to turn around that spot. **Reset view** fits the model again. **Facets** shows the individual faces on smooth surfaces. Tap a part and write what needs to change. `cargo run -p mw-cli -- pins <revision>` then returns each note with its part, surface point, view and picture. The engine adds how far the point lies from that part's stored surface, so an agent can tell a good pick from a bad one.

After an edit, `review <new revision> --before <revision>` shows both versions from one camera with the earlier notes in place, and asks **Fixed** or **Still wrong** for each. `review --stop` ends the server. It also exits after 30 minutes without a request, and the notes stay in the project folder.

The link works on the same machine only, unless you pass another address. Anyone who has it can read the model and change its notes. The viewer never changes the model. See the [viewer's guide](crates/mw-view/README.md) for the fields an agent receives, the limits and this project's memory measurements.

[Read the plan](docs/plan.md) · [Explore the research](docs/research.md) · [Download the visual study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip) · [Download the review viewer study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/review-viewer.zip)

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

Agents work from scripts, so the engine needs no modeling interface for people. A person reviews instead: a [light viewer](docs/adr/0025-people-review.md) shows a revision and collects notes pinned to its surface. To keep memory use low, the core loads geometry on demand and shares unchanged geometry across revisions.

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

## Try the review viewer study

Download the [prototype archive](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/review-viewer.zip), extract it and open `review-viewer.prototype.html`. No dependencies or network access are needed to run it.

Turn the plug gauge, tap the grip and type a note. The panel shows what an agent would receive: the revision, the part, the point on its surface, your view and a picture. Step to version 2 to see the pin stay in place on the corrected model. The bar at the bottom switches between pins, drawing on a frozen view and a side-by-side round.

The page is throwaway code. No agent is connected, the replies in the third variant are scripted and nothing is saved. Its three models came from the engine. The [verdict](https://github.com/millZach/Matterwright/issues/40) was to start the real viewer from pins with a before and after switch. This project measured the page adding about 60 MiB to an already open Edge browser on one Windows laptop.

## First milestone

Use `mw reference` or `python -m matterwright reference` to read the corresponding language and request catalog. The [engine interface](crates/mw-engine/README.md) covers mesh import, parent revisions, inspection, comparison and file delivery. CI checks formatting, lint, tests and dependency licenses on every pull request.

This project [measured the server](crates/mw-engine/README.md#process-measurements) on one Windows laptop. In release mode it stayed below 5.39 MiB while a helper peaked near 402 MiB during subdivision.

To finish [stage 1](docs/plan.md#stages), test the core on three unfamiliar inputs. Revise a measured assembly, a deforming organic form and an invention described only in words. Check both the intended change and what should have stayed fixed.

Compare a Python library and a compact command language on the same briefs using the same operations. Choose between them based on accuracy, token use and retries.

The broader evaluation will repeat at least three tasks per group. In each group, at least two independently authored briefs will stay hidden from developers until the interface is frozen. See [How to avoid designing for a single example](docs/plan.md#how-to-avoid-designing-for-a-single-example) for the full evaluation plan.

## License

[MIT](LICENSE) © 2026 millZach
