# matterwright

Build recipes in Python and send them to [mw-engine](../mw-engine/README.md).
The wheel contains the engine. Review and pins also need a matching `mw` executable.

## Build and try

Use CPython 3.11 or later in a virtual environment with the [native build tools](../../README.md#try-a-script).
From the repository root, use an empty wheel directory and run

```sh
python -m pip install maturin==1.16.0
maturin build --release --locked --manifest-path crates/mw-py/Cargo.toml --out target/wheels
python -m pip install --no-index --find-links target/wheels matterwright
cargo build --locked --release -p mw-cli
# Put target/release on PATH for the review test.
python -m unittest discover -s crates/mw-py/tests -v
python -m matterwright reference
python examples/gauge.py
```

Maturin configures extension linking only for the wheel. One stable ABI wheel serves
GIL-enabled CPython versions on each platform and architecture. See the [decision](../../docs/adr/0021-python-host.md).

## Calls

```python
import matterwright as mw

s = mw.Scene(units="mm")
s.part("body", s.box(size=[2, 4, 6]).translate(offset=[0, 0, 3]))
first = s.run(stats=True)
print(first.id, first.parts["body"]["measurements"])
```

- `Scene(units="m", project=".matterwright", helper=None)` opens a sequential engine session.
  Set `helper` to a trusted `mw` executable to move geometry work to short-lived processes.
- `mw.reference()` returns the guide. Pass nodes positionally and parameters by keyword.
  `node.rotate(angle=90)` supplies the first input. Calls capture lists and tuples.
  Python keywords and names reserved by the builder or mesh inputs gain a trailing underscore.
  Use `from_="z_max"` or unpack `**{"from": "z_max"}`.
- `s.part(name, node)` binds each name once and allows rebinding after `s.run()` succeeds or fails.
  Reuse `{"literal": digest}` in the same project with `s.inputs.update(rev.show()["inputs"])`.
- `s.run(parent=None, parts=None, stats=False)` saves the entire recipe. The revision has
  `id`, `units`, selected `parts` with IDs and measurements, and `stats` or `None`.
  A `measurements` visit in `stats["operations"]` means the engine reused stored measurements without loading the mesh.
  `mw.revision(id_or_prefix, project=..., helper=...)` uses `show`, so its `parts` maps names
  to IDs without evaluating geometry. Pass a revision or its ID or prefix for `parent` and `before`.
- `rev.show()`, `rev.describe(parts=None, pair_budget=None)`, `rev.check(checks, before=None)`,
  `rev.sheet(path, before=None, options=None)`, `rev.compare(before, region=None, samples=None)`,
  `rev.export(path, meters_per_unit=None, smooth_angle_degrees=None)` and
  `mw.import_file(path, format=None, units=None, project=..., helper=...)` return
  [result dictionaries](../mw-engine/README.md#json-interface). Pass lists and dictionaries directly.
  Write sheets and GLBs outside the project and avoid recorded inputs.
  Open an import with `mw.revision(result["revision"], project=...)` and call `describe()` for measurements.
  Pass `pair_budget` to `describe()` to cap exact self-intersection tests on box-overlapping triangle pairs (plus broad-phase and ear work).
- `rev.review(before=None, address=None)["url"]` opens a private review link.
  `rev.pins(wait_seconds=None)` reads checked notes and answers, optionally waiting that
  long for a change. Both use the configured helper or `mw` on PATH.
  `rev.review(stop=True)` ends the project's review server and expires its links.
- `mw.Error` carries `message`, `details` and each available detail as an attribute.
  Calls check argument names and types. The engine checks value limits at `run()`.
  Check findings remain data. Geometry errors identify the operation and affected parts. `run()` adds the file line.

## Measurements

This project counted 11,399 characters in the Python guide and 11,786 in `mw reference`
with the current registry, including final newlines. It measured the times and memory below
on release builds with engine `70d6764` on one Windows laptop with CPython 3.14.9. In five fresh processes, `import matterwright` took a median
53.37 ms (47.15–60.91 ms), excluding interpreter startup. Median peak working set was 15.41 MiB.

Each row below gives medians from three new processes and empty stores with statistics enabled.
Wall time includes startup, reading the model or building it in Python, output and exit.
We read Windows peak working sets by process handle and the helper's peak from engine statistics.

| Model | Host | Wall ms | Host peak MiB | Helper peak MiB |
| --- | --- | ---: | ---: | ---: |
| [Box](../../examples/box.recipe.json) | `mw run` | 19.89 | 5.79 | — |
| Box | Python | 94.84 | 16.35 | — |
| Grid | `mw run` | 1,100.84 | 401.18 | — |
| Grid | Python | 1,348.01 | 412.02 | — |
| Grid | Python with helper | 1,346.37 | 15.98 | 401.29 |

The [grid](../mw-engine/README.md#process-measurements) starts at 50 × 40 quads.
Five subdivision levels with `limit_surface=False` produced 2,048,000 quads.
Node IDs and measurements matched across hosts. Other work shared the laptop.
These short runs do not measure steady-state edit latency.
