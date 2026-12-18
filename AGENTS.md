# Working on Matterwright

Build a standalone 3D engine in which agents do all the modeling and people review the result. A person opens a revision in a light viewer, points at it and leaves notes for the agent. Keep a small Rust core running and start helpers on demand. Use Blender only for the optional export of an editable `.blend` file.

A short creative brief, an imported scene or mesh and a dimensioned assembly must each be valid starting points. Preserve the ability to create unfamiliar geometry without registering an object type. References, rigs and connected parts are all optional.

## Read first

- [Overview](README.md) gives the current status and the scope of the next experiment.
- [Build plan](docs/plan.md) defines the stages and evaluation criteria. Check [Research](docs/research.md) for library licenses and benchmark limits.
- [Vocabulary](CONTEXT.md) separates measured facts, inferences, design choices and user requirements.

Before a feature or fix, look for existing work in open issues, open and merged pull requests, branches and other active threads. If work overlaps, surface what it covers before duplicating it.

## What is expensive to get wrong

- Keep Matterwright MIT-licensed. Check each dependency's license before adding it. Never copy or link GPL code, including Blender's and Sculta's. Link LGPL code dynamically or run it in a separate process.
- Keep the core workflow independent of Blender. Test modeling, inspection, revision and rendering without Blender installed.
- Low system RAM use during modeling and revision is a primary goal. Measure it with every core change. Run heavy work in helpers that exit so the system reclaims their memory.
- People review and agents model ([decision](docs/adr/0025-people-review.md)). The review viewer shows revisions and collects pins. Every change to geometry goes through the agent's interface. Measure what the viewer costs in memory with each change to it.
- For each number, say whether this project measured it, another project reported it or it is an estimate.
- Do not tune the interface or acceptance criteria to a single demo. Test a change against unrelated subjects, including an invented one without reference images. Keep held-out briefs independent.
- Preserve authored asymmetry, open surfaces, intentional separation and impossible motion when the brief calls for them. Report unknowns and avoid false precision.
- Inspect evaluated geometry, a second view, and unaffected regions after relevant edits. Keep reference camera, pose and shape distinct. Check contact surfaces independently of rig anchors.
- Save and reopen each requested export (GLB, USD and optionally `.blend`). Verify the requested rigs, motion, materials and lighting in each file. Keep source, provenance and revision state reproducible. Never silently replace approved inputs or publish private references.

## How to verify work today

Read the [architecture](docs/architecture.md). Run `cargo run -p mw-cli -- reference` for the text an agent works from, then run `cargo run -p mw-cli -- run examples/gauge.mw --stats` twice. The second run should answer every part from stored measurements (`measurements` hits) without loading a mesh or recomputing geometry. Pass the returned revision to `cargo run -p mw-cli -- sheet <revision> --to target/gauge.png` and look at the sheet.

For the review viewer, run `cargo run -p mw-cli -- review <revision>`, open the link, pin a note on a part and read it back with `cargo run -p mw-cli -- pins <revision>`. Check that the part and the point are the ones you tapped, then end the server with `cargo run -p mw-cli -- review --stop`. `tools/review_drive.py` does the same in Edge with real clicks and prints the browser's memory.

Run focused checks locally, such as `cargo test --locked -p mw-engine -p mw-cli`. Check staged changes with `git diff --cached --check`. Follow changed links in the rendered documentation and verify the remote revision after pushing.

CI jobs `Rust (ubuntu-latest)` and `Rust (windows-latest)` run `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace` and `node crates/mw-view/selftest.cjs`. On both systems, `Python` builds the release CLI and wheel, installs the wheel and runs the tests in `crates/mw-py/tests`. `Grader` runs the tests in `eval/tools` and `eval/trials` and checks the assignments with `python eval/tools/verify_targets.py` on both systems. `Licenses` runs `cargo deny check licenses`.

Two optional studies live at Git tags: `prototype/visual-feedback` illustrates an inspection decision with synthetic inputs, and `prototype/review-viewer` tried three ways for a person to point at a model before the real viewer was built. The [overview](README.md) explains how to open them. Neither can validate the production design.

Start with stage 1 (Spine) of the plan. Compare RAM and edit speed with headless Blender at equivalent accuracy. Test the Python library and compact command language on the same briefs. Record the brief, inputs, revision, views, measurements, expected result and remaining gaps.

Build native components and run full suites on GitHub Actions. Ask before heavy rendering, GPU use or paid compute.

## Agent skills

### Issue tracker

Use GitHub Issues. See [issue tracker](docs/agents/issue-tracker.md).

### Triage labels

Use the five default triage roles. See [triage labels](docs/agents/triage-labels.md).

### Domain docs

Use a single project context. See [domain docs](docs/agents/domain.md).
