# Matterwright · Stating computed shapes in the command language

18 December 2026 · Research snapshot · [Current language](adr/0017-command-language.md) · [Plan](plan.md)

**Keep the grammar and add operations.** The gap the trials show is in the operations. A script has no way to bend a surface by a formula or to join rows of points without listing every face. Two new operations could close much of that gap (untested), and both hosts would get them from the [one registry](adr/0002-one-registry.md). Variables, loops and an embedded language cost more and have less evidence behind them so far. Keeping only Python is a real alternative, and the running comparison decides it.

## Recommendation

| Rank | Option | Why |
| ---: | --- | --- |
| 1 | **C. Richer operations** | Add `deform` (move every vertex by a formula) and `net` (join rows of points into faces). The language stays flat. Node identities stay portable because they hash the formula text. |
| 2 | **A. Leave it as it is** | The default until C proves itself. With the current commands both models delivered accepted organic shapes. Computing in Python already works. |
| 3 | **G. Python only** | Already computes, and verified in all six complete organic sittings. Gives up the short form, replay without running code and a host without Python. Moves to first if Python also wins the dimensioned and invented briefs. |
| 4 | **F. Computed data by reference** | A small aid for arrays an agent has already computed elsewhere. It shortens scripts and leaves the calculation outside the stored model. |
| 5 | **B. Constants and arithmetic** | Helps linked dimensions. It does nothing for a surface, and no completed sitting needed it. |
| 6 | **E. Embed a language** | Gives full computing power at the cost of a second language to learn, a larger core and the same floating-point problem. Python already fills this role. |
| 7 | **D. Our own loops and functions** | Shortest for repeated parts. It turns a notation into a programming language that this project must design, document and maintain. |

**The choice in three lines.**

| Choice | What speaks for it | What it costs |
| --- | --- | --- |
| Keep both interfaces | Commands were shorter and faster on the dimensioned subject. Python kept the calculation on the organic ones. | Two guides, two sets of tests and an agent that must pick |
| Keep only Python (G) | One guide. Loops, formulas and constants exist today. | The losses listed under G, and about 11 to 15 MiB more memory per process |
| Let the command language compute (C first, then B, D or E) | A delivered script would keep its calculation and stay free of side effects. | New code and a longer reference. No trial has tested it. |

C does not depend on this choice, because Python would get the same operations.

**Smallest experiment.** Run it after the full language comparison ends, in this order.

1. *Replay, no model calls.* Rewrite the point-producing code of the delivered organic Python sources with `grid`, `deform` and `net`. Stop if most of it does not fit. This is the cheapest way to prove C wrong.
2. *Portability check in CI.* Run one script on both systems CI uses. Compare node IDs and mesh bytes.
3. *Trial.* Give the command language with and without the two operations to both models on three new briefs: a dimensioned assembly with a hole circle, a branching organic form and an invention described only in words. Use neither the petal nor the tooth. One repeat is 12 trials or 24 sittings, about three hours at the sitting times below (estimate).

Fix the rule for success before starting. A suggested rule: verification does not fall on any brief, models choose the new operations unprompted on the organic and invented briefs, the delivered source contains the calculation instead of its results, and output tokens or revision time fall there. The assembly brief can only show that a longer reference does no harm.

**Wait for the full comparison** before changing anything the trials use. [The comparison](plan.md) holds the operations constant, so adding one midway would spoil it. Its result also decides whether B, D, E and F matter at all. If Python wins overall, G makes them unnecessary.

## What this project measured

**Eleven trials were complete at 18:17 UTC on 18 December 2026.** Ten have an initial sitting and a revision and one stopped after its initial sitting, so this covers 21 sittings. Four trials are measured (one dimensioned locator), six are organic (a tooth and a petal) and one is invented, in commands only. Two organic trials were invalid and are excluded, one per interface, both from GPT-6.3-Astra. Every cell is one repeat. Nothing here is a significance claim.

