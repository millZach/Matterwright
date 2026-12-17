# Stage 1 architecture

A host sends requests to an engine for one project folder. The [decisions](adr/) record the tradeoffs.
[Stage 1](plan.md#stages) defines the broader evaluation. Version numbers, limits and defaults below
are project choices unless identified as measurements.

## Crate map

| Crate | Responsibility |
| --- | --- |
| [mw-cli](../crates/mw-cli/src/main.rs) | `mw` commands, JSON lines server and one-shot helper |
| [mw-engine](../crates/mw-engine/README.md) | Full registry, request dispatch, revision lookup, helper lifecycle and file delivery |
| [mw-core](../crates/mw-core/README.md) | Typed parameters, registry, recipe validation, identity, sessions, storage, revisions, errors and statistics |
| [mw-lang](../crates/mw-lang/README.md) | Parse scripts, print recipes and generate the agent's operation reference |
| [mw-geom](../crates/mw-geom/README.md) | Polygon meshes, codec, topology, primitives, face edits, transforms, triangulation and measurements |
| [mw-solid](../crates/mw-solid/README.md) | Validate solids, compute Booleans, trims and hulls with Manifold |
| [mw-subdiv](../crates/mw-subdiv/README.md) | Catmull-Clark refinement and limit placement with OpenSubdiv |
| [mw-inspect](../crates/mw-inspect/README.md) | Surface queries, inspection, named checks and geometric comparisons |
| [mw-preview](../crates/mw-preview/README.md) | CPU review and comparison sheets, camera framing and visibility evidence |
| [mw-view](../crates/mw-view/README.md) | Browser viewer, review server and persistent pins and answers |
| [mw-io](../crates/mw-io/README.md) | Import GLB, OBJ, STL and PLY meshes, export and verify GLB bytes |
| [mw-py](../crates/mw-py/README.md) | Python recipe builder, revision methods and a PyO3 bridge to the engine |
| [mw-bench](../crates/mw-bench/README.md) | Compare modeling memory and edit time against headless Blender at matching geometry |

The workspace uses Rust 1.99 or later, edition 2024 and resolver 3. Serde parses JSON with round-trip floats.
BLAKE3 uses its pure Rust implementation. A cold build needs Git, GitHub access, CMake and a C++17 compiler
for [Manifold](adr/0013-solid-booleans.md) and [OpenSubdiv](adr/0014-subdivision.md).
Modeling, inspection, previews and exchange run without Blender.

## Request interface

Open `mw_engine::Engine::open(project, options)` and call `handle(request)`.
[Request and response types](../crates/mw-engine/src/protocol.rs) have the same JSON form across hosts.
`mw request [file]` reads one request from a file or standard input. `mw serve` reads one per line
until EOF, flushes one reply per line in order and continues after errors. For example, send

```json
{"request":"run","script":"blank=box size=[2,4,6]\npart body=blank","id":"draft"}
```

For valid JSON, a reply echoes any `id` unchanged, including large integers and explicit null,
even if the request fields are wrong. Invalid JSON gets an error without an ID. Match it by line order.
Read `result` on `ok: true` or `error.message` on `ok: false`.
Script errors carry line, column, found and expected text and a possible suggestion.
Operation errors include the local label, operation, node ID when available and affected parts.
During `run` they also include the script position or the JSON call's `location` when supplied.
Named commands print just the result and send errors to stderr. `mw ops [--json]` lists registered operations.
`mw reference` prints the contents of `result.text` directly, including command usage and a worked exchange.

Use [the field reference](../crates/mw-engine/README.md#json-interface) or `mw reference`.
Use a full revision ID or a unique prefix of at least eight hex digits. Each request specifies its
own revision. Responses use full IDs. With `before`, `check` exposes earlier parts as `before:<name>`
and `sheet` frames both revisions together. All requests with `before` require matching unit labels.
A check can pass, fail, be inapplicable or lack evidence.
Only a supplied pair budget enables self-intersection testing in `describe`. `compare` separates added,
removed and changed names, returns unchanged node IDs and measures only changed surfaces.

In `serve`, `reference` and `show` read metadata locally. Every other request runs in a fresh
`mw request --project <folder>` process. The server drains stdout and stderr while writing the request,
keeping only the last 2,048 bytes of stderr. It waits for exit, validates the envelope, ID and
any error's string `message`, and forwards the result or error as raw JSON. It retains no evaluated mesh.
The server encodes a complete line before writing. A failed launch, abnormal exit, invalid reply
or encoding error fails that request. See the
[decision and measured cost](adr/0020-engine-interface.md). One-shot commands use the engine in process.

The [Python host](adr/0021-python-host.md) generates methods on `Scene` and `Node` from the registry.
These two Python classes record calls before validation. The engine prepares the validated
[scene and nodes](../CONTEXT.md) at `run()`.
Each call checks argument names and types and records a versioned node with its Python file and line.
`Scene.run()` sends one `run` request to check values, obtain part measurements and save a revision.
Reopening a revision reads part IDs with `show`. Call `describe()` for measurements.
Inspection and file methods return the engine's result dictionaries.
PyO3 releases the interpreter lock during each request. Pass `helper` to use the same process isolation
as `mw serve`. Run `python -m matterwright reference` for Python calls and the shared protocol notes.

## Reviewing a revision

Run `mw review <revision>` and give the person the returned private URL. Read `mw pins <revision>`
for checked notes. After an edit run `mw review <new> --before <old>` and send the new link.
Use `mw pins <new> --wait 60` to wait up to a minute for a change, including a person's answer
about an earlier pin. Waiting does not hold a mesh. Use `mw review --stop` to end all links
for this project. Keep the project folder and its tokens private.

Both requests use a one-shot process even in the Python and Rust hosts, via the configured
helper or `mw` on PATH. The review process writes and reopens a GLB per revision and
starts or reuses a [separate HTTP server](adr/0026-review-viewer.md). The browser sends
scene coordinates. A `pins` process queries the stored geometry with `RayScene::closest_point`.
Distances refer to the named part in the requested revision, even where another part is closer.

## From script to geometry

1. `mw_engine::registry()` registers `mw_geom`, `mw_subdiv` and `mw_solid`. This project counted 30 operations with `mw ops --json`. The engine opens a `Session<Mesh>` on the project store.
2. `mw run` takes the file first, even when its name starts with a dash. A literal `.json` suffix selects a recipe and every other file is a script. The wire request names `script` or `recipe` explicitly. `mw_lang::parse` resolves chains and checks the registry. For example, [the bud](../examples/bud.mw) moves a named face group before subdivision.
3. `session.prepare(recipe)` resets counters, validates the graph, binds defaults and computes identities in dependency order. Iterative traversal accepts forward references and rejects cycles. Only the preparing session can evaluate or save a scene.
4. For each selected output (`--part`), `run` checks that the [measurement record](adr/0024-stored-measurements.md) and mesh each resolve to a regular file. A hit requires a valid digest, the expected fields and types, and an exact round trip of the compact JSON bytes. It returns the measurements without loading the mesh or visiting its inputs. This works across revisions and processes, with or without a parent.
5. On a miss, `session.evaluate_with` returns an immutable `Arc<Mesh>`. It checks memory, then disk. A mesh hit skips all inputs of that node. A miss evaluates inputs in order and publishes the result on disk before caching it. For newly computed outputs with at least 32,768 faces and three available processors, `run` can write the mesh while two threads measure it. It waits for both tasks and restores any missing mesh file and directory before saving the optional measurement record. Other requests that need geometry still evaluate meshes directly.
6. `session.save_revision(&scene, parent)` saves every prepared call without source locations and returns the revision ID. `session.reopen(id)` verifies the stored bytes and discards any locations in older recipes before preparation. `show` prints `scene.recipe()` as a script with pinned versions, explicit defaults and stored array references. Keep the store to resolve those references.

`import` turns each input part into a `mesh` call and records the file digest as `inputs.source`.
Scene parts form a named set and all ordered engine outputs list them by name, while the import report lists parts in file order.
The importer maps GLB to meters and +Z up. For OBJ, STL and PLY, supply `--units` and resolve the
unknown up axis in the script. Check the report for omitted data. Keep the original file.
`sheet` and `export` return a path, byte count and BLAKE3 digest alongside their reports.
Paths resolve from the host's working directory. Sheet and export destinations must name files outside
the project folder. The rule protects the resolved project folder and does not support stores with internal folders linked elsewhere.
The engine rejects directories and trailing separators before writing.
It also refuses an existing file whose digest matches an input recorded by a revision in the request.
It writes a temporary sibling, closes it, reopens GLBs for independent
verification and renames only on success. Export and verification use the same optional
`meters_per_unit` (`--meters-per-unit`) and `smooth_angle_degrees` (`--smooth-angle`) settings.

## Recipe JSON

See [box](../examples/box.recipe.json) for a dimensioned solid and [sail](../examples/sail.recipe.json) for an open surface.
The [recipe types](../crates/mw-core/src/recipe.rs) define the envelope. The registry defines each call.

- `nodes` maps local labels to calls. `outputs` maps at least one part name to a label. Multiple parts can share a node.
- A call names its `op`. Optional fields are `version` (current by default), ordered `inputs` (labels), `params` (named values) and `location` (a source string). Missing lists and maps are empty.
- Top-level `inputs` maps provenance names to content IDs. Omitting `settings` or passing `{}` defaults `settings.units` to `m`. Units label the numeric coordinates. The engine performs no implicit conversion.
- `mw ops` prints compact signatures. `mw ops --json` returns descriptors keyed by name. A null default marks a required parameter. Empty units mean dimensionless and `scene` means the chosen length unit.
- Every declared input is required. A trailing `+` in a signature (`"repeat_last": true` in the JSON descriptor) allows more inputs of the last kind. For example, `mesh+` takes one or more meshes in order.
- Recipes reject unknown fields, parameters, operations, versions and mismatched input kinds. The registry checks defaults at registration and supplied values during recipe preparation.
- `box` is centered. `translate` adds an offset. `scale` uses XYZ factors about the origin. `rotate` uses right-handed axis-angle rotation about the origin in degrees, defaulting to +Z.
- `mesh` accepts vertices and polygon faces. An array with at least 4096 bytes of numeric payload including face lengths becomes `{"literal":"<hex ID>"}`. The store streams typed JSON on a miss and verifies the digest.
- An operation error after reopening a revision still identifies the failed call but has no source location. Malformed JSON can fail before a call exists.

The Rust `Kind` and `Value` variants use the names in the first column. JSON descriptors use lowercase kind names.

| Kind | Recipe value | Evaluator method on `mut params: Params` |
| --- | --- | --- |
| `Float` | Finite f64 | `take_float` |
| `Integer` | Signed i64 written as a JSON integer. Both `2.0` and `2.5` fail. | `take_integer` |
| `Boolean` | `true` or `false` | `take_boolean` |
| `Text` | UTF-8 string of at most 256 bytes without control characters | `take_text` |
| `Vec3` | Three finite XYZ coordinates | `take_vec3` |
| `Points` | Array of XYZ triples | `take_points` |
| `Faces` | Array of polygons, each an array of zero-based u32 indices | `take_faces` |

## Identities, storage and measurements

For a node ID, the BLAKE3 input is the length-prefixed operation name, u32 version, parameter count, sorted length-prefixed names and typed value digests, then ordered 32-byte input IDs. Lengths and counts use u64. All numbers use little-endian bytes.
Hash every input occurrence, including repeated IDs. Each value starts with a distinct type tag. Hash floats by bits, integers as i64, booleans as a single 0 or 1 byte, text as length-prefixed UTF-8 and faces with a length before each polygon's indices.
Inline and stored values have the same identity. Labels, provenance, locations and unit labels do not change geometry IDs.

The revision ID is the BLAKE3 digest of the JSON record containing the recipe ID, named part IDs, recorded inputs, settings and optional parent.
The recipe ID hashes the normalized recipe JSON, including node labels and unused calls, with source locations omitted.
With the same parent, changing only script layout or a JSON call's `location` preserves both IDs.
Older revisions keep their original IDs on disk. Saving an older recipe that contained locations gives it a new ID.

The project defaults to `.matterwright/` in the current directory. Use `--project <folder>` to select another store.
Identity-addressed files use 64 hexadecimal digits as names. Writers flush a temporary sibling and rename it into place.

| Directory | Contents |
| --- | --- |
| `objects/` | Versioned mesh bytes keyed by node ID |
| `measurements/` | Optional `run` measurements keyed by node ID, with a digest covering the format, node ID and JSON bytes |
| `literals/` | Large arrays keyed by typed value digest |
| `recipes/` | Normalized recipes without source locations, keyed by JSON digest |
| `revisions/` | Records of recipe, parts, inputs, settings and parent, keyed by JSON digest |
| `review/` | Mutable notes, answers and PNGs, generated GLBs and descriptions, server state and locks. Keep these separate from revision identity. |

Runs save independent revisions by default. Use `mw run <file> --parent <revision>` to record an edit.
Load records with `session.store().revision(id)`. `Scene::parts()` and `Revision::parts` map part names to node IDs. `Revision::diff` returns the sorted names of added, removed and changed parts.

The core is generic over `Artifact`, which supplies encoding, decoding and a byte estimate. The default session cache budget is 16 MiB of estimated artifact bytes. Eviction is least recently used. Oversized results bypass memory caching. Shared topology counts toward each entry and callers can retain their own references.

[Mesh format v1](../crates/mw-geom/src/binary.rs) starts with `MWM\0`, then seven little-endian u32 values for version, vertex count, index count, offset count, crease count, group count and reserved zero.
The aligned arrays hold f64 XYZ triples, crease records (two u32 endpoints and f64 sharpness), u32 indices and u32 offsets including a final sentinel. Groups follow the arrays. Each has a byte-counted UTF-8 name and counted face IDs, both counts u32.
Each crease must follow a face edge with the same sharpness in either direction.

Measurements use planar polygon area vectors and sum the magnitudes of signed volumes per connected shell. Volume is null for no faces, edges without exactly two opposite uses, or overlapping shell bounds where nesting is uncertain. Basic measurements skip self-intersection.
The CLI emits units, revision and per-part IDs and measurements. With `--stats`, `cache_hits` counts `memory` and `disk` mesh hits plus `measurements` hits. A `measurements` visit times the lookup in nanoseconds and loads no mesh. Only successful `computed` visits increment `computed`. Mesh timings include retrieval or computation and publication, which may overlap measurement. They exclude input evaluation, waiting for measurement after publication and restoring a missing mesh file after a memory hit.
If evaluation fails, `--stats` emits the trace on stdout and the diagnostic stays on stderr. A `failed` visit counts toward neither hits nor successful computations.
Peak bytes cover the evaluating process lifetime through the sample. In `serve` this measures the helper. Linux reads `VmHWM` from procfs and Windows reads `PeakWorkingSetSize`. An unavailable counter yields null.

## Add an operation

Follow [the geometry registrations](../crates/mw-geom/src/ops.rs). Implement `fn(Params, &[Arc<Mesh>]) -> Result<Mesh, String>` and register one `Operation<Mesh>` with metadata, typed parameters and the function pointer.
Declare `inputs` in order. Set `repeat_last: false` for fixed arity. Set it to `true` with a nonempty list to repeat the last kind while keeping any preceding inputs fixed.
Take each resolved argument once, for example `let size = params.take_vec3("size")?;`. Arrays move without copying. Inputs are shared in declared order. Return a specific reason on failure and let the session add context.
Keep evaluators deterministic. Change the operation version whenever an existing call could produce different geometry. The registry drives validation, call generation and both references without a CLI dispatch change.
