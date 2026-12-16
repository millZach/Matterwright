# Stage 1 architecture

A host builds a recipe, asks for named outputs and keeps a session alive for as many edits as it needs.
The [decisions](adr/) record the tradeoffs. [Stage 1](plan.md#stages) defines the broader evaluation.

## Crate map

| Crate | Responsibility |
| --- | --- |
| [mw-core](../crates/mw-core/src/lib.rs) | Typed values, registry, recipes, identity, sessions, storage, revisions, errors and statistics |
| [mw-geom](../crates/mw-geom/src/lib.rs) | Polygon meshes, binary codec, five operations and basic measurements |
| [mw-cli](../crates/mw-cli/src/main.rs) | `mw` host for JSON recipes and operation references |

The other crates compile as empty libraries. Each owns a later part of the work.

| Crates | Planned work |
| --- | --- |
| `mw-solid`, `mw-subdiv` | Manifold solids and Booleans, polygon subdivision |
| `mw-inspect`, `mw-preview` | Checks and findings, CPU review sheets |
| `mw-io` | Mesh import and GLB export |
| `mw-lang`, `mw-py` | Compact language and Python hosts for the same registry |
| `mw-bench` | Memory and speed measurements |

The workspace uses Rust 1.99 or later, edition 2024 and resolver 3. Serde handles JSON with round-trip float parsing.
BLAKE3 uses its pure Rust implementation. The sole unsafe block calls the Windows process counter through windows-sys.

## From script to geometry

1. Start with `Registry::<Mesh>::default()`, call `mw_geom::register` and pass the registry to `Session::open(project, registry, budget)`.
2. Look up an operation with `session.registry().get(name)`. Its `call()` generates a versioned call with defaults. Supply required parameters and input labels. Insert calls into `Recipe::nodes` and name the outputs.
3. `session.prepare(recipe)` resets run counters, validates the graph, binds parameters and computes node identities in dependency order. Iterative traversal accepts forward references and rejects cycles. Only the preparing session can evaluate or save the scene.
4. `session.evaluate(&scene, part)` returns an immutable `Arc<Mesh>`. It checks memory, then disk. A hit skips all inputs of that node. A miss evaluates inputs in order, runs the operation and publishes its result on disk before caching it.
5. `scene.recipe()` produces normalized JSON-ready data with pinned versions, defaults and literal references. `session.save_revision(&scene, parent)` returns the revision ID. Use `session.reopen(id)` to prepare it again.

The core is generic over `Artifact`, which supplies encoding, decoding and a byte estimate. Hosts own sessions and choose their lifetimes. Project paths are resolved on open.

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
- Operation errors carry the local name, affected output names, source location when supplied and the digest once defined. Malformed JSON can fail before a call exists.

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

The BLAKE3 input is the length-prefixed operation name, u32 version, parameter count, sorted length-prefixed names and typed value digests, then ordered 32-byte input IDs. Lengths and counts use u64. All numbers use little-endian bytes.
Hash every input occurrence, including repeated IDs. Each value starts with a distinct type tag. Hash floats by bits, integers as i64, booleans as a single 0 or 1 byte, text as length-prefixed UTF-8 and faces with a length before each polygon's indices.
Inline and stored values have the same identity. Labels, provenance, locations and unit labels do not change geometry IDs.

`mw run <recipe.json> [--project <folder>] [--stats]` uses `.matterwright/` in the current directory by default.
Files use 64 hexadecimal digits as names. Writers flush a temporary sibling and rename it into place.

| Directory | Contents |
| --- | --- |
| `objects/` | Versioned mesh bytes keyed by node ID |
| `literals/` | Large arrays keyed by typed value digest |
| `recipes/` | Normalized recipes keyed by JSON digest |
| `revisions/` | Records of recipe, parts, inputs, settings and parent, keyed by JSON digest |

CLI runs save independent parentless revisions on success. Library callers pass `Some(parent_id)` for an edit.
Load records with `session.store().revision(id)`. `Scene::parts()` and `Revision::parts` map part names to node IDs. `Revision::diff` returns the sorted names of added, removed and changed parts.

The default cache budget is 16 MiB of estimated artifact bytes. Eviction is least recently used. Oversized results bypass memory caching. Shared topology counts toward each entry and callers can retain their own references.

[Mesh format v1](../crates/mw-geom/src/binary.rs) starts with `MWM\0`, then seven little-endian u32 values for version, vertex count, index count, offset count, crease count, group count and reserved zero.
The aligned arrays hold f64 XYZ triples, crease records (two u32 endpoints and f64 sharpness), u32 indices and u32 offsets including a final sentinel. Groups follow the arrays. Each has a byte-counted UTF-8 name and counted face IDs, both counts u32.
Each crease must follow a face edge with the same sharpness in either direction.

Measurements use planar polygon area vectors and sum the magnitudes of signed volumes per connected shell. Volume is null for no faces, edges without exactly two opposite uses, or overlapping shell bounds where nesting is uncertain. Self-intersection is unchecked.
The CLI emits units, revision and per-part IDs and measurements. With `--stats`, each visit records its source and elapsed nanoseconds for retrieval or computation including publication, excluding input evaluation.
If evaluation fails, `--stats` emits the trace on stdout and the diagnostic stays on stderr. A `failed` visit counts toward neither hits nor successful computations.
Peak bytes cover the process lifetime through the sample. Linux reads `VmHWM` from procfs and Windows reads `PeakWorkingSetSize`. An unavailable counter yields null.

## Add an operation

Follow [the geometry registrations](../crates/mw-geom/src/ops.rs). Implement `fn(Params, &[Arc<Mesh>]) -> Result<Mesh, String>` and register one `Operation<Mesh>` with metadata, typed parameters and the function pointer.
Declare `inputs` in order. Set `repeat_last: false` for fixed arity. Set it to `true` with a nonempty list to repeat the last kind while keeping any preceding inputs fixed.
Take each resolved argument once, for example `let size = params.take_vec3("size")?;`. Arrays move without copying. Inputs are shared in declared order. Return a specific reason on failure and let the session add context.
Keep evaluators deterministic. Change the operation version whenever an existing call could produce different geometry. The registry drives validation, call generation and both references without a CLI dispatch change.