| This project measured | Measured, commands | Measured, Python | Organic, commands | Organic, Python | Invented, commands |
| --- | ---: | ---: | ---: | ---: | ---: |
| Sittings | 4 | 4 | 6 | 6 | 1 |
| Verified | 4 | 4 | 5 | 6 | 0 |
| Source size, characters | 380–441 | 3,289–12,398 | 11,541–66,253 | 9,549–22,660 | 12,238 |
| Delivered triangles | 780–2,060 | 784–2,060 | 8,192–173,568 (5 files) | 5,824–221,184 | none delivered |
| Sitting time, seconds | 37–341 | 60–409 | 354–1,200 | 122–633 | 1,200 |
| Output tokens, reasoning included | 731–36,053 | 1,500–44,359 | 20,859–76,299 (one missing) | 3,448–78,672 | 148,094 |
| Engine runs / failed | 11 / 0 | 37 / 0 | 35 / 2 | 56 / 1 | 26 / 0 |
| Peak memory of an engine run, MiB: median (range) | 6.6 (5.9–6.8) | 21.1 (20.5–23.3) | 6.6 (5.2–88.3) | 25.8 (20.2–244.4) | 7.5 (6.1–7.9) |
| Peak memory of a sitting, MiB | 24.1–61.5 | 39.7–60.1 | 24.2–88.3 | 46.0–544.7 | 31.9 |

**Triangles.** The grade files hold file sizes and no triangle counts. Command counts come from the engine's export reports. For Python, five of ten deliveries have a logged triangle or face count. The other five are inferred from file size, either because it matches a counted file or because the exporter writes 84 bytes per triangle plus a short header when no vertices are shared. Density followed the model and its subdivision level more than the interface: on the petal and the tooth, Gemini 4 Neon delivered 5,824 to 47,104 triangles and Astra 173,568 to 221,184.

**Memory.** The two interfaces are not measured alike. Each command is a fresh process. A Python figure is the peak of the whole script so far, including the interpreter and any sheet or comparison it made earlier. The locator is the fairest pair because its meshes match in size.

The organic columns hold different mixes of model and subject. Only these sets match in model and subject across interfaces.

| Matched totals, this project measured | Commands | Python |
| --- | ---: | ---: |
| Locator, both models: seconds | 587 | 735 |
| Locator, both models: output tokens | 52,161 | 64,659 |
| Tooth and petal, Gemini 4 Neon: seconds | 2,280 | 2,060 |
| Tooth and petal, Gemini 4 Neon: output tokens | 264,948 | 229,828 |
| Tooth and petal, Gemini 4 Neon: uncached input tokens | 609,117 | 530,457 |

**How the point data was produced**

| Sittings | Method | Basis |
| --- | --- | --- |
| Locator, commands (4) | No point data. The script states boxes, cylinders and one cut. | Delivered source |
| Locator, Python (4) | Named constants passed to boxes, cylinders and a turned profile. | Delivered source |
| Tooth first sitting and both petal sittings, commands, Gemini (3) | Computed beside the language in shell scripts, rounded to at most four decimals and written in as literals. | Recorded commands and delivered source |
| Tooth revision, commands, Gemini (1) | The earlier literals were kept and edited directly. | Recorded edits |
| Tooth, commands, Astra (2) | Very likely computed beside the language, then patched for the revision. | Inference, below |
| Invented subject, commands, Gemini (1) | Written straight into the file: 154 points and 29 boxes placed one by one. The log shows no calculating command. | Recorded commands and delivered source |
| Tooth and petal, Python (6) | Computed inside the interface from small tables and formulas. | Delivered source |

**File size does not show that a model typed the numbers.** Astra's tooth script holds 1,717 points in 66,033 characters, about 40,500 proxy tokens. The whole sitting reported 20,859 output tokens, and the file was written five times. Of its coordinates, 491 carry 11 or 12 decimals. The log names a code tool without recording what it ran. The numbers therefore probably came from code. An excluded Astra petal trial shows the same pattern, as this project measured. In its first sitting the script, with an 18 by 49 cage, was written whole 11 times while the sitting reported 15,219 output tokens, 5,427 of them reasoning. Beside it were 52 calls to a code tool whose input the log does not record. That cage was therefore computed beside the language too. No sitting shows a dense cage typed out. The invented sitting did write its 154 points directly, all in small hand-shaped meshes.

**What the records say**

