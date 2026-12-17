# mw-engine

Use `registry()?` for the complete operation catalog. Open `Engine::open(project, options)?`
once per store and pass each `Request` to `engine.handle(request)`. Construct an `Action`
and call `.into()` for a request without an ID, or deserialize [the wire types](src/protocol.rs).
Use `Options::default()` to work in process. With `helper: Some(executable)` only
`reference` and `show` stay local. Each other request starts `executable request --project <folder>`
and waits for its response and exit. Use a trusted local helper and trusted paths.
Requests run in order with no timeout. There is no implicit current revision.

## JSON interface

```json
{"request":"run","id":1,"script":"a=grid\npart sheet=a","stats":true}
```

A response has `ok` and either `result` or `error`. An optional `id` travels both ways.
Failures include `message` and available script or node context. `mw request` and
`mw serve` return the full envelope. Named commands print the result or diagnose on stderr.
Revision references accept a full ID or a unique prefix of at least eight hex digits.
The following fields, limits and defaults are interface choices. A question mark indicates an optional field.

| Request | Fields | Result |
| --- | --- | --- |
| `reference` | None | `text` with syntax, operation signatures and requests |
| `run` | `script` or `recipe`, `parts?`, `parent?`, `stats?` | Revision, units and named node IDs with measurements. Selection limits evaluation. The entire recipe is saved. |
| `show` | `revision` | Pinned script, parent, units, part IDs and recorded inputs. Keep the store for literals. |
| `describe` | `revision`, `parts?`, `pair_budget?` | [Descriptions](../mw-inspect/README.md). Without a budget, self-intersection is `not checked`. |
| `check` | `revision`, [`checks`](../mw-inspect/README.md#checks), `before?` | Ordered findings. With `before` the earlier names have a reserved `before:` prefix. A failed check is a finding in a successful request. |
| `sheet` | `revision`, `path`, [`options?`](../mw-preview/README.md), `before?` | PNG file record and description. Supply `before` for shared comparison views. |
| `compare` | `revision`, `before`, `region?`, `samples?` | Added and removed names, identical IDs and changed surfaces. Defaults to 1,024 samples per direction. Use [group or box regions](../mw-inspect/src/compare.rs). |
| `export` | `revision`, `path` | GLB file record, export and disk verification reports. Uses [default export settings](../mw-io/README.md). |
| `import` | `path`, `format?`, `units?` | Revision, script, units, up axis, file record and importer report including losses. Format defaults to the extension. |

File records give `path`, `bytes` and BLAKE3 `digest`. Paths resolve from the process working directory.
Only verified GLBs replace the destination. Import records `inputs.source` and stores mesh calls.
GLB decoding yields meters and +Z up. OBJ, STL and PLY need a unit label and report an unknown up axis.
No additional rotation, scaling, welding or repair is applied. Keep the source for omitted data.

## Process measurements

This project measured release commit `a39d206` on one Windows laptop in three fresh stores.
After warming each server with the [box](../../examples/box.recipe.json), we ran a 50 × 40 grid
at subdivision level 5 with `limit_surface=false`. The 2,000 quads became 2,048,000.
We requested a default sheet and a GLB of that revision. An external sampler read working sets
and helper peak counters with a 2 ms polling delay, then read the server again 100 ms after each reply.
The table gives observed ranges in MiB. Initially idle servers used 4.58 MiB before their first request.

| Request | Server before | Server maximum during | Server after | Helper peak |
| --- | ---: | ---: | ---: | ---: |
| Cold run | 5.37–5.38 | 5.37–5.38 | 5.37–5.38 | 401.57–401.58 |
| Sheet | 5.37–5.38 | 5.39–5.40 | 5.39–5.40 | 235.27 |
| Export | 5.39–5.40 | 5.41–5.43 | 5.41–5.43 | 373.20–373.25 |

This project also timed three pairs of warm box runs per store with statistics enabled.
All read the output from disk. Times include pipe I/O, starting the helper or one-shot process
and reading stdout. The server was already running. The client sent the recipe as inline JSON
and the one-shot command read the file. These ranges overlap and do not isolate startup alone.

| Trial | `mw serve` round trip | `mw run` wall time |
| --- | ---: | ---: |
| First | 9.98–11.28 ms | 10.54–12.86 ms |
| Second | 6.00–6.35 ms | 5.95–8.19 ms |
| Third | 9.74–11.35 ms | 10.10–12.95 ms |
