# mw-engine

Use `registry()?` for the complete operation catalog. Open `Engine::open(project, options)?`
once per store and pass each `Request` to `engine.handle(request)`. Construct an `Action`
and call `.into()` for a request without an ID, or deserialize [the wire types](src/protocol.rs).
Use `Options::default()` to work in process except for `review` and `pins`, which use
`mw` on PATH. With `helper: Some(executable)` only
`reference` and `show` stay local. Each other request starts `executable request --project <folder>`
and waits for its response and exit. Use a trusted local helper and trusted paths.
Requests run in order with no timeout. There is no implicit current revision.

## JSON interface

```json
{"request":"run","id":1,"script":"a=grid\npart sheet=a","stats":true}
```

A response has `ok` and either `result` or `error`. For valid JSON, replies echo any `id` unchanged,
including explicit null, even if request fields are wrong. Invalid JSON gets an error without an ID.
Match these failures by line order. In Rust, use `RawJson::get()` for the ID, result or error text.
Failures include `message` and available script or node context. `mw request` and
`mw serve` return the full envelope. Named commands print the result or diagnose on stderr.
`mw reference` prints `result.text` directly. This project counted 11,320 characters in that
output, including the final newline, with the current registry.
Revision references accept a full ID or a unique prefix of at least eight hex digits.
The revision ID depends on the normalized recipe including node labels, named part IDs,
recorded inputs, settings and optional parent. Script positions and JSON call locations
appear in `run` errors only. To replay a revision, pass `script` and `parent` from `show` to `run`
with the original `parts`, because a selective run can save a call that fails when evaluated.
A revision that an earlier build saved with locations replays to a new ID.
Requests with `before` require matching unit labels and never convert coordinates.
Scene parts form a named set listed in name order in every ordered engine output, while the import report keeps file order.
The following fields, limits and defaults are interface choices. A question mark indicates an optional field.

| Request | Fields | Result |
| --- | --- | --- |
| `reference` | None | `text` with syntax, operation signatures and requests |
| `run` | `script` or `recipe`, `parts?`, `parent?`, `stats?` | Revision, units and selected node IDs with fresh or stored measurements. All calls are saved without source locations. |
| `show` | `revision` | Pinned script, parent, units, part IDs and recorded inputs. Keep the store for literals. |
| `describe` | `revision`, `parts?`, `pair_budget?` | [Descriptions](../mw-inspect/README.md). Without a budget, self-intersection is `not checked`; with one, `pair_budget` caps exact tests on box-overlapping triangle pairs (plus broad-phase and ear work). |
| `check` | `revision`, [`checks`](../mw-inspect/README.md#checks), `before?` | Ordered findings. With `before` the earlier names have a reserved `before:` prefix. A failed check is a finding in a successful request. |
| `sheet` | `revision`, `path`, [`options?`](../mw-preview/README.md), `before?` | PNG file record and description. Supply `before` for shared comparison views. |
| `review` | `revision`, `before?`, `address?` or just `stop: true` | Private `url`, server `pid`, revision, before and units. Stop returns `stopped`. |
| `pins` | `revision`, `wait_seconds?` | Revision, units, [checked pins and answers](../mw-view/README.md), each oldest first. |
| `compare` | `revision`, `before`, `region?`, `samples?` | Added and removed names, identical IDs and changed surfaces. Defaults to 1,024 samples per direction. Use [group or box regions](../mw-inspect/src/compare.rs). |
| `export` | `revision`, `path`, `meters_per_unit?`, `smooth_angle_degrees?` | GLB file record, export and disk verification reports using the same [scale and normal settings](../mw-io/README.md). |
| `import` | `path`, `format?`, `units?` | Revision, script, units, up axis, file record and importer report including losses. Format defaults to the extension. |

`run` reuses [measurements](../../docs/adr/0024-stored-measurements.md) by node ID when the
mesh and record resolve to regular files and the record passes the digest and format checks.
With `stats`, each such part has one `measurements` visit and no mesh load. It contributes to
`cache_hits` alongside `memory` and `disk` mesh hits. Only `computed` visits count as computations.
A `failed` visit increments neither counter.

For a freshly computed part with at least `Mesh::PARALLEL_MEASURE_FACES` (32,768) faces,
`run` measures on a worker thread while the store writes the mesh, when three processors
are available. The reply and the stored files do not depend on it.

File records give `path`, `bytes` and BLAKE3 `digest`. Paths resolve from the process working directory.
Save sheets and GLBs outside the project folder. Give a file name without a trailing separator.
The rule protects the resolved project folder and does not support stores with internal folders linked elsewhere.
Use `--meters-per-unit` for an explicit positive
export scale and `--smooth-angle` for smoothing from 0 to 180 degrees. The default uses flat normals.
Only verified GLBs replace the destination. Import records `inputs.source` and stores mesh calls.
A destination whose contents match an input recorded by `revision` or `before` is refused.
GLB decoding yields meters and +Z up. OBJ, STL and PLY need a unit label and report an unknown up axis.
No additional rotation, scaling, welding or repair is applied. Keep the source for omitted data.

## Process measurements

This project measured release commit `d88c375` on one Windows laptop in three fresh stores.
After warming each server with the [box](../../examples/box.recipe.json), we ran a 50 × 40 grid
at subdivision level 5 with `limit_surface=false`. The 2,000 quads became 2,048,000.
We requested a default sheet and a GLB of that revision. An external sampler read the server's
working set and each helper's lifetime peak counter about every 20 ms, then read the server again
100 ms after each reply. The table gives observed ranges in MiB. Initially idle servers used
4.52–4.53 MiB before their first request.

| Request | Server before | Server maximum during | Server after | Helper peak |
| --- | ---: | ---: | ---: | ---: |
| Cold run | 5.30–5.32 | 5.32–5.34 | 5.30–5.32 | 401.51–401.53 |
| Sheet | 5.30–5.32 | 5.34–5.35 | 5.33–5.34 | 235.20–235.21 |
| Export | 5.33–5.34 | 5.35–5.37 | 5.34–5.35 | 373.18–373.22 |

This project also timed three pairs of warm box runs per store with statistics enabled.
All read the output from disk. Times include pipe I/O, starting the helper or one-shot process
and reading stdout. The server was already running. The client sent the recipe as inline JSON
and the one-shot command read the file. These ranges overlap and do not isolate startup alone.
Other jobs shared the laptop while these were timed.

| Trial | `mw serve` round trip | `mw run` wall time |
| --- | ---: | ---: |
| First | 8.70–13.10 ms | 11.59–13.77 ms |
| Second | 10.58–13.50 ms | 8.18–11.70 ms |
| Third | 7.88–9.26 ms | 7.39–15.96 ms |
