# Matterwright

**3D modeling for agents, from real objects to things that have never existed.**

Matterwright is a project to help agents build, inspect, revise, rig, animate and light editable 3D assets in Blender. A text brief is enough to start. Photographs, drawings, dimensions and style references can guide the work when available.

**Status** · Design and research. The interactive study runs in a browser. The Blender tooling is still to come.

[Read the plan](docs/plan.md) · [Explore the research](docs/research.md) · [Download the visual study](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip)

## The idea

Imagine two requests.

> Reconstruct a folding camera from its drawings. Extend the bellows and keep the lens centered.

> Make a glazed ceramic bird with three rings orbiting its body. Give it wider wings without changing the orbit.

Both need a way to inspect the result and preserve what already works. The checks differ. A detached lens mount might be a mistake. Detached rings are part of the design.

Matterwright will start with a small inspection tool for ordinary Blender Python. An agent should be able to combine modeling techniques freely, ask for a useful view of its work, and get specific evidence about what changed.

| What the agent needs | What it should get |
| --- | --- |
| See a first draft | A compact set of views chosen to reveal the form |
| Match a reference | A side-by-side comparison, with measured differences when camera and pose are reliable |
| Diagnose a failed edit | A named region, measurement, close-up or frame that exposes the problem |
| Verify a revision | Evidence that the requested change worked and protected details still hold |
| Deliver the asset | Reproducible source and an editable Blender scene with the requested motion, materials and lighting |

## Try the visual study

Download the [prototype archive](https://github.com/millZach/Matterwright/archive/refs/tags/prototype/visual-feedback.zip), extract it and open `visual-feedback.prototype.html`. No dependencies or network access are needed to run it.

Try **Mixed errors** and change the arm bend. Then choose **No reference** and align the joint. The study shows why a camera shift, a pose mismatch and a physical gap need different corrections.

The example uses synthetic geometry and known landmarks. It illustrates a feedback technique. It is excluded from the evaluation of general modeling ability.

## First milestone

Give the same inspection tool three unfamiliar inputs. Start with a measured assembly, a deforming organic shape and an invention described only in words. Revise each, reopen the saved scenes and check both the intended change and the features that should have stayed fixed.

The broader evaluation will repeat at least nine tasks across those three groups. At least six briefs will stay hidden from the developers until the interface is fixed. See [How to avoid designing for a single example](docs/plan.md#how-to-avoid-designing-for-a-single-example) for the full evaluation plan.

## License

[MIT](LICENSE) © 2026 millZach
