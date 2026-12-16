# Working on Matterwright

Build a general 3D creation and inspection tool for agents. Start with Blender Python. A short creative brief, an arbitrary Blender scene and a dimensioned assembly must each be valid starting points. Preserve the ability to create unfamiliar geometry without registering an object type. References, rigs and connected parts are all optional.

## Read first

- [Overview](README.md) gives the current status and the scope of the next experiment.
- [Build plan](docs/plan.md) describes behavior and evaluation. [Research](docs/research.md) records existing tools and benchmark limits.
- [Vocabulary](CONTEXT.md) separates measured facts, inferences, design choices and user requirements.

Before a feature or fix, look for existing work in open issues, open and merged pull requests, branches and other active threads. If work overlaps, surface what it covers before duplicating it.

## What is expensive to get wrong

- Do not tune the interface or acceptance criteria to a single demo. Test a change against unrelated subjects, including an invented one without reference images. Keep held-out briefs independent.
- Preserve authored asymmetry, open surfaces, intentional separation and impossible motion when the brief calls for them. Report unknowns and avoid false precision.
- Inspect evaluated geometry, a second view, and unaffected regions after relevant edits. Keep reference camera, pose and shape distinct. Check contact surfaces independently of rig anchors.
- Verify requested rigs, motion, materials and lighting after saving and reopening. Keep source, provenance and revision state reproducible. Never silently replace approved inputs or publish private references.

## How to verify work today

This is a planning repository. There is no installed package, product entry point, test suite or required CI job yet. Check staged changes with `git diff --cached --check`. Follow changed links in the rendered documentation and verify the remote revision after pushing.

The optional visual study lives at Git tag `prototype/visual-feedback`. The [overview](README.md) explains how to open it. It illustrates an inspection decision with synthetic inputs. It cannot validate the production design.

For the first implementation, reproduce the actual agent journey in Blender. Record the brief, inputs, revision, views, measurements, expected result and remaining gaps. Add CI with the first executable check and document the job here. Run only focused checks on a local Windows laptop. Use GitHub Actions for full suites. Ask before heavy rendering, GPU use or paid compute.

## Agent skills

### Issue tracker

Use GitHub Issues. See [issue tracker](docs/agents/issue-tracker.md).

### Triage labels

Use the five default triage roles. See [triage labels](docs/agents/triage-labels.md).

### Domain docs

Use a single project context. See [domain docs](docs/agents/domain.md).