- **A third of every organic script is face indices.** They take 33–38% of the proxy tokens in all six organic command scripts and 23% of the invented one. Nearly all the rest is vertices. Python sources build the faces in a loop.
- **The calculation is lost.** The delivered command script keeps the results without the formula. In the Gemini petal revision, the model parsed its own script text to recover the cage before it could edit it. That revision took 673 seconds against 547 in Python. This is one pair.
- **A local edit did not need it.** Both tooth revisions patched a few lines of the existing script. One changed a single scale factor on a named piece and added two face selections.
- **The missing calculation did not stop delivery.** All three organic command trials delivered an accepted shape in the first sitting.
- **The unfinished organic revisions are not evidence against the language.** In both, the model was ready within three minutes and the rest went to a self-intersection test that compares every pair of triangles ([issue 58](https://github.com/millZach/Matterwright/issues/58)). The tooth revision finished its last engine call 45 seconds in and spent the other 19 minutes on one test of 15.1 billion pairs (173,568 triangles). The excluded petal revision ended the same way. Its checks ran 166 seconds in, a test of 87.3 billion pairs (417,792 triangles) then ended without a result after about 14 minutes, and a test of 341 million pairs on a coarser copy (26,112 triangles) was still running when time ran out.
- **The invented sitting failed for another reason.** It reached the limit without exporting a file. Of its 26 engine runs, 17 were small test scripts, mostly looking for the cuts that left self-intersections. Its points were never the obstacle.
- **The invented source asks for `net` more than for a loop.** All five of its meshes are rows of points joined into closed tubes, and four of them repeat one face list. Those four shrink from 30 to 12 mm tall, but each has its own proportions. Its 29 boxes have 27 different sizes and follow no visible rule. A loop or a scaling `repeat` would have saved it little.
- **Dimensioned work favours the short form so far.** Commands took less time for both models. The Python files also carry checks, cameras and export code around a few modelling calls.
- **One formula would not hold a delivered petal.** Astra's petal source defines 12 functions and has 21 loops or comprehensions. It samples an outline by arc length, applies a table of folds and normalizes against a maximum. `deform` covers the height formula. It does not cover that outline.

**What they cannot say.** There is no repeat, one dimensioned subject and one invented sitting without its Python counterpart. The two models report tokens differently, so compare interfaces within a model only. The trial kit counted 11,725 characters for the command reference and 11,344 for Python.

**What the petal alone cannot show.** It is one open sheet, which is the ideal case for a formula over a grid. It says nothing about branching, closed ends, exact dimensions, holes, separate parts or repetition with a changing size.

## What limits any change

**Anything resolved to numbers needs the same bits everywhere.** [A node identity](adr/0003-recipe-identities.md) hashes floats by their bits. One different last bit gives a new node ID, a new ID for everything built on it and a miss in the [stored measurements](adr/0024-stored-measurements.md).

- Rust documents that `sin`, `cos`, `exp` and `powf` have [non-deterministic precision](https://doc.rust-lang.org/std/primitive.f64.html) that varies by platform and Rust version, and can differ within one execution. It guarantees `sqrt` and `mul_add` to be correctly rounded.
- Python has the same weakness today. CPython's `math` module is [mostly thin wrappers around the platform C library](https://docs.python.org/3/library/math.html). A Python source that calls `sin` can produce different node IDs on Windows and Linux. The saved recipe keeps the numbers, so replaying a stored revision is still exact.
- Sculta-Pipe states the same limit: `sin`, `cos`, `atan2` and `pow` [can differ in the last bit between native and WASM](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md#expression-maths).
- Rounding to four decimals hides most such differences. A value beside a rounding boundary can still fall either way.

**Two ways to get stable values.** The [`libm` crate](https://github.com/rust-lang/compiler-builtins/blob/master/libm/README.md) is a pure Rust port, MIT by [its manifest](https://github.com/rust-lang/compiler-builtins/blob/master/libm/Cargo.toml), and already in this project's lock file at 0.2.16 through the Manifold bindings. Its [architecture-specific code](https://github.com/rust-lang/compiler-builtins/blob/master/libm/src/math/arch/mod.rs) covers operations such as `sqrt`, `fma` and rounding. Sine is [ordinary Rust arithmetic](https://github.com/rust-lang/compiler-builtins/blob/master/libm/src/math/sin.rs). Identical results on 64-bit systems are therefore likely. The project does not promise them, so CI must check. [CORE-MATH](https://core-math.gitlabpages.inria.fr/) offers correctly rounded binary64 functions in C under MIT and reports that Houdini 22 uses it. Correct rounding leaves one right answer, so a version change cannot move it.

**Existing operations already separate identity from bits.** `rotate`, `sphere`, `revolve` and `sweep` compute sines during evaluation. Their node IDs hash the parameters, so they match everywhere even if a mesh differs in a last bit. Whether the bytes do match between Windows and Linux has not been measured. A formula stored as a parameter inherits this behavior. A formula resolved to literals does not.

## Prior art

### Modelling languages

| Project | How it states computed shapes | License |
| --- | --- | --- |
| OpenSCAD | [List comprehensions](https://en.wikibooks.org/wiki/OpenSCAD_User_Manual/List_Comprehensions) with `for`, `let`, `if` and `each` build point lists. [Variables](https://en.wikibooks.org/wiki/OpenSCAD_User_Manual/General) hold one value per scope and the last assignment wins, which the manual calls counter-intuitive. | [GPL-2.0](https://github.com/openscad/openscad/blob/master/COPYING) |
| KCL (Zoo) | [Functions](https://zoo.dev/docs/kcl-lang/functions) and [ranges](https://zoo.dev/docs/kcl-lang/arrays). [`patternTransform`](https://zoo.dev/docs/kcl-std/functions/std-solid-patternTransform) takes a function from copy number to transform. Its authors chose code as the stored model for [parameters, reuse and language models](https://zoo.dev/research/introducing-kcl). | [MIT](https://github.com/KittyCAD/modeling-app/blob/main/LICENSE) |
| CadQuery | Ordinary Python. [`parametricSurface`](https://cadquery.readthedocs.io/en/latest/classreference.html) samples a function of two numbers on an N by N grid and fits a surface. | [Apache-2.0](https://github.com/CadQuery/cadquery/blob/master/LICENSE) |
| build123d | [Ordinary Python](https://build123d.readthedocs.io/en/latest/) over a solid kernel. | [Apache-2.0](https://github.com/gumyr/build123d/blob/dev/LICENSE) |
| JSCAD | [JavaScript](https://github.com/jscad/OpenJSCAD.org). [`extrudeFromSlices`](https://github.com/jscad/OpenJSCAD.org/blob/master/packages/modeling/src/operations/extrusions/extrudeFromSlices.js) calls a function per slice and joins the walls. | [MIT](https://github.com/jscad/OpenJSCAD.org/blob/master/LICENSE) |
| ImplicitCAD | An OpenSCAD dialect in which a parameter can be a function, as in [`twist(h) = 35*cos(h*2*pi/60)`](https://github.com/Haskell-Things/ImplicitCAD#readme). | [AGPL-3.0](https://github.com/Haskell-Things/ImplicitCAD/blob/master/LICENSE) |
| libfive and Studio | Shapes are functions of position, scripted through [Scheme or Python bindings](https://github.com/libfive/libfive#readme). No language of its own. | [MPL-2.0 library, GPL Studio](https://libfive.com/) |
| Curv | A [pure functional language](https://github.com/curv3d/curv#readme) whose shapes are functions. The repository has moved to Codeberg. | [Apache-2.0](https://github.com/curv3d/curv/blob/master/LICENSE) |
| ShapeScript | `for` loops inside [paths](https://github.com/nicklockwood/ShapeScript/blob/main/docs/src/paths.md), plus [`loft`](https://github.com/nicklockwood/ShapeScript/blob/main/docs/src/builders.md) through differing sections. | [MIT](https://github.com/nicklockwood/ShapeScript#readme) |
| Sculta-Pipe | Near Matterwright's pipes, with [macros, comprehensions and arithmetic](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md). Caps 512 items per range and 8,192 comprehension steps. | [GPL-3.0-or-later](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/Cargo.toml#L24) |

Most of these ended up with loops or a host language. Three also put the formula inside one operation: CadQuery, JSCAD and ImplicitCAD. Matterwright can take that idea alone because Python already covers the rest.

### Fields: one formula, many points

**Both major node systems let a formula drive every point in one step.** Blender describes a field as [a function whose result is calculated many times with different input data](https://docs.blender.org/manual/en/latest/modeling/geometry_nodes/fields.html) and uses Set Position as its example. Houdini's [Attribute Wrangle](https://www.sidefx.com/docs/houdini/nodes/sop/attribwrangle.html) runs a text snippet on every point. The snippet reads and writes [`@P`](https://www.sidefx.com/docs/houdini/vex/snippets.html). `deform` is that wrangle cut down to positions, with no loops or access to other geometry. Houdini's own page warns that wrangle code is very easy to get wrong.

### Small languages made for embedding

| Language | Deterministic and bounded | Floats | Size, as each project reports | License |
| --- | --- | --- | --- | --- |
| [Starlark](https://github.com/bazelbuild/starlark/blob/master/spec.md) in [Rust](https://github.com/meta/starlark-rust) | Specified as deterministic. No recursion or unbounded loops. | IEEE 754 double. The specification has no sine. | [695 KB crate](https://crates.io/api/v1/crates/starlark), [38 direct dependencies](https://github.com/facebook/starlark-rust/blob/main/starlark/Cargo.toml) (this project counted) | Apache-2.0 |
| [CEL](https://github.com/google/cel-spec/blob/master/doc/langdef.md) in [Rust](https://github.com/cel-rust/cel-rust) | Terminating and free of side effects | 64-bit IEEE. The definition lists no sine. | [252 KB crate](https://crates.io/api/v1/crates/cel) | [Apache-2.0](https://github.com/google/cel-spec/blob/master/LICENSE) specification, MIT crate |
| [Jsonnet](https://jsonnet.org/ref/spec.html) | Pure values. This review found no bound on evaluation in the specification. | IEEE double. [Has `std.sin`](https://jsonnet.org/ref/stdlib.html) without a stated precision. | Not found | [Apache-2.0](https://github.com/google/jsonnet/blob/master/LICENSE) |
| [Dhall](https://github.com/dhall-lang/dhall-lang#readme) | Always terminates | [The standard](https://github.com/dhall-lang/dhall-lang/blob/master/standard/beta-normalization.md) gives `Double` only conversion to text, so it cannot compute coordinates. | Not found | [BSD-3-Clause](https://github.com/dhall-lang/dhall-lang/blob/master/LICENSE) |
| [CUE](https://cuelang.org/docs/reference/spec/) | Not established by the pages read | Decimal floats, yet [`math.Sin`](https://pkg.go.dev/cuelang.org/go/pkg/math) takes `float64`. Written in Go. | Not found | [Apache-2.0](https://github.com/cue-lang/cue/blob/master/LICENSE) |
| [Rhai](https://github.com/rhaiscript/rhai) | [Unbounded by default](https://rhai.rs/book/safety/max-operations.html). The host can cap operations. | `f64` with [`sin` and `cos`](https://rhai.rs/book/language/num-fn.html). `libm` is wired only to the [`no_std` build](https://github.com/rhaiscript/rhai/blob/main/Cargo.toml). | [525 KB crate](https://crates.io/api/v1/crates/rhai), 8 required dependencies (this project counted) | MIT or Apache-2.0 |
| [Lua 5.4](https://www.lua.org/manual/5.4/manual.html) | Unbounded unless the host sets a count hook. Table traversal order is unspecified. | Usually IEEE double | [Library 484 KB](https://www.lua.org/about.html) on 64-bit Linux, for 5.5.1 | [MIT](https://www.lua.org/license.html) |

**None of them specifies the last bit of a sine.** Adopting one would not remove the identity problem. The host would still have to supply its own functions.

### What studies of language models measured

- **Format matters, and fewer features did not help.** [P3D-Bench](https://arxiv.org/html/2606.11152v2) ran eleven general models on 400 text, 400 image and 203 assembly cases. On text descriptions, judges scored all nine models tested higher in OpenSCAD than in a minimal JSON format. On images, valid programs ranged from 0.98 to 1.00 for OpenSCAD and from 0.34 to 0.94 for CadQuery. The authors trace most CadQuery failures to wrong arguments. The formats differ in their operations as well as their grammar, so this does not isolate loops.
- **A short grammar teaches an unseen language partway.** On [CangjieBench](https://arxiv.org/html/2603.14501v1), 248 tasks in a general-purpose language, GPT-5 passed 4.3% with no help and 53.8% with a 2,146-token grammar. An agent that could consult the documentation passed 77.6%.
- **Without documentation an unfamiliar language can fail completely.** Frontier models passed [0% of instruction and tutorial tasks in FORM](https://arxiv.org/abs/2609.23367) in one attempt with no documentation.
- **Grammar in the prompt helps with domain languages.** [Grammar prompting](https://arxiv.org/abs/2305.19234) reported competitive results on parsing, planning and molecule tasks. None is geometry.
- **Coordinates are expensive as text.** [LLaMA-Mesh](https://arxiv.org/html/2411.09595v1) notes that decimal vertices give long token sequences. It rounds them to 64 steps per axis and trains on meshes of at most 500 faces.

This review found no study that changes only the presence of arithmetic, loops or a formula operation in a modelling language. The experiment above would be a first measurement.

## Options compared

**Three subjects.** A *bracket*: an 80 by 60 by 6 mm plate with four bolt holes and a bore. A *petal*: one curved, rippled sheet on a 17 by 17 cage. A *fin ladder*, invented for this note: twelve fins climb a post, each turned 25 degrees and shorter than the last.

Proxy tokens follow [0017](adr/0017-command-language.md). These scripts were written for this note and have not been run, and all counts are this project's estimates. The petal formula is far simpler than any delivered petal.

| Option | Bracket | Petal | Fin ladder |
| --- | ---: | ---: | ---: |
| A. As it is | 104 | 6,767 | 437 |
| B. Constants and arithmetic | 136 | 6,767 | 622 |
| C. `deform` | 104 | 126 | 111, similar shape |
| C. `net` with typed points | 104 | 4,207 | not applicable |
| D. Comprehensions | 94 | 211 | 97 |
| E. Starlark or similar | 129 | 228 | 128 |
| F. Array by reference | 104 | 49, plus 224 for a program beside it | 437 |
| G. Python only | 140 | 243 | 139 |

### A. Leave the language as it is

```text
units mm
plate=box size=[80,60,6]
bolts=cylinder bottom_radius=3.3 top_radius=3.3 height=10 | translate offset=[-30,-20,0] | repeat count=2 offset=[60,0,0] | repeat count=2 offset=[0,40,0]
bore=cylinder bottom_radius=10 top_radius=10 height=10 segments=64
bracket=difference plate bolts bore
part bracket=bracket
```

- **Writing it.** The bracket is already short because `repeat` states the hole pattern. The petal needs 289 points and 256 faces. The ladder needs one line per fin, such as `f1=box size=[9.5,1,3] | translate offset=[5.75,0,2.2] | rotate angle=25`.
- **Identities, errors, reference and core.** No change.
- **Trials.** For: every locator passed and commands were faster there. Against: the calculation behind organic shapes is lost. Unknown: an agent without a shell could not have computed those points at all.

### B. Constants and arithmetic in values

```text
let w=80 d=60 t=6 inset=10 r=3.3
plate=box size=[w,d,t]
bolts=cylinder bottom_radius=r top_radius=r height=t+4 | translate offset=[inset-w/2,inset-d/2,0] | repeat count=2 offset=[w-2*inset,0,0] | repeat count=2 offset=[0,d-2*inset,0]
```

- **Writing it.** One edit to `w` moves the holes with the plate. That is worth more than the 32 extra tokens when dimensions are linked. The petal does not change. The ladder gets longer.
- **Identities.** Values resolve before hashing. The four basic operations and `sqrt` are safe. Leave sine out or pin it. `show` prints the recipe, so the names vanish unless the project also stores the source.
- **Errors.** The parser holds the position of each expression and can point at it. A range error found later would show the computed number beside the author's expression.
- **Cost (estimate).** About 300 lines in a [language crate](../crates/mw-lang/README.md) that has 686 today (this project counted), and some 200 characters of reference.
- **Trials.** The locator revision changed one diameter, typed twice as two radii. Nothing in the records asks for this yet. A larger assembly might.

### C. Richer operations

```text
petal=grid width=2 depth=1 x_divisions=16 y_divisions=16 | deform formula="v=y+0.5; s=x; x=s*(2.5+26*sin(2.3*v)^1.2); y=48*v-6*s^2*v^4; z=9*v^3+7*s^2*v+1.2*v^3*sin(11*s+2)" | subdivide levels=2 boundary="all"

fins=box size=[10,1,3] | translate offset=[6,0,0] | repeat count=12 offset=[0,0,2.2] angle=25 | deform formula="k=1-0.022*z; x=x*k; y=y*k"
```

- **`deform`** takes any mesh and runs a list of assignments once per vertex. It reads position and normal, and writes position. Twist, taper, bend and displacement become formulas, so they need no operation of their own. Faces, groups and creases carry over. The work is bounded by formula length times vertex count, with no loops or calls.
- **`net`** takes rows of points and a column count and supplies the faces, optionally closing rows into rings and capping the ends. A loft through sections is one `net`. It suits tables of section data like those in the delivered Python tooth source, and would drop the face indices wherever the surface is a plain sheet or tube. Forks still need `mesh` and `weld`.
- **Limits.** The ladder differs from the other options: `deform` narrows each fin with height instead of shortening it rigidly. Rules such as "every third fin is longer" stay awkward. A cage or lattice operation could come later if trials ask for it.
- **Identities.** The node hashes the formula text and its input. The ID is the same on every platform. Reformatting a formula changes the ID and costs one recomputation. With a pinned maths library the mesh should match too. Any change to a function's results needs a new operation version, as for any evaluator.
- **Errors.** Text parameters stop at 256 bytes, so formulas need their own value kind and a larger limit. Check the syntax when the script is read, in both hosts, and report the position inside the formula. For a non-finite result, name the expression, the vertex and its position. This must not widen the gap in [issue 31](https://github.com/millZach/Matterwright/issues/31).
- **Cost (estimate).** A draft of the added reference text is 560 characters, about 5% of today's command reference. The code might be 500 to 700 lines plus `libm`, which the lock file already holds. Memory grows with the mesh alone. All of this must be measured.
- **Write the evaluator or reuse one.** [exmex](https://github.com/bertiqwerty/exmex) is the closest fit: [MIT](https://github.com/bertiqwerty/exmex/blob/main/LICENSE-MIT) or Apache-2.0, active this month, and the host supplies [its own operator table](https://github.com/bertiqwerty/exmex/blob/main/src/operators.rs), `sin` included. It would add `regex` and `smallvec` and about 7,400 lines (this project counted) to replace perhaps 200 to 300 of ours (estimate). Assignments, name checks and error positions would still be ours. [fasteval](https://github.com/likebike/fasteval) is [MIT](https://github.com/likebike/fasteval/blob/master/LICENSE) without dependencies, but [built-in names win over the host's](https://github.com/likebike/fasteval/blob/master/src/parser.rs) and its `sin` is [Rust's own](https://github.com/likebike/fasteval/blob/master/src/evaler.rs). Current [evalexpr](https://github.com/ISibboI/evalexpr/blob/main/Cargo.toml) is AGPL-3.0 and ruled out. Writing a small one looks better, with exmex as a cross-check in tests.
- **Trials.** For: all three complete organic Python trials build their cage from section tables or height formulas, which is what `net` and `deform` state, and the five invented meshes are all `net` shapes. Against: the delivered petal outlines need more than one formula. Unknown: whether a model would choose `deform` or go on computing in its shell.

### D. Loops, comprehensions or functions of our own

```text
fins=[box size=[10-0.5*i,1,3] | translate offset=[6-0.25*i,0,2.2*i] | rotate angle=25*i for i in 0..11]
ladder=join post fins
```

- **Writing it.** Best for repetition with a changing size, and compact for the petal.
- **Identities.** Everything resolves to literals, so it needs pinned maths before any sine. One comprehension becomes many nodes, and each needs a stable generated label because [labels enter the revision ID](adr/0003-recipe-identities.md).
- **Errors.** One source position now stands for many calls. A message must also carry the loop values.
- **Cost (estimate).** 800 lines or more, limits on iterations and output, and 600 to 1,000 characters of reference. [Sculta's limits](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md) show how much there is to specify.
- **Trials.** Organic Python sources use 21 to 37 loops or comprehensions each, so models do reach for them. That argues as well for Python as for a second looping language.

### E. Embed an existing language

```text
fins = [s.box(size=[10 - 0.5 * i, 1, 3]).translate(offset=[6 - 0.25 * i, 0, 2.2 * i]).rotate(angle=25 * i) for i in range(12)]
s.part("ladder", post.join(*fins))
```

- **Writing it.** Nearly identical to today's Python host. Starlark fits best: deterministic, bounded and close to Python.
- **Identities.** As in D. The host must supply `sin` and the rest from a pinned library.
- **Errors.** The embedded evaluator can report positions, and each call must carry its position into the recipe as Python calls do now.
- **Cost.** The largest dependency of any option. Effects on binary size and memory are not measured. It could run in a helper that exits.
- **Trials.** No evidence separates it from Python. Its real case is a host without Python, which no trial covers.

### F. Computed data by reference

```text
petal=mesh vertices={"file":"petal.points.json"} faces={"file":"petal.faces.json"} | subdivide levels=2 boundary="all"
```

**Most of the parts exist.** A run stores point and face arrays of 4,096 bytes or more, which is 171 points. `show` prints them as `{"literal":"64hex"}`, and later scripts in the same project may use that form. Four things are missing.

1. A way to store an array without running a script that contains it, and to learn its ID.
2. A form that works in a new project. An ID alone fails there, so a delivered script would not rebuild from scratch. A file name beside the script, resolved to an ID when read, would.
3. Any record of how the numbers were made. At minimum, record the file digest as `import` does.
4. Errors that name the file and the position in it.

- **Identities.** Unchanged. Stored and inline arrays already hash alike. Numbers computed on another system may differ, as in Python today.
- **Cost (estimate).** 150 lines and 150 characters of reference. The parser reads no files today, so the engine should resolve the name.
- **Trials.** For: it matches what the models already do beside the language. Against: it keeps the calculation outside the model, the weakness the petal revision exposed.

### G. Python only

The ladder reads as in E, with an import, a `Scene` and a closing `run()`.

**What could go, and what stays** (this project counted the lines)

| Piece | Today | With Python only |
| --- | --- | --- |
| [Language crate](../crates/mw-lang/README.md) | 686 lines, plus 486 of tests | The parser and the signature guide go, about 600 lines. `print` is 26 lines and could stay. |
| `show` and `import` | Print a script | Need another text. The recipe JSON exists already. Generated Python would be new code. |
| Stored revision | Normalized recipe JSON | No change and no migration. It never held a script. |
| `mw run` | Reads a script, or a recipe if the name ends in `.json` | Reads recipes only. Python already sends recipes. |
| Rebuilding a delivery | `mw` runs the script and exports it | Python runs the delivered file |
| Examples | Three scripts (24 lines), the same three in Python (60), four JSON recipes | The scripts go. Tests that compare the pairs need a recipe instead. |
| Python guide (105 lines) | Takes signatures from the catalog and slices notes out of the engine's command reference | The notes need a home of their own, and its worked example starts from a script |
| Benchmark and review driver | Write scripts | Move to recipes |

- **Writing it.** Computes today, with one familiar language. Dimensioned work pays for it: the locator took 3,289 to 12,398 characters against 380 to 441, and 25% more seconds and 24% more output tokens in the matched totals. A large part of those files is checks, cameras and export code that the guide could shorten.
- **Identities.** No change to the format. Sines computed in the script keep the platform problem described above. The saved recipe keeps the numbers.
- **Errors.** Already good: argument checks at the call, and the file and line for failures in `run()`.
- **Replay without running code.** A script can only describe a graph. The parser opens no files and evaluates nothing, so reading one from a stranger is safe, though evaluating its geometry can still use memory and time. Delivered Python is a program with the reader's rights. This project's trial runner already refuses to run submitted Python outside a sandbox, though it sandboxes scripts too. Delivering the recipe beside the Python would restore safe replay. It costs about three times the proxy tokens of a script (521 against 151 for [the twelve-call assembly](adr/0017-command-language.md)), and large arrays are stored by reference, so it would need them written out. A host without Python would have only that JSON. `mw` is one program. The Python host needs CPython 3.11 or later and a wheel, and review still needs `mw`.
- **Memory.** [This project's measurements](../crates/mw-py/README.md#measurements) put the Python host 10.6 MiB above `mw` on a box and 10.8 MiB above it on a 2-million-quad grid. In the locator trials the medians differ by 14.5 MiB. That triples a small run and hardly matters for a large mesh. The larger risk is a long script that keeps everything in one process, as in the 544.7 MiB sitting. A helper process moves the geometry out and leaves 16 MiB in the host.
- **Cost (estimate).** Removing about 600 lines and 486 of tests, against 200 to 400 lines of rewiring. The gain is one guide and one interface to teach. It adds no capability.
- **Trials.** For: six of six organic sittings verified. The calculation survives in the source. Against: commands were cheaper on the one dimensioned subject. Unknown: the invented group in Python.

A middle way is to stop teaching commands and keep the crate, so `show` and safe replay stay as they are. It saves no code. It still leaves one language to learn.

## Open questions

- Do `sphere`, `rotate` and `revolve` give identical mesh bytes on Windows and Linux today?
- Will other invented sources need repetition with a changing size? The first one did not. One source from one model cannot settle it.
- Does the short form's advantage hold on a larger assembly? Only one dimensioned subject is measured, and G depends on it.
- Should a saved revision also keep the authored source? Comments, constants and Python code are all lost today.
- Does `net` alone carry most of the benefit? Step 1 of the experiment can tell.

**Sources that could not be opened.** The CORE-MATH source repository refused automated access, so the claims above rest on its project page. Its slides on differences between maths libraries did not load, and are not cited. KCL's cheat sheet for Python users was not found at the address tried.
